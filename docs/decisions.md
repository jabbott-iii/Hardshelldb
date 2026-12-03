# Decision log

Each architecture decision record (ADR) below records one significant or hard-to-reverse choice:
the forces behind it, what was decided, what it costs, and the event that would reopen it. Records
are numbered in the order they were made and are never renumbered. An accepted decision changes
only through a new record that supersedes it.

Numbering restarted at ADR-0001 on 2026-12-02, after the reset in commit `5140b23` removed the
previous plan (ADR-0001). ADR numbers in commits and documents before that commit belong to the
removed plan, whose records are in Git history at `5140b23^:docs/decisions.md`.

## ADR-0001 — A new plan after the reset

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** On 2026-12-02, commit `5140b23` (`feat: total reset`) removed the Cargo workspace,
  the code of roadmap tasks M0.1–M0.6, `LICENSE`, `AGENTS.md`, `CLAUDE.md`, and every document in
  `docs/`: the 12 specs, a roadmap of milestones M0–M12, and 17 decision records. The new request
  of the same day keeps the project's direction (an embedded SQL engine and a PostgreSQL-style
  server, written in Rust with no third-party crates) and adds first-party crates from the
  `jabbott-iii` account (ADR-0004), a server with full database management (ADR-0002), and
  concurrent writers before the file format freezes (ADR-0007).
- **Decision** (the user chose this on 2026-12-02): write a new plan. The removed documents are a
  source, not a base: their ideas may be reused, but nothing in them is binding. Task IDs restart
  at M0.1 and decision records at ADR-0001.
- **Consequences:**
  - Good: the plan fits the new request without carrying the old plan's ordering, in which the
    server came last and the file format froze before concurrent writers were designed.
  - Good: the removed plan's work stays readable in Git history.
  - Bad: commits before `5140b23` cite task and record IDs, such as `M0.5` and `ADR-0013`, that
    now name different things. `docs/roadmap.md` and this log say so at the top.
  - Follow-up: M0.1 rebuilds the workspace; `LICENSE` is restored from `5140b23^` in a commit of
    its own.
- **Alternatives considered:** restoring the removed documents and merging the new request into
  them. Rejected: the reset was deliberate, and the new request reorders the milestones and
  changes the dependency rule, so most of the documents would change anyway.
- **Revisit when:** never for the numbering. A later reset would get a record of its own.

## ADR-0002 — One engine, three ways in

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** The request asks for two products from one SQL engine. One is a minimal embedded
  database, like SQLite, for applications that need a local database with no setup. The other is
  a larger server for full database management, like PostgreSQL. Managing a database also needs
  an interactive tool. The removed plan named the embedded crate `hardshelldb` and the server
  `hardshelld`.
- **Decision** (the user chose the products on 2026-12-02, and their names the same day): one
  engine, reached three ways.
  - **`hardshellite`**, the embedded library crate: an application opens one file and runs SQL
    in its own process, with no server, no configuration, and no users. It runs the full SQL
    dialect (ADR-0009); "minimal" means a small footprint and no setup, not less SQL.
  - **`hardshell`**, the shell: a command-line program that runs SQL and `psql`-style backslash
    commands against a file, imports and exports CSV, dumps and restores databases, and checks
    files.
  - **`hardshelldb`**, the server: the same engine behind the PostgreSQL wire protocol
    (ADR-0021), with what an embedded database doesn't need: roles and privileges, many databases
    in one data directory, connection management, activity views, and online backup.
- **Consequences:**
  - Good: one engine means one set of storage, SQL semantics, and tests for all three.
  - Good: an application can start embedded and move to the server without changing its SQL.
  - Bad: the engine must serve both a single-application library and a multi-user server, so
    features such as privileges must cost nothing when the embedded library doesn't use them.
  - Follow-up: the embedded API is built in M6.6, the shell in M8, and the server in M11–M12.
- **Alternatives considered:** two engines, one small and one large (twice the code and tests,
  and SQL that differs between them); a server only (fails the embedded request); a GUI (not
  requested; a non-goal).
- **Revisit when:** a user needs a product that none of the three can serve, such as a GUI.

## ADR-0003 — Targets: Linux, macOS, and Windows on x86_64 and aarch64

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** The repository's bug form already lists six platforms: Linux, macOS, and Windows,
  each on x86_64 and aarch64. GitHub-hosted runners exist for all six. Mobile apps, browsers
  (WebAssembly), and 32-bit or big-endian systems each need their own storage and testing work.
- **Decision** (the user chose this on 2026-12-02): support six targets:
  `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-apple-darwin`,
  `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`, and `aarch64-pc-windows-msvc`. Android, iOS,
  WebAssembly, 32-bit, and big-endian targets are non-goals for now, each with a backlog trigger
  in `docs/roadmap.md`.
