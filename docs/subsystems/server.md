# Subsystem: `hardshelldb`

`hardshelldb` is the server: a program that serves the hardshellDB engine over PostgreSQL's wire
protocol, so `psql` and PostgreSQL drivers can connect to it, and that adds what a shared database
needs and an embedded one doesn't: many databases in one data directory, roles and privileges,
connection rules, activity views, controlled shutdown, and online backup. The package at
`apps/server` holds a library with the server's logic, so tests can run it in-process, and the
`hardshelldb` binary. It will guarantee that a client reaches only what its role is allowed to,
that no SQL makes the server touch files outside its data directory, and that a committed
transaction survives any way the server stops. ADR-0002 (one engine, three ways in) defined its
job, ADR-0021 (protocol 3.0 from one data directory) its protocol and layout, ADR-0015 (synchronous
threads, no async runtime) its threads, and ADR-0010 (TLS and authentication decided in M11.1) its
security.

## Why a thread per connection over the embedded API

PostgreSQL runs one process per connection; the server does the same with threads (ADR-0015):
each connection's thread reads a message, runs it through a `hardshellite` `Connection`, and writes
the reply. A blocking read on one connection never delays another, a slow query occupies only its
own thread, and the code reads top to bottom. The cost is one thread and its stack per connection,
which is why `max_connections` defaults to 100, as in PostgreSQL, and why sites that need
thousands of clients put a connection pooler in front, as they do with PostgreSQL.

The server uses only the public `hardshellite` API (`subsystems/api.md`). It never reaches into the
planner or storage crates, so the server can't bypass a check the engine makes, and the API is
proven complete by a real client of it. Where the server needs more than an application does, such
as describing a statement's types or acting on statements that span databases, the API grows a
documented hook instead.

## The TLS and authentication decision (M11.1)

PostgreSQL clients expect Transport Layer Security (TLS) and the SCRAM-SHA-256 password method
(Salted Challenge Response Authentication Mechanism, RFC 5802 and RFC 7677). Both need
cryptography that Rust's standard library lacks, and `.claude/rules/dependencies.md` rules out
writing it here (ADR-0010). M11.1 writes an ADR that chooses how to get:

- a TLS 1.3 server implementation, and whether to support PostgreSQL 17's direct TLS connections
  (no `SSLRequest`) as well as the `SSLRequest` exchange;
- SHA-256, HMAC, and PBKDF2 for SCRAM-SHA-256, and whether to offer SCRAM-SHA-256-PLUS, which ties
  the login to the TLS connection (channel binding);
- a random number source fit for secrets, for SCRAM nonces, salts, and cancel keys, on all three
  OSes.

The ADR gives the evaluation `dependencies.md` asks for: owners, license, the packages each choice
brings in, and the smallest wrapper module. Everything below describes the interface M11.9 builds,
whatever the choice.

## Data directory and configuration (M11.3)

```text
<data directory>/
  hardshelldb.conf        settings, read at startup
  hardshelldb_hba.conf    connection rules (M12.3)
  hardshelldb.pid         lock file: held with an exclusive lock while the server runs
  global.hsdb             the global database: roles and the list of databases
  base/<id>.hsdb          one file per database, named by its numeric ID
  log/                    log files, when log_directory is set (M12.4)
```

`hardshelldb init -D DIR` creates a data directory with default configuration files, a global
database, a database named `postgres` (the name clients connect to by default), and one superuser
role. A second server on the same directory fails to start, because it can't lock
`hardshelldb.pid` (ADR-0011, one process owns a database file). Each database file has the same
format as an embedded file, so `hardshell` can open a copy for inspection.

`hardshelldb.conf` uses `postgresql.conf`'s syntax: one `name = value` per line, `#` comments, and
values that are bare words, numbers with optional units (`64MB`, `60s`), or single-quoted strings
with `''` for a quote. The file is input from outside the program, so the parser has limits: 1 MiB
per file and 4 KiB per line. An unknown setting fails startup with `42704` (`undefined_object`)
and its line number; a bad value fails with `22023` (`invalid_parameter_value`). Settings and
their defaults are in "Configuration" in `docs/01-architecture.md`; this spec adds the server's:

