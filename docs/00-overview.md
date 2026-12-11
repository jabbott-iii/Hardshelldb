# 00 — Overview

## Purpose

hardshellDB is a SQL database engine written in Rust, for Linux, macOS, and Windows, with SQL
modeled on PostgreSQL's. It is one engine reached three ways (ADR-0002, one engine with three ways
in):

- **`hardshellite`**, an embedded library: an application adds one crate, opens a file, and runs
  SQL in its own process, the way applications use SQLite.
- **`hardshell`**, a shell: a command-line program for running SQL against a file, importing and
  exporting CSV, dumping and restoring databases, and checking files.
- **`hardshelldb`**, a server: the same engine behind PostgreSQL's wire protocol, with roles,
  privileges, many databases, connection management, and online backup, so `psql` and PostgreSQL
  drivers can use it.

It is written for application developers who need a local database with no setup, and for
operators who need a PostgreSQL-style server, from one code base with no third-party crates.

One rule shapes the rest: **never lose or corrupt committed data, and never let hostile input
crash the engine. Within that, be as fast as measurements show it can be.** Where safety and
speed conflict, ADR-0006 (safety over speed where they conflict) decides.

`docs/roadmap.md` says what each milestone builds and in what order.

## Goals

1. An application adds `hardshellite` with one dependency line, opens a file, and runs SQL with
   no configuration (M6.6).
2. A committed transaction survives a process crash or a power loss with `durability = Full`: the
   crash campaigns find no lost or corrupted commit (M2.6, M6.8, M14.4).
3. SQL text, database and WAL files, CSV input, and wire messages never cause a panic, a hang, or
   unbounded memory use: each parser has a fuzz target that CI runs on every change (M0.6, M0.8).
4. Supported SQL returns PostgreSQL's results and SQLSTATE error codes, shown by sqllogictest
   files (M6.7) and differential tests against PostgreSQL (M9.6).
5. `psql` and PostgreSQL drivers connect to `hardshelldb` over TLS, log in with SCRAM-SHA-256,
   and manage roles, privileges, and databases (M11, M12).
6. No crate contains `unsafe` code, checked by `cargo xtask unsafe-audit` (M0.5).
7. The dependency tree holds only the workspace's crates and `nadir-core`, checked by
   `cargo xtask deps` (M0.5).
8. Every budget below holds on the reference machine (M9.7, M14.8).
9. CI checks every change on Linux, macOS, and Windows, on x86_64 and aarch64 (M0.8).

## Non-goals

- Android, iOS, WebAssembly, 32-bit, and big-endian targets (ADR-0003, the six supported
  targets).
- Several processes opening one database file without the server, and databases on network file
  systems (ADR-0011, one process owns a database file).
- PostgreSQL's file format, extensions, procedural languages such as PL/pgSQL, replication, and
  sharding (ADR-0009, a PostgreSQL-flavored SQL subset).
- Language-aware text sorting (ADR-0018, binary collation only).
- An async API (ADR-0015, synchronous threads).
- A graphical interface (ADR-0002, the three ways in).

Bringing any of these back needs a new decision record.

## Budgets

These are targets, not measurements: no budget's own benchmark exists yet. The user set them on
2026-12-02. They are measured on the **reference machine**: a laptop with an Intel Core i7-11800H
(8 cores, 16 threads), 16 GB of RAM, and Linux on x86_64. M0.7 recorded the rest of it with
`cargo xtask bench --machine` on 2026-12-10:

- **Storage device:** a Kingston OM8PDP3512B-AI1, a 512 GB NVMe solid-state drive. The benchmark
  data folder sits in an LVM volume inside a LUKS2-encrypted partition (dm-crypt), so every write
  is encrypted before it reaches the drive.
- **File system:** ext4.
- **OS:** Pop!_OS 24.04 LTS, with Linux 7.2.15-76070215-generic.
- **Measured `fdatasync` time:** overwriting 4 KiB and calling `sync_data`, which is `fdatasync`
  on Linux (the `device/fdatasync-4k` benchmark), took a median of 3.72 ms (4.41 ms at the 99th
  percentile) in the run that saved the baseline, and 3.76 ms (4.32 ms) in the run after it. An
  earlier run measured 6.83 ms (10.9 ms), so the drive's sync time can vary by about a factor of
  two between runs.

