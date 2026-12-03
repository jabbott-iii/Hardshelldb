# Subsystem: `hardshellite`

`hardshellite` is the embedded library: the crate an application adds to open a database file and
run SQL in its own process, with no server and no configuration. It will be the only crate an
embedding application needs, and the top of the engine's layers: it ties the parser, planner,
executor, catalog, and storage together behind a small synchronous API. It will guarantee that every
statement runs in a serializable transaction (ADR-0008, serializable is the only isolation level),
that a commit returns only once it is durable under `durability = Full` (ADR-0013, a redo-only WAL
of page images), and that every error carries a PostgreSQL SQLSTATE code. ADR-0002 (one engine,
three ways in) made it the shared entry point for the shell and the server, ADR-0007 (one writer and
many snapshot readers first) shapes its transactions, and ADR-0015 (synchronous threads, no async
runtime) shapes its threading.

## Why one small synchronous API

Applications embed a database to avoid running one, so the API has to work from any thread with
no runtime to set up, and stay small enough to keep stable after 1.0. SQLite's C API and the
`rusqlite` crate show the shape most Rust developers expect: open a file, get a connection,
prepare, bind, step through rows. `hardshellite` follows that shape with Rust types: errors are
values, rows borrow from their result set, and a transaction is a guard that rolls back when it is
dropped.

The alternatives were an async API (it would need a runtime, which is third party under ADR-0004,
and gains nothing for disk-bound work), and exposing the engine crates directly (callers would
depend on internals that change every milestone). The cost of one facade is that the server
(M11) can't reach below it either: every capability the server needs, such as describing a
statement's parameter types or cancelling a running statement, has to be part of this API. The
section "What the server needs" lists them.

## Database and configuration (M6.6)

A `Database` is a handle to one open database file. Opening it takes the file's exclusive lock
(ADR-0011, one process owns a database file), runs recovery if the last session crashed, and reads
the catalog. The handle is `Send + Sync` and cheap to clone: clones share one buffer pool, one WAL
index, and one writer lock. The file closes when the last clone and the last connection are
dropped, or when `close` is called, which runs a final checkpoint and reports its errors.

Planned in M6.6; the code settles the details.

```rust
pub struct Database { /* shared state behind an Arc */ }

impl Database {
    /// Opens the file at `path`, creating it if it doesn't exist, with `Config::default()`.
    pub fn open(path: impl AsRef<Path>) -> Result<Database, Error>;
    pub fn open_with(path: impl AsRef<Path>, config: Config) -> Result<Database, Error>;
    pub fn connect(&self) -> Result<Connection, Error>;
    pub fn checkpoint(&self) -> Result<(), Error>;
    pub fn close(self) -> Result<(), Error>;
}

#[non_exhaustive]
pub struct Config {
    pub open_mode: OpenMode,          // CreateIfMissing (default), MustExist, ReadOnly
    pub page_size: PageSize,          // used only when the file is created; 4 KiB default
    pub cache_size: u64,              // bytes; 8 MiB default
    pub durability: Durability,       // Full (default) or Relaxed
    pub wal_autocheckpoint: u64,      // bytes of WAL; 4 MiB default
    pub session: SessionDefaults,     // work_mem, statement_timeout, parser limits, TimeZone
}
```

`Config` implements `Default` with the values in "Configuration" in `docs/01-architecture.md`; each
owning spec confirms its default. A second `Database::open` of the same file in the same process
returns `55P03` (`lock_not_available`), as a second process would, so a program can't open two
handles that disagree about the WAL.

## Connections and statements (M6.6, M7.9)

A `Connection` is one session: its settings (`work_mem`, `statement_timeout`, `TimeZone`), its
open transaction, and its prepared statements. It is `Send` but not `Sync`: a thread can hand a
connection to another thread, but two threads can't use one at once, which matches PostgreSQL's
one-session-per-backend model and needs no locking inside the session.