- **Consequences:**
  - Good: on-disk integers can be little-endian everywhere, and `usize` is always 64 bits.
  - Good: CI can check every target on every change (M0.8).
  - Bad: apps on Android and iOS, a common home for embedded databases, can't use hardshellDB
    yet.
  - Follow-up: `docs/03-platforms.md` records each OS's file behavior; M1.2 checks it.
- **Alternatives considered:** Linux only (fails the request); adding Android and iOS now (two
  more OS layers to test, with no user asking yet).
- **Revisit when:** an issue asks to embed hardshellDB on Android or iOS, or to build it for
  `wasm32`.

## ADR-0004 — First-party dependencies only, from the `jabbott-iii` account

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** The request says dependencies are first party only, and points to the
  `jabbott-iii` account on GitHub and crates.io. On 2026-12-02 that crates.io account owned 18
  crates: 15 crates of the Nadir game engine at 0.4.0 and three crates of rustedscreep at 0.1.0.
  The rustedscreep crates wrap `screeps-game-api`, which is third party. Of the Nadir crates, only
  `nadir-core` 0.4.0 fits a database. Its one registry owner is `jabbott-iii`, its source is
  `github.com/jabbott-iii/Nadir`, it has no dependencies, its workspace denies `unsafe_code`, and
  it is licensed under Apache 2.0. It offers a seeded random number generator (`Pcg32`), a
  property-test harness (`testing::check`), a command-line parser (`cli::Args`), UTC calendar time
  (`civil::DateTime`), and a logger. The other repositories on GitHub (softshellDB, Tidepool,
  Lunaferra) hold no finished crate that a database needs.

  The survey found three limits in `nadir-core`. Its logger writes every record at `Info` and
  above to stderr until the application turns that off, and each record takes one global lock.
  Its checksum is CRC-32 (IEEE 802.3), not the CRC-32C the page format uses (ADR-0014). Its
  `FastHashMap` hashes with no secret key, so values chosen by an attacker could all collide.
