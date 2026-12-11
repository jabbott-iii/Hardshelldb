# Subsystem: `xtask`

`xtask` is the project's own build tool: a binary in the workspace, run as `cargo xtask <command>`,
that holds every check and harness Cargo doesn't provide. It runs the full gate that must pass
before a change merges, checks the rules the project sets for itself (the dependency allowlist, the
layer matrix, no `unsafe`, license headers, and no test code in release builds), fuzzes every parser
of outside data, runs the crash and concurrency campaigns, checks the documentation, and measures
coverage. Each check fails, with one line per problem, whenever the rule it checks is broken.
ADR-0004 (first-party dependencies only) is why these tools are written here instead of installed,
ADR-0005 (no `unsafe` code) and ADR-0020 (the Apache-2.0 header on every source file) are two of the
rules it enforces, and ADR-0013 (a redo-only WAL) and ADR-0014 (checksums and poisoned handles)
define what the crash campaign checks.

## Why the project's own tooling

The usual Rust tools for these jobs (`cargo-deny`, `cargo-fuzz` with libFuzzer, `proptest`,
`criterion`, `cargo-llvm-cov`, `cargo-mutants`) are third party, and `cargo-fuzz` also needs a
nightly toolchain and links libFuzzer, a C++ library. Writing the checks here keeps the build
first party and lets each check enforce this project's exact rules, such as the layer matrix in
`docs/01-architecture.md`, which no general tool knows about.

The cost is real. The fuzzer is a mutation fuzzer without coverage guidance: it can't see which
branches an input reached, so it finds deep bugs more slowly than libFuzzer. Per-target mutators
that know each format's structure, good seed corpora, and long campaigns before 1.0 (M14.4) make
up part of the difference. Each command is also code to maintain and test.

The cargo alias in `.cargo/config.toml` (M0.1) runs `xtask` with a `xtask` profile that inherits
the dev profile with `opt-level = 3`: optimized, so fuzzing tries more inputs per second, with
overflow checks and debug assertions still on, so they catch bugs while it runs. Every `cargo`
command that `xtask` runs gets `--locked`, so a stale `Cargo.lock` fails instead of being
rewritten. The one exception is `cargo fmt`, which reads no lock file and rejects the flag.

M0.5 built the gate and the five checks below as this document describes them, M0.6 built the
fuzzer, and M0.7 built `bench`. `xtask` reads its command line with `hardshell_core::args`
(`subsystems/core.md`), so its build holds `hardshell-core` and, through it, `nadir-core` 0.4, and
nothing else. Each command prints its problems on standard output and exits with status 0 when it
finds none and 1 when it finds any. When the command line is wrong, it prints the error and the
usage on standard error and exits with status 2. `cargo xtask help` lists the commands.

## The full gate: `ci` (M0.5)

`cargo --locked xtask ci` runs these steps in order and prints a table of their results:

| Step | What it runs |
| :- | :- |
| `fmt` | `cargo fmt --all --check` |
| `clippy` | `cargo clippy --workspace --all-targets --locked -- -D warnings` |
| `test` | `cargo test --workspace --locked` |
| `doc` | `cargo doc --workspace --no-deps --locked` with `RUSTDOCFLAGS="-D warnings"` |
| `deps`, `layers`, `unsafe-audit`, `headers`, `release-no-testing` | The checks below, in-process |
| `docs` | The documentation check, from M0.9 |

```text
step                 result   time
fmt                  ok        0.6 s
clippy               ok       14.2 s
test                 FAILED   31.0 s
...
```

The gate runs every step even after one fails, so one run shows every problem, and exits with status
1 if any step failed. Before each step it prints `==> <step>`, so the output of each `cargo`
command, which goes straight to the terminal while it runs, sits under the name of its step. CI runs
the same command on all six targets (M0.8), so a pass locally on Linux and a pass in CI mean the
same thing.

## Dependency check: `deps` (M0.5)

`cargo xtask deps` runs `cargo metadata --format-version 1 --locked --all-features` without a
platform filter, so it sees the dependencies of every target, not only the host's. `std` has no
JSON reader, so `xtask` has a small one of its own, which limits nesting to 128 levels. The check
fails on any package outside the workspace that `xtask/deps-allowlist.txt` doesn't list with the
same name, version range, and source.

