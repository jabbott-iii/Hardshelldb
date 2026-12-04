# 01 — Architecture

This document describes how hardshellDB is put together: the principles every crate follows, the
crates and the layers that decide which may use which, the layout of the repository, how a
statement travels through the engine, the threads, and the settings. Each crate's design is in
its spec in `docs/subsystems/`, and each choice cited here is a record in `docs/decisions.md`.

This is the design. `docs/roadmap.md` names the task that builds each part.

## Principles

1. **Committed data comes first.** A commit returns only after its WAL frames are synced
   (`durability = Full`). The main database file changes only at a checkpoint. A failed sync
   stops the database instead of retrying (ADR-0013, a redo-only WAL of page images; ADR-0014,
   checksums and poisoned handles).
2. **Hostile input never panics.** SQL text, database and WAL files, CSV, and wire messages are
   parsed once, where they enter, into validated types, under limits with named defaults. Every
   parser has a fuzz target (`docs/threat-model.md`).
3. **Safe code from first-party sources.** Every crate forbids `unsafe` (ADR-0005, no `unsafe`
   code). The build holds only workspace crates and `nadir-core` (ADR-0004, first-party
   dependencies only).
4. **One-way layers.** A crate uses only the crates its row of the dependency matrix allows, so
   the storage engine never depends on SQL, and SQL never depends on the server.
5. **PostgreSQL's semantics.** Supported SQL behaves as PostgreSQL documents it, with its SQLSTATE
   codes; everything else fails with `0A000` (ADR-0009, a PostgreSQL-flavored SQL subset).
6. **Measured speed.** A performance claim needs a benchmark on the reference machine, and the
   budgets in `docs/00-overview.md` fail the build when missed (from M0.7).
7. **Deterministic tests.** Files, time, and randomness reach the engine through interfaces
   (`Vfs`, `Clock`, and seeded `Pcg32`), so tests replace them with fakes and replay any run from
   its seed.

## Crates and layers

M0.1 creates the workspace's 15 packages. A crate in one layer may use crates in lower layers
only, and only those its row lists. `cargo xtask layers` (M0.5) checks each package's
dependencies, as `cargo metadata` reports them, against this table, so keep its shape: one row per
package, with the names in backticks.

### Dependency matrix

| Package | Path | Layer | May depend on |
| :- | :- | :- | :- |
| `hardshell-core` | `crates/core` | 0 | `nadir-core` |
| `hardshell-os` | `crates/os` | 1 | `hardshell-core` |
| `hardshell-types` | `crates/types` | 1 | `hardshell-core` |
| `hardshell-sql` | `crates/sql` | 1 | `hardshell-core` |
| `hardshell-wire` | `crates/wire` | 1 | `hardshell-core` |
| `hardshell-storage` | `crates/storage` | 2 | `hardshell-core`, `hardshell-os` |
| `hardshell-btree` | `crates/btree` | 3 | `hardshell-core`, `hardshell-os`, `hardshell-storage` |
| `hardshell-catalog` | `crates/catalog` | 4 | `hardshell-core`, `hardshell-types`, `hardshell-storage`, `hardshell-btree` |
| `hardshell-plan` | `crates/plan` | 5 | `hardshell-core`, `hardshell-types`, `hardshell-sql`, `hardshell-catalog` |
| `hardshell-exec` | `crates/exec` | 6 | `hardshell-core`, `hardshell-os`, `hardshell-types`, `hardshell-storage`, `hardshell-btree`, `hardshell-catalog`, `hardshell-plan` |
| `hardshellite` | `crates/hardshellite` | 7 | `hardshell-core`, `hardshell-os`, `hardshell-types`, `hardshell-sql`, `hardshell-storage`, `hardshell-btree`, `hardshell-catalog`, `hardshell-plan`, `hardshell-exec` |
| `hardshell` | `apps/shell` | 8 | `hardshell-core`, `hardshell-types`, `hardshellite` |
| `hardshelldb` | `apps/server` | 8 | `hardshell-core`, `hardshell-types`, `hardshell-wire`, `hardshellite` |
| `xtask` | `xtask` | tool | any package above |
| `hardshell-bench` | `bench` | tool | any package in layers 0–7 |

Two more rules hold beside the table:

- A crate's tests (`[dev-dependencies]`) may use any package its own row allows, plus
  `hardshell-os` with its `testing` feature, which adds the fakes `MemVfs` and `FaultVfs`.
  `cargo xtask release-no-testing` fails if a release build of `hardshellite`, `hardshell`, or
  `hardshelldb` turns that feature on (M0.5).
- No package depends on `xtask`, `hardshell-bench`, or a binary.

### What each crate does

| Package | Job | Spec |
| :- | :- | :- |
| `hardshell-core` | Errors and SQLSTATE codes, CRC-32C, varints, the logging hook, and wrappers over `nadir-core` for the RNG, property tests, argument parsing, and UTC timestamps; later a CSV codec | `subsystems/core.md` |
| `hardshell-os` | The `Vfs` file interface and `Clock`, with `StdVfs` for real files and the test fakes | `subsystems/os.md` |
| `hardshell-types` | SQL types and values, their text forms, casts, and the key and row encodings | `subsystems/types.md` |
| `hardshell-sql` | The lexer, the parser, the syntax tree (AST), and the printer | `subsystems/sql.md` |
| `hardshell-wire` | PostgreSQL protocol 3.0 messages, decoded and encoded without I/O | `subsystems/wire.md` |
| `hardshell-storage` | The file format, the buffer pool, the WAL, transactions, checkpoints, and recovery | `subsystems/storage.md` |
| `hardshell-btree` | B+trees over pages: search, insert, delete, cursors, overflow values, and the tree checker | `subsystems/btree.md` |
| `hardshell-catalog` | The system tables that describe tables, indexes, views, sequences, schemas, and roles | `subsystems/catalog.md` |
| `hardshell-plan` | Binding names and types, rewriting, statistics, costing, and choosing a plan | `subsystems/plan.md` |
| `hardshell-exec` | Operators, expression evaluation, functions, DML, constraints, limits, and spilling | `subsystems/exec.md` |
| `hardshellite` | The embedded API: `Database`, `Connection`, statements, rows, and transactions | `subsystems/api.md` |
| `hardshell` | The shell binary | `subsystems/cli.md` |
| `hardshelldb` | The server: a library for its logic, and the `hardshelldb` binary | `subsystems/server.md` |
| `xtask` | Project checks, fuzzing, crash and concurrency campaigns, coverage, and the full gate | `subsystems/xtask.md` |
| `hardshell-bench` | Benchmarks, the stored baseline, and the budget checks | `subsystems/bench.md` |

## Source layout

```text
Cargo.toml              workspace manifest, lints, and profiles (M0.1)
Cargo.lock
rust-toolchain.toml     the pinned toolchain (M0.1)
LICENSE                 Apache License 2.0
crates/<name>/          the library crates in the matrix above
apps/shell/             the `hardshell` binary
apps/server/            the `hardshelldb` library and binary
xtask/                  `cargo xtask …` (M0.5)
bench/                  `cargo xtask bench` runs these (M0.7)
tests/slt/<area>/       SQL logic tests, `<feature>.slt` (M6.7)
fuzz/corpus/<target>/   fuzz seeds (M0.6)
docs/                   this documentation
```

M0.1 also adds `.cargo/config.toml`, which defines the `cargo xtask` alias. Fuzz findings go to
`fuzz/crashes/`, which Git ignores.

## The planned embedded API

This sketch shows the API that M6.6 builds; `subsystems/api.md` gives the details. It doesn't
compile yet.

```rust
use hardshellite::{Database, params};

fn main() -> Result<(), hardshellite::Error> {
    let db = Database::open("app.hsdb")?;
    let mut conn = db.connect()?;
    conn.execute("CREATE TABLE users (id BIGINT PRIMARY KEY, name TEXT NOT NULL)", params![])?;
    conn.execute("INSERT INTO users VALUES ($1, $2)", params![1_i64, "Ada"])?;
    let mut rows = conn.query("SELECT name FROM users WHERE id = $1", params![1_i64])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        println!("{name}");
    }
    Ok(())
}
```

## The life of a statement

This is how `conn.query("SELECT name FROM users WHERE id = $1", …)` will run in the embedded
library:

1. **Parse** (`hardshell-sql`). The lexer splits the text into tokens, and the parser builds a
   syntax tree, within the length and nesting limits (ADR-0016, a hand-written parser with
   limits). Unsupported syntax fails here with `0A000`.
2. **Begin.** Without an open transaction, the statement runs in its own. A read takes a
   snapshot: the current end of the WAL, which fixes which committed changes it sees (ADR-0007,
   one writer and many snapshot readers). A write first takes the database's single writer lock.