- **Decision** (the user chose the allowed publisher and `nadir-core` on 2026-12-02, and how to
  log the same day, after the survey):
  - The crates.io user `jabbott-iii` and the GitHub account `jabbott-iii` are the **Allowed
    publishers** in `.claude/rules/dependencies.md`. Their crates still pass that rule's owner
    and source checks before use.
  - `nadir-core` 0.4 provides `Pcg32`, the property-test harness, the command-line parser, and
    UTC timestamps, each behind one wrapper module in `hardshell-core`, so replacing it changes
    one crate.
  - Library crates log through `hardshell_core::log`, a hook that is silent until the
    application installs a callback. The `hardshell` shell and the `hardshelldb` server install
    `nadir-core`'s logger as that callback.
  - hardshellDB writes its own CRC-32C, variable-length integers, SQLSTATE errors, and anything
    that hashes user data (with std's keyed `RandomState`, ADR-0006).
  - Any other crate is third party and needs the user's approval under `dependencies.md`.
- **Consequences:**
  - Good: no third-party code in the build, so no third-party supply chain.
  - Good: the RNG, the property-test harness, and the parsers come already tested.
  - Bad: `nadir-core` also carries 2D math, colors, and key names that hardshellDB doesn't use.
    The linker drops what isn't called, and M0.7 measures the binary size against the footprint
    budget.
  - Bad: `nadir-core` is at 0.4, so its API can change; a move to 0.5 needs a new look.
  - Follow-up: M0.4 adds `nadir-core` and the wrappers; M0.5's `cargo xtask deps` fails on any
    crate that isn't in the workspace or `nadir-core` 0.4.
- **Alternatives considered:** no crates from outside the workspace (the removed plan's rule;
  the request names the account, so reusing its crates comes first under `dependencies.md`);
  `nadir-core`'s logger in the library too (prints to stderr from inside applications); third-
  party crates such as `log` or `proptest` (not first party).
- **Revisit when:** `nadir-core` 0.5 is published; the `jabbott-iii` account publishes a crate
  that replaces code written here; or a need arises that only a third-party crate can meet, such
  as the server's cryptography (ADR-0010).

## ADR-0005 — No `unsafe` code

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** The request asks to limit `unsafe` as much as possible. A database parses hostile
  input (`SECURITY.md`), and memory-safety bugs there are vulnerabilities. On 2026-12-02, a test
  program built with rustc 1.99.0 under `#![forbid(unsafe_code)]` locked a file
  (`File::try_lock`), wrote and read at an offset (`FileExt::write_all_at`, `read_exact_at`), and
  synced it (`sync_data`) on Linux. So the storage layer's OS needs are met by safe std APIs on
  Linux; M1.2 checks macOS and Windows. The removed plan allowed `unsafe` in its OS layer by a
  future record, and in a test-only counting allocator.
- **Decision** (the user chose this on 2026-12-02): every crate starts with
  `#![forbid(unsafe_code)]`, and no exception is planned, including in tests. An exception needs
  a benchmark or a failing safe alternative that shows why, the user's approval, and a new
  accepted ADR.
- **Consequences:**
  - Good: memory-safety bugs can only come from std or the compiler.
  - Good: tests don't need Miri, a slower interpreter that checks `unsafe` code.
  - Bad: no SIMD through `std::arch`, no hardware CRC-32C with runtime CPU detection, no memory
    mapping, and no direct OS calls that std doesn't wrap, such as raw terminal mode for the
    shell. Each is a backlog item with a trigger.
  - Bad: tests can't count allocations with a custom global allocator.
  - Follow-up: M0.1 adds the attribute to every crate; M0.5's `cargo xtask unsafe-audit` fails on
    any `unsafe` keyword or missing attribute.
- **Alternatives considered:** `unsafe` allowed in the OS layer only (std already covers the
  need); `unsafe` for SIMD and hardware checksums from the start (speed not yet shown to be
  needed).
- **Revisit when:** a benchmark on the reference machine shows a budget missed by work that only
  `unsafe` code could speed up, such as CRC-32C above 10% of a budget benchmark's time.

## ADR-0006 — Safety over speed where they conflict

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** The request asks for the engine to be as secure as possible without giving up much
  speed, and as fast as possible. Some choices trade one for the other: integer overflow checks,
  checksum verification, memory-mapped files, limits on what one statement can use, and how hash
  tables hash values that users control.
- **Decision** (the user chose this on 2026-12-02):
  - Release builds keep integer overflow checks on (`overflow-checks = true` in
    `[profile.release]`).
  - Every page read from disk has its checksum verified before use (ADR-0014).
  - The engine reads and writes files through its buffer pool with positional I/O, and never
    memory-maps them.
  - Every statement runs under a memory limit (`work_mem`, per operation) and a time limit
    (`statement_timeout`), with PostgreSQL's setting names.
  - Hash tables keyed by user data use std's `RandomState`, whose keys are random for each
    process, so an attacker can't choose values that all land in one bucket.
- **Consequences:**
  - Good: an arithmetic bug fails with an error instead of silently wrapping; a damaged page is
    caught before it spreads; one query can't use all memory or run forever.
  - Good: without memory mapping, an I/O error is a returned error, not a signal that kills the
    process, and the engine decides what stays in memory.
  - Bad: overflow checks and checksums cost CPU time; M0.7 and M9.7 measure how much.
  - Bad: hash-table order differs between runs, so tests must not depend on the order of an
    unordered result (sqllogictest's `rowsort` handles this).
  - Follow-up: M1.4 verifies page checksums; M6.5 adds the statement limits; M9.4 spills to disk
    instead of failing when `work_mem` runs out.
- **Alternatives considered:** release builds without overflow checks (the common default; a
  few percent faster in some code); memory-mapped reads (faster on some workloads, but I/O errors
  arrive as signals and need `unsafe`); an unkeyed fast hash (faster, but open to hash flooding).
- **Revisit when:** M9.7 shows that one of these choices alone misses a budget; the fix then
  needs a new ADR with the measurements.

## ADR-0007 — One writer and many snapshot readers first

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** SQLite in write-ahead log mode lets one transaction write at a time while any
  number read a consistent snapshot. PostgreSQL lets many transactions write at once, by keeping
  several versions of each row (multiversion concurrency control, MVCC). Many writers need row
  versions in the file format, cleanup of old versions, and conflict detection, which would delay
  the first working query by about two milestones. An embedded database rarely has more than one
  writer at a time; a busy server often does.
- **Decision** (the user chose this on 2026-12-02): at first, both the embedded library and the
  server allow one write transaction at a time and any number of readers. Each reader sees the
  database as of its start, without blocking the writer or being blocked by it. Milestone M13
  adds concurrent writers, designed in M13.1, before the file format freezes in M14.1, so the
  frozen format can hold what concurrent writers need.
- **Consequences:**
  - Good: the first durable, serializable engine arrives early (M2), with less to get wrong.
  - Good: every transaction is serializable without any conflict detection, because writes don't
    overlap.
  - Bad: until M13, a server with many writing clients queues their write transactions one after
    another.
  - Bad: M13 may change the file format, which is allowed because the format isn't frozen until
    M14.1 (`docs/05-release.md`).
  - Follow-up: M2.3 builds the writer lock; M13.1 decides the multi-writer design.
- **Alternatives considered:** concurrent writers from the start (about two milestones later
  for the first query); one writer forever (fails a busy server).
- **Revisit when:** M13.1 starts, or an embedded user reports write throughput limited by the
  single writer.

## ADR-0008 — Serializable is the only isolation level

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** An isolation level says which effects of other transactions running at the same
  time a transaction can see. PostgreSQL offers `READ COMMITTED` (its default), `REPEATABLE
  READ`, and `SERIALIZABLE`. The SQL standard lets an implementation run a transaction at a
  stricter level than the one requested. Under ADR-0007, writes never overlap, so serializable
  costs nothing extra until M13.
- **Decision** (the user chose this on 2026-12-02): every transaction is serializable: its result
  is the same as if the transactions had run one at a time in some order. A request for a weaker
  level is accepted and runs as serializable. `SHOW transaction_isolation` reports
  `serializable`.
- **Consequences:**
  - Good: applications can't see anomalies such as lost updates or write skew.
  - Bad: from M13, a conflicting transaction can fail with SQLSTATE `40001`
    (`serialization_failure`) where PostgreSQL's `READ COMMITTED` would have let it through, so
    clients must retry it.
  - Bad: applications that rely on `READ COMMITTED` behavior, such as seeing other commits in the
    middle of a transaction, behave differently.
  - Follow-up: M5.4 parses the isolation clauses; M13.4 builds serializable snapshot isolation.
- **Alternatives considered:** PostgreSQL's three levels (more modes to build and test, and the
  weaker ones allow anomalies).
- **Revisit when:** a server user shows a workload where retries on `40001` cost more than a
  weaker level would allow.

## ADR-0009 — A PostgreSQL-flavored, strictly typed SQL subset

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** The request bases the engine on PostgreSQL and SQLite. SQLite's types are loose (a
  column declared `INTEGER` can hold text); PostgreSQL's are strict, and its SQLSTATE error codes
  are what PostgreSQL drivers understand. A server for "full PostgreSQL-style database
  management" needs management SQL as well as queries.