| Setting | Default | Task |
| :- | :- | :- |
| `superuser_reserved_connections` | 3 | M11.4 |
| `unix_socket_directories` | `/tmp` on Linux and macOS; none on Windows | M11.4 |
| `authentication_timeout` | 60 s | M11.4 |
| `max_message_size` | 64 MiB | M11.4 |
| `idle_in_transaction_session_timeout` | 0 (no limit) | M11.8 |
| `ssl`, `ssl_cert_file`, `ssl_key_file` | `off`, none, none | M11.9 |
| `scram_iterations` | 4096, as in PostgreSQL | M11.9 |
| `log_min_messages`, `log_statement`, `log_directory` | `warning`, `none`, none (stderr only) | M12.4 |

`pg_reload_conf()` rereads the connection rules and the logging settings without a restart; other
server settings need a restart.

## Databases (M11.3)

`CREATE DATABASE name [OWNER role]` adds a row to the global database and creates `base/<id>.hsdb`
with an empty catalog. Files are named by the database's numeric ID, never by its name, so no
database name can become a path. `DROP DATABASE name` fails with `55006` (`object_in_use`) while
any session is connected to it, and otherwise removes the row and then the file. Connecting to a
database that doesn't exist fails with `3D000` (`invalid_catalog_name`). Each open database runs
one background thread for checkpoints (ADR-0015), so client commits don't wait for them.

Both statements act on more than one file, so the engine passes them to the server through the
host interface (`subsystems/api.md`, "What the server needs"); the embedded library rejects them
with `0A000` (`feature_not_supported`).

## Listener, connections, and startup (M11.4)

The server listens on TCP at `listen_addresses` and `port`, and, on Linux and macOS, on a
Unix-domain socket named `.s.PGSQL.<port>` in each of `unix_socket_directories`, where `psql` looks
for it. Until M11.9, it refuses to start if `listen_addresses` names anything but a loopback
address, and it accepts every local connection without a password.

One thread accepts connections. When `max_connections` are open, it refuses the next with `53300`
(`too_many_connections`) without starting a thread; after authentication, a role that isn't a
superuser is also refused while fewer than `superuser_reserved_connections` slots are free. Each
accepted connection gets its own thread, which runs the startup sequence under
`authentication_timeout`:

1. Read the initial message (`subsystems/wire.md`). To `SSLRequest` reply `N` until M11.9, and to
   `GSSENCRequest` always reply `N`. A `CancelRequest` goes to cancellation (M11.8).
2. Check the startup message. Major version 3 is required; a newer minor version, or options that
   start with `_pq_.`, get a `NegotiateProtocolVersion` offering 3.0 (ADR-0021). `user` is required
   (`28000`, `invalid_authorization_specification`); `database` defaults to the user name.
   `client_encoding` must be `UTF8`; `DateStyle` must use ISO output; `TimeZone` must be `UTC` or a
   fixed offset (ADR-0019, fixed-offset time zones only). Other values fail with `22023`.
