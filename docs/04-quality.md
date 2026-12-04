# 04 — Quality

How tests are written is set by `.claude/rules/testing.md`: a failing test means the code is
wrong, tests are strict and deterministic, every behavior and edge is covered, and no test is
weakened to pass. This document keeps what is particular to hardshellDB: its test layers, the
harnesses it builds for itself, the checks in the full gate, continuous integration (CI), and
the review checklists. `subsystems/xtask.md` and `subsystems/bench.md` specify each command.

Each harness below names the task that builds it.

## Test layers

| Layer | What it checks | Where | Task |
| :- | :- | :- | :- |
| Unit tests | One module's behavior, beside the code | `#[cfg(test)] mod tests` | From M0.2 |
| Integration tests | A crate's public API | `crates/<name>/tests/` | From M0.2 |
| Property tests | A rule that holds for every input, such as `decode(encode(x)) == x`, over many generated inputs, reproducible from a seed | `hardshell_core::testing`, over `nadir-core` | M0.4 |
| Fuzz smoke | Parsers and decoders never panic, hang, or allocate without bound on mutated input | `cargo xtask fuzz-smoke` | M0.6 |
| Benchmarks | Speed and size against the budgets in `docs/00-overview.md` and a stored baseline | `cargo xtask bench` | M0.7 |
| Crash campaign | No committed transaction is lost or corrupted when the simulated machine loses power at a random moment | `cargo xtask crash` | M2.6, M6.8 |
| Process-kill test | A real process killed during commits leaves a database that reopens with every acknowledged commit | `hardshell-storage` tests | M2.7 |
| SQL logic tests | SQL results and SQLSTATE codes, in sqllogictest files | `tests/slt/<area>/<feature>.slt` | M6.7 |
| Differential tests | The same SQL gives the same results in hardshellDB and in PostgreSQL | `cargo xtask diff-pg` | M9.6 |
| Concurrency campaign | Histories of concurrent transactions are serializable | `cargo xtask concurrency` | M13.6 |
| Client tests | `psql` and drivers work against `hardshelldb` | `apps/server/tests/` | M11.10 |

The project writes each harness itself, because test tools are dependencies too (ADR-0004,
first-party dependencies only). The register in `docs/02-dependency-policy.md` lists them.

### Fuzz targets

Each parser or decoder of outside data gets a target when it is built, with seed inputs in
`fuzz/corpus/<target>/`. Every input that ever made a target fail stays in its corpus as a
regression test.

| Target | Input | Task |
| :- | :- | :- |
| `varint` | Variable-length integers | M0.6 |
| `db-open` | A database file's header and pages | M1.4 |
| `wal-recover` | A WAL file replayed by recovery | M2.5 |
| `btree-open` | B+tree pages reached from a damaged file | M3.5 |
| `value-text` | The text input of every SQL type | M4.4 |
| `row-decode` | Encoded rows | M4.6 |
| `sql` | SQL text | M5.5 |
| `csv` | CSV input | M8.1 |
| `wire` | PostgreSQL protocol messages | M11.2 |
| `config` | `hardshelldb.conf` | M11.3 |

## The full gate

`cargo --locked xtask ci` runs every check that must pass before a change merges, in this order,
and prints a table with each step's result (M0.5). `--locked` makes Cargo fail instead of
updating `Cargo.lock`.

| Step | What it checks | Task |
| :- | :- | :- |
| `fmt` | `cargo fmt --all --check` | M0.5 |
| `clippy` | Clippy on every target, with warnings as errors | M0.5 |
| `test` | Every test in the workspace | M0.5 |
| `doc` | The API docs build with warnings as errors, so a broken intra-doc link fails | M0.5 |
| `deps` | Every package from outside the workspace is on `xtask/deps-allowlist.txt`, which holds only `nadir-core` 0.4 | M0.5 |
| `layers` | Each crate's dependencies match its row of the dependency matrix in `docs/01-architecture.md` | M0.5 |
| `unsafe-audit` | Every crate root forbids `unsafe_code`, and no source file contains `unsafe` | M0.5 |
| `headers` | Every source file, manifest, and workflow starts with the Apache-2.0 header (ADR-0020) | M0.5 |
| `release-no-testing` | No release build turns on `hardshell-os`'s `testing` feature, and no `cfg!` names `test` | M0.5 |
| `docs` | The roadmap, the decision log, and the feature list agree, and every cited task and record exists | M0.9 |

Coverage (`cargo xtask coverage`, M0.10) reports line and branch coverage. The floor in
`testing.md` is 100% of lines and branches, enforced once the command exists.

## Continuous integration

Today, only CodeQL code scanning runs (`.github/workflows/codeql.yml`), on every push and pull
request to `main` and once a week, on the Rust code and the workflows. The release workflow
(`.github/workflows/release.yml`) runs only for a version tag; it checks rustfmt, Clippy, and the
tests before it publishes, as "Publishing the crates" in `docs/05-release.md` describes.

M0.8 adds a CI workflow that runs, on all six targets in `docs/03-platforms.md`:

- on every pull request and push to `main`: the full gate, every fuzz target for 60 s, and a
  short crash campaign;
- once a day: longer fuzz and crash campaigns, and the benchmarks on Linux x86_64, which are
  informational on shared runners; budgets are enforced on the reference machine (M0.7).

Every job uses the same commands and flags as a local run. Actions are pinned to full commit
SHAs, and each job gets only the permissions it needs. Which checks block a merge is a branch
protection setting on GitHub that an administrator sets; M0.8's acceptance includes asking for
it.

## Review checklists

A pull request answers the checklist for each kind of change it makes.

### Storage changes

For any change to `hardshell-os`, `hardshell-storage`, or `hardshell-btree`:

- [ ] Which writes reach disk, in what order, and which sync makes each one durable?
- [ ] What does a crash between any two of those writes leave, and does recovery handle it?
- [ ] Does the crash campaign cover the new path? Give its iteration count and seed.
- [ ] Is every page read from disk checksum-verified before use (ADR-0006)?
- [ ] Does a failed sync poison the handle instead of retrying (ADR-0014)?
- [ ] Does the file format change? If so, which ADR records it, and does M14.1's freeze still
  hold?

### Parsers and decoders of outside data

- [ ] Is every length, count, and offset checked against a limit and against the remaining input
  before use?
- [ ] Is recursion bounded by a depth limit, and every loop that follows links bounded?
- [ ] Does each limit have a named default and a test that the first value over it fails with
  its documented error?
- [ ] Does the parser have a fuzz target with seeds, and did it run for at least 60 s?

### SQL features

- [ ] Does the feature match PostgreSQL's documented behavior, with a link to the page?
- [ ] Are there SQL logic tests for each outcome, matched by SQLSTATE code?
- [ ] Are `docs/sql-reference.md` and the parser spec updated?

### Dependencies

- [ ] Does the change add or update a package? If so, does it pass `.claude/rules/dependencies.md`,
  and is the register in `docs/02-dependency-policy.md` updated?