- **Decision** (the user chose this on 2026-12-02):
  - The dialect is a subset of PostgreSQL's, with PostgreSQL's strict static types, semantics,
    and SQLSTATE codes. `docs/sql-reference.md` lists the planned surface.
  - Syntax outside the subset fails with SQLSTATE `0A000` (`feature_not_supported`) and the
    feature's name, never with a different meaning.
  - The server adds management SQL: roles, `GRANT` and `REVOKE`, schemas, `CREATE DATABASE`,
    `COPY`, and the parts of `pg_catalog` and `information_schema` that `psql` and drivers read.
  - Non-goals: PostgreSQL's file format, extensions, procedural languages such as PL/pgSQL,
    replication, and sharding.
  - Backlog, each with a trigger in `docs/roadmap.md`: `JSONB`, triggers, and full-text search.
- **Consequences:**
  - Good: PostgreSQL's documentation is the specification, and `psql` and its drivers work.
  - Good: PostgreSQL itself can check results (differential tests, M9.6).
  - Bad: SQL written for SQLite's loose types may need casts.
  - Follow-up: each SQL feature lands with sqllogictest files matched by SQLSTATE code (M6.7).
- **Alternatives considered:** SQLite's dialect (loose types, and no wire protocol for
  PostgreSQL clients); all of PostgreSQL (far larger than one engine can test well).
- **Revisit when:** a feature in the backlog meets its trigger, or `psql` or a driver needs SQL
  outside the subset.

## ADR-0010 — The server's TLS and password authentication are decided in M11.1

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** PostgreSQL clients expect Transport Layer Security (TLS) and the SCRAM-SHA-256
  password method. SCRAM-SHA-256 needs SHA-256, HMAC, PBKDF2, and a random number source fit
  for secrets. Rust's standard library has none of these, and no `jabbott-iii` crate provides
  them. `.claude/rules/dependencies.md` treats homemade cryptography as impossible to write here,
  which makes it one of the cases where a third-party crate can be approved.
- **Decision** (the user chose this on 2026-12-02): M11.1, the first task of the server
  milestone, writes a record that chooses how the server gets TLS and SCRAM-SHA-256, with the
  evaluation that `dependencies.md` asks for. Until then, the plan assumes both will exist, and
  nothing before M11 needs cryptography.
- **Consequences:**
  - Good: the choice is made with the cryptography crates as they are then.
  - Bad: the server's security rests on a decision not yet made; it is a top risk in
    `docs/00-overview.md`.
  - Follow-up: M11.1 decides; M11.9 builds what it chooses.