Each line of the allowlist names a package, a version requirement, and a source, separated by
spaces; lines that start with `#` are comments. The requirement is Cargo's default (caret) form, one
to three numbers: `0.4` allows 0.4.0 up to, but not including, 0.5.0, and `1.2` allows 1.2.0 up to
2.0.0. The source is the `source` field that `cargo metadata` prints, and only a registry can be
allowed. The allowlist starts with one line, for `nadir-core` 0.4 from crates.io (ADR-0004). A Git
or path dependency outside the workspace always fails, because nothing pins the code it holds.
Adding a line is a change to the dependency policy: it needs the user's approval under
`.claude/rules/dependencies.md`, and an entry in the register in `docs/02-dependency-policy.md`.

## Layer check: `layers` (M0.5)

`cargo xtask layers` parses the table under "Dependency matrix" in `docs/01-architecture.md` and
compares it with the workspace's manifests, read from `cargo metadata`. It fails when:

- a package is in the workspace but not the table, or the other way round, or its path differs;
- a normal or build dependency isn't in the package's "May depend on" cell;
- a dependency's layer isn't lower than its dependent's (packages in the `tool` layer are exempt);
- a dev dependency is anything but a package the row allows or `hardshell-os` with its `testing`
  feature;
- any package depends on `xtask`, `hardshell-bench`, or a binary package.

Each failure names the package, the dependency, and the table's line in the document.

## Unsafe audit: `unsafe-audit` (M0.5)

`cargo xtask unsafe-audit` reads every `.rs` file in the workspace with a small Rust lexer that
recognizes comments (including nested block comments), string, raw string, byte string, and
character literals, lifetimes, and raw identifiers such as `r#unsafe`, which name a variable rather
than use the keyword. It fails on:

- any `unsafe` token outside comments and literals, with its file and line;
- any crate root without `#![forbid(unsafe_code)]`. The crate roots are the source files of the
  targets that `cargo metadata` lists for each member: its library, binaries, build script, tests,
  benchmarks, and examples;
- any library root without `#![doc(test(attr(forbid(unsafe_code))))]`, which extends the rule to
  doc tests;
- a workspace manifest without `unsafe_code = "forbid"` in `[workspace.lints.rust]`, or a member
  without `[lints] workspace = true`.

A crate root that the lexer can't read is reported once, even when the walk of the workspace's files
reads it too. The walk and `cargo metadata` can give one file different paths. The walk's paths
start with the folder it was given, even when that folder's path goes through a symbolic link. The
paths that `cargo metadata` lists start with the workspace root it reports. On Linux and macOS, that
root has every symbolic link resolved, that is, replaced by the folder the link points to. A
target's path can also leave its package's folder with `..`, as in `<root>/a/../shared/lib.rs`. On
macOS, `/var` is a symbolic link to `/private/var`, so every folder under the default temporary
folder has two paths. The check therefore compares canonical paths to find a crate root among the
walk's files. A canonical path is the absolute path that `std::fs::canonicalize` returns, with every
symbolic link, `.`, and `..` resolved. The check names each crate root relative to the root that
`cargo metadata` reports. Named relative to the walk's folder, a crate root would climb out of that
folder with `..` whenever the two roots differ.

## License headers: `headers` (M0.5)

`cargo xtask headers` checks that every `.rs` file, every `Cargo.toml`, and every workflow in
`.github/workflows/` starts with the Apache-2.0 header (ADR-0020), in `//` comments for Rust and
`#` comments for TOML and YAML. The copyright line may name any four-digit year; the rest must
match the header text the check holds, character for character. A line may end with `\r\n`,
because Git can check files out with Windows line endings. The checks that read source files
(`unsafe-audit`, `headers`, and `release-no-testing`) skip the workspace's `target/` folder and
every hidden folder, such as `.git/`, and report a symbolic link instead of following it; `headers`
lists the files in `.github/workflows/` itself.

## Test code in release builds: `release-no-testing` (M0.5)

For each of `hardshellite`, `hardshell`, and `hardshelldb`, `cargo xtask release-no-testing` runs
`cargo tree --locked --edges normal,build,features --target all --prefix none --package <name>`
and fails if `hardshell-os`'s `testing` feature appears, because the fakes behind it (`MemVfs` and
`FaultVfs`) must never ship. It also fails on any `cfg!` whose input names `test`, such as
`cfg!(test)` or `cfg!(not(test))`, found in the workspace's source with the same lexer, because
`.claude/rules/testing.md` forbids code that behaves differently under test. The `#[cfg(test)]`
attribute on a test module is fine: it leaves test code out of other builds instead of changing
what code does.

