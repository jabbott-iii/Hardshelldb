# hardshellDB

hardshellDB is an all-in-one SQL database engine and library for Linux,
macOS, and Windows, written in Rust. It doesn't run SQL yet ([Status](#status)
says what exists), so this overview describes the design. It will be one
engine with three ways in:

- **Embedded (M6):** an application will add the `hardshellite` crate,
  open a file, and run SQL, with no server and no configuration.
- **Shell (M8):** `hardshell app.hsdb` will run SQL and `psql`-style
  backslash commands, import and export CSV, and dump databases as SQL.
- **Server (M11–M12):** `hardshelldb` will serve the same engine over the
  PostgreSQL wire protocol, so `psql` and PostgreSQL drivers can connect,
  with roles, privileges, many databases, and online backups.

Its SQL will be PostgreSQL-flavored and strictly typed, with PostgreSQL's
SQLSTATE error codes. A database will be a single file of checksummed
pages, with B+tree tables and indexes and a write-ahead log. One writer and
many readers will work at once, with concurrent writers added in M13, and
every transaction will be serializable.

It has no third-party crates and no `unsafe` code. The parser, storage
engine, planner, executor, types, and test harnesses are each written here,
and the only crate from outside the workspace is `nadir-core`, from the same
author (ADR-0004 in [`docs/decisions.md`](docs/decisions.md)).

## Status

**M0 in progress.** The Cargo workspace and its 15 packages exist, built
with a pinned Rust toolchain. `hardshell-core` defines the SQLSTATE codes
(PostgreSQL's five-character error codes) that every error will report,
and the CRC-32C checksum and variable-length integers that the file
formats will use. It also holds the logging hook that the library crates
will report through, silent until an application installs a sink, and
seeded random numbers, property tests, and argument parsing built on
`nadir-core`, the one crate from outside the workspace. One command,
`cargo --locked xtask ci`, runs every check a change must pass:
formatting, lints, tests, the API docs, and the project's own rules on
dependencies, layers, `unsafe` code, license headers, and test code in
release builds. `cargo xtask fuzz-smoke` feeds each decoder of outside data
mutated inputs and saves any input that makes it panic, hang, or break a
rule; its one target so far is the variable-length integer decoder.
`cargo xtask bench` measures the checksum, the integer encoding, the cost
of overflow checks, and the drive's sync time, and fails when a result is
slower than the baseline saved for that machine, or misses a performance
budget on the reference machine. No engine code exists yet: nothing can
store or query data. The plan is in [`docs/`](docs/), and the next task is
M0.8 in the [roadmap](docs/roadmap.md).

The project restarted on December 2, 2026: commit `5140b23` removed the
earlier workspace and plan, and the plan was rewritten the same day
(ADR-0001). Task IDs in commits before that one belong to the old plan.

| Milestone | What it delivers |
| :- | :- |
| M0 | The workspace, project checks, fuzzing and benchmark harnesses, and CI on six targets |
| M1–M3 | Pages, the buffer pool, the WAL, crash safety, and B+trees |
| M4–M6 | Types, the SQL parser, and first queries end to end through the embedded API |
| M7 | Joins, aggregates, subqueries, views, foreign keys, indexes, and sequences |
| M8 | The `hardshell` shell |
| M9 | The optimizer, statistics, spilling, and measured performance |
| M10 | Window functions, recursive `WITH`, `ALTER TABLE`, `ON CONFLICT`, savepoints, and schemas |
| M11 | The `hardshelldb` server: protocol, `COPY`, TLS, and authentication |
| M12 | Server management: roles, privileges, activity views, and backups |
| M13 | Concurrent writers, still serializable |
| M14 | 1.0: a frozen file format, `CHECK DATABASE`, long campaigns, and releases |

## What it will look like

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

This is the planned API (`docs/01-architecture.md`), which M6.6 builds;
it doesn't compile yet.

## Documentation

| Document | Covers |
| :- | :- |
| [`docs/00-overview.md`](docs/00-overview.md) | Goals, non-goals, performance budgets, and risks |
| [`docs/01-architecture.md`](docs/01-architecture.md) | Crates, layers, the life of a statement, threads, and settings |
| [`docs/02-dependency-policy.md`](docs/02-dependency-policy.md) | The first-party dependency rule and the build-or-buy register |
| [`docs/03-platforms.md`](docs/03-platforms.md) | Targets, and file I/O, sync, and lock rules for each OS |
| [`docs/04-quality.md`](docs/04-quality.md) | Test layers, fuzzing, crash campaigns, the full gate, and CI |
| [`docs/05-release.md`](docs/05-release.md) | Build profiles, versions, the file format promise, and releases |
| [`docs/sql-reference.md`](docs/sql-reference.md) | The planned SQL and its differences from PostgreSQL |
| [`docs/threat-model.md`](docs/threat-model.md) | Hostile input, trust boundaries, and their defenses |
| [`docs/roadmap.md`](docs/roadmap.md) | Every milestone and task, with how each is checked |
| [`docs/decisions.md`](docs/decisions.md) | Architecture decision records |
| [`docs/features.jsonc`](docs/features.jsonc) | Features, tied to the tasks that build them |
| [`docs/subsystems/`](docs/subsystems/) | One design spec per crate |

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md). Coding agents read
[`AGENTS.md`](AGENTS.md) (Claude Code also reads [`CLAUDE.md`](CLAUDE.md)).
Report security issues privately, as [`SECURITY.md`](SECURITY.md)
describes.

## License

Apache License 2.0. See [`LICENSE`](LICENSE).