- **Alternatives considered:** choosing a crate now (the choice may be stale by M11); writing the
  cryptography here (ruled out by `dependencies.md`); a server with no TLS (fails "as secure as
  possible").
- **Revisit when:** M11.1 starts, or the `jabbott-iii` account publishes a cryptography crate.

## ADR-0011 — One process owns a database file

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** SQLite lets several processes share one file through shared memory and file locks,
  which needs memory mapping and careful locking on every OS. PostgreSQL lets only its server
  touch its files. Rust's std can take an exclusive lock on a file (`File::try_lock`, stable since
  Rust 1.89) without `unsafe`, but can't share memory between processes without it (ADR-0005).
- **Decision** (the user accepted this with the plan on 2026-12-02): opening a database takes an
  exclusive OS lock on its file. A second process that tries to open it gets SQLSTATE `55P03`
  (`lock_not_available`). Inside the one process, many threads and connections share the
  database. Applications that need several processes use the `hardshelldb` server. Network file
  systems are unsupported, because their locks and syncs aren't reliable.
- **Consequences:**
  - Good: the WAL index and the buffer pool live in ordinary process memory, with no shared
    memory or cross-process locking.
  - Bad: two programs can't open the same file at once; a tool must wait or go through the
    server.
  - Follow-up: M1.1 takes the lock; M1.2 records each OS's lock behavior in
    `docs/03-platforms.md`.
- **Alternatives considered:** shared memory between processes like SQLite (needs memory
  mapping and `unsafe`); advisory locks that a careless program can ignore (risks corruption).
- **Revisit when:** an embedded user needs two processes on one file and the server doesn't fit.

## ADR-0012 — A single-file page store with clustered B+tree tables

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** A database file is divided into fixed-size pages, the unit of reading, writing,
  caching, and checksumming. SQLite stores each table as a B+tree (a balanced tree that keeps keys
  in order, with the data in its leaves) keyed by a 64-bit row ID; PostgreSQL stores rows in an
  unordered heap with separate indexes. Keying the table's tree by its primary key makes a lookup
  by primary key one tree search instead of two. Comparing keys as plain bytes (`memcmp`) is
  faster than decoding values, if the encoding keeps their order (M4.5).
- **Decision** (the user accepted this with the plan on 2026-12-02):
  - One database is one file of pages. The page size is fixed when the file is created: 4 KiB by
    default, or any power of two from 4 KiB to 64 KiB.
  - Page 0 holds the file header. All integers on disk are little-endian.
  - Each table is a B+tree clustered on its primary key: the tree is keyed by the primary key,
    and its leaves hold the rows. A table without a primary key is keyed by a hidden 64-bit row
    ID.
  - Each secondary index is a B+tree from the index key to the table's key.
  - Keys use an order-preserving byte encoding, so the B+tree compares them as bytes.
- **Consequences:**
  - Good: one file to copy, back up, and check; one tree search for a primary-key lookup.
  - Bad: secondary-index entries carry the primary key, so a wide primary key makes indexes
    larger.
  - Bad: updating a primary key moves the row.
  - Follow-up: M1.4 builds the file header and pages; M3 the B+trees; M4.5 the key encoding.
- **Alternatives considered:** a heap with separate indexes like PostgreSQL (two searches per
  lookup, and a vacuum process for the heap); row-ID tables like SQLite (two searches by primary
  key); one file per table (more files to sync and lock).
- **Revisit when:** M13.1's multi-writer design needs a different row layout, or M9.7 shows the
  clustering missing a budget.

## ADR-0013 — A redo-only WAL of page images

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** A write-ahead log (WAL) records changes before they reach the main file, so a crash
  can be recovered. Logging whole page images, as SQLite's WAL mode does, makes recovery a copy
  and needs no undo. Logging individual row changes, as ARIES-style systems do, writes less but
  needs undo and much more complex recovery. Under ADR-0007, one writer means uncommitted changes
  never need to be undone in the main file.
- **Decision** (the user accepted this with the plan on 2026-12-02):
  - Committed changes go to a sidecar file named after the database with `-wal` appended. Each
    frame holds one page's new image; the last frame of a transaction marks its commit.
  - The main file changes only at a checkpoint, which copies committed page images back and then
    resets the WAL. A checkpoint never overwrites a page that a running reader's snapshot still
    needs.
  - Recovery replays the WAL up to its last valid commit frame and ignores the rest.
  - `durability = Full`, the default, syncs the WAL before a commit returns.
    `durability = Relaxed` syncs only at checkpoints: a crash may lose the most recent commits,
    but never corrupts the database.
