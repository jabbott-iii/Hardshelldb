# hardshellDB — guide for coding agents

**Status: M0 in progress.** The Cargo workspace and its 15 packages exist (M0.1), and
`hardshell-core` holds the SQLSTATE codes and the error trait (M0.2), the CRC-32C checksum and
varints (M0.3), and the silent logging hook with the wrappers over `nadir-core` 0.4 for random
numbers, property tests, and argument parsing (M0.4). `xtask` runs the project's checks and the
full gate, `cargo --locked xtask ci` (M0.5), and fuzzes the parsers of outside data with
`cargo xtask fuzz-smoke`, whose one target so far is the varint decoder (M0.6).
`cargo xtask bench` runs the benchmarks in `hardshell-bench` against a stored baseline and the
budgets, and `hardshell-core` gained UTC dates for it (M0.7). No engine code exists yet. The plan
is in `docs/`, and the next task is M0.8 in `docs/roadmap.md`.

hardshellDB is a SQL database engine in Rust, with SQL modeled on PostgreSQL's, reached three
ways: the embedded `hardshellite` crate, the `hardshell` shell, and the `hardshelldb` server
(ADR-0002). It has no third-party crates and no `unsafe` code. `docs/00-overview.md` gives its
goals, non-goals, and budgets.

This file is for any coding agent. Claude Code also reads `CLAUDE.md`, which adds what is
specific to it.

## Read before working

Read the documents for the area you will touch, and every ADR they cite, before writing code.
A task's `Do` lines name the spec sections it follows.

| Area | Read |
| :- | :- |
| Any task | `docs/roadmap.md` (the task and its `Depends`), `docs/01-architecture.md`, and `docs/decisions.md` |
| `hardshell-core` | `docs/subsystems/core.md` and `docs/02-dependency-policy.md` |
| `hardshell-os` | `docs/subsystems/os.md` and `docs/03-platforms.md` |
| `hardshell-storage` | `docs/subsystems/storage.md`, `docs/subsystems/os.md`, and "Storage changes" in `docs/04-quality.md` |
| `hardshell-btree` | `docs/subsystems/btree.md`, `docs/subsystems/storage.md`, and "Storage changes" in `docs/04-quality.md` |
| `hardshell-types` | `docs/subsystems/types.md` and `docs/sql-reference.md` |
| `hardshell-sql` | `docs/subsystems/sql.md` and `docs/sql-reference.md` |
| `hardshell-catalog` | `docs/subsystems/catalog.md` |
| `hardshell-plan` | `docs/subsystems/plan.md` and `docs/sql-reference.md` |
| `hardshell-exec` | `docs/subsystems/exec.md` and `docs/sql-reference.md` |
| `hardshellite` | `docs/subsystems/api.md` and `docs/05-release.md` |
| `hardshell` (the shell) | `docs/subsystems/cli.md` |
| `hardshell-wire` | `docs/subsystems/wire.md` |
| `hardshelldb` (the server) | `docs/subsystems/server.md`, `docs/subsystems/wire.md`, and `docs/threat-model.md` |
| `xtask` and CI | `docs/subsystems/xtask.md` and `docs/04-quality.md` |
| `hardshell-bench` | `docs/subsystems/bench.md` and "Budgets" in `docs/00-overview.md` |
| Any parser or decoder of outside data | `docs/threat-model.md` and "Parsers and decoders of outside data" in `docs/04-quality.md` |
| Any new SQL | `docs/sql-reference.md` and "SQL features" in `docs/04-quality.md` |
| Any dependency | `.claude/rules/dependencies.md` and `docs/02-dependency-policy.md` |
| Releases and the file format | `docs/05-release.md` |

## Ground rules

The rules in `.claude/rules/` apply to every agent. These are the ones that shape the code most:

- **First-party crates only.** The build holds workspace crates and `nadir-core` 0.4, nothing
  else (ADR-0004, `.claude/rules/dependencies.md`). Ask before adding any crate.
- **No `unsafe`.** Every crate forbids it, with no planned exception (ADR-0005).
- **One-way layers.** A crate depends only on what its row of the dependency matrix in
  `docs/01-architecture.md` allows.