## Fuzzing: `fuzz-smoke` (M0.6)

```bash
cargo xtask fuzz-smoke --secs 60 --target varint --seed 7
```

A fuzzer feeds code a large number of generated inputs and reports each one that makes it fail.
This one is a mutation fuzzer: it changes known inputs at random, without seeing which branches
they reach ("Why the project's own tooling" says what that costs). Built in M0.6 as described
here.

- Each target is a function from bytes to a result, registered in `xtask/src/fuzz_targets.rs`
  with its name, the longest input that mutation makes, and an optional mutation of its own. It
  returns `Ok` when the code under test accepted or rejected the input correctly, and an error
  when the code broke a rule the target checks: the `varint` target, for example, checks that
  every accepted input re-encodes to the bytes it was read from, and that the signed and
  unsigned decoders agree. Without `--target`, every target runs for `--secs` seconds each (60
  by default).
- A run first replays every file in `fuzz/corpus/<target>/`, in name order, skipping names that
  start with `.`, such as `.DS_Store`; a missing folder, or an entry that isn't a file, is a
  problem. Then it tries mutated inputs until `--secs` runs out. Each starts from a random corpus
  file (or the empty input, when there are none) and takes one to four mutations: bit flips,
  insertions of 1–8 random bytes, deletions of 1–8 bytes, splices of its prefix with another
  file's suffix, interesting integers (such as 0, 127, 128, 2³¹ − 1, and −1) written in 1, 2, 4,
  or 8 bytes in either byte order at a random offset, and the target's own structure-aware
  mutations, such as swapping SQL keywords or fixing up a page's checksum so the mutation reaches
  the code behind it. `--secs` limits only the mutated inputs: the corpus is always replayed in
  full, because it holds every input that ever failed, and `--secs 0` replays the corpus alone.
- The inputs run on a thread of their own, and the calling thread checks on it every tenth of
  the timeout, and at least every 100 ms. A panic is caught with `std::panic::catch_unwind`. An
  input still running after `--timeout-ms` (1,000 by default) is a hang. A thread can't be
  stopped from outside, so the run saves the input, leaves the thread behind, and stops, skipping
  the targets after it. On Linux, each check also reads the process's peak resident memory
  (`VmHWM` in `/proc/self/status`) and fails above `--max-rss-mb` (2,048 by default, in
  mebibytes of 2²⁰ bytes), blaming the input running at that moment; it checks once more after
  each target's last input, when no input is to blame. Peak memory never goes down, so this
  finding stops the run too. On macOS and Windows the memory check is skipped, and the run says
  so.
- A target stops at its first finding. Each finding is saved as
  `fuzz/crashes/<target>/<kind>-<crc>.bin`, which Git ignores, where the kind is `panic`,
  `check`, `hang`, or `memory`, and `<crc>` is the input's CRC-32C in eight hex digits, so the
  same input always lands in the same file. Its problem line ends with the command that replays
  it: `cargo xtask fuzz-smoke --target <target> --replay <file>`, which runs that one input with
  the same checks and saves nothing. The command names the file relative to the workspace root,
  but `cargo xtask` runs in whatever folder it was started from. So `--replay` reads a relative
  path from the current folder when it exists there, and otherwise under the workspace root,
  and the report names the file as it was typed. After the bug is fixed, the input moves to
  `fuzz/corpus/<target>/`, so every later run checks it. `.gitattributes` marks everything under
  `fuzz/` as binary, so Git never changes a seed's line endings on Windows.
- The inputs depend only on `--seed` (0 by default), the target's name, and the corpus, so a run
  can be repeated exactly; only how many inputs fit in `--secs` varies. The seed and the target's
  name choose a PCG32 stream (`hardshell_core::rng`), so adding a target doesn't change another's
  inputs.
- A target that overflows its stack, or fails to allocate memory, aborts the whole process, and
  Rust can't catch either. The run then ends with a failing exit status but without saving the
  input. Rerunning with the seed that the run prints first reaches the same input again.

The run prints its settings, then one line for each target, then the problem lines and a last
line, as the other checks do:

```text
fuzz-smoke: seed 0, 60 s per target, timeout 1000 ms, memory limit 2048 MB
varint: 23 corpus inputs and 313959660 mutated inputs in 60.0 s, 0 failures
fuzz-smoke: ok
```