Planned in M6.6, with `prepare` in M7.9; the code settles the details.

```rust
impl Connection {
    /// Runs one statement and returns the number of rows it changed.
    pub fn execute(&mut self, sql: &str, params: &[&dyn ToValue]) -> Result<u64, Error>;
    /// Runs one query and returns its rows.
    pub fn query(&mut self, sql: &str, params: &[&dyn ToValue]) -> Result<Rows<'_>, Error>;
    /// Runs several statements separated by `;`, with no parameters.
    pub fn execute_batch(&mut self, sql: &str) -> Result<(), Error>;
    pub fn prepare(&mut self, sql: &str) -> Result<Statement, Error>;
    pub fn transaction(&mut self) -> Result<Transaction<'_>, Error>;
    pub fn cancel_handle(&self) -> CancelHandle;
}

let n = conn.execute("UPDATE users SET name = $1 WHERE id = $2", params!["Ada", 1_i64])?;
```

- `params![…]` builds a `&[&dyn ToValue]` from Rust values. `ToValue` is implemented for the Rust
  types that match SQL types (`bool`, `i16`, `i32`, `i64`, `f32`, `f64`, `&str`, `String`,
  `&[u8]`, `Vec<u8>`, `Option<T>` for `NULL`) and for the value types `hardshell-types` exports
  (`Numeric`, `Date`, `Time`, `Timestamp`, `TimestampTz`, `Interval`, `Uuid`).
- A parameter's type comes from its context in the statement, as in PostgreSQL. A value that
  doesn't fit the inferred type fails with PostgreSQL's code for that case, such as `22003`
  (`numeric_value_out_of_range`) for `300_i64` bound to a `SMALLINT`, before the statement runs.
- `execute` on a statement that returns rows discards them and returns the row count, as
  PostgreSQL's command tag does. `query` on a statement that returns no rows returns an empty
  `Rows`.
- A `Statement` from `prepare` is parsed, bound, and planned once. It keeps the parameter types
  and result columns (`param_types()`, `columns()`), and is replanned when the catalog changes
  under it, as PostgreSQL replans a cached plan after DDL.
- `RETURNING` on `INSERT`, `UPDATE`, and `DELETE` (M7.9) makes the statement return rows through
  `query`. `EXPLAIN` (M7.9) returns the plan as rows of text, one line per row, in the shape
  `subsystems/plan.md` defines.

## Rows and values (M6.6)

Planned in M6.6; the code settles the details.

```rust
impl<'c> Rows<'c> {
    pub fn columns(&self) -> &[Column];               // name and DataType of each column
    pub fn next(&mut self) -> Result<Option<Row<'_>>, Error>;
}

impl Row<'_> {
    pub fn get<T: FromValue>(&self, index: usize) -> Result<T, Error>;
    pub fn get_by_name<T: FromValue>(&self, name: &str) -> Result<T, Error>;
}
```

`Rows` pulls batches of up to 1,024 rows from the executor (ADR-0017, a pull-based executor that
passes batches of rows) and hands them out one `Row` at a time, so a `Row` borrows from the batch
and can't outlive the next call to `next`. `FromValue` converts a SQL value to a Rust type and fails
with `22003` when the value doesn't fit the Rust type. Reading a `NULL` into a non-`Option` type
fails with `22004` (`null_value_not_allowed`). Dropping `Rows` before the end stops the query and
releases its memory.

## Transactions (M6.6, M10.5)

Without an explicit transaction, each statement runs in its own and commits when it finishes
successfully. `conn.transaction()` returns a guard:

Planned in M6.6, with savepoints in M10.5; the code settles the details.

```rust
impl Transaction<'_> {
    pub fn execute(&mut self, sql: &str, params: &[&dyn ToValue]) -> Result<u64, Error>;
    pub fn query(&mut self, sql: &str, params: &[&dyn ToValue]) -> Result<Rows<'_>, Error>;
    pub fn savepoint(&mut self) -> Result<Savepoint<'_>, Error>;   // M10.5
    pub fn commit(self) -> Result<(), Error>;
    pub fn rollback(self) -> Result<(), Error>;
}
// Dropping a Transaction without commit rolls it back.
```

