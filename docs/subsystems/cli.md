# Subsystem: `hardshell`

`hardshell` is the shell: a command-line program that opens a database file through the
`hardshellite` API and runs SQL typed at a prompt or read from a script, along with `psql`-style
backslash commands. It also imports and exports CSV, dumps a database as a SQL script and restores
one, and checks a file for damage. It will guarantee that it reaches the database only through the
public `hardshellite` API, so it can't do anything an embedding application couldn't, and that a
failed restore leaves no half-restored database behind. ADR-0002 (one engine, three ways in)
created it, ADR-0004 (first-party dependencies only) gives it `nadir-core`'s argument parser and
logger, and ADR-0005 (no `unsafe` code) limits how it reads the terminal.

## Why a `psql`-style shell over the embedded API

People who manage PostgreSQL databases already know `psql`, and people who use SQLite know
`sqlite3`. `hardshell` borrows `psql`'s commands and flags where they mean the same thing, such as
`-c`, `-f`, `--csv`, and `\d`, and `sqlite3`'s model of opening a file directly, because there is
no server to connect to. Building it on the `hardshellite` API keeps it honest: every command is
something an application could do, so the shell is also a test of the API.

The cost comes from ADR-0005. Line editing with arrow keys and history needs the terminal in raw
mode, which needs OS calls that Rust's standard library doesn't wrap, so the shell reads plain
lines from standard input. Line editing is a backlog item with a trigger in `docs/roadmap.md`.
A user who wants history today can run the shell under a line-editing wrapper of their choice.

## Command line (M8.2)

```text
hardshell [OPTIONS] FILE                 open FILE and read SQL from standard input
hardshell [OPTIONS] FILE -c SQL          run one command and exit
hardshell [OPTIONS] FILE -f SCRIPT       run a script and exit
hardshell dump FILE [-o OUTPUT]          write FILE as a SQL script (M8.5)
hardshell restore NEW_FILE SCRIPT        create NEW_FILE from a dump (M8.5)
hardshell check FILE                     check FILE for damage (M8.6)
```

Options, spelled as `psql` spells them where `psql` has the same option:

| Option | Meaning |
| :- | :- |
| `-c SQL` | Run `SQL` and exit; may be given more than once |
| `-f SCRIPT` | Run the statements in `SCRIPT` and exit |
| `-o OUTPUT` | Write results to `OUTPUT` instead of standard output |
| `--csv` | Print results as CSV |
| `-A` | Print unaligned results, separated by `-F` (default `\|`) |
| `-t` | Print rows only, with no header or row count |
| `--on-error-stop` | Stop at the first failed statement (exit code 3) |
| `--create` | Create `FILE` if it doesn't exist |
| `--read-only` | Open the file read-only |
| `--log-level LEVEL` | `error`, `warn` (default), `info`, `debug`, or `trace` |
| `--help`, `--version` | Print help or the version and exit |

`hardshell` opens an existing file and creates one only with `--create`, so a typo in a file name
fails with an error instead of leaving an empty database behind. Arguments are parsed with
`nadir-core`'s `cli::Args`, through the wrapper in `hardshell-core` (`subsystems/core.md`). At
startup the shell installs `nadir-core`'s logger, writing to stderr at `--log-level`, as the
callback of `hardshell_core::log`, so the library crates' diagnostics reach the user.

## Reading statements (M8.2)