3. **Bind** (`hardshell-plan`). Names resolve against the catalog as of the snapshot, and every
   expression gets a type, with `$1` typed from its context. Errors here are PostgreSQL's, such as
   `42P01` (`undefined_table`).
4. **Plan** (`hardshell-plan`). The bound tree is rewritten and optimized into a physical plan:
   here, a primary-key lookup on the `users` B+tree, because the table is clustered on `id`
   (ADR-0012, clustered B+tree tables).
5. **Execute** (`hardshell-exec`). The plan becomes a tree of operators. The caller's
   `rows.next()` pulls a batch of up to 1,024 rows from the root, which pulls from its children
   (ADR-0017, batches of rows). Each operator charges the memory it holds to the statement's
   `work_mem`.
6. **Read pages** (`hardshell-btree`, `hardshell-storage`). The B+tree asks the buffer pool for
   pages. For each page, the pool returns the newest version visible to the snapshot: from the
   WAL if one is there, otherwise from the main file. A page read from disk has its CRC-32C
   checked first.
7. **Commit.** For a write, the changed pages are appended to the WAL as frames, the last one
   marked as a commit, and the WAL is synced before `execute` returns. When the WAL grows past
   `wal_autocheckpoint`, the committing thread runs a checkpoint.
8. **Errors.** Every crate's error maps to a SQLSTATE code. The API returns it with the message,
   and, for a syntax error, the position in the statement.

In the server, the same path runs on the connection's thread: `hardshell-wire` decodes the
client's messages first and encodes the rows and errors last (ADR-0021, protocol 3.0).

## Threads

The engine is synchronous and has no async runtime (ADR-0015, synchronous threads).

- **Embedded.** `Database` will be a handle that threads share (`Send + Sync`, and cheap to
  clone). Each thread opens its own `Connection`. The library starts no threads of its own:
  checkpoints run on the thread whose commit crosses `wal_autocheckpoint`.
- **Inside the engine.** One writer lock admits one write transaction at a time. The WAL index
  and the buffer pool are shared through locks held only for short, bounded steps;
  `subsystems/storage.md` documents the order in which they may be taken.
- **Server.** One thread accepts connections, and each accepted connection gets its own thread,
  up to `max_connections` (ADR-0015). One background thread per database runs checkpoints, so
  client commits don't pay for them. A cancel request arrives on a new connection and sets a
  flag that the running statement checks between batches.

## Configuration

Settings use PostgreSQL's names where PostgreSQL has the same setting. The embedded library will
take them in a `Config` struct whose `Default` gives the values below; the server reads them from
`hardshelldb.conf`, and a session can change the ones marked "session" with `SET`. The default
values are proposals that each owning task confirms.

| Setting | Default | Scope | Owner |
| :- | :- | :- | :- |
| `page_size` | 4 KiB | When the file is created | `subsystems/storage.md` |
| `cache_size` | 8 MiB | Database | `subsystems/storage.md` |
| `durability` | `Full` | Database | `subsystems/storage.md` |
| `wal_autocheckpoint` | 4 MiB of WAL | Database | `subsystems/storage.md` |
| `lock_timeout` | 0 (no limit), as in PostgreSQL: how long a write transaction waits for the writer lock | Session | `subsystems/storage.md` |
| `work_mem` | 4 MiB per operation | Session | `subsystems/exec.md` |
| `statement_timeout` | 0 (no limit), as in PostgreSQL | Session | `subsystems/exec.md` |
| `max_statement_length` | 1 MiB | Session | `subsystems/sql.md` |
| `max_nesting_depth` | 200 | Session | `subsystems/sql.md` |
| `temp_file_limit` | -1 (no limit), as in PostgreSQL | Session | `subsystems/exec.md` |
| `join_dp_limit` | 10 tables | Session | `subsystems/plan.md` |
| `search_path` | `"$user", public`, as in PostgreSQL | Session | `subsystems/catalog.md` |
| `TimeZone` | `UTC` | Session | `subsystems/types.md` |
| `max_connections` | 100 | Server | `subsystems/server.md` |
| `listen_addresses` | `localhost` | Server | `subsystems/server.md` |
| `port` | 5432 | Server | `subsystems/server.md` |

The server's other settings, such as `ssl` and `authentication_timeout`, are listed in "Data
directory and configuration" in `subsystems/server.md`.