- SQL's `BEGIN`, `COMMIT`, `ROLLBACK`, `SAVEPOINT`, `RELEASE`, and `ROLLBACK TO` work through
  `execute` too; the guard and the SQL share one state machine.
- A transaction that writes takes the database's single writer lock at its first write. It
  waits for the lock for up to `lock_timeout` (PostgreSQL's setting; 0, the default, waits until
  the lock is free or `statement_timeout` ends the statement), then fails with `55P03`
  (`lock_not_available`). A read-only transaction never waits.
- After an error inside an explicit transaction, every statement except `ROLLBACK` (and
  `ROLLBACK TO` a savepoint, from M10.5) fails with `25P02` (`in_failed_sql_transaction`), as in
  PostgreSQL.
- `BEGIN ISOLATION LEVEL READ COMMITTED` and the other weaker levels are accepted and run as
  serializable (ADR-0008).

## Errors (M6.6)

`hardshellite::Error` is the crate's one error enum. Every variant reports a SQLSTATE through
`sqlstate()`, and the variant from a SQL statement carries the fields PostgreSQL's error messages
have.

Planned in M6.6; the code settles the details.

```rust
#[non_exhaustive]
pub enum Error {
    /// The engine rejected or failed a statement.
    Sql { code: SqlState, message: String, detail: Option<String>, hint: Option<String>,
          position: Option<u32> },
    /// A value couldn't convert between SQL and Rust.
    Conversion { code: SqlState, message: String },
    /// The handle is poisoned by a failed sync, or was closed (ADR-0014).
    Unavailable { code: SqlState, source: Option<Box<dyn std::error::Error + Send + Sync>> },
}
```

`position` is the 1-based character offset in the statement where a syntax or binding error was
found, as in PostgreSQL's `P` error field. Tests and callers match on `code`, never on the message
text, which may change.

## Cancellation and limits (M6.5, M6.6)

`CancelHandle` is `Send + Sync` and can be used from another thread: `cancel()` makes the
connection's running statement stop at its next batch boundary with `57014` (`query_canceled`),
and does nothing if no statement is running. The statement limits come from
`subsystems/exec.md` (M6.5): `work_mem` per operation, and `statement_timeout`, which also ends a
statement with `57014`.

## What the server needs (M6.6, M11.6, M12.1)

The `hardshelldb` server (`subsystems/server.md`) uses only this API, so M11 never reaches into the
engine crates. The API therefore provides, besides what an application uses:

- **Sessions:** a `Connection` is the server's session; the server opens one per client.
- **Describe:** `Statement::param_types()` and `Statement::columns()` give the types that
  PostgreSQL's `ParameterDescription` and `RowDescription` messages report (M7.9).
- **Portals:** an owned cursor that keeps its place between calls, so the server can run a
  prepared statement with a row limit and resume it later, as the extended query protocol's
  `Execute` and `PortalSuspended` require (M11.6 adds it here).
- **Cancellation:** `CancelHandle`, which the server stores with the connection's cancel key.
- **Role context:** `Database::connect_as(&SessionOptions)` with the session's role, its role
  memberships, and its attributes, so the planner can check privileges (M12.1 adds it, behind the
  additive Cargo feature `roles`). Embedded connections have no role and every privilege, so
  privilege checks cost nothing there (ADR-0002).
- **Host interface:** a `Host` trait that the server implements and passes in `SessionOptions`.
  The engine calls it for what spans more than one database file or lives outside the engine:
  `CREATE DATABASE` and `DROP DATABASE` (M11.3), role statements (M12.1), the rows of
  `pg_stat_activity` and the functions `pg_cancel_backend`, `pg_terminate_backend`,
  `pg_reload_conf`, and `hardshell_shutdown` (M11.8, M12.4), and backups (M12.5). Without a host,
  as in an embedded application, these fail with `0A000` (`feature_not_supported`).