| Target | What it feeds | Task |
| :- | :- | :- |
| `varint` | The variable-length integer decoder in `hardshell-core` | M0.6 |
| `db-open` | Opening a database file built from the input, then reading every page | M1.4 |
| `wal-recover` | Recovery over a WAL file built from the input, beside a valid main file | M2.5 |
| `btree-open` | Walking and checking B+tree pages from a file built from the input | M3.5 |
| `value-text` | The text input function of every SQL type | M4.4 |
| `row-decode` | Decoding row bytes against a generated table layout | M4.6 |
| `sql` | The lexer and parser | M5.5 |
| `csv` | The CSV decoder | M8.1 |
| `wire` | The wire protocol's message decoders | M11.2 |
| `config` | The parsers of `hardshelldb.conf` and, from M12.3, `hardshelldb_hba.conf` | M11.3 |

The task that builds a parser registers its target and seeds in the same change.

## Documentation check: `docs` (M0.9)

`cargo xtask docs` replaces the Python check in step 6 of the `build-roadmap-and-docs` skill, and
adds checks of its own. It fails on:

- a task ID used twice, a task that depends on a task listed after it, or a ticked task whose
  dependency isn't ticked, in `docs/roadmap.md`;
- a backlog item without a trigger;
- a decision record numbered out of order, without a `Status` line, or with an unknown status, in
  `docs/decisions.md`;
- a task or record cited in any document under `docs/`, or in `README.md`, `CONTRIBUTING.md`,
  `SECURITY.md`, or `AGENTS.md`, that doesn't exist;
- a relative Markdown link that doesn't resolve to a file;
- in `docs/features.jsonc` (JSON with comments, which the check strips before parsing): a feature
  without its fields, a task that isn't in the roadmap, a `ticked` list that differs from the
  feature's tasks ticked in the roadmap, or a ticked task that belongs to no feature or to more
  than one.

## Coverage: `coverage` (M0.10)

M0.10 first asks the user whether rustup's `llvm-tools` component counts as part of the platform
in `.claude/rules/dependencies.md`. If it does, `cargo xtask coverage` builds the tests with
`-C instrument-coverage` into `target/coverage/`, runs `cargo test --workspace --locked` with a raw
profile file per process, merges the profiles with `llvm-profdata`, and reports line and region
coverage for each file with `llvm-cov`. It reports branch coverage only if the pinned toolchain
supports it on stable, which M0.10 checks and records. `--check` fails when coverage is below the
**Coverage floor** in `.claude/rules/testing.md`.

## Crash campaigns: `crash` (M2.6, M3.5, M6.8)

```bash
cargo xtask crash --iterations 10000 --seed 42 --workload storage
```

Each iteration runs a random workload on `FaultVfs` (`subsystems/os.md`), stops it at a random
write or sync, applies the power-loss model in `subsystems/os.md` to the writes that weren't
synced, reopens the database, which runs recovery, and checks:

- every transaction whose commit returned under `durability = Full` is present, with exactly its
  contents, compared against an in-memory model of the committed state;
- nothing from a transaction that didn't commit is visible;
- under `durability = Relaxed`, the database equals the model after some prefix of the commits;
- every checker passes: page checksums, the free list, and, from M3.5, the B+tree checker.

Some iterations inject a failed write or sync instead of a crash, and check that the handle is
poisoned (ADR-0014) and that the database reopens intact. The workloads grow with the engine:
`storage` writes random pages in transactions (M2.6), `btree` inserts and deletes keys against a
`BTreeMap` model (M3.5), and `sql` runs SQL transactions through `hardshellite` (M6.8). Each
iteration's seed comes from `--seed` and its number, so a failure prints a command that replays
that one iteration exactly. CI runs each workload with the iteration counts in
`docs/04-quality.md`.

## Differential tests: `diff-pg` (M9.6)

`cargo xtask diff-pg --pg <connection string> [--files <pattern>] [--generate N --seed S]` runs
the statements of each SQL logic test file, and, with `--generate`, random queries built from a
grammar over generated tables, against a fresh `hardshellite` database and against a scratch
database on a PostgreSQL server. It reaches PostgreSQL through `psql`, run as a separate program in
a mode that prints SQLSTATE codes. `psql` and the server are tools a person installs to run this
command; nothing else in the build needs them. The command compares rows, as text and in the
file's sort mode, and SQLSTATE codes, and prints each difference. A difference is fixed in the
engine, or, with the user's agreement, listed as a known difference in `docs/sql-reference.md`.