- **Durability first.** The main file changes only at a checkpoint, a commit returns only after
  its WAL sync, and a failed sync is never retried (ADR-0013, ADR-0014). Storage changes answer
  the storage checklist in `docs/04-quality.md` and run the crash campaign.
- **Hostile input never panics.** Every parser of outside data has limits and a fuzz target
  (`docs/threat-model.md`).
- **PostgreSQL's semantics** for supported SQL, with its SQLSTATE codes; everything else fails
  with `0A000` (ADR-0009). New SQL surface needs the user's decision first.
- **Honest verification.** Report what you ran, with its real result, and what you couldn't run.

## Workspace map

M0.1 created every package below; the task column says when each one gets its first real code.
`docs/01-architecture.md` gives each one's job and allowed dependencies.

| Package | Path | First code |
| :- | :- | :- |
| `hardshell-core` | `crates/core` | M0.2 |
| `hardshell-os` | `crates/os` | M1.1 |
| `hardshell-types` | `crates/types` | M4.1 |
| `hardshell-sql` | `crates/sql` | M5.1 |
| `hardshell-wire` | `crates/wire` | M11.2 |
| `hardshell-storage` | `crates/storage` | M1.4 |
| `hardshell-btree` | `crates/btree` | M3.1 |
| `hardshell-catalog` | `crates/catalog` | M6.1 |
| `hardshell-plan` | `crates/plan` | M6.2 |
| `hardshell-exec` | `crates/exec` | M6.3 |
| `hardshellite` | `crates/hardshellite` | M6.6 |
| `hardshell` | `apps/shell` | M8.2 |
| `hardshelldb` | `apps/server` | M11.3 |
| `xtask` | `xtask` | M0.5 |
| `hardshell-bench` | `bench` | M0.7 |

## Commands

None of these exists until its task lands. Check that a command exists before relying on it.

| Command | What it does | From |
| :- | :- | :- |
| `cargo --locked xtask ci` | The full gate: fmt, Clippy, tests, docs, and the project checks | M0.5 |
| `cargo xtask fuzz-smoke --secs N [--target T]` | Mutation fuzzing of every parser and decoder | M0.6 |
| `cargo xtask bench [filter]` | Benchmarks against the stored baseline and the budgets | M0.7 |
| `cargo xtask docs` | Checks the roadmap, decision log, and feature list | M0.9 |
| `cargo xtask coverage` | Line and branch coverage | M0.10 |
| `cargo xtask crash --iterations N [--seed S]` | Crash campaigns under `FaultVfs` | M2.6 |
| `cargo test -p hardshellite --test slt` | SQL logic tests in `tests/slt/` | M6.7 |
| `cargo xtask diff-pg` | Differential tests against PostgreSQL, through `psql` | M9.6 |
| `cargo xtask concurrency --runs N` | Concurrency campaigns with a serializability checker | M13.6 |
| `cargo xtask campaign --hours H` | Long runs of every fuzz target and crash workload | M14.4 |
| `make release VERSION=vX.Y.Z [DRY_RUN=1]` | Tags `HEAD` and pushes the tag, which publishes the crates to crates.io; the maintainer runs it, never an agent | M0.11 |

## Definition of done

A roadmap task is done, and its box may be ticked, only when all of these hold:

1. Every `Accept` item of the task is met.
2. Every `Verify` command ran in this session and gave the expected result. A check that needs an
   environment the session lacks stays open as a `⏳ needs …` line, and the box stays unticked.
3. `cargo --locked xtask ci` passes (from M0.5; before that, the task's own `Verify` commands).
4. The documents that "Documentation" in `CONTRIBUTING.md` lists for the change are updated in
   the same change: the spec, `docs/sql-reference.md`, `docs/decisions.md`, and the status
   locations (this file's status line, the roadmap, the "Status" section of `README.md`, and
   `docs/features.jsonc`).
5. The report says what changed, what ran with its real results, what didn't run and why, and
   the risks that remain.