- **Statement splitting:** `hardshellite::split_statements`, which finds where each `;`-terminated
  statement ends while respecting quotes, comments, and dollar quoting, for the server's simple
  query protocol and the shell (M6.6).

## Maintenance and backup (M14.3)

`VACUUM` (with no arguments) rewrites the database file so it holds no free pages, then truncates
it; it takes the writer lock for its duration. `Database::backup_to(path)` writes a consistent copy
of the database as of one snapshot to a new file, while other connections keep reading and
writing. The backup takes its path from the application's Rust code, never from SQL: SQL that
names a file on disk is refused, because SQL text is hostile input and writing files other than
the database's own through SQL is in scope as a vulnerability (`SECURITY.md`).

## The 1.0 API (M14.5)

Before 1.0, M14.5 reviews every public item against the Rust API Guidelines, marks the enums and
structs that may grow `#[non_exhaustive]`, removes what nothing needs, and freezes the API. From
1.0, a breaking change to this crate needs a new major version and an ADR, as "Breaking changes"
in `.claude/rules/commits.md` says. A tool that catches public-API breaks automatically is a
backlog item, because the common one is third party.

## Invariants

1. A statement that returns without an error under `durability = Full` is in the WAL and synced.
2. A `Row` can't be used after the next call to `Rows::next` (the borrow checker enforces it).
3. Dropping a `Transaction` without `commit` leaves the database as if it never started.
4. Every `Error` returns a SQLSTATE from `sqlstate()`, and no public function panics on any SQL
   text, parameter value, or file content.
5. After an error in an explicit transaction, every statement but `ROLLBACK` fails with `25P02`.
6. `Database` is `Send + Sync`; `Connection` is `Send` and not `Sync`.
7. A second open of a locked file fails with `55P03` and leaves the first open untouched.
8. `CancelHandle::cancel` ends a running statement with `57014` within one batch.
9. No SQL statement reads or writes a file other than the database's own and its WAL.

## Tests

- **SQL logic tests (M6.7).** The runner is the integration test `tests/slt.rs` in this crate,
  with `harness = false`, run as `cargo test -p hardshellite --test slt`. It reads every
  `tests/slt/<area>/<feature>.slt` file at the repository root and runs each in a fresh database
  on `MemVfs`. A file holds sqllogictest records: `statement ok`, `statement error <SQLSTATE>`
  (matched by code, never by message text), and `query <column types> <sort mode>` followed by
  `----` and the expected values, with the sort modes `nosort`, `rowsort`, and `valuesort`, so an
  unordered result doesn't depend on hash order (ADR-0006). Arguments after `--` filter the files
  by path. These tests check invariants 4 and 5, and the SQL behavior of every feature.
- **SQL-level crash campaign (M6.8).** `cargo xtask crash --workload sql` (`subsystems/xtask.md`)
  runs random SQL transactions through this API on `FaultVfs`, crashes at random points, reopens,
  and checks that every acknowledged commit is present and nothing else is (invariants 1 and 3).
- **Unit and integration tests (M6.6).** `tests/api.rs` checks the type-level invariants with
  compile-time assertions that `Database: Send + Sync` and `Connection: Send` (invariant 6), and a
  `compile_fail` doc test that uses a `Row` after `next` (invariant 2). Further tests check
  `55P03` on a second open (invariant 7), cancellation from another thread (invariant 8), and
  each `ToValue` and `FromValue` conversion at its limits.
- **Refused file access (M14.3).** A test runs every statement form that names a path and
  expects `0A000` or `42501`, and checks that no file outside the database and its WAL appears
  (invariant 9).
- **Doc tests.** The crate docs' example is the sketch in `docs/01-architecture.md`, compiled and
  run by `cargo test --doc` from M6.6.