The shell reads standard input line by line. When standard input is a terminal (checked with
`std::io::IsTerminal`), it prints the prompt `hardshell=> `, and `hardshell-> ` while a statement
continues on the next line. A statement ends at a `;` outside quotes, comments, and dollar-quoted
strings; `hardshellite::split_statements` (`subsystems/api.md`) finds that point, so the shell and
the engine agree on where a statement ends. A line that starts with `\` is a backslash command and
ends at the end of the line.

Each statement runs through `Connection::query` or `execute`. Errors print as
`ERROR:  <message>`, followed by `DETAIL:`, `HINT:`, and the position marked under the statement
when the error has them, in `psql`'s layout, and with the SQLSTATE code. Without
`--on-error-stop`, the shell carries on with the next statement.

## Backslash commands and output formats (M8.3)

| Command | Does |
| :- | :- |
| `\q` | Quit |
| `\?` | List the backslash commands |
| `\d` | List tables, views, and sequences |
| `\d NAME` | Describe a table, view, index, or sequence: columns, types, defaults, constraints, and indexes |
| `\dt`, `\di`, `\dv`, `\ds` | List tables, indexes, views, or sequences |
| `\dn` | List schemas (from M10.6) |
| `\x` | Toggle expanded output: one column per line |
| `\timing` | Toggle printing each statement's elapsed time |
| `\pset format aligned\|unaligned\|csv` | Choose the output format |
| `\a`, `\t` | Toggle unaligned output, or rows only |
| `\echo TEXT` | Print `TEXT` |

The `\d` commands run ordinary SQL queries against the system tables that
`subsystems/catalog.md` defines, so they need no API of their own, and their output matches what
a user could query.

Output formats:

- **aligned** (the default on a terminal): columns padded to a common width, a header and a
  separator line, and a row count footer such as `(3 rows)`. Widths are measured in characters,
  not bytes. Characters that take two terminal columns, such as Chinese characters, may misalign
  columns, because measuring display width needs Unicode data that isn't available first party.
- **unaligned**: values separated by `-F` (default `|`), one row per line.
- **csv**: RFC 4180 CSV through the codec in `hardshell-core` (M8.1), with a header row unless
  `-t` is set.

`NULL` prints as an empty string in every format, as in `psql`.

## Files: `\copy`, `\i`, and `\o` (M8.4)

- `\copy TABLE [(COLUMNS)] FROM 'PATH' [WITH (FORMAT csv, HEADER)]` reads a CSV file and inserts
  its rows in one transaction; `\copy TABLE TO 'PATH'` or `\copy (QUERY) TO 'PATH'` writes one.
  The shell, not the engine, opens the file, with the permissions of the user running it, which
  is why this is a backslash command and not SQL: SQL `COPY` with a file name fails with `0A000`
  (`subsystems/server.md`).
- CSV input is hostile: the codec enforces a maximum field size and column count (its limits are
  in `subsystems/core.md`), and a bad row fails the whole `\copy` with `22P04`
  (`bad_copy_file_format`) and the line number, inserting nothing.
- `\i PATH` runs the statements in a script file, as `-f` does; scripts may include other scripts
  up to a depth of 16, so a script that includes itself fails instead of recursing forever.
- `\o PATH` sends later results to a file; `\o` with no argument sends them back to standard
  output.

## Dump and restore (M8.5)

`hardshell dump FILE` writes a SQL script that recreates the database: `CREATE SCHEMA` (from
M10.6), `CREATE SEQUENCE`, `CREATE TABLE` with columns and constraints, the data as multi-row
`INSERT` statements of up to 1,000 rows each, then indexes, foreign keys, views, and finally
`setval` calls that restore each sequence's position. Objects come out in an order in which each
one's dependencies exist before it. The dump reads one snapshot, so it is consistent even while
another thread writes, and its text is deterministic: the same database gives the same bytes.

`hardshell restore NEW_FILE SCRIPT` creates `NEW_FILE`, fails if it already exists, and runs the
script inside one transaction. If any statement fails, the transaction rolls back and the shell
deletes `NEW_FILE`, so a failed restore leaves nothing behind.

## Checking a file (M8.6)

`hardshell check FILE` opens the file read-only and runs every check the engine has: each page's
checksum, the free list, the B+tree invariants through the checker from M3.5
(`subsystems/btree.md`), and the catalog's consistency. It prints one line for each problem with
the page number and what is wrong, then a summary. M8.6 adds the check to the `hardshellite` API
as `Database::check()`, returning a report; M14.2 adds the same checks to SQL as
`CHECK DATABASE`.

## Exit codes

| Code | Meaning |
| :- | :- |
| 0 | Success; for `check`, no problems found |
| 1 | The shell couldn't start: bad arguments, or the file is missing, locked, or unreadable |
| 2 | `check` found damage |
| 3 | A statement failed with `--on-error-stop` set, or a `restore` failed |

## Invariants

1. The shell reaches the database only through the public `hardshellite` API.
2. A statement split by the shell is the same statement the engine would see from
   `split_statements`, for any input text.
3. `hardshell dump` gives byte-identical output for the same database.
4. Restoring a dump gives a database whose dump is byte-identical to the original dump.
5. A failed `restore` leaves no `NEW_FILE` behind.
6. A malformed CSV row in `\copy FROM` inserts no rows and reports `22P04` with its line number.
7. `\i` nesting deeper than 16 fails instead of recursing.
8. `hardshell check` exits with 2 on any file whose damage the checkers detect, and with 0 on a
   clean file.
9. The shell never opens a file without `--create` that didn't already exist.

## Tests

- **Integration tests (M8.2–M8.6)** in `apps/shell/tests/` run the built binary with real
  arguments and files in a temporary directory, feeding standard input and comparing standard
  output, standard error, and the exit code. They cover each option, each backslash command, each
  output format, and each exit code (invariants 7 and 9).
- **Statement splitting (M8.2).** A property test feeds generated SQL text, with quotes, comments,
  and dollar quotes, to the shell's reader and to `split_statements`, and checks they agree
  (invariant 2).
- **Dump and restore (M8.5).** A property test builds random schemas and data with the seeded
  `Pcg32`, dumps, restores, and dumps again, and compares the two dumps byte for byte
  (invariants 3 and 4). A test that injects a failing statement into a dump checks invariant 5.
- **CSV (M8.4).** Tests with truncated quotes, oversized fields, too many columns, and invalid
  UTF-8 check invariant 6; the codec's own fuzz target, `csv`, is in `subsystems/xtask.md`.
- **Check (M8.6).** Tests flip bits in pages of a database on disk, break a B+tree's key order,
  and corrupt the free list, and expect exit code 2 with the damaged page named; a clean file
  gives 0 (invariant 8).
- **API boundary (M8.2).** `cargo xtask layers` fails if `apps/shell/Cargo.toml` depends on any
  crate its row of the dependency matrix doesn't list (invariant 1).