- **Consequences:**
  - Good: recovery is simple and fast, and the main file is always consistent on disk.
  - Good: readers find recent page versions in the WAL without blocking the writer.
  - Bad: a one-row change writes a whole page to the WAL.
  - Follow-up: M2.1–M2.5 build the WAL, snapshots, checkpoints, and recovery; M9.5 adds group
    commit, which shares one sync among several commits.
- **Alternatives considered:** ARIES-style logical logging (less writing, much harder to get
  right); a rollback journal like SQLite's default mode (readers block during writes).
- **Revisit when:** M13.1's multi-writer design needs undo, or M9.7 shows WAL volume missing the
  bulk-load budget.

## ADR-0014 — CRC-32C on every page and frame; a failed sync poisons the handle

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** Storage devices and files get damaged; a checksum detects that before damaged data
  spreads. CRC-32C (the Castagnoli polynomial) is the checksum many storage systems use, and a
  table-driven software version processes several bytes per step. In 2018, PostgreSQL found that
  retrying a failed `fsync` on Linux can report success while the data is lost, because the
  kernel may drop the failed pages from its cache. PostgreSQL now stops instead of retrying.
- **Decision** (the user accepted this with the plan on 2026-12-02):
  - Every page and every WAL frame carries a CRC-32C, computed in software, and every read from
    disk verifies it. A mismatch fails with SQLSTATE `XX001` (`data_corrupted`).
  - A failed sync is never retried. It poisons the database handle: every later operation fails
    with SQLSTATE `58030` (`io_error`) until the database is closed and reopened, which runs
    recovery.
- **Consequences:**
  - Good: damage is caught on read, and a lost write can't be reported as committed.
  - Bad: checksums cost CPU time on every disk read and write, which M0.7 measures.
  - Bad: a transient sync error takes the database offline until it is reopened.
  - Follow-up: M0.3 builds CRC-32C; M1.4 and M2.1 put it in the page and frame formats; M2.5
    builds poisoning.
- **Alternatives considered:** hardware CRC-32C (needs `unsafe` or a CPU baseline, ADR-0005;
  a backlog item); no checksums (damage found late or never); retrying a failed sync (can report
  lost data as committed).
- **Revisit when:** a profile shows CRC-32C above 10% of a budget benchmark's time.

## ADR-0015 — Synchronous threads, no async runtime

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** An async runtime such as Tokio would be third party (ADR-0004), and the engine's
  work is mostly disk I/O and CPU, which async doesn't speed up. std's file I/O is blocking.
  PostgreSQL itself runs one process per connection.
- **Decision** (the user accepted this with the plan on 2026-12-02): the engine and its API are
  synchronous. The embedded library uses the caller's threads and starts none of its own except
  where a spec names one, such as a background checkpointer. The server runs one thread per
  connection, up to `max_connections`; a connection over the limit is refused with SQLSTATE
  `53300` (`too_many_connections`).
- **Consequences:**
  - Good: plain stack traces, no runtime to choose or ship, and an API callable from any thread.
  - Bad: each server connection costs a thread and its stack, so `max_connections` stays in the
    hundreds, not the tens of thousands.
  - Follow-up: M11.4 builds the connection threads and the limit.