## Concurrency campaign: `concurrency` (M13.6)

`cargo xtask concurrency --runs N [--threads T] [--seed S]` checks serializability once concurrent
writers exist. Each run starts `T` threads that run random transactions over a small table,
writing values that are unique, so every read can be traced to the write that produced it. The run
records a history of every read, write, commit, and abort (including `40001` failures). The checker
then builds a graph of the committed transactions with an edge for each dependency between them
(write then read, write then overwrite, and read then overwrite), and fails if the graph has a
cycle, because then no serial order of the transactions explains what they saw. It also fails if a
committed transaction read data from one that aborted, or a value that was later overwritten
inside the same transaction. Thread timing varies between runs, so each failing history is saved
to a file with its seed.

## Long campaigns: `campaign` (M14.4)

`cargo xtask campaign --hours H` rotates through every fuzz target and every crash workload for
`H` hours and writes a report to `target/campaign/` with the inputs and iterations run and any
findings. The 1.0 gate requires a clean 24-hour run.

## Benchmarks: `bench` (M0.7)

`cargo xtask bench [filter]` runs the benchmarks in `hardshell-bench` against the stored baseline
and the budgets; `subsystems/bench.md` specifies the runner, its options, and its report. No package
may depend on `hardshell-bench`, so `xtask` doesn't call it: it runs

```bash
cargo bench --locked --package hardshell-bench --bench main --target-dir target/bench \
  -- <options> [filter]
```

which builds the runner in Cargo's `bench` profile and passes it the options. The build adds
`-C llvm-args=-align-loops=64` to rustc's flags, so every loop starts on a 64-byte boundary and a
change elsewhere in the code can't move a benchmark's tight loop ("The harness" in
`subsystems/bench.md` says why). `xtask` adds the flag to the variable Cargo would read: to
`CARGO_ENCODED_RUSTFLAGS` when it is set, and otherwise to `RUSTFLAGS`, which then replaces any
`rustflags` in Cargo's config files; the workspace's `.cargo/config.toml` sets none. The build goes
to `target/bench` because Cargo rebuilds everything when rustc's flags change, and a folder of its
own keeps the gate's builds in `target/` as they are. `xtask` reads the
options first, so an unknown option, a missing value, or a second filter fails before the slow
optimized build; the runner rejects the rest, such as `--smoke` with `--save-baseline`. It takes
`--save-baseline`, `--smoke`, `--machine`, and `--data-dir <dir>`, and makes a relative
`--data-dir` absolute, because Cargo runs the runner in `bench/` rather than in the folder where
the command was typed. The filter goes in as a plain argument, because Cargo adds `--bench` after
the arguments it passes on. The runner's report goes straight to the terminal. When the build or
the runner fails, `xtask bench` prints the `cargo` command and its exit status, and exits with
status 1.

## Invariants

1. Each check exits with status 0 only when it finds no problem, and otherwise prints one line per
   problem, with the file and line where there is one.
2. `ci` runs every step after a failure, and exits non-zero exactly when a step failed.
3. Every `cargo` command `xtask` runs includes `--locked`, except `cargo fmt`, which reads no lock
   file.
4. `deps` fails on any package outside the workspace that the allowlist doesn't match, for any
   target.
5. `layers` fails on every dependency the matrix doesn't allow, and on any package that is on one
   side only.
6. `unsafe-audit` fails on every `unsafe` token outside comments and literals, and on every crate
   root without `#![forbid(unsafe_code)]`.
7. `fuzz-smoke` with the same seed and corpus tries the same inputs in the same order.
8. Every input that made a target panic, fail its check, or hang is saved, and replaying it
   reproduces the failure.
9. A failing `crash` iteration replays exactly from its seed and number.
10. `xtask` depends on no package from outside the workspace except `nadir-core`, which it reaches
    through `hardshell-core` (ADR-0004).

## Tests