3. Authenticate (M11.9, then M12.3's rules), and check that the role may connect to the database.
4. Send `AuthenticationOk`, then `ParameterStatus` for `server_version`, `server_encoding`
   (`UTF8`), `client_encoding`, `DateStyle`, `IntervalStyle` (`postgres`), `TimeZone`,
   `integer_datetimes` (`on`), `standard_conforming_strings` (`on`), `application_name`,
   `is_superuser`, and `session_authorization`; then `BackendKeyData` and `ReadyForQuery`.

A failure at any step sends an `ErrorResponse` with severity `FATAL` and closes the connection.
The connection's thread installs nothing global: the binary installs `nadir-core`'s logger as the
callback of `hardshell_core::log` once, at startup (ADR-0004, first-party dependencies only).

## Simple query protocol (M11.5)

A `Query` message may hold several statements, split with `hardshellite::split_statements`. As in
PostgreSQL, they run as one implicit transaction unless the text contains its own `BEGIN` or
`COMMIT`. For each statement the server sends `RowDescription`, `DataRow`s, and `CommandComplete`
with PostgreSQL's command tag (`SELECT 3`, `INSERT 0 1`, `UPDATE 2`, `CREATE TABLE`); an empty
query gets `EmptyQueryResponse`. Results use the text format. The first error sends an
`ErrorResponse`, skips the remaining statements, and rolls back the implicit transaction. Every
`Query` ends with `ReadyForQuery`, whose status byte says idle (`I`), in a transaction (`T`), or in
a failed transaction (`E`).

Rows stream: the thread pulls a batch from `Rows`, encodes it, and writes the output buffer to the
socket whenever it passes 64 KiB, so a connection's memory depends on `work_mem` and the buffer
size, not on the size of the result.

## Extended query protocol (M11.6)

`Parse` prepares a statement, named or unnamed, with optional parameter type OIDs (0 means infer).
`Bind` creates a portal from a statement and parameter values, decoded in text or binary format.
`Describe` reports `ParameterDescription` and `RowDescription` (or `NoData`). `Execute` runs a
portal up to a row limit and sends `PortalSuspended` if rows remain; the portal keeps its place
through the API's owned cursor. After an error, the server discards messages until `Sync`. `Sync`
commits an implicit transaction and sends `ReadyForQuery`; `Flush` sends buffered output. The
unnamed statement and portal follow PostgreSQL's lifetime rules.

Types are reported with PostgreSQL's built-in OIDs (object identifiers): `bool` 16, `bytea` 17,
`int8` 20, `int2` 21, `int4` 23, `text` 25, `float4` 700, `float8` 701, `varchar` 1043, `date`
1082, `time` 1083, `timestamp` 1114, `timestamptz` 1184, `interval` 1186, `numeric` 1700, and
`uuid` 2950. Every type supports the text format. M11.6 lists the types that support the binary
format and checks each binary form against PostgreSQL with `cargo xtask diff-pg`; a binary
parameter or result in any other type fails with `0A000`.

## `COPY` (M11.7)

`COPY table [(columns)] FROM STDIN` and `COPY {table | (query)} TO STDOUT` use the copy
sub-protocol, in the `text` and `csv` formats with `HEADER`, `DELIMITER`, and `NULL` options. `COPY
FROM STDIN` inserts all rows in one transaction; a malformed row fails with `22P04`
(`bad_copy_file_format`) and its line number, and inserts nothing. A client's `CopyFail` ends the
command with `57014` (`query_canceled`), as in PostgreSQL. `COPY` with a file name or `PROGRAM`
fails with `0A000` and never opens a file or runs a program: reading or writing files through SQL
is in scope as a vulnerability (`SECURITY.md`). The binary `COPY` format also fails with `0A000`.

## Cancellation, timeouts, and shutdown (M11.8)

- **Cancel keys.** `BackendKeyData` gives each connection a number and a secret key drawn from the
  secret random source M11.1 chooses. A `CancelRequest` on a new connection with a matching pair,
  compared in constant time, calls the connection's `CancelHandle`; its running statement fails
  with `57014`. The cancelling connection gets no reply and is closed, as the protocol specifies,
  whether the key matched or not.
- **Timeouts.** `statement_timeout` ends a statement with `57014`. A session idle inside a
  transaction longer than `idle_in_transaction_session_timeout` is closed with `25P03`
  (`idle_in_transaction_session_timeout`). A client that doesn't finish startup within
  `authentication_timeout` is disconnected.
- **Shutdown.** `hardshelldb stop -D DIR [--mode smart|fast|immediate]` connects as a superuser and
  calls `hardshell_shutdown(mode)`. `smart` stops accepting connections and waits for sessions to
  end. `fast`, the default, closes every session with `57P01` (`admin_shutdown`), rolls back their
  transactions, checkpoints every database, and exits. `immediate` exits without checkpoints;
  the next start runs recovery. While shutting down, new connections get `57P03`
  (`cannot_connect_now`). Rust's standard library can't install signal handlers without
  `unsafe` code (ADR-0005), so an OS signal such as `SIGTERM` or Ctrl-C ends the process at once,
  as `immediate` does. That is safe, because every commit is in the synced WAL (ADR-0013), and
  process managers should run `hardshelldb stop` as their stop command.

## TLS and SCRAM-SHA-256 (M11.9)

- With `ssl = on`, the server answers `SSLRequest` with `S` and runs the TLS handshake with
  `ssl_cert_file` and `ssl_key_file`; with `ssl = off`, it answers `N`.
- Passwords are stored only as SCRAM-SHA-256 verifiers (a salt, an iteration count, and two
  derived keys), in PostgreSQL's `SCRAM-SHA-256$<iterations>:<salt>$<StoredKey>:<ServerKey>`
  format, never as text. `hardshelldb init --pwfile FILE` sets the first superuser's password from
  a file, because reading a password from the terminal without echo needs raw terminal mode.
- Login runs the SASL exchange: `AuthenticationSASL` lists the mechanisms, then
  `AuthenticationSASLContinue` and `AuthenticationSASLFinal` carry the SCRAM messages. A wrong
  password fails with `28P01` (`invalid_password`), after the same work as a right one, and the
  message doesn't say whether the role exists.
- From M11.9, every connection needs a password, and a non-loopback address in `listen_addresses`
  requires `ssl = on`. M12.3 replaces these fixed rules with the rules file.

## Compatibility with `psql` and drivers (M11.10)

M11.10 adds the parts of `pg_catalog` that `psql`'s `\d` commands and common drivers query at
connect time (`subsystems/catalog.md`), chooses the `server_version` string the server reports,
and runs a written test procedure with `psql` and the drivers it names. A person runs the
procedure and records the results as evidence for the M11 gate. The procedure also records
whether any driver sends a `TimeZone` other than `UTC` or a fixed offset at startup, which is the
trigger for the backlog item that adds IANA time zone names (ADR-0019).

## Roles (M12.1)

`CREATE ROLE`, `CREATE USER`, `ALTER ROLE`, and `DROP ROLE` manage roles in the global database,
with the attributes `LOGIN`, `SUPERUSER`, `CREATEDB`, `CREATEROLE`, `INHERIT`, and `PASSWORD`
(stored as a verifier). `GRANT role TO role` and `REVOKE` manage membership. These statements reach
the server through the host interface; at connect time the server passes the session's role, its
memberships, and its attributes to `Database::connect_as`.

## Privileges (M12.2)

`GRANT` and `REVOKE` manage privileges as PostgreSQL defines them: `CONNECT` and `CREATE` on
databases; `USAGE` and `CREATE` on schemas; `SELECT`, `INSERT`, `UPDATE`, `DELETE`, `TRUNCATE`,
and `REFERENCES` on tables and views; and `USAGE`, `SELECT`, and `UPDATE` on sequences, each to a
role or to `PUBLIC`. Object privileges live in each database's catalog; database privileges in the
global database. Defaults follow PostgreSQL 15 and later: an object's owner has every privilege
on it, `PUBLIC` has `CONNECT` on databases, and nobody but the owner may create objects in the
`public` schema. The planner checks privileges while binding a statement (`subsystems/plan.md`),
so a statement that would touch something forbidden fails with `42501`
(`insufficient_privilege`) before it runs. Superusers pass every check.

## Connection rules (M12.3)

`hardshelldb_hba.conf` follows `pg_hba.conf`'s format: each line names a connection type (`local`
for the Unix socket, `host`, or `hostssl`), a database, a role, an address range for `host` lines,
and a method: `scram-sha-256`, `trust`, or `reject`. The first matching line decides; no match
fails with `28000`. The parser shares the configuration parser's limits and fuzz target, and
rejects `trust` on a line whose address range reaches beyond loopback. The default file allows
`scram-sha-256` on the socket and on loopback, and `hostssl` with `scram-sha-256` everywhere else.