- **Alternatives considered:** an async runtime (third party, and no gain for disk-bound work);
  a fixed pool of threads that switch between connections (needs non-blocking sockets, which std
  doesn't fully provide).
- **Revisit when:** a server user needs more connections than threads allow, and a pooler in
  front of the server doesn't fit.

## ADR-0016 — A hand-written parser with limits

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** Parser generators would be third party (ADR-0004). SQL text is hostile input
  (`SECURITY.md`): deeply nested expressions can overflow the stack, which aborts the process
  instead of returning an error. Pratt parsing handles operator precedence in one small loop.
- **Decision** (the user accepted this with the plan on 2026-12-02): a hand-written lexer and a
  recursive-descent parser, with Pratt parsing for expressions. Statement length and nesting
  depth have configurable limits with named defaults; going over either fails with SQLSTATE
  `54001` (`statement_too_complex`). Unsupported syntax fails with `0A000` (ADR-0009).
- **Consequences:**
  - Good: precise error positions, no stack overflow, and code that can be fuzzed directly.
  - Bad: the grammar lives in code, not in a grammar file, so each change needs its own tests.
  - Follow-up: M5 builds the parser; M5.5 adds its fuzz target.
- **Alternatives considered:** a parser generator (third party); PostgreSQL's grammar file
  (C and Bison, not usable here).
- **Revisit when:** the grammar grows past what recursive descent handles clearly, shown by
  repeated precedence bugs.

## ADR-0017 — A pull-based executor that passes batches of rows

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** Most executors are trees of operators, each pulling rows from its children. Pulling
  one row per call pays the call's cost for every row; pulling a batch of rows spreads it, and
  lets the compiler optimize loops over the batch. The full-scan budget asks for 5 million rows
  per second.
- **Decision** (the user accepted this with the plan on 2026-12-02): operators pull batches of up
  to 1,024 rows from their children. Expressions are evaluated over a whole batch. Every
  operator accounts for the memory it holds against the statement's `work_mem` (ADR-0006).
- **Consequences:**
  - Good: lower overhead per row, and memory use that is measured, not guessed.
  - Bad: more complex operators than row-at-a-time, and a `LIMIT 1` may compute a few rows it
    doesn't return.
  - Follow-up: M6.3 builds the batch format and the first operators; M9.4 adds spilling.
- **Alternatives considered:** one row per call (simpler, slower); columnar vectors per column
  (faster for analytics, but every operator and the storage format would need to change).
- **Revisit when:** M9.7 shows a scan or aggregate budget missed because of the batch format.

## ADR-0018 — UTF-8 text with binary collation only

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** A collation decides how text sorts and compares. Language-aware collations need the
  Unicode Collation Algorithm and locale data, usually from ICU, which is third party.
  PostgreSQL's `C` collation sorts text by its bytes, which for UTF-8 is code point order.
- **Decision** (the user accepted this with the plan on 2026-12-02): text is UTF-8, validated on
  input, and compares by code point, like PostgreSQL's `C` collation. A `COLLATE` clause naming
  anything else fails with `0A000`.
- **Consequences:**
  - Good: fast, stable comparisons and indexes that never need rebuilding after an OS update.
  - Bad: `ORDER BY name` sorts `"Zoe"` before `"adam"`, and accented letters after all ASCII
    letters, unlike a language-aware sort.
  - Follow-up: M4.1 validates text; M4.5 encodes it for keys.
- **Alternatives considered:** ICU collations (third party); a homemade Unicode collation (large,
  and needs locale data from outside the project).
- **Revisit when:** an issue asks for language-aware sorting with a use case `lower()` can't
  meet.

## ADR-0019 — Timestamps in UTC; fixed-offset time zones only

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** PostgreSQL stores `TIMESTAMPTZ` as UTC microseconds and converts it using the
  session's `TimeZone` setting, which can name a zone from the IANA time zone database, such as
  `America/Denver`. Std has no time zone database. Linux and macOS ship one as files under
  `/usr/share/zoneinfo`; Windows doesn't. Some drivers send the client's zone name when they
  connect.
- **Decision** (the user accepted this with the plan on 2026-12-02): `TIMESTAMPTZ` is stored as
  UTC microseconds, as in PostgreSQL. A session's `TimeZone` may be `UTC` or a fixed offset such
  as `+02:00`. Setting any other zone fails with SQLSTATE `22023` (`invalid_parameter_value`).
  IANA names are a backlog item, triggered when a driver sends one at startup.
- **Consequences:**
  - Good: stored values match PostgreSQL's, so adding IANA names later changes no data.
  - Bad: output for zones with daylight saving time needs an explicit offset.
  - Bad: a driver that sends a zone name at startup fails to connect until the backlog item is
    built; M11.10's driver tests check this.
  - Follow-up: M4.3 builds the date and time types.
- **Alternatives considered:** reading `/usr/share/zoneinfo` now (Linux and macOS only); copying
  the IANA data into the repository (a dependency under `dependencies.md`, needing approval).
- **Revisit when:** M11.10's driver tests show a driver sending a named `TimeZone` at startup.

## ADR-0020 — The Apache-2.0 header on every source file

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** hardshellDB is licensed under the Apache License 2.0. A header in each file keeps
  the license with the file when it is copied elsewhere. `.github/workflows/codeql.yml` already
  carries the header that the license's appendix gives.
- **Decision** (the user accepted this with the plan on 2026-12-02): every Rust source file,
  manifest, and workflow starts with the Apache-2.0 header from the appendix of `LICENSE`, in that
  file type's comment syntax.
- **Consequences:**
  - Good: the license and copyright travel with every file.
  - Bad: 13 lines at the top of every file.
  - Follow-up: `LICENSE` is restored from `5140b23^`; M0.5's `cargo xtask headers` fails on a
    file without the header.
- **Alternatives considered:** a short SPDX line only (common, but not the form the license's
  appendix gives); no headers (the license separates from copied files).
- **Revisit when:** the project's license changes.

## ADR-0021 — The server speaks PostgreSQL protocol 3.0 from one data directory

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:** PostgreSQL clients (`psql`, libpq, JDBC, and others) speak version 3.0 of
  PostgreSQL's frontend/backend protocol; PostgreSQL 18 added version 3.2, which clients
  negotiate down from. A PostgreSQL server keeps all its databases, plus the roles they share, in
  one data directory.
- **Decision** (the user accepted this with the plan on 2026-12-02):
  - `hardshelldb` speaks protocol 3.0. A client asking for a newer minor version gets a
    `NegotiateProtocolVersion` message offering 3.0.
  - It supports the simple and extended query protocols, `COPY`, and cancel requests.
  - One data directory holds the configuration file `hardshelldb.conf`, one database file for
    each database, and a global database file for roles and the list of databases.
  - Each database file has the same format as an embedded `hardshellite` file, so `hardshell` can
    open a copy of it.
- **Consequences:**
  - Good: existing PostgreSQL clients and drivers connect without changes.
  - Good: one file format for the embedded library and the server.
  - Bad: features of protocol 3.2, such as longer cancel keys, aren't available.
  - Follow-up: M11.2 builds the message codec; M11.3 the data directory.
- **Alternatives considered:** a new protocol (no existing clients); protocol 3.2 only (shuts out
  older clients).
- **Revisit when:** a supported client requires protocol 3.2.

## ADR-0022 — Reserve the crate names on crates.io now, published from a version tag

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:**
  - On 2026-12-02 the user asked to publish every crate to crates.io at version 0.1.0, even
    though the crates hold no code yet, so that nobody else takes the names first. They asked for
    a workflow that publishes when a tag is pushed, and for a `Makefile` like Nadir's whose
    `make release VERSION=v0.1.0` pushes that tag.
  - On 2026-12-02, crates.io's API reported all 14 `hardshell*` package names as unused, and
    `xtask` as owned by someone else.
  - The plan in `docs/05-release.md` published only `hardshellite` and the library crates it
    depends on, and only from M14.6. `.claude/rules/rust.md` gives each published crate a README
    and its license files.
  - crates.io takes 5 new crates at once, then one every 10 minutes, as Nadir's release workflow
    found. Its trusted publishing (short-lived tokens issued to a CI job) can't create a crate,
    and its GitHub action, `rust-lang/crates-io-auth-action`, is third party under
    `.claude/rules/dependencies.md`.
  - RFC 3463, the draft of crates.io's terms of use, forbids content that only reserves a name
    "for a prolonged period of time" without genuine functionality or significant development
    activity, and lets the crates.io team delete such crates. A version can be yanked but not
    unpublished.
- **Decision** (the user asked for this on 2026-12-02):
  - Publish all 14 packages except `xtask`, which has `publish = false`, at 0.1.0 as
    placeholders. Each has its own `README.md`, which says what the crate will be and links to its
    spec and the roadmap, a copy of the root `LICENSE`, and the crates.io metadata in
    `.claude/rules/rust.md`.
  - `.github/workflows/release.yml` publishes on a pushed tag `v<version>`. A gate job checks that
    the tag names the workspace's version and is on `main`, and runs rustfmt, Clippy, and the
    tests. A crates job then runs `cargo publish --workspace --locked` with a crates.io API token
    from the `crates-io` environment, skipping the crates that crates.io already has and waiting
    out its limit on new crates.
  - The root `Makefile`, copied from Nadir's, checks what the gate will, then tags `HEAD` and
    pushes the tag. Only the maintainer runs it; agents never tag or push.
- **Consequences:**
  - Good: the names are hardshellDB's once the first release runs, and every later version
    publishes the same way.
  - Good: the workflow uses no action but `actions/checkout`, and the token can reach only jobs
    that run for a `v*` tag.
  - Bad: crates.io may treat placeholders as name squatting if development stalls, and delete
    them. Steady roadmap work, and the README in each crate, are the defense.
  - Bad: a published version is permanent, and the first release waits about 90 minutes on
    crates.io's limit.
  - Bad: 14 copies of `LICENSE`, which nothing yet checks against the root file.
  - Bad: the crates.io token is a long-lived secret until trusted publishing replaces it.
  - Follow-up: the maintainer sets up the environment, the token, and the tag ruleset
    ("Publishing the crates" in `docs/05-release.md`), then runs `make release VERSION=v0.1.0`
    (M0.11). M0.8's CI replaces the gate's own checks; M14.6 adds the binaries' archives to the
    workflow.
- **Alternatives considered:** publish only `hardshellite` and its library crates, as planned
  (leaves the names `hardshell`, `hardshelldb`, `hardshell-wire`, and `hardshell-bench` open);
  publish by hand from a laptop (no record of what was published, and the token sits on the
  laptop); wait until each crate has code (the names may be taken); trusted publishing from the
  start (it can't create crates, and its action is third party).
- **Revisit when:** crates.io flags or deletes a placeholder, crates.io's trusted publishing can
  create new crates, or M14.6 builds the full release workflow.