`cargo xtask bench` enforces each budget on this machine once its benchmark exists ("Budgets as
benchmarks" in `docs/subsystems/bench.md`). The durable commit budget depends on how fast the
storage device flushes, so it is stated relative to that, and its check compares the two
benchmarks from the same run.

| Budget | Target |
| :- | :- |
| Point lookup | A prepared lookup by primary key with a warm cache: ≤ 5 µs median and ≤ 20 µs at the 99th percentile, through the `hardshellite` API |
| Read scaling | 8 reader threads doing point lookups reach ≥ 6× the throughput of one thread |
| Bulk load | 1,000,000 rows of `(BIGINT, TEXT(32), DOUBLE PRECISION)` in one transaction in ≤ 3 s |
| Durable commit | A one-row autocommit `INSERT` takes ≤ 1.5× the device's measured `fdatasync` time |
| Full scan | ≥ 5 million rows/s for `SELECT count(*) FROM t WHERE x > $1` on a warm 3-column table |
| Open | Opening a cleanly closed 10 GiB database takes ≤ 50 ms (no scan of the whole file) |
| Footprint | Adding `hardshellite` to an application grows its stripped release binary by ≤ 3 MB |
| Recovery | Reopening after a crash takes ≤ 200 ms with the default checkpoint size |
| Server throughput | ≥ 20,000 simple single-row reads per second per core, over loopback (the machine's own network interface) |

## Assumptions

Revisit these if any turns out to be wrong.

- Rust's standard library gives safe positional reads and writes, syncs, and exclusive file locks
  on all three systems. This held on Linux with rustc 1.99.0 on 2026-12-02 (ADR-0005); M1.2
  checks macOS and Windows.
- Storage devices complete the flushes they acknowledge. A device that lies about flushing can
  lose data under any database (`SECURITY.md` puts it out of scope).
- `nadir-core` 0.4 stays available on crates.io (ADR-0004, first-party dependencies only).
- One writer at a time is fast enough for the embedded library, and for the server until M13 adds
  concurrent writers (ADR-0007).
- PostgreSQL's documentation describes the behavior to match, and a PostgreSQL server is
  available to a person running the differential tests (M9.6).
- GitHub-hosted runners keep offering the six targets to public repositories at no cost (M0.8).

## Scope estimate

Sizes measure focused work by one experienced engineer: **S** is up to a week, **M** is one to
three weeks, **L** is one to two months, and **XL** is more than two months.

| Area | Size | Why |
| :- | :- | :- |
| `core` | S | Errors, checksums, and varints, all with published test vectors |
| `os` | M | Small code, but its behavior must be checked on three OSes |
| `storage` | L | Pages, the buffer pool, the WAL, checkpoints, and recovery, where every bug can lose data |
| `btree` | L | Splits, merges, overflow values, and a checker, under crash testing |
| `types` | L | Sixteen types, each with PostgreSQL's text formats, casts, and key encoding |
| `sql` | L | A large grammar with exact error positions and limits |
| `catalog` | M | System tables, then views, sequences, schemas, roles, and `pg_catalog` |
| `plan` | XL | Binding, subqueries, statistics, a cost model, and join ordering |
| `exec` | XL | Every operator and function, with memory limits and spilling |
| `api` | M | A small, stable embedded API, with its test runner |
| `cli` | M | Commands, output formats, CSV, and dump and restore |
| `wire` | S | A well-documented message format |
| `server` | L | Connections, both query protocols, `COPY`, TLS, authentication, and operations |
| Concurrent writers | XL | Row versions, row locks, serializable snapshot isolation, and cleanup |
| Tooling | L | Six harnesses: checks, fuzzing, benchmarks, crash and concurrency campaigns, and SQL logic tests |

## Top risks and mitigations

| Risk | Mitigation |
| :- | :- |
| A durability bug loses committed data | `FaultVfs` simulates crashes and power loss from M1.3; crash campaigns run from M2.6, on every change in CI, and for 24 hours before 1.0 (M14.4) |
| Sync and lock behavior differs between OSes | M1.2 checks each OS and records the rules in `docs/03-platforms.md`; CI runs the storage tests on all six targets |
| Without `unsafe` or SIMD, the engine misses its budgets | Benchmarks exist from M0.7 and fail the build on regressions; M9.7 checks every budget; an exception needs measurements and a new ADR (ADR-0005, no `unsafe` code) |
| The plan is too large to finish | Each milestone ends in a gate and delivers something usable; the embedded library works at M6, long before the server |
| SQL results drift from PostgreSQL's | sqllogictest files from M6.7, and differential tests against PostgreSQL from M9.6 |
| No first-party cryptography for the server | ADR-0010 (TLS and authentication decided in M11.1) makes M11.1 choose with the evaluation that `dependencies.md` requires |
| One writer limits a busy server | M13 adds concurrent writers before the file format freezes in M14.1 (ADR-0007) |
| `nadir-core` makes a breaking change | It sits behind wrapper modules in `hardshell-core` and stays pinned to 0.4 (ADR-0004) |
| Crafted values flood a hash table | Hash tables over user data use std's keyed `RandomState` (ADR-0006) |
| Drivers send IANA time zone names at startup | M11.10 tests drivers; the backlog item for IANA names has that test as its trigger (ADR-0019, fixed-offset time zones only) |