## Activity, cancel and terminate, and logs (M12.4)

- `pg_stat_activity` lists each connection: its number, database, role, `application_name`,
  client address, start time, transaction and statement start times, state, and current
  statement text. Roles other than superusers see the text only of their own sessions, as in
  PostgreSQL. The server provides the view's rows through the host interface.
- `pg_cancel_backend(n)` cancels a connection's statement and `pg_terminate_backend(n)` closes the
  connection with `57P01`. A superuser may act on any connection; another role only on its own,
  otherwise `42501`.
- Logs go through `nadir-core`'s logger: to stderr, and to size-rotated files in `log_directory`
  when it is set. `log_min_messages` sets the level, and `log_statement` (`none`, `ddl`, `mod`, or
  `all`) decides which statements are logged. Passwords, SCRAM messages, and parameter values
  are never logged.

## Online backup and restore (M12.5)

A backup is a consistent copy of one database as of one snapshot, taken while clients keep
reading and writing. The server streams the database's pages, the newest version of each that the
snapshot sees, to the client through the copy sub-protocol, and a superuser runs it with
`hardshelldb backup --database NAME --output FILE`, which writes the file on the client side and
verifies every page's checksum. `hardshelldb restore -D DIR --database NAME FILE` adds a backup to
a stopped server's data directory under a new ID. M12.5 decides the form of the request on the
wire, because it is new SQL surface (`CONTRIBUTING.md`, "Contribution workflow"). The server never
writes a backup to a path that SQL names.