- **Checks (M0.5).** Each check has tests that build a small workspace in a temporary directory,
  with a `Cargo.lock` made offline, and assert the exact problem lines (invariants 1, 4, 5, and 6):
  a matrix with a forbidden edge and a dependency on a binary; a lock file with crates.io packages,
  one allowed, one not listed, and one of the wrong version, served from a vendored folder so the
  test needs no network; a path package outside the workspace; a file with `unsafe` in code beside
  one with it only in a comment and a raw string, a file the lexer can't read, a library root
  without its doc-test attribute, and a manifest without `[lints]`; missing and altered headers; and
  a release build with the `testing` feature beside a `cfg!(test)`. `unsafe-audit` and
  `release-no-testing` each report a Rust file that isn't valid UTF-8. `unsafe-audit` reports
  exactly once each crate root that the lexer can't read, whether or not the walk of the workspace
  finds it. In another test, a member's `[lib] path` reaches such a crate root through `..`. The
  walk finds the same file, and the test expects one problem. A third test expects a crate root that
  isn't valid UTF-8 to be named relative to the workspace root, as `a/.gen/lib.rs`. Three more
  tests, which run only on Unix, reach the workspace through a symbolic link of their own. On Linux,
  the link gives the workspace two paths, as macOS does for every folder under its default temporary
  folder. These tests check that each crate root the lexer can't read is still reported once. They
  also check that a crate root and a member manifest that aren't valid UTF-8 are still named
  relative to the workspace root. Named relative to the link, they would climb out of it with `..`.
  Another test hands the check of crate roots a walked file that doesn't exist, and checks that the
  other files still match. A real folder can't be made to fail partway through a listing, so a test
  hands the walk's entry reader a failed entry and checks that the problem names the folder. The Git
  case and the other registry and version cases of `deps` run on `cargo metadata` output written in
  the test. Each check also runs on the real workspace, which must pass.
- **Gate (M0.5).** Unit tests run the gate with stand-in steps, one of them failing, and check that
  every step ran and that the gate failed (invariant 2). Two tests run every check on a fixture
  workspace that has one problem planted for each check: one through each check's own command,
  and one through the gate's steps. Each check must report exactly its own problem. Tests in
  `xtask/tests/cli.rs` run the built binary and check its exit statuses 0 and 2.
- **Lexer and JSON reader (M0.5).** Unit tests cover nested block comments, `r#"…"#` raw strings,
  byte and C strings, character literals, lifetimes such as `'unsafe_name`, and raw identifiers;
  and, for JSON, every kind of value, escapes with surrogate pairs, hex digits in either case and
  the byte on each side of each range of them, each error with its byte offset, and nesting at
  and past the limit. Property tests check that neither panics on random text.
- **Fuzzer (M0.6).** `the_same_seed_and_corpus_give_the_same_inputs` generates 10,000 inputs
  twice from one seed and corpus and compares them (invariant 7); other tests check that another
  seed or target name gives other inputs, that the corpus comes first, and what each mutation
  does. `finds_a_planted_panic_within_10_s_and_saves_it` fuzzes a test-only target that panics on
  the 4-byte prefix `FUZZ`, from the seed `FUZz`, and must find it within 10,000 mutated inputs
  and 10 s; its saved file must reproduce the panic on replay (invariant 8). Other test-only
  targets fail their check, hang until the test lets them go, and run while a 1 MB memory limit
  is checked, and each finding is saved and checked the same way. For the `varint` target,
  `varint_seeds_are_what_their_names_say` checks each seed against the decoder, and
  `varint_passes_its_corpus_and_mutations` runs the corpus and 100,000 mutated inputs. Replay
  tests check that a relative path is read from the current folder first and under the
  workspace root otherwise, and `fuzz_smoke_replays_a_workspace_path_from_another_folder` runs
  the built binary in the `xtask` folder on a corpus file named from the workspace root.
- **Documentation check (M0.9).** Fixture roadmaps, decision logs, and feature lists, each with one
  planted problem, give exactly that problem's line.
- **Crash campaign (M2.6).** A test runs the campaign against a `FaultVfs` configured to report
  syncs as done without doing them, and expects the campaign to fail and print a replay command;
  the replayed iteration fails the same way (invariant 9).
- **Concurrency checker (M13.6).** Hand-written histories, including a write skew (two
  transactions that each read what the other writes), must be rejected, and serial histories
  accepted.
- **Differential tests (M9.6).** The comparison logic is tested on recorded `psql` output, so the
  tests don't need a PostgreSQL server.
- **Dependencies (M0.5).** `cargo xtask deps` checks invariant 10 in every run of the gate.