## Packaging and the operator guide (M12.6)

M12.6 builds a release archive of the `hardshelldb` binary for each of the six targets, with
`LICENSE`, sample configuration files, and an example systemd unit whose stop command is
`hardshelldb stop`. It writes the operator guide: initializing a data directory, settings,
connection rules, TLS, roles, backup and restore, upgrades, and what each shutdown mode costs.

## Invariants

1. Until M11.9, the server listens only on loopback and Unix sockets, and answers `SSLRequest`
   with `N`.
2. A connection beyond `max_connections` is refused with `53300` and no thread is started for it.
3. No statement makes the server read or write a file outside its data directory, or run a
   program.
4. Database files are named only by numeric IDs.
5. A `CancelRequest` with a wrong key changes nothing; with the right key, the statement fails
   with `57014`.
6. A client that doesn't finish authentication within `authentication_timeout` is disconnected.
7. A role without a privilege gets `42501`, and nothing is changed.
8. Passwords are stored only as SCRAM verifiers, and never appear in a log.
9. After a `fast` shutdown, every database opens without running recovery.
10. A connection's memory stays bounded while it streams a result of any size.
11. A second server can't start on a data directory that one is using.

## Tests

- **In-process integration tests (M11.4–M12.5)** in `apps/server/tests/` start the server on a
  temporary data directory and port 0, and talk to it with a test client built on
  `hardshell-wire`'s `encode_frontend` and `decode_backend`. They check each message flow, error,
  and SQLSTATE above, including invariants 1, 2, 5, 6, and 11.
- **Configuration (M11.3, M12.3).** Unit tests cover each syntax rule, limit, unknown setting, and
  bad value; the fuzz target `config` (`subsystems/xtask.md`) feeds mutated files to both parsers.
- **File safety (M11.7, M12.5).** Tests run every `COPY` form with a file name or `PROGRAM`, and
  `CREATE DATABASE` with names such as `../x` and `/tmp/x`, and check that no file outside the
  data directory appears (invariants 3 and 4).
- **Privileges (M12.2).** SQL logic tests run statements as roles with and without each privilege
  and match `42501` (invariant 7).
- **Secrets (M11.9, M12.4).** Tests log in and change passwords with `log_statement = all` and
  search the logs and the global database for the password text (invariant 8).
- **Shutdown (M11.8).** Tests run the built binary, stop it in each mode under load, and reopen
  each database with recovery tracing on (invariant 9).
- **Memory (M11.5).** A test streams a 1 GiB result and checks that the connection's buffers never
  pass their limit (invariant 10).
- **Compatibility (M11.10).** The written procedure with `psql` and drivers, run by a person, with
  results recorded as gate evidence.
- **Throughput (M11.5).** The server budget in `docs/00-overview.md` runs through
  `hardshell-bench` (`subsystems/bench.md`) against the in-process server.
