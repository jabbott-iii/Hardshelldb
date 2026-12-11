# Roadmap

This file lists every milestone and task that builds hardshellDB, in the order they are to be
done, with how each task is checked. The goals and budgets that the milestones serve are in
`docs/00-overview.md`, and each design is in its spec in `docs/subsystems/`.

## How to use this file

- Work from the top down. A task is unblocked when every task in its `Depends` line is ticked.
- Before starting a task, answer its `Decide first` question with the user, and read the docs that
  "Read before working" in `AGENTS.md` lists for its area.
- Tick a task only after its acceptance criteria are met and its `Verify` commands ran and passed,
  as "Definition of done" in `AGENTS.md` says. A check that needs an environment the session
  doesn't have stays open as a `⏳ needs …` line under the task.
- A human checks each milestone's gate and records the evidence under it.
- Within each milestone, work starts on Linux; CI checks macOS and Windows on every change from
  M0.8 (`docs/03-platforms.md`).
- Task IDs never change and are never reused. A new task takes the next free number in its
  milestone. IDs restarted at M0.1 on 2026-12-02 (ADR-0001, a new plan after the reset): task IDs
  in commits before `5140b23` belong to the removed plan.
- When a task finishes, update the documents that "Documentation" in `CONTRIBUTING.md` lists, in
  the same change.

The plan runs from M0 to M14. On 2026-12-02 the user chose to plan every milestone through the
server and 1.0 in full; later milestones use larger tasks, which are split when they are reached.

---

## M0 — A guarded workspace

**Goal:** The Cargo workspace builds, and every project check, the fuzzer, and the benchmarks run
locally and in CI on all six targets, before any engine code exists.

- [x] **M0.1 — build: workspace skeleton**
  - Note (2026-12-02): the user chose to pin Rust 1.100.1, the newest stable release (published
    November 25, 2026), in `rust-toolchain.toml`, and to set the MSRV to 1.100
    (`rust-version = "1.100"`). The MSRV names the minor version only, because patch releases add
    no language or library features.
  - Note: `LICENSE` was already back (commit `08a5e93`), identical to `5140b23^`. Every package
    has version 0.1.0 and declares no dependencies yet, so each row of the dependency matrix holds
    (checked with `cargo metadata`). Each later task adds the edges its code needs, and M0.4
    creates `[workspace.dependencies]`.
  - Note: the lints are set to `warn`, and the gate's `-D warnings` turns them into errors.
    `clippy.toml` sets `allow-unwrap-in-tests = true`, so `unwrap_used` applies outside tests
    only, as `.claude/rules/rust.md` says. Planting each linted item in a copy of the workspace
    failed Clippy for all seven lints, and `unsafe {}` failed the build.
  - Depends: none
  - Decide first: the pinned toolchain and the minimum supported Rust version (MSRV). Proposed:
    pin the newest stable release when the task starts (1.99.0 or later), and set the MSRV to the
    same version.
  - Do:
    - Restore `LICENSE` from `5140b23^` first, in a commit of its own, if it isn't back yet.
    - Create the root `Cargo.toml` with the 15 packages in "Dependency matrix" in
      `docs/01-architecture.md`. Each crate is empty except its crate docs (`//!`), which name its
      spec, `#![forbid(unsafe_code)]` and `#![doc(test(attr(forbid(unsafe_code))))]` (ADR-0005),
      and the Apache-2.0 header (ADR-0020).
    - Set edition 2024, `[workspace.package]`, `[workspace.lints]` (`unsafe_code = "forbid"`,
      `missing_docs`, `unreachable_pub`, and Clippy's `unwrap_used`, `print_stdout`,
      `print_stderr`, `dbg_macro`, and `todo`), and the profiles in "Build profiles" in
      `docs/05-release.md`.
    - Add `rust-toolchain.toml` and `.cargo/config.toml` with the `xtask` alias. Fill **Crates**,
      **Toolchain**, and **Lint configuration** in `.claude/rules/rust.md`.
    - Add a `cargo` entry to `.github/dependabot.yml`, shaped like its `github-actions` entry,
      with the `build` commit prefix, so Dependabot proposes `nadir-core` updates once M0.4 adds
      it. Leave `rust-toolchain` out: a person chooses each toolchain bump.
  - Accept:
    - The workspace builds and its (empty) tests pass on Linux with no warnings.
    - Each package's dependencies match its row of the dependency matrix, checked by hand until
      M0.5 automates it.
  - Verify: `cargo build --workspace --locked`; `cargo test --workspace --locked`;
    `cargo clippy --workspace --all-targets --locked -- -D warnings` (expect success and no
    warnings)

- [ ] **M0.11 — release: publish the crates from a version tag**
  - Note (2026-12-02): the user asked for this task, to reserve the crate names on crates.io
    before anyone else takes them (ADR-0022). That day all 14 `hardshell*` names were unused, and
    `xtask` belonged to another owner, so `xtask` isn't published.
  - Note: the 14 placeholder crates pass `cargo publish --workspace --dry-run`, each with its
    README and `LICENSE`. `make release` was tried in a scratch repository with a local remote:
    it refused each bad case, then tagged and pushed. The workflow's publish loop was run against
    stub `cargo` and `curl` commands that limit new crates as crates.io does: it published all 14
    in 10 attempts, with no crate tried twice.
  - ⏳ needs the maintainer: the steps in "Setting it up, once" in `docs/05-release.md`, then
    `make release VERSION=v0.1.0` on the `main` commit that holds this task, and the workflow's
    run (expect 14 crates at 0.1.0 on crates.io, about 90 minutes after the tag). Then tick this
    box, list the crates under **Published crates** in `.claude/rules/rust.md`, and add 0.1.0 to
    the supported versions in `SECURITY.md`.
  - Depends: M0.1
  - Do:
    - Give each package except `xtask` a README, a copy of `LICENSE`, and the crates.io metadata
      in `.claude/rules/rust.md`, and mark `xtask` `publish = false`.
    - Add `.github/workflows/release.yml` and the root `Makefile`, as "Publishing the crates" in
      `docs/05-release.md` describes.
  - Accept:
    - `cargo publish --workspace --dry-run --locked` packages and verifies 14 crates, and each
      package lists its `README.md` and `LICENSE`.
    - `make release` refuses a missing or wrong `VERSION`, a `HEAD` that isn't on the remote's
      `main`, and a tag that the remote already has; otherwise it tags `HEAD` and pushes the tag.
    - A pushed `v*` tag publishes every crate, waiting out crates.io's limit on new crates.
  - Verify: `cargo publish --workspace --dry-run --locked` (expect 14 packages, each verified);
    `cargo package --list -p <crate>` (expect `README.md` and `LICENSE`);
    `make release VERSION=v0.1.0 DRY_RUN=1` on `main` (expect the checks to pass and the tag and
    push to be printed); the workflow's run for `v0.1.0` (expect 14 crates on crates.io at 0.1.0)

- [x] **M0.2 — core: errors and SQLSTATE codes**
  - Note (2026-12-04): `hardshell_core::SqlState` holds 48 codes, every one that `docs/` cites,
    each checked against Table A.1 of PostgreSQL 19.0's documentation (appendix A). A later task
    that needs another code adds it to `crates/core/src/sqlstate.rs` and to the test's copy of
    the table, from the same appendix. A malformed code fails the build: planting `xx001` and
    `xx01` in a copy of the crate failed `cargo build` with each guard's message.
  - Note: the error pattern is on `SqlError`'s doc comment: one lowercase line, the wrapped
    error kept as `source()` and not repeated in the message, and a code for every variant.
  - Depends: M0.1
  - Do:
    - Build "Errors and SQLSTATE codes" in `docs/subsystems/core.md`: the SQLSTATE type with every
      code the specs cite, and the error pattern each crate follows.
  - Accept:
    - Each code's five characters and condition name match Appendix A of PostgreSQL's
      documentation, checked by a table-driven test.
    - An error formats as one lowercase line, keeps its source, and reports its SQLSTATE.
  - Verify: `cargo test -p hardshell-core --locked sqlstate` (expect every test to pass)

- [x] **M0.3 — core: CRC-32C and varints**
  - Note (2026-12-04): `hardshell_core::crc32c` and `Crc32c` match all five examples in RFC 3720
    (iSCSI), appendix B.4, read from the RFC that day. The RFC doesn't say in which order it
    prints a CRC's bytes; they match read least significant first, so its `aa 36 91 8a` is
    `0x8A9136AA`. A one-bit-at-a-time version in Python gave the same five values and the check
    value.
  - Note: the varints are in the module `hardshell_core::varint`, with `MAX_LEN = 10` as the
    decoder's limit. A 10th byte above `0x01` is `Overflow`, including one that says an 11th byte
    follows; a 10th byte of `0x00` is `Overlong`, like any last byte of zero after the first.
    `VarintError` maps to `XX001` and has three variants, which cover every way a byte string can
    fail, so it isn't `#[non_exhaustive]`.
  - Note: planting 12 bugs one at a time (a swapped table, the IEEE polynomial, a missing
    inversion, a removed overlong check, a wrong shift, a length off by one, and others) failed
    the tests each time.
  - Depends: M0.1
  - Do:
    - Build "CRC-32C" and "Variable-length integers" in `docs/subsystems/core.md`, in software
      (ADR-0014).
  - Accept:
    - The CRC-32C of the ASCII bytes `123456789` is `0xE3069283`, the standard check value, and
      the results match a bit-by-bit reference on random inputs.
    - The varint decoder rejects truncated, overlong, and over-64-bit input with typed errors,
      and `decode(encode(x)) == x` holds in a property test.
  - Verify: `cargo test -p hardshell-core --locked crc32c`; `cargo test -p hardshell-core --locked
    varint` (expect both to pass)

- [x] **M0.4 — core: logging, RNG, and property tests over `nadir-core`**
  - Note (from M0.3): the CRC-32C and varint property tests draw their inputs from
    `crates/core/src/test_rng.rs`, a SplitMix64 generator with a fixed seed in each test,
    compiled only into test builds. Move those tests onto `testing`, so a failure prints its
    seed, then delete `test_rng.rs` and its paragraph under "Tests" in `docs/subsystems/core.md`.
  - Note (2026-12-04): `nadir-core` 0.4.0 passed the owner and source checks that day:
    `cargo owner --list nadir-core` printed only `jabbott-iii`, and the commit its package
    records (`af17ec2`, path `crates/core`) is "chore: bump to 0.4.0" in
    `github.com/jabbott-iii/Nadir`. Its source holds no `unsafe` code and it has no
    dependencies, so the full tree gained only `nadir-core v0.4.0`, on every target.
  - Note (2026-12-04): the user chose two things that day. The seed variable is `NADIR_SEED`,
    which `nadir-core`'s harness reads, instead of the spec's `HARDSHELL_TEST_SEED`, which would
    have needed a harness of hardshellDB's own. And the `time` wrapper waits for its first user,
    because nothing needs it yet; the Do line didn't name it, though the spec planned it here.
  - Note: `forward_to_nadir` calls `nadir_core::log::__log`, the one entry point that takes a
    record's target; it is public but hidden from `nadir-core`'s docs, so `tests/log_forward.rs`
    checks it on every run. `set_sink(sink, level)` and `remove_sink()` replace the spec's
    `set_sink(Option<…>, level)`. `ArgsError` reports `22023` (`invalid_parameter_value`).
  - Note: planting 13 bugs one at a time (a hook enabled at startup, a macro that skips the level
    check, a lost target, a wrong level mapping, `below` without rejection, swapped `next_u64`
    halves, big-endian `fill`, a harness wrapper that ignores the case's generator, and others)
    failed the tests each time.
  - Depends: M0.1
  - Do:
    - Rerun the owner and source checks in `.claude/rules/dependencies.md` for `nadir-core`, then
      add `nadir-core = "0.4"` to `[workspace.dependencies]` (ADR-0004).
    - Build the wrappers in `docs/subsystems/core.md`: `rng`, `testing`, `args`, and the silent
      `log` hook, with its helper that forwards to `nadir-core`'s logger.
  - Accept:
    - With no callback installed, logging writes nothing: a test runs a child process that logs
      and checks that its stdout and stderr stay empty.
    - A failing property test prints its seed, and rerunning with that seed reproduces it.
    - The dependency tree adds only `nadir-core` 0.4, which has no dependencies of its own.
  - Verify: `cargo test -p hardshell-core --locked` (expect every test to pass);
    `cargo tree -p hardshell-core --prefix none` (expect only `hardshell-core` and
    `nadir-core v0.4.x`); `cargo owner --list nadir-core` (expect only `jabbott-iii`)

- [x] **M0.5 — xtask: project checks and the full gate**
  - Note (from M0.1): until this task builds them, `xtask` is an empty binary, so
    `cargo --locked xtask ci` exits with status 0 without checking anything. Don't count that
    exit status as a pass.
  - Note (from M0.11): the 14 published packages each carry a copy of the root `LICENSE`
    (ADR-0022), and nothing checks yet that the copies match it.
  - Note (2026-12-04): built as `docs/subsystems/xtask.md` describes. `cargo --locked xtask ci`
    runs nine steps, all `ok` on Linux, so the note from M0.1 no longer applies.
    `cargo test -p xtask --locked` runs 123 unit tests and 5 tests of the built binary.
  - Note (2026-12-04): `xtask` uses `hardshell_core::args` and the error trait, so its build
    includes `nadir-core` 0.4 through `hardshell-core`. The matrix allows the dependency, and
    invariant 10 in the spec now says so.
  - Note (2026-12-04): the allowlist is `xtask/deps-allowlist.txt`, one line per package, with
    Cargo's caret ranges. It holds one line, for `nadir-core` 0.4 from crates.io.
  - Note (2026-12-04): `unsafe-audit` takes the crate roots from the targets that
    `cargo metadata` lists. It found that the three integration tests in `crates/core/tests/`
    lacked `#![forbid(unsafe_code)]`, and this task added it.
  - Note (2026-12-04): the `deps` test for crates.io packages serves them from a vendored folder
    (a Cargo directory source), so it needs no network.
  - Note (2026-12-04): nothing compares the `LICENSE` copies with the root file yet (the note
    from M0.11). That check isn't in this task's `Do` or `Accept`, so it is left for the user to
    schedule.
  - Depends: M0.1
  - Do:
    - Build the checks in `docs/subsystems/xtask.md`: `deps`, `layers`, `unsafe-audit`,
      `headers`, `release-no-testing`, and the full gate `ci`, which also runs `fmt`, `clippy`,
      `test`, and `doc`.
    - Fill **Check commands** in `.claude/rules/rust.md`.
  - Accept:
    - Each check fails on a fixture that breaks its rule (a third-party crate in a lock file, a
      dependency the matrix forbids, an `unsafe` block, a missing header, a release build with
      the `testing` feature) and passes on the workspace.
    - The full gate prints a table with each step and its result.
  - Verify: `cargo --locked xtask ci` (expect every step `ok`); `cargo test -p xtask --locked`
    (expect each check's fixture tests to pass)

- [x] **M0.6 — xtask: fuzz-smoke harness**
  - Note (from M0.3): beyond not panicking, the `varint` target can check that every accepted
    input re-encodes to the bytes it took, as `check_against_model` in
    `crates/core/src/varint.rs` does. The seeds can come from that file's tests: one valid
    varint of each width from 1 to 10 bytes, and the rejected inputs in `rejects_truncated`,
    `rejects_overlong`, and `rejects_overflow`.
  - Note (2026-12-04): built as "Fuzzing" in `docs/subsystems/xtask.md` describes.
    `cargo xtask fuzz-smoke --secs 60 --target varint` replayed the 23 seeds, then tried
    313,959,660 mutated inputs in 60 s with no failure, on this session's Linux machine.
    `cargo test -p xtask --locked fuzz` runs 53 unit tests and 2 tests of the built binary, one
    of which fuzzes `varint` for 1 s.
  - Note (2026-12-04): the `varint` target does what the note from M0.3 suggests, and also
    checks that `decode_u64` and `decode_i64` agree. Its seeds are that note's list: the
    smallest value of each width (`valid-01.bin` to `valid-10.bin`), the rejected inputs
    (`truncated-*`, `overlong-*`, and `overflow-*`), and `ac 02 ff` (`trailing-1.bin`).
    `varint_seeds_are_what_their_names_say` checks each file against the decoder.
  - Note (2026-12-04): the planted-panic test runs in a temporary workspace and saves the input
    in that workspace's `fuzz/crashes/planted/`. From the seed `FUZz`, the fuzzer finds the
    prefix `FUZZ` after 83 mutated inputs (seed 0), well inside the limits of 10,000 inputs and
    10 s.
  - Note (2026-12-04): the code settled what the spec left open. The default seed is 0, fixed
    like `NADIR_SEED`'s default, so a run without `--seed` repeats the last one. A crash file is
    named by the input's CRC-32C. A target stops at its first finding, and a hang or a memory
    finding stops the whole run. `--replay` rejects `--secs` and `--seed`, which it can't use.
    The new `.gitattributes` marks `fuzz/**` as binary, so Git never changes a seed's bytes.
  - Note (2026-12-04): a target that overflows its stack or fails to allocate aborts the whole
    process, which Rust can't catch, so the run fails without saving the input. Rerunning with
    the seed it printed reaches the same input again. Saving that input would need the fuzzer to
    run each target in a child process; no task plans it yet.
  - Depends: M0.3, M0.5
  - Do:
    - Build `fuzz-smoke` in `docs/subsystems/xtask.md`, with its first target, `varint`, and seeds
      in `fuzz/corpus/varint/`.
  - Accept:
    - A planted panic in a test-only fixture target is found within 10 s, and the input that
      found it is saved to `fuzz/crashes/`.
    - The `varint` target runs for 60 s with no failure.
  - Verify: `cargo xtask fuzz-smoke --secs 60 --target varint` (expect 0 failures);
    `cargo test -p xtask --locked fuzz` (expect the planted-panic test to pass)

- [x] **M0.7 — bench: harness, baseline, and the reference machine**
  - Note (2026-12-10): built as `docs/subsystems/bench.md` describes, in `bench/src/`, with the
    runner `bench/benches/main.rs` (a Cargo bench target with `harness = false`) and the `bench`
    command in `xtask/src/bench.rs`. No package may depend on `hardshell-bench`, so `xtask` runs
    the runner through `cargo bench` instead of calling it. `hardshell_core::time` came with
    this task, for the date in a baseline's header, as the user chose on 2026-12-04 (M0.4).
  - Note (2026-12-10): the first benchmarks are `crc32c/4k`, `varint/encode`, `varint/decode`,
    `overflow/checked-sum`, `overflow/wrapping-sum`, and `device/fdatasync-4k`, the half of
    the durable commit budget that measures the drive. The first run that saved
    `bench/baseline/11th-gen-intel-core-i7-11800h-8c16t-16gib.txt`, on the reference machine
    at `d52eb75` with this task's changes uncommitted, measured 1.78 GB/s for CRC-32C,
    180 million and 219 million values/s for varint encoding and decoding, 4.00 billion
    values/s with overflow checks against 8.38 billion without (a loop that only adds runs at
    48% of its unchecked speed), and 6.83 ms median and 10.9 ms p99 for `fdatasync`. The timer
    costs 13 ns per reading.
  - Note (2026-12-10): the next run of `cargo xtask bench` exited with status 0, every verdict
    `ok`, and 0 of 9 budgets measured. It measured CRC-32C 23% faster (2.20 GB/s) and
    `fdatasync` 46% faster (3.68 ms median) than the saving run. Being faster never fails, but
    differences this large between runs are wider than the 10% threshold, so a baseline saved
    on a fast run could fail a later, slower one without any code change.
  - Note (2026-12-10): the code settled what the spec left open. A throughput benchmark reports
    one rate and no p99, because it times whole repetitions, so only latency benchmarks print a
    p99. The noise check uses a benchmark's first metric. Baseline lines carry the MAD too.
    `--save-baseline` keeps the lines of benchmarks the run skipped. Machine detection works on
    Linux only; on macOS and Windows a machine has no ID, so it has no baseline and checks no
    budget. `--smoke` and `--data-dir` are options of `cargo xtask bench` too.
  - Note (2026-12-10): a later `cargo xtask bench` failed (exit status 1). After a change to
    `bench/src/run.rs` that doesn't touch any benchmark, `varint/encode` measured 144–156 million
    values/s in four runs, 13–20% under the baseline, with under 2% noise inside each run. With
    the old `run.rs` it measured 181 and 184 million. Built with every loop aligned to 64 bytes
    (`-C llvm-args=-align-loops=64`), both versions measured 160–162 million, so the unaligned
    benchmark measures where the linker places the loop, not only the code in it. In the same
    run, right after the full gate, both `overflow/` benchmarks were 12–13% under the baseline;
    rerun on the same binary they were within 4%, so the CPU's heat moves results too.
  - Note (2026-12-10): the user chose to build benchmarks with every loop aligned to 64 bytes,
    over failing only on budget and `device/` benchmarks or re-saving the baseline whenever a
    loop moved. `cargo xtask bench` now adds `-C llvm-args=-align-loops=64` to rustc's flags and
    builds in `target/bench`, so the gate's builds in `target/` aren't rebuilt
    (`docs/subsystems/xtask.md`). "Running it" in `docs/subsystems/bench.md` now says to run
    benchmarks on an idle machine that has cooled down, not right after the gate.
  - Note (2026-12-10): the baseline was saved again from the aligned build, on the idle
    reference machine with the CPU at 57 °C. That run measured 2.31 GB/s for CRC-32C, 164
    million and 244 million values/s for varint encoding and decoding, 4.04 billion values/s
    with overflow checks against 8.46 billion without (48%), and 3.72 ms median and 4.41 ms p99
    for `fdatasync`; the timer costs 14 ns per reading. The Verify run right after it exited
    with status 0, with every verdict `ok` and 0 of 9 budgets measured. Every result was within
    3% of the baseline except `overflow/wrapping-sum`, which was 10.1% faster (9.31 billion
    values/s) with ±0.1% noise, so a tight loop can still move by about the threshold between
    two runs of one binary. `cargo test -p hardshell-bench --locked` passed: 92 unit tests and
    35 integration and doc tests.
  - Depends: M0.4, M0.5
  - Do:
    - Build the harness and the baseline in `docs/subsystems/bench.md`, with the first
      benchmarks: CRC-32C throughput, varint encoding and decoding, and the cost of overflow
      checks in release builds (ADR-0006).
    - Record the reference machine's storage device, file system, and OS version, and its
      measured `fdatasync` time, in "Budgets" in `docs/00-overview.md`.
  - Accept:
    - `cargo xtask bench` prints the median and 99th percentile of each benchmark, compares them
      with the stored baseline, and exits with an error when one is slower than its threshold.
    - A benchmark tied to a budget fails the run when it misses the budget.
  - Verify: `cargo xtask bench` (expect exit status 0 against the new baseline);
    `cargo test -p hardshell-bench --locked` (expect the regression-detection test to pass)

- [ ] **M0.8 — ci: CI workflow on Linux, macOS, and Windows**
  - Note (from M0.7): `cargo xtask bench --smoke` runs each benchmark's setup and one operation,
    without timing, and exits with status 0 when every benchmark works. It writes
    `target/bench-data/device-fdatasync-4k.dat`. A timed run on a runner finds no baseline,
    because a runner's machine ID isn't the reference machine's, so every result is `new` and no
    budget is checked; on macOS and Windows the machine has no ID at all. The benchmark tests in
    `bench/src/benches.rs` sync a file and can take a few seconds on a busy disk. `cargo xtask
    bench` builds in `target/bench` with flags of its own, so a cache of `target/` holds both
    builds.
  - Note (from M0.11): until CI exists, the gate job in `.github/workflows/release.yml` runs
    rustfmt, Clippy, and the tests itself. Once `ci.yml` runs the full gate, the release gate can
    check instead that CI passed on the tagged commit, as Nadir's does.
  - Note (from M0.6): `cargo xtask fuzz-smoke --secs 60` runs every target for 60 s and exits
    with status 1 on any finding, which it saves under `fuzz/crashes/` (ignored by Git). Its
    default seed is fixed at 0, so a daily run that should try new inputs passes a changing
    `--seed`, such as the run number; the run prints its seed first. The memory check runs on
    Linux only, and `memory_is_not_checked_off_linux` in `xtask/src/fuzz.rs` is the one test
    that runs only on macOS and Windows; no session has run it yet.
  - Depends: M0.5, M0.6
  - Do:
    - Add `.github/workflows/ci.yml` as "Continuous integration" in `docs/04-quality.md`
      describes: one job per target, actions pinned to full commit SHAs, no default permissions,
      the full gate, and 60 s of each fuzz target; plus a daily run of longer campaigns.
    - Record the runner chosen for each target in "Targets" in `docs/03-platforms.md`.
  - Accept:
    - A pull request shows a passing job for each of the six targets.
    - A deliberately failing test, pushed to a test branch, fails its jobs.
    - The maintainer is asked to make the six jobs required in branch protection.
  - Verify: the CI run on the pull request (expect six passing jobs); `cargo --locked xtask ci`
    (expect `headers` to cover `ci.yml`)

- [ ] **M0.9 — xtask: documentation check**
  - Note (from M0.5, updated 2026-12-04): add `docs` as the last row of `CHECKS` in
    `xtask/src/gate.rs`, after `release-no-testing`. The gate's steps and each check's own command
    both read that list. Also add the command to `USAGE` in `xtask/src/main.rs`, and to the step
    names that `the_gate_runs_its_steps_in_order` in `gate.rs` expects. Add a last row to
    `FAILING_CHECKS` in `xtask/src/fixture.rs`, and plant in the workspace that `failing_checks`
    writes the one problem that `docs` must find there. `each_check_step_runs_its_own_check` expects
    each check in `CHECKS`, in order, to report exactly its row's problem and nothing else.
    `xtask/src/json.rs` reads JSON without comments, so strip the comments from `features.jsonc`
    first. `problem::report` prints the problem lines and the summary line that every check uses,
    and `xtask/src/fixture.rs` holds the temporary-folder helpers.
  - Depends: M0.5
  - Do:
    - Build `docs` in `docs/subsystems/xtask.md`: the checks of step 6 of the
      `build-roadmap-and-docs` skill, written in Rust, plus the feature list's checks in
      "The feature list" in `.claude/rules/roadmap-and-docs.md`.
  - Accept:
    - Each kind of problem (a duplicate task, a task that depends on a later one, a ticked task
      with an unticked dependency, a backlog item without a trigger, a record out of order, a
      citation of a missing task or record, and a feature list out of step) is reported on a
      fixture.
    - The real documents pass.
  - Verify: `cargo xtask docs` (expect no problems); `cargo test -p xtask --locked docs` (expect
    each fixture test to pass)

- [ ] **M0.10 — xtask: coverage report**
  - Depends: M0.5
  - Decide first: whether rustup's `llvm-tools` component counts as part of the **Platform** in
    `.claude/rules/dependencies.md`. It comes from rustup with the toolchain, but the Platform
    list names only rustc, Cargo, the standard library, rustfmt, and Clippy.
  - Do:
    - Build `coverage` in `docs/subsystems/xtask.md`, and fill **Coverage command** in
      `.claude/rules/testing.md`.
  - Accept:
    - `cargo xtask coverage` reports line and branch coverage for each crate, and fails when
      either is under the **Coverage floor** in `testing.md`.
  - Verify: `cargo xtask coverage` (expect a report for every crate and exit status 0)

**Gate (M0):** not passed.
- [ ] The full gate passes on all six targets.
  - Check: the CI run for the gate's commit (expect six passing jobs)
  - Evidence: none yet
- [ ] The build holds only workspace crates and `nadir-core` 0.4.
  - Check: `cargo tree --workspace --all-features --edges normal,build,dev --target all --prefix
    none` (expect no other package); `cargo xtask deps` (expect `ok`)
  - Evidence: none yet
- [ ] Every fuzz target runs for 60 s without a failure, and the benchmarks fail on a regression.
  - Check: `cargo xtask fuzz-smoke --secs 60` (expect 0 failures);
    `cargo test -p hardshell-bench --locked` (expect the regression-detection test to pass)
  - Evidence: none yet

---

## M1 — Pages on disk

**Goal:** The engine creates a database file of checksummed pages, caches pages within a fixed
memory limit, and reads back exactly what it wrote after a reopen, on every target.

- [ ] **M1.1 — os: `Vfs` trait, `MemVfs`, and `StdVfs` on Linux**
  - Depends: M0.2, M0.5
  - Do:
    - Build the `Vfs` and `Clock` interfaces, `StdVfs` on Linux, and `MemVfs` behind the
      `testing` feature, as `docs/subsystems/os.md` describes, with the exclusive file lock of
      ADR-0011 (one process owns a database file).
  - Accept:
    - One conformance suite passes against both `MemVfs` and `StdVfs`.
    - Opening a file that another handle has locked fails with SQLSTATE `55P03`.
  - Verify: `cargo test -p hardshell-os --locked --features testing` (expect the conformance
    suite to pass for both); `cargo --locked xtask ci` (expect every step `ok`)

- [ ] **M1.2 — os: `StdVfs` on macOS and Windows, with sync semantics recorded**
  - Note (from M0.7): question 4, the reference machine's `fdatasync` time, is measured by the
    `device/fdatasync-4k` benchmark and recorded in "Budgets" in `docs/00-overview.md`: a
    3.72 ms median in the run that saved the baseline, and 6.83 ms in an earlier run.
  - Depends: M1.1, M0.8
  - Do:
    - Run the conformance suite on all six targets, and answer the four questions in "File
      handling on each OS" in `docs/03-platforms.md`, recording each answer and its evidence
      there.
    - If std doesn't use `F_FULLFSYNC` for syncs on macOS, stop and ask the user, because the fix
      may need an exception to ADR-0005.
  - Accept:
    - The conformance suite passes in CI on six targets.
    - `docs/03-platforms.md` answers each question with its evidence: a test, or the std source
      for the toolchain in use.
  - Verify: the CI run (expect six passing jobs); `cargo test -p hardshell-os --locked --features
    testing conformance` (expect it to pass)

- [ ] **M1.3 — os: `FaultVfs` for injected faults and power loss**
  - Depends: M1.1
  - Do:
    - Build `FaultVfs` as `docs/subsystems/os.md` describes: seeded injection of I/O errors,
      short and torn writes, failed syncs, and a power-loss model.
  - Accept:
    - A run is reproduced exactly from its seed.
    - After a simulated power loss, every write that a sync completed survives.
    - With no faults injected, `FaultVfs` passes the conformance suite.
  - Verify: `cargo test -p hardshell-os --locked --features testing fault` (expect every test to
    pass)

- [ ] **M1.4 — storage: file header and page format**
  - Depends: M0.3, M1.1
  - Do:
    - Build the file header and the page format in `docs/subsystems/storage.md` (ADR-0012), with
      CRC-32C on every page (ADR-0014), and the fuzz target `db-open`.
  - Accept:
    - A new file has a header with the format version and the page size.
    - Flipping any bit of any page makes its read fail with SQLSTATE `XX001`.
    - A page size that isn't a power of two from 4 KiB to 64 KiB is rejected at creation and at
      open.
  - Verify: `cargo test -p hardshell-storage --locked header`; `cargo xtask fuzz-smoke --secs 60
    --target db-open` (expect both to pass, with 0 fuzz failures)

- [ ] **M1.5 — storage: buffer pool and pager**
  - Depends: M1.4
  - Do:
    - Build the buffer pool and the pager in `docs/subsystems/storage.md`, and the `pager/hit`
      benchmark in `docs/subsystems/bench.md`.
  - Accept:
    - Under a property test of random reads and writes, the pool never holds more than
      `cache_size` bytes of pages, and never evicts a page in use.
    - A page read from disk has its checksum verified before any caller sees it.
  - Verify: `cargo test -p hardshell-storage --locked pager` (expect every test to pass)

- [ ] **M1.6 — storage: free list and page allocation**
  - Depends: M1.5
  - Do:
    - Build the free list and page allocation in `docs/subsystems/storage.md`.
  - Accept:
    - Freed pages are reused before the file grows, and a property test never sees one page
      handed out twice.
    - A cycle in a damaged free list fails with `XX001` instead of looping.
  - Verify: `cargo test -p hardshell-storage --locked freelist` (expect every test to pass)

**Gate (M1):** not passed.
- [ ] Pages survive a reopen on all six targets.
  - Check: the CI run for the gate's commit (expect six passing jobs)
  - Evidence: none yet
- [ ] Damage is detected, never used.
  - Check: `cargo test -p hardshell-storage --locked header`; `cargo xtask fuzz-smoke --secs 600
    --target db-open` (expect both to pass, with 0 fuzz failures)
  - Evidence: none yet

---

## M2 — Crash-safe transactions

**Goal:** Transactions commit through the WAL, readers see consistent snapshots while one writer
works, and no committed transaction is lost or corrupted by a crash or a power loss.

- [ ] **M2.1 — storage: WAL frame format and writer**
  - Depends: M1.5, M1.3
  - Do:
    - Build the WAL frames and the WAL writer in `docs/subsystems/storage.md` (ADR-0013, a
      redo-only WAL of page images).
  - Accept:
    - Each frame carries its page number, its commit mark, and a checksum, and a frame from a
      previous WAL generation or a torn frame is detected and treated as the end of the WAL.
  - Verify: `cargo test -p hardshell-storage --locked wal` (expect every test to pass)

- [ ] **M2.2 — storage: WAL index and snapshot reads**
  - Depends: M2.1
  - Do:
    - Build the WAL index and snapshot reads in `docs/subsystems/storage.md` (ADR-0007, one
      writer and many snapshot readers).
  - Accept:
    - A reader that started before a commit never sees it; one that starts after does.
    - A property test of interleaved readers and commits agrees with a model.
  - Verify: `cargo test -p hardshell-storage --locked snapshot` (expect every test to pass)

- [ ] **M2.3 — storage: write transactions and durability modes**
  - Depends: M2.2, M1.6
  - Do:
    - Build write transactions, the writer lock, rollback, and the `Full` and `Relaxed`
      durability modes in `docs/subsystems/storage.md`, and the `commit/page-level` benchmark in
      `docs/subsystems/bench.md`.
  - Accept:
    - Only one write transaction runs at a time, and a rolled-back transaction leaves no trace.
    - With `durability = Full`, `FaultVfs` records the WAL sync before the commit returns.
  - Verify: `cargo test -p hardshell-storage --locked txn` (expect every test to pass)

- [ ] **M2.4 — storage: checkpoint, WAL reset, and clean close**
  - Depends: M2.3
  - Do:
    - Build checkpoints, the WAL reset, and the clean close in `docs/subsystems/storage.md`.
  - Accept:
    - After a checkpoint, the main file holds every committed page, and the WAL starts over.
    - A checkpoint never overwrites a page that a running reader's snapshot still needs.
  - Verify: `cargo test -p hardshell-storage --locked checkpoint` (expect every test to pass)

- [ ] **M2.5 — storage: recovery and poisoned handles**
  - Depends: M2.4
  - Do:
    - Build recovery and poisoned handles in `docs/subsystems/storage.md` (ADR-0014), and the
      fuzz target `wal-recover`.
  - Accept:
    - Reopening after a crash at any point replays the WAL to its last valid commit.
    - After a failed sync, every operation fails with SQLSTATE `58030` until the database is
      reopened.
  - Verify: `cargo test -p hardshell-storage --locked recovery`; `cargo xtask fuzz-smoke --secs 60
    --target wal-recover` (expect both to pass, with 0 fuzz failures)

- [ ] **M2.6 — xtask: crash campaign**
  - Depends: M2.5, M1.3
  - Do:
    - Build `crash` in `docs/subsystems/xtask.md`, with the storage workload and the invariants
      in `docs/subsystems/storage.md`.
  - Accept:
    - Each iteration runs a seeded workload on `FaultVfs`, cuts the power at a random moment,
      reopens, and finds every acknowledged commit and nothing that wasn't committed.
    - A fixture with recovery deliberately broken fails the campaign, which prints the seed.
  - Verify: `cargo xtask crash --iterations 1000` (expect 0 failures); `cargo test -p xtask
    --locked crash` (expect the broken-recovery test to pass)

- [ ] **M2.7 — storage: process-kill test**
  - Depends: M2.5, M0.8
  - Do:
    - Build the process-kill test in `docs/subsystems/storage.md`.
  - Accept:
    - A child process commits and reports each acknowledged commit to its parent, which kills it
      at random moments 100 times; after each kill, the reopened database holds every
      acknowledged commit.
  - Verify: `cargo test -p hardshell-storage --locked --test process_kill` (expect it to pass on
    every target in CI)

**Gate (M2):** not passed.
- [ ] No acknowledged commit is lost or corrupted.
  - Check: `cargo xtask crash --iterations 10000` (expect 0 failures)
  - Evidence: none yet
- [ ] A real process kill loses nothing on Linux, macOS, and Windows.
  - Check: the CI run for the gate's commit (expect `process_kill` to pass on six targets)
  - Evidence: none yet

---

## M3 — B+trees

**Goal:** Ordered keys and values are stored in crash-safe B+trees, the structure that every table
and index will use (ADR-0012, clustered B+tree tables).

- [ ] **M3.1 — btree: node format and search**
  - Depends: M2.3
  - Do:
    - Build the node format and search in `docs/subsystems/btree.md`.
  - Accept:
    - Search finds every key in hand-built trees and reports each missing one.
    - A malformed node fails with `XX001` instead of panicking.
  - Verify: `cargo test -p hardshell-btree --locked search` (expect every test to pass)

- [ ] **M3.2 — btree: insert, splits, and cursors**
  - Depends: M3.1
  - Do:
    - Build insertion, splits, and cursors in `docs/subsystems/btree.md`, and the `btree/insert`
      and `btree/lookup` benchmarks in `docs/subsystems/bench.md`.
  - Accept:
    - A model-based property test of inserts and of cursor scans in both directions agrees with
      std's `BTreeMap`.
  - Verify: `cargo test -p hardshell-btree --locked insert` (expect every test to pass)

- [ ] **M3.3 — btree: delete, merge, and redistribution**
  - Depends: M3.2
  - Do:
    - Build deletion, merging, and redistribution in `docs/subsystems/btree.md`.
  - Accept:
    - The model-based property test, now with deletes, agrees with `BTreeMap`, and the tree
      keeps the balance and fill rules the spec gives.
  - Verify: `cargo test -p hardshell-btree --locked delete` (expect every test to pass)

- [ ] **M3.4 — btree: overflow values and key limits**
  - Depends: M3.2
  - Do:
    - Build overflow values and the key size limit in `docs/subsystems/btree.md`.
  - Accept:
    - Values larger than a page round-trip through overflow pages.
    - A key over the limit fails with the error the spec names, and a damaged overflow chain
      fails with `XX001` instead of looping.
  - Verify: `cargo test -p hardshell-btree --locked overflow` (expect every test to pass)

- [ ] **M3.5 — btree: tree checker, crash coverage, and open fuzzing**
  - Depends: M3.3, M3.4, M2.6
  - Do:
    - Build the tree checker in `docs/subsystems/btree.md`, add a B+tree workload to the crash
      campaign that runs the checker after every crash, and add the fuzz target `btree-open`.
  - Accept:
    - The checker reports each kind of damage on a fixture: keys out of order, an unbalanced
      tree, a page reachable twice, and a broken overflow chain.
  - Verify: `cargo xtask crash --iterations 1000` (expect 0 failures, the B+tree workload
    included); `cargo xtask fuzz-smoke --secs 60 --target btree-open` (expect 0 failures)

**Gate (M3):** not passed.
- [ ] B+trees agree with a model and survive crashes.
  - Check: `cargo test -p hardshell-btree --locked` (expect every test to pass);
    `cargo xtask crash --iterations 10000` (expect 0 failures)
  - Evidence: none yet

---

## M4 — Types and values

**Goal:** Every planned SQL type parses, prints, compares, casts, and encodes as PostgreSQL's does,
ready for the SQL layers to use.

- [ ] **M4.1 — types: `DataType`, `Value`, booleans, integers, floats, text, and `BYTEA`**
  - Depends: M0.2
  - Do:
    - Build `DataType`, `Value`, and the types in this task's title, as `docs/subsystems/types.md`
      describes (ADR-0018, UTF-8 with binary collation).
  - Accept:
    - Text input and output match PostgreSQL's on a table of cases for each type, including
      `22P02` for bad input and `22003` for out-of-range integers.
    - Invalid UTF-8 is rejected.
  - Verify: `cargo test -p hardshell-types --locked` (expect every test to pass)

- [ ] **M4.2 — types: `NUMERIC`**
  - Depends: M4.1
  - Do:
    - Build `NUMERIC` as `docs/subsystems/types.md` describes.
  - Accept:
    - Arithmetic, rounding, and result scales match PostgreSQL's on a table of cases, and
      precision overflow fails with `22003`.
  - Verify: `cargo test -p hardshell-types --locked numeric` (expect every test to pass)

- [ ] **M4.3 — types: dates, times, timestamps, and intervals**
  - Depends: M4.1
  - Do:
    - Build `DATE`, `TIME`, `TIMESTAMP`, `TIMESTAMPTZ`, and `INTERVAL` as
      `docs/subsystems/types.md` describes (ADR-0019, fixed-offset time zones only).
  - Accept:
    - Input, output, ranges, and arithmetic match PostgreSQL's on a table of cases.
    - Setting `TimeZone` to a zone name fails with `22023`.
  - Verify: `cargo test -p hardshell-types --locked datetime` (expect every test to pass)

- [ ] **M4.4 — types: `UUID`, text I/O for every type, and casts**
  - Depends: M4.2, M4.3
  - Do:
    - Build `UUID`, the shared text input and output, and the cast rules in
      `docs/subsystems/types.md`, and the fuzz target `value-text`.
  - Accept:
    - Which casts exist, and which are implicit, matches PostgreSQL's rules for the 16 types.
    - `value-text` runs for 60 s with no failure.
  - Verify: `cargo test -p hardshell-types --locked cast`; `cargo xtask fuzz-smoke --secs 60
    --target value-text` (expect both to pass, with 0 fuzz failures)

- [ ] **M4.5 — types: order-preserving key encoding**
  - Depends: M4.4
  - Do:
    - Build the key encoding in `docs/subsystems/types.md` (ADR-0012).
  - Accept:
    - For every type, a property test shows that comparing encodings as bytes gives the same
      order as comparing the values, including `NULL` and descending columns.
  - Verify: `cargo test -p hardshell-types --locked key` (expect every test to pass)

- [ ] **M4.6 — types: row encoding**
  - Depends: M4.4
  - Do:
    - Build the row encoding in `docs/subsystems/types.md`, and the fuzz target `row-decode`.
  - Accept:
    - `decode(encode(row)) == row` holds in a property test, and damaged input fails with
      `XX001`.
  - Verify: `cargo test -p hardshell-types --locked row`; `cargo xtask fuzz-smoke --secs 60
    --target row-decode` (expect both to pass, with 0 fuzz failures)

**Gate (M4):** not passed.
- [ ] Types behave as PostgreSQL's do, and their decoders survive fuzzing.
  - Check: `cargo test -p hardshell-types --locked` (expect every test to pass);
    `cargo xtask fuzz-smoke --secs 600 --target value-text` and `--target row-decode` (expect 0
    failures)
  - Evidence: none yet

---

## M5 — The SQL front end

**Goal:** The planned grammar parses into a syntax tree with exact error positions, and the tree
prints back to equivalent SQL.

- [ ] **M5.1 — sql: lexer**
  - Note (from M0.2): `hardshell_core::SqlError` is the trait every error enum implements, and
    `docs/subsystems/sql.md` sketches this crate's error type as a struct of the same name. Give
    the struct another name, such as `ParseError`, so the two don't clash.
  - Depends: M0.2, M0.6
  - Do:
    - Build the lexer in `docs/subsystems/sql.md` (ADR-0016, a hand-written parser with limits).
  - Accept:
    - Keywords, identifiers, quoted identifiers, string forms, numbers, operators, parameters,
      and comments match PostgreSQL's lexical rules on a table of cases.
    - Text longer than `max_statement_length` fails with `54001`.
  - Verify: `cargo test -p hardshell-sql --locked lexer` (expect every test to pass)

- [ ] **M5.2 — sql: expressions**
  - Depends: M5.1
  - Do:
    - Build expression parsing in `docs/subsystems/sql.md`.
  - Accept:
    - Operator precedence and associativity match PostgreSQL's table.
    - Nesting 100,000 levels deep fails with `54001` instead of overflowing the stack.
  - Verify: `cargo test -p hardshell-sql --locked expr` (expect every test to pass)

- [ ] **M5.3 — sql: DDL statements**
  - Depends: M5.2
  - Do:
    - Build the DDL statements in `docs/subsystems/sql.md` and `docs/sql-reference.md`.
  - Accept:
    - Each planned DDL statement parses, and unplanned syntax fails with `0A000` naming the
      feature.
  - Verify: `cargo test -p hardshell-sql --locked ddl` (expect every test to pass)

- [ ] **M5.4 — sql: queries, DML, and transaction statements**
  - Depends: M5.2
  - Do:
    - Build `SELECT`, `INSERT`, `UPDATE`, `DELETE`, and the transaction and session statements
      in `docs/subsystems/sql.md` and `docs/sql-reference.md`.
  - Accept:
    - Each planned statement parses, and syntax errors report PostgreSQL's code, `42601`, with
      the position of the first token that doesn't fit.
  - Verify: `cargo test -p hardshell-sql --locked query` (expect every test to pass)

- [ ] **M5.5 — sql: printer, round trip, and fuzzing**
  - Depends: M5.3, M5.4
  - Do:
    - Build the printer and the fuzz target `sql` in `docs/subsystems/sql.md`.
  - Accept:
    - `parse(print(tree)) == tree` holds in a property test over generated trees.
    - `sql` runs for 60 s with no failure.
  - Verify: `cargo test -p hardshell-sql --locked roundtrip`; `cargo xtask fuzz-smoke --secs 60
    --target sql` (expect both to pass, with 0 fuzz failures)

**Gate (M5):** not passed.
- [ ] SQL text can't crash the parser, and parsing is stable.
  - Check: `cargo test -p hardshell-sql --locked` (expect every test to pass);
    `cargo xtask fuzz-smoke --secs 600 --target sql` (expect 0 failures)
  - Evidence: none yet

---

## M6 — First queries end to end

**Goal:** An application adds `hardshellite`, opens a file, creates tables, and runs single-table
queries and changes in transactions, with SQL logic tests and an SQL-level crash campaign behind
it.

- [ ] **M6.1 — catalog: system tables and schema loading**
  - Depends: M3.5, M4.6
  - Do:
    - Build the system tables, object IDs, and schema loading in `docs/subsystems/catalog.md`,
      with creating and dropping tables through the catalog's API.
  - Accept:
    - A table created through the catalog survives a reopen, and a reader sees the catalog as
      of its snapshot.
    - A damaged catalog row fails with `XX001`.
  - Verify: `cargo test -p hardshell-catalog --locked` (expect every test to pass)

- [ ] **M6.2 — plan: binder**
  - Depends: M6.1, M5.5
  - Do:
    - Build the binder and parameter typing in `docs/subsystems/plan.md`.
  - Accept:
    - Unknown and ambiguous names fail with PostgreSQL's codes (`42P01`, `42703`, `42702`), and
      type errors with `42804`.
    - Each `$n` gets the type its context implies, or fails with `42P18` when nothing implies
      one.
  - Verify: `cargo test -p hardshell-plan --locked bind` (expect every test to pass)

- [ ] **M6.3 — exec: single-table queries**
  - Depends: M6.2, M4.5
  - Do:
    - Build the batch format and the operators for scans, filters, projections, sorts, and
      limits in `docs/subsystems/exec.md` (ADR-0017, batches of rows), with single-table plans in
      `docs/subsystems/plan.md`.
  - Accept:
    - `SELECT` with `WHERE`, `ORDER BY`, `LIMIT`, and `OFFSET` returns PostgreSQL's results on a
      table of cases.
    - An equality on the primary key uses one search of the clustered tree.
  - Verify: `cargo test -p hardshell-exec --locked` (expect every test to pass)

- [ ] **M6.4 — exec: DML and constraints**
  - Depends: M6.3
  - Do:
    - Build `INSERT`, `UPDATE`, `DELETE`, and the `NOT NULL`, `PRIMARY KEY`, `UNIQUE`, and `CHECK`
      constraints in `docs/subsystems/exec.md`.
  - Accept:
    - Each constraint fails with its code (`23502`, `23505`, `23514`), and a failed statement
      leaves no partial change.
  - Verify: `cargo test -p hardshell-exec --locked dml` (expect every test to pass)

- [ ] **M6.5 — exec: statement memory and time limits**
  - Depends: M6.3
  - Do:
    - Build `work_mem` accounting, `statement_timeout`, and cancellation checks in
      `docs/subsystems/exec.md` (ADR-0006).
  - Accept:
    - An operation that needs more than `work_mem` fails with `53200` (until M9.4 spills it).
    - With a fake clock, a statement past its timeout fails with `57014` within one batch.
  - Verify: `cargo test -p hardshell-exec --locked limits` (expect every test to pass)

- [ ] **M6.6 — api: embedded API v0**
  - Note (from M0.7): `BUDGETS` in `bench/src/budgets.rs` already holds this task's limits, each
    against the benchmark name and metric in "Budgets as benchmarks" in
    `docs/subsystems/bench.md`, so add the benchmarks to `BENCHES` in `bench/src/benches.rs`
    with exactly those names and metrics. `lookup/pk-warm-8t` and `lookup/pk-warm-1t` report
    `lookups_per_s`, and `scan/count-filter` reports `rows_per_s`, which need new `Unit`
    variants; `size/embed` reports `bytes`, a size that neither of the harness's modes measures
    yet. `device/fdatasync-4k`, the other half of the durable commit budget, exists. Then add the
    new names to `the_benchmarks_are_the_ones_in_the_spec` in `benches.rs`.
  - Depends: M6.4
  - Do:
    - Build `Database`, `Config`, `Connection`, statements, rows, and transactions in
      `docs/subsystems/api.md`, with `SET`, `SHOW`, and `RESET`.
    - Add the benchmarks that "Budgets as benchmarks" in `docs/subsystems/bench.md` assigns to
      this task: point lookup, read scaling, bulk load, durable commit, full scan, open, and
      footprint.
  - Accept:
    - The example in "The planned embedded API" in `docs/01-architecture.md` runs as a doc test
      in the crate docs.
    - Every error carries its SQLSTATE code, and syntax errors carry their position.
  - Verify: `cargo test -p hardshellite --locked`; `cargo test -p hardshellite --doc --locked`
    (expect both to pass)

- [ ] **M6.7 — api: SQL logic test runner**
  - Depends: M6.6
  - Do:
    - Build the runner in `docs/subsystems/api.md` and the first suites in `tests/slt/` for the
      types, statements, and constraints that M4–M6 built.
  - Accept:
    - The runner matches errors by SQLSTATE code, never by message, and a wrong result fails
      with the file and line.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M6.8 — api: SQL-level crash campaign**
  - Note (from M0.7): the recovery budget in `bench/src/budgets.rs` expects
    `recovery/default-wal` to report `median_ns`, so make it a latency benchmark.
  - Depends: M6.6, M2.6, M2.7
  - Do:
    - Add an SQL workload to `cargo xtask crash`, as `docs/subsystems/api.md` describes.
    - Add the `recovery/default-wal` benchmark in `docs/subsystems/bench.md`, which reuses
      M2.7's child-process pattern.
  - Accept:
    - After each simulated crash, query results match a model of the acknowledged transactions,
      and the tree checker passes.
  - Verify: `cargo xtask crash --iterations 1000` (expect 0 failures, the SQL workload included)

**Gate (M6):** not passed.
- [ ] An application can use the embedded API from start to finish.
  - Check: `cargo test -p hardshellite --doc --locked` (expect the architecture example to pass)
  - Evidence: none yet
- [ ] SQL results are right, and survive crashes.
  - Check: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass);
    `cargo xtask crash --iterations 10000` (expect 0 failures)
  - Evidence: none yet
- [ ] The point-lookup budget is measured and recorded, for information.
  - Check: `cargo xtask bench lookup/pk-warm` (record the median and 99th percentile)
  - Evidence: none yet

---

## M7 — The relational core

**Goal:** Joins, aggregates, subqueries, set operations, views, foreign keys, secondary indexes,
sequences, prepared statements, and the second set of functions work as in PostgreSQL.

Each task adds its suites to `tests/slt/` and keeps its rows in `docs/sql-reference.md` accurate.

- [ ] **M7.1 — exec: joins**
  - Depends: M6.7
  - Do:
    - Build nested-loop, hash, and merge joins in `docs/subsystems/exec.md`, with hash tables
      keyed by `RandomState` (ADR-0006).
  - Accept:
    - Every join type in `docs/sql-reference.md` returns PostgreSQL's results in
      `tests/slt/join/`.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M7.2 — exec: aggregates, `GROUP BY`, `HAVING`, and `DISTINCT`**
  - Depends: M6.7
  - Do:
    - Build aggregation in `docs/subsystems/exec.md`.
  - Accept:
    - The aggregates in `docs/sql-reference.md`, `FILTER`, and `DISTINCT` return PostgreSQL's
      results, including on empty input and with `NULL`s.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M7.3 — plan: subqueries**
  - Depends: M7.1, M7.2
  - Do:
    - Build subqueries in `docs/subsystems/plan.md`.
  - Accept:
    - Scalar, `IN`, `EXISTS`, `ANY`, `ALL`, and `FROM` subqueries return PostgreSQL's results,
      including `21000` when a scalar subquery returns more than one row.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M7.4 — plan: set operations and non-recursive `WITH`**
  - Depends: M7.1
  - Do:
    - Build set operations, `VALUES` lists, and non-recursive `WITH` in
      `docs/subsystems/plan.md`.
  - Accept:
    - `UNION`, `INTERSECT`, and `EXCEPT`, with and without `ALL`, return PostgreSQL's results.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M7.5 — catalog: views**
  - Depends: M7.4
  - Do:
    - Build views in `docs/subsystems/catalog.md`.
  - Accept:
    - A view survives a reopen, and dropping a table that a view uses fails with `2BP01` unless
      the view is dropped first.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M7.6 — exec: foreign keys**
  - Depends: M7.1
  - Do:
    - Build foreign keys and their actions in `docs/subsystems/exec.md`.
  - Accept:
    - A violating change fails with `23503`, and each `ON DELETE` and `ON UPDATE` action matches
      PostgreSQL.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M7.7 — plan: secondary indexes**
  - Depends: M6.7
  - Do:
    - Build `CREATE INDEX` and index selection in `docs/subsystems/plan.md`, over the index
      trees of ADR-0012.
  - Accept:
    - A query with an equality or range on an indexed column uses the index, shown by the
      planner's test API, and returns the same rows as without it.
    - The tree checker also checks that every index entry matches its table row.
  - Verify: `cargo test -p hardshell-plan --locked index`; `cargo test -p hardshellite --locked
    --test slt` (expect both to pass)

- [ ] **M7.8 — catalog: sequences and identity columns**
  - Depends: M6.7
  - Do:
    - Build sequences, identity columns, `SERIAL`, and `BIGSERIAL` in
      `docs/subsystems/catalog.md`.
  - Accept:
    - `nextval` never returns a value twice, including after a crash, and isn't rolled back with
      its transaction, as in PostgreSQL.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M7.9 — api: `RETURNING`, prepared statements, and `EXPLAIN`**
  - Depends: M6.7
  - Do:
    - Build `RETURNING`, `PREPARE`, `EXECUTE`, `DEALLOCATE`, prepared statements in the API, and
      `EXPLAIN` in `docs/subsystems/api.md` and `docs/subsystems/plan.md`.
  - Accept:
    - A prepared statement runs again without being parsed again, and reports its parameter and
      result types.
  - Verify: `cargo test -p hardshellite --locked` (expect every test to pass, the slt suites
    included)

- [ ] **M7.10 — exec: scalar functions, set 2**
  - Depends: M6.7
  - Do:
    - List each function from PostgreSQL's documentation in `docs/sql-reference.md`, then build
      them in `docs/subsystems/exec.md`.
  - Accept:
    - Each function returns PostgreSQL's results, including for `NULL` and edge inputs.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

**Gate (M7):** not passed.
- [ ] The relational core matches PostgreSQL and stays crash-safe with indexes.
  - Check: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass);
    `cargo xtask crash --iterations 10000` (expect 0 failures)
  - Evidence: none yet

---

## M8 — The shell

**Goal:** `hardshell` runs SQL and backslash commands against a database file, imports and
exports CSV, dumps and restores databases, and checks files.

- [ ] **M8.1 — core: CSV codec**
  - Depends: M0.6
  - Do:
    - Build the CSV codec in `docs/subsystems/core.md`, and the fuzz target `csv`.
  - Accept:
    - Reading and writing follow RFC 4180, the CSV specification, on a table of cases, and each
      size limit fails at the first value over it.
  - Verify: `cargo test -p hardshell-core --locked csv`; `cargo xtask fuzz-smoke --secs 60
    --target csv` (expect both to pass, with 0 fuzz failures)

- [ ] **M8.2 — cli: REPL and scripts**
  - Note (from M0.4): `hardshell_core::log::forward_to_nadir(level)` installs the sink, and
    `hardshell_core::args::Args` parses the arguments. Nothing yet turns `--log-level`'s text
    into a `log::Level`, and `nadir-core`'s logger writes to stderr unless a wrapper turns that
    off; add what the shell needs to `hardshell_core::log` (`docs/subsystems/core.md`).
  - Depends: M6.6, M0.4
  - Do:
    - Build the read-eval-print loop (REPL), script input, arguments, and logging in
      `docs/subsystems/cli.md`.
  - Accept:
    - `hardshell app.hsdb` runs SQL typed or piped on stdin, and exits with the status the spec
      gives for each outcome.
  - Verify: `cargo test -p hardshell --locked` (expect the end-to-end tests, which run the built
    binary, to pass)

- [ ] **M8.3 — cli: catalog commands and output formats**
  - Depends: M8.2, M7.5
  - Do:
    - Build the backslash commands and output formats in `docs/subsystems/cli.md`.
  - Accept:
    - `\d`, `\dt`, and the other listed commands print what the spec shows, in each format.
  - Verify: `cargo test -p hardshell --locked` (expect every test to pass)

- [ ] **M8.4 — cli: `\copy`, `\i`, and `\o`**
  - Depends: M8.1, M8.2
  - Do:
    - Build `\copy`, `\i`, and `\o` in `docs/subsystems/cli.md`.
  - Accept:
    - A table exported with `\copy … TO` and imported with `\copy … FROM` is unchanged.
  - Verify: `cargo test -p hardshell --locked copy` (expect every test to pass)

- [ ] **M8.5 — cli: dump and restore**
  - Depends: M8.3, M7.8
  - Do:
    - Build `hardshell dump` and restore in `docs/subsystems/cli.md`.
  - Accept:
    - Dumping a database, restoring it into a new file, and dumping again gives identical output.
  - Verify: `cargo test -p hardshell --locked dump` (expect every test to pass)

- [ ] **M8.6 — cli: `hardshell check`**
  - Depends: M8.2, M3.5
  - Do:
    - Build `hardshell check` in `docs/subsystems/cli.md`, over the tree checker.
  - Accept:
    - Each kind of damage that the tree checker detects is reported, with a nonzero exit status.
  - Verify: `cargo test -p hardshell --locked check` (expect every test to pass)

**Gate (M8):** not passed.
- [ ] A database round-trips through the shell, and CSV input can't crash it.
  - Check: `cargo test -p hardshell --locked` (expect every test to pass);
    `cargo xtask fuzz-smoke --secs 600 --target csv` (expect 0 failures)
  - Evidence: none yet

---

## M9 — The optimizer, memory, and measured speed

**Goal:** Plans are chosen by cost from statistics, large operations spill to disk instead of
failing, commits share syncs, results match PostgreSQL's in differential tests, and every budget
holds on the reference machine.

- [ ] **M9.1 — plan: statistics and `ANALYZE`**
  - Depends: M7.7
  - Do:
    - Build statistics and `ANALYZE` in `docs/subsystems/plan.md`.
  - Accept:
    - `ANALYZE` stores the statistics the spec lists, from a sample of the size the spec gives,
      chosen with a seeded generator.
  - Verify: `cargo test -p hardshell-plan --locked stats` (expect every test to pass)

- [ ] **M9.2 — plan: cost model and access paths**
  - Depends: M9.1
  - Do:
    - Build the cost model and the choice between scans and indexes in
      `docs/subsystems/plan.md`.
  - Accept:
    - On the spec's test tables, the planner picks the access path the spec predicts for each
      query.
  - Verify: `cargo test -p hardshell-plan --locked cost` (expect every test to pass)

- [ ] **M9.3 — plan: join ordering and decorrelation**
  - Depends: M9.2, M7.3
  - Do:
    - Build join ordering and the rewriting of correlated subqueries into joins
      (decorrelation) in `docs/subsystems/plan.md`.
  - Accept:
    - Rewritten queries return the same results, and the planner's choices on the spec's test
      queries match its predictions.
  - Verify: `cargo test -p hardshell-plan --locked join_order`; `cargo test -p hardshellite
    --locked --test slt` (expect both to pass)

- [ ] **M9.4 — exec: spilling sorts, hash joins, and aggregates**
  - Depends: M7.1, M7.2, M6.5
  - Do:
    - Build spilling to temporary files in `docs/subsystems/exec.md`.
  - Accept:
    - A sort, hash join, or aggregate over 10 times `work_mem` completes with the same result as
      in memory, and its temporary files are gone when the statement ends.
  - Verify: `cargo test -p hardshell-exec --locked spill` (expect every test to pass)

- [ ] **M9.5 — storage: pipelined group commit**
  - Depends: M2.5
  - Do:
    - Build group commit in `docs/subsystems/storage.md`.
  - Accept:
    - With 8 threads committing, fewer syncs than commits happen, and the crash campaign still
      finds every acknowledged commit.
  - Verify: `cargo test -p hardshell-storage --locked group_commit`; `cargo xtask crash
    --iterations 1000` (expect both to pass, with 0 crash failures)

- [ ] **M9.6 — xtask: differential tests against PostgreSQL**
  - Depends: M6.7
  - Do:
    - Build `diff-pg` in `docs/subsystems/xtask.md`, which runs the SQL logic suites through
      `psql` against a PostgreSQL server that a person starts.
  - Accept:
    - Every difference is either fixed or listed in "Differences from PostgreSQL" in
      `docs/sql-reference.md`.
  - Verify: `cargo xtask diff-pg` with `psql` on the `PATH` and PostgreSQL running (expect no
    unlisted differences)

- [ ] **M9.7 — bench: performance pass against every budget**
  - Depends: M9.3, M9.4, M9.5, M0.7
  - Do:
    - Add a benchmark for each budget in `docs/00-overview.md` that lacks one, as
      `docs/subsystems/bench.md` describes, run them all on the reference machine, and fix what
      misses.
  - Accept:
    - Every budget is met, or the user accepts an ADR that changes it, with the measurements.
  - Verify: `cargo xtask bench` on the reference machine (expect every budget benchmark to pass)

**Gate (M9):** not passed.
- [ ] Every budget holds on the reference machine.
  - Check: `cargo xtask bench` on the reference machine (expect every budget benchmark to pass)
  - Evidence: none yet
- [ ] Results match PostgreSQL's, except for the listed differences.
  - Check: `cargo xtask diff-pg` (expect no unlisted differences)
  - Evidence: none yet

---

## M10 — SQL breadth

**Goal:** Window functions, recursive queries, `ALTER TABLE`, upserts, savepoints, schemas,
`information_schema`, and the third set of functions work as in PostgreSQL.

Each task adds its suites to `tests/slt/` and keeps its rows in `docs/sql-reference.md`
accurate.

- [ ] **M10.1 — exec: window functions**
  - Depends: M9.4, M9.6
  - Do:
    - Build window functions in `docs/subsystems/exec.md`.
  - Accept:
    - Each window function and frame in `docs/sql-reference.md` returns PostgreSQL's results.
  - Verify: `cargo test -p hardshellite --locked --test slt`; `cargo xtask diff-pg` (expect both
    to pass)

- [ ] **M10.2 — plan: recursive `WITH`**
  - Depends: M7.4
  - Do:
    - Build `WITH RECURSIVE` in `docs/subsystems/plan.md`.
  - Accept:
    - Recursive queries return PostgreSQL's results, and a query that never ends is stopped by
      `statement_timeout` or `work_mem`.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M10.3 — catalog: `ALTER TABLE`**
  - Depends: M7.6
  - Do:
    - Build the `ALTER TABLE` forms in `docs/sql-reference.md`, as `docs/subsystems/catalog.md`
      describes.
  - Accept:
    - Each form matches PostgreSQL's results and errors, and survives a crash in the middle.
  - Verify: `cargo test -p hardshellite --locked --test slt`; `cargo xtask crash --iterations 1000`
    (expect both to pass, with 0 crash failures)

- [ ] **M10.4 — exec: `INSERT … ON CONFLICT`**
  - Depends: M7.7
  - Do:
    - Build `ON CONFLICT DO NOTHING` and `DO UPDATE` in `docs/subsystems/exec.md`.
  - Accept:
    - Upserts match PostgreSQL's results, including `21000` when one statement affects a row
      twice.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M10.5 — storage: savepoints**
  - Depends: M6.6
  - Do:
    - Build savepoints in `docs/subsystems/storage.md` and `docs/subsystems/api.md`.
  - Accept:
    - `ROLLBACK TO SAVEPOINT` undoes exactly the changes after the savepoint, and an error inside
      a transaction leaves it failed (`25P02`) until rolled back, as in PostgreSQL.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M10.6 — catalog: schemas and `search_path`**
  - Depends: M7.5
  - Do:
    - Build schemas and `search_path` in `docs/subsystems/catalog.md`.
  - Accept:
    - Names resolve through `search_path` as in PostgreSQL, with `public` as the default schema.
  - Verify: `cargo test -p hardshellite --locked --test slt` (expect every suite to pass)

- [ ] **M10.7 — catalog: `information_schema` subset**
  - Depends: M10.6, M9.6
  - Do:
    - Build the `information_schema` views in `docs/sql-reference.md`, as
      `docs/subsystems/catalog.md` describes.
  - Accept:
    - Each view returns the columns and rows PostgreSQL's does for the same objects.
  - Verify: `cargo test -p hardshellite --locked --test slt`; `cargo xtask diff-pg` (expect both
    to pass)

- [ ] **M10.8 — exec: functions, set 3, and set-returning functions**
  - Depends: M7.10, M9.6
  - Do:
    - List each function in `docs/sql-reference.md`, then build them in
      `docs/subsystems/exec.md`.
  - Accept:
    - Each function returns PostgreSQL's results, including `generate_series` with every step
      sign and type.
  - Verify: `cargo test -p hardshellite --locked --test slt`; `cargo xtask diff-pg` (expect both
    to pass)

**Gate (M10):** not passed.
- [ ] The M10 features match PostgreSQL.
  - Check: `cargo test -p hardshellite --locked --test slt`; `cargo xtask diff-pg` (expect both
    to pass)
  - Evidence: none yet

---

## M11 — The server: PostgreSQL clients connect

**Goal:** `hardshelldb` serves databases from a data directory over PostgreSQL protocol 3.0, so
`psql` and PostgreSQL drivers connect over TLS, log in with SCRAM-SHA-256, and run queries
(ADR-0021, protocol 3.0 from one data directory).

- [ ] **M11.1 — security: decide TLS and password authentication**
  - Depends: M0.9
  - Decide first: how the server gets TLS and SCRAM-SHA-256 (ADR-0010). The options include a
    third-party exception under `.claude/rules/dependencies.md`, or a crate that the
    `jabbott-iii` account publishes from an audited implementation.
  - Do:
    - Write the evaluation that "Ask before you add one" in `.claude/rules/dependencies.md`
      requires for each option, and a new ADR with the user's choice.
    - Update the register in `docs/02-dependency-policy.md`, "Open questions" in
      `docs/threat-model.md`, and, for an approved exception, **Approved exceptions** in the rule.
  - Accept:
    - The user accepts the ADR, which records the date and the choice.
  - Verify: `cargo xtask docs` (expect no problems)

- [ ] **M11.2 — wire: message codec**
  - Depends: M0.6
  - Do:
    - Build the codec in `docs/subsystems/wire.md`, with a length limit for every message, and
      the fuzz target `wire`.
  - Accept:
    - Each message round-trips through encoding and decoding, and a length over its limit fails
      before anything is allocated.
  - Verify: `cargo test -p hardshell-wire --locked`; `cargo xtask fuzz-smoke --secs 60 --target
    wire` (expect both to pass, with 0 fuzz failures)

- [ ] **M11.3 — server: data directory, configuration, and databases**
  - Depends: M6.6, M10.6
  - Do:
    - Build the data directory, `hardshelldb.conf`, the global database, and `CREATE DATABASE`
      and `DROP DATABASE` in `docs/subsystems/server.md`, and the fuzz target `config`.
  - Accept:
    - A new data directory and its files are readable only by the server's OS user.
    - A database created by the server opens in `hardshell`.
  - Verify: `cargo test -p hardshelldb --locked datadir`; `cargo xtask fuzz-smoke --secs 60
    --target config` (expect both to pass, with 0 fuzz failures)

- [ ] **M11.4 — server: listener, connections, and startup**
  - Note (from M0.4): the server logs through `hardshell_core::log::forward_to_nadir(level)`.
    Opening `nadir-core`'s rotating log file needs a wrapper in `hardshell_core::log`, which
    doesn't exist yet, because only `hardshell-core` may name `nadir-core` (ADR-0004).
  - Depends: M11.2, M11.3
  - Do:
    - Build the listener, the connection threads, startup, and `max_connections` in
      `docs/subsystems/server.md` (ADR-0015, one thread per connection), with logging through
      `nadir-core`'s logger.
  - Accept:
    - A connection over `max_connections` gets `53300`, and a startup that asks for an unknown
      database gets `3D000`.
  - Verify: `cargo test -p hardshelldb --locked startup` (expect every test to pass)

- [ ] **M11.5 — server: simple query protocol**
  - Note (from M0.7): the server throughput budget in `bench/src/budgets.rs` expects
    `server/simple-read` to report `reads_per_cpu_s`, which needs a measurement of its own: the
    harness's throughput mode divides by elapsed time, not by the server's CPU time.
  - Depends: M11.4
  - Do:
    - Build the simple query protocol in `docs/subsystems/server.md`.
    - Add the `server/simple-read` benchmark in `docs/subsystems/bench.md`.
  - Accept:
    - `psql` runs queries and sees PostgreSQL's errors, with their SQLSTATE codes.
    - The SQL logic suites pass when run through the server instead of the embedded API.
  - Verify: `cargo test -p hardshelldb --locked simple_query` (expect every test to pass)

- [ ] **M11.6 — server: extended query protocol**
  - Depends: M11.5, M7.9
  - Do:
    - Build the extended query protocol in `docs/subsystems/server.md`.
  - Accept:
    - Parse, bind, describe, execute, and sync behave as PostgreSQL's documentation says,
      including error recovery at the next sync.
  - Verify: `cargo test -p hardshelldb --locked extended_query` (expect every test to pass)

- [ ] **M11.7 — server: `COPY`**
  - Depends: M11.5, M8.1
  - Do:
    - Build `COPY FROM STDIN` and `COPY TO STDOUT` in `docs/subsystems/server.md`.
  - Accept:
    - `psql`'s `\copy` loads and unloads a table through the server unchanged.
  - Verify: `cargo test -p hardshelldb --locked copy` (expect every test to pass)

- [ ] **M11.8 — server: cancellation, timeouts, and shutdown**
  - Note (2026-12-02): cancel keys must be unguessable, so they use the secret random source that
    M11.1 chooses (`docs/subsystems/server.md`).
  - Depends: M11.5, M6.5, M11.1
  - Decide first: the `hardshell_shutdown(mode)` function that `hardshelldb stop` calls, which is
    new SQL surface (`docs/subsystems/server.md`).
  - Do:
    - Build cancel requests, timeouts, and the shutdown modes in `docs/subsystems/server.md`.
  - Accept:
    - A cancel request stops a running query with `57014`, and each shutdown mode ends sessions
      as the spec says, with no committed data lost.
  - Verify: `cargo test -p hardshelldb --locked cancel` (expect every test to pass)

- [ ] **M11.9 — server: TLS and authentication**
  - Depends: M11.1, M11.4
  - Do:
    - Build TLS and SCRAM-SHA-256 as M11.1's ADR decides, in `docs/subsystems/server.md`.
  - Accept:
    - `psql` connects with `sslmode=verify-full` and logs in with SCRAM-SHA-256.
    - A wrong password fails with `28P01`, with the same message whether or not the role exists.
  - Verify: `cargo test -p hardshelldb --locked auth` (expect every test to pass)

- [ ] **M11.10 — catalog: `pg_catalog` subset for `psql` and drivers**
  - Depends: M10.7, M11.6
  - Do:
    - Build the `pg_catalog` tables and functions that `psql`'s `\d` commands and common drivers
      read, as `docs/subsystems/catalog.md` describes, and the client tests in
      `docs/subsystems/server.md`.
  - Accept:
    - `psql`'s `\l`, `\dt`, `\d table`, `\dn`, and `\du` work.
    - The client tests record, for each driver tried, whether it connects and whether it sends
      a named `TimeZone` at startup (the trigger for a backlog item).
  - Verify: `cargo test -p hardshelldb --locked psql` with `psql` on the `PATH` (expect every
    test to pass)

**Gate (M11):** not passed.
- [ ] `psql` and drivers connect securely and work.
  - Check: connect with `psql "sslmode=verify-full …"`, log in with SCRAM-SHA-256, and run
    `\l`, `\dt`, and a query (observe each succeed); `cargo test -p hardshelldb --locked` (expect
    every test to pass)
  - Evidence: none yet
- [ ] Wire and configuration input can't crash the server.
  - Check: `cargo xtask fuzz-smoke --secs 600 --target wire` and `--target config` (expect 0
    failures)
  - Evidence: none yet
- [ ] The server throughput budget holds.
  - Check: `cargo xtask bench server/simple-read` on the reference machine (expect the budget
    benchmark to pass)
  - Evidence: none yet

---

## M12 — Server management

**Goal:** Operators manage `hardshelldb` as they would PostgreSQL: roles and privileges, rules for
who may connect from where, activity views, online backups, and a packaged server with an
operator guide.

- [ ] **M12.1 — catalog: roles and membership**
  - Depends: M11.9
  - Do:
    - Build roles, attributes, and membership in the global database, as
      `docs/subsystems/catalog.md` describes.
  - Accept:
    - `CREATE ROLE`, `ALTER ROLE`, `DROP ROLE`, and `GRANT role TO role` behave as in PostgreSQL.
  - Verify: `cargo test -p hardshelldb --locked roles` (expect every test to pass)

- [ ] **M12.2 — plan: privileges, `GRANT`, and `REVOKE`**
  - Depends: M12.1
  - Do:
    - Build privileges and their checks in `docs/subsystems/plan.md`.
  - Accept:
    - A role without a privilege gets `42501`, including through views and prepared statements.
  - Verify: `cargo test -p hardshelldb --locked privileges` (expect every test to pass)

- [ ] **M12.3 — server: connection rules by role, database, and address**
  - Depends: M12.1
  - Do:
    - Build the connection rules in `docs/subsystems/server.md`.
  - Accept:
    - A connection that no rule allows is refused before authentication, with `28000`.
  - Verify: `cargo test -p hardshelldb --locked access_rules` (expect every test to pass)

- [ ] **M12.4 — server: activity views, cancel and terminate, and logs**
  - Depends: M11.8
  - Do:
    - Build the activity views, `pg_cancel_backend`, `pg_terminate_backend`, and the server logs
      in `docs/subsystems/server.md`.
  - Accept:
    - The activity view lists each session's role, database, state, and query, and only a role
      allowed to can cancel or end another role's session.
  - Verify: `cargo test -p hardshelldb --locked activity` (expect every test to pass)

- [ ] **M12.5 — server: online backup and restore**
  - Note (from M0.4): if a backup's file name carries a UTC timestamp, build the `time` wrapper
    over `nadir_core::civil::DateTime` in "Wrappers over `nadir-core`" in
    `docs/subsystems/core.md` here; the user chose on 2026-12-04 to build it with its first user.
  - Depends: M11.3, M2.4
  - Decide first: the form of the backup request, which is new SQL surface
    (`docs/subsystems/server.md`).
  - Do:
    - Build online backup and restore in `docs/subsystems/server.md`.
  - Accept:
    - A backup taken while clients write restores to a database that passes `hardshell check`
      and holds every transaction committed before the backup began.
  - Verify: `cargo test -p hardshelldb --locked backup` (expect every test to pass)

- [ ] **M12.6 — release: server packaging and operator guide**
  - Depends: M12.2, M12.3, M12.4, M12.5
  - Do:
    - Write the operator guide and the service definitions that "Packaging" in
      `docs/05-release.md` lists, as `docs/subsystems/server.md` describes.
  - Accept:
    - Following the guide on a clean machine of each OS gives a running, TLS-only server.
  - Verify: follow the guide on Linux, macOS, and Windows (observe a running server that `psql`
    reaches over TLS)

**Gate (M12):** not passed.
- [ ] Access control holds.
  - Check: `cargo test -p hardshelldb --locked` (expect every test to pass, including `42501`
    and `28000` cases)
  - Evidence: none yet
- [ ] A backup under load restores and checks clean.
  - Check: `cargo test -p hardshelldb --locked backup` (expect it to pass)
  - Evidence: none yet

---

## M13 — Concurrent writers

**Goal:** Many transactions write at once, in the server and in the embedded library, and every
transaction stays serializable (ADR-0007, one writer first; ADR-0008, serializable only).

- [ ] **M13.1 — storage: decide the multi-writer design and its file format**
  - Depends: M9.7
  - Decide first: the multi-writer design, among the options that `docs/subsystems/storage.md`
    lists for M13, with what each needs from the file format.
  - Do:
    - Write a new ADR with the user's choice, the measurements from M9.7 that motivate it, and
      the changes to the file format, the WAL (ADR-0013), and the specs it affects.
  - Accept:
    - The user accepts the ADR, and the specs it names are updated to match.
  - Verify: `cargo xtask docs` (expect no problems)

- [ ] **M13.2 — storage: row versions and visibility**
  - Depends: M13.1
  - Do:
    - Build row versions and the visibility rules that M13.1's ADR chooses.
  - Accept:
    - A property test shows each snapshot seeing exactly the versions committed before it began.
  - Verify: `cargo test -p hardshell-storage --locked visibility` (expect every test to pass)

- [ ] **M13.3 — storage: concurrent write transactions and row locks**
  - Depends: M13.2
  - Do:
    - Replace the single writer lock with concurrent write transactions and row locks, as M13.1
      chooses.
  - Accept:
    - Two transactions that write different rows run at the same time, and two that write the
      same row are ordered by the lock.
    - The crash campaign passes with concurrent writers.
  - Verify: `cargo test -p hardshell-storage --locked concurrent`; `cargo xtask crash --iterations
    1000` (expect both to pass, with 0 crash failures)

- [ ] **M13.4 — storage: serializable snapshot isolation**
  - Depends: M13.3
  - Do:
    - Build serializable snapshot isolation (SSI), which detects the patterns of reads and
      writes that could make a result non-serializable and fails one transaction, as M13.1
      chooses.
  - Accept:
    - The write-skew examples from PostgreSQL's documentation fail one transaction with `40001`.
  - Verify: `cargo test -p hardshell-storage --locked ssi` (expect every test to pass)

- [ ] **M13.5 — storage: version cleanup**
  - Depends: M13.3
  - Do:
    - Build the cleanup of row versions that no snapshot can see, as M13.1 chooses.
  - Accept:
    - Under a steady update load, the file stops growing once old versions are cleaned up.
  - Verify: `cargo test -p hardshell-storage --locked cleanup` (expect every test to pass)

- [ ] **M13.6 — xtask: concurrency campaign with a history checker**
  - Depends: M13.4
  - Do:
    - Build `concurrency` in `docs/subsystems/xtask.md`: seeded concurrent workloads, recorded
      histories, and a checker that finds any history with no serial order.
  - Accept:
    - A fixture with a known anomaly is caught, and real runs find none.
  - Verify: `cargo xtask concurrency --runs 1000` (expect 0 violations); `cargo test -p xtask
    --locked concurrency` (expect the anomaly fixture to be caught)

- [ ] **M13.7 — bench: write scaling**
  - Depends: M13.4, M13.5
  - Do:
    - Add the `write/concurrent-n` benchmark in `docs/subsystems/bench.md`, and propose a
      write-scaling budget to the user with the measurements.
  - Accept:
    - The benchmark reports throughput for 1, 2, 4, and 8 writer threads on the reference
      machine, and the user decides the budget.
  - Verify: `cargo xtask bench write/concurrent` on the reference machine (expect the results
    to be recorded)

**Gate (M13):** not passed.
- [ ] Concurrent transactions stay serializable and crash-safe.
  - Check: `cargo xtask concurrency --runs 10000` (expect 0 violations); `cargo xtask crash
    --iterations 10000` (expect 0 failures)
  - Evidence: none yet

---

## M14 — 1.0: a frozen format, hardening, and release

**Goal:** hardshellDB 1.0: format version 1 is frozen, every check and campaign passes at length,
the API is reviewed, and a release candidate builds, installs, and runs on all six targets.

- [ ] **M14.1 — storage: file format v1 freeze**
  - Depends: M13.6
  - Do:
    - Review the file format against "The file format promise" in `docs/05-release.md`, write
      the format's full description into `docs/subsystems/storage.md`, and freeze it with an ADR.
  - Accept:
    - A file written now is kept as a test fixture, and a test opens it on every later change.
  - Verify: `cargo test -p hardshell-storage --locked format_v1` (expect it to pass)

- [ ] **M14.2 — storage: `CHECK DATABASE`**
  - Depends: M14.1
  - Do:
    - Build `CHECK DATABASE` in `docs/subsystems/storage.md`, over the tree checker and the
      catalog checks.
  - Accept:
    - Each kind of damage that the checker knows is reported, and a clean database reports none.
  - Verify: `cargo test -p hardshellite --locked check_database` (expect every test to pass)

- [ ] **M14.3 — api: `VACUUM` and the embedded backup API**
  - Depends: M14.1, M13.5
  - Do:
    - Build `VACUUM` and the backup API in `docs/subsystems/api.md`.
  - Accept:
    - `VACUUM` shrinks a file with free pages, and a backup taken during writes restores
      cleanly.
  - Verify: `cargo test -p hardshellite --locked vacuum`; `cargo test -p hardshellite --locked
    backup` (expect both to pass)

- [ ] **M14.4 — xtask: long fuzz and crash campaigns**
  - Depends: M14.1
  - Do:
    - Build `campaign` in `docs/subsystems/xtask.md`, run it and the concurrency campaign for
      24 hours, and fix what they find.
  - Accept:
    - A 24-hour run finds no failure, and each earlier failure's input is in its corpus.
  - Verify: `cargo xtask campaign --hours 24`; `cargo xtask concurrency --runs 1000000` (expect 0
    failures in each)

- [ ] **M14.5 — api: API review and stabilization**
  - Depends: M14.3
  - Do:
    - Review the public API of `hardshellite` against `.claude/rules/rust.md` and
      `docs/subsystems/api.md`, and fix what the review finds.
    - Decide with the user how to catch breaking API changes after 1.0 (a backlog item).
  - Accept:
    - Every public item is documented and follows the Rust API Guidelines, and the user approves
      the API for 1.0.
  - Verify: `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`; `cargo test --doc
    --workspace --locked` (expect both to pass)

- [ ] **M14.6 — release: release pipeline**
  - Note (from M0.11): `.github/workflows/release.yml` already publishes the crates to crates.io
    from a `v*` tag (ADR-0022); this task adds the binaries' archives and checksums to it.
  - Depends: M0.8, M12.6
  - Do:
    - Build the release workflow in "Packaging" and "Release checklist" in
      `docs/05-release.md`.
  - Accept:
    - A tag pushed by a person on a test fork builds archives and checksums for six targets.
  - Verify: the release workflow's run on the test fork (expect six archives and their
    checksums)

- [ ] **M14.7 — security: threat model review and security pass**
  - Depends: M14.4
  - Do:
    - Review `docs/threat-model.md` against the code, run the `security-sweep` skill, and fix or
      record each finding.
  - Accept:
    - Every threat has a defense that exists and is tested, or an accepted ADR that says why
      not.
  - Verify: `cargo --locked xtask ci` (expect every step `ok`); the review's findings, each
    closed or recorded

- [ ] **M14.8 — release: 1.0 release-candidate dry run**
  - Depends: M14.2, M14.5, M14.6, M14.7
  - Do:
    - Follow the release checklist in `docs/05-release.md` for a release candidate, without
      publishing it.
  - Accept:
    - Every step of the checklist passes, with every budget met on the reference machine.
  - Verify: each checklist step's command or observation, recorded in the gate below

**Gate (M14):** not passed.
- [ ] The release candidate builds and installs on six targets.
  - Check: install one archive per target and run `hardshell --version` and `hardshelldb
    --version` (observe each print the candidate's version)
  - Evidence: none yet
- [ ] The long campaigns are clean, and every budget holds.
  - Check: M14.4's commands (expect 0 failures); `cargo xtask bench` on the reference machine
    (expect every budget benchmark to pass)
  - Evidence: none yet

---

## Backlog (each needs a trigger or a decision)

| Item | Trigger / reason |
| :- | :- |
| Android and iOS: embedding on mobile, which ADR-0003 leaves out | An issue asks to embed hardshellDB in an Android or iOS app |
| WebAssembly: a `wasm32` build, which needs a storage backend for browsers | An issue asks for a `wasm32` build and says where its data would live |
| IANA time zone names, which ADR-0019 leaves out | M11.10's client tests show a driver sending a named `TimeZone` at startup |
| `JSONB`: a JSON column type with PostgreSQL's operators | An issue asks for JSON columns with a use case, or 1.0 ships |
| Triggers | An issue asks for them with a use case that constraints and foreign keys can't cover |
| Full-text search | An issue asks for it, or 1.0 ships |
| POSIX regular expressions: the `~` operators and the `regexp_` functions | `tidepool-regex` is published by the `jabbott-iii` account, or an issue asks for regular expressions |
| Line editing and history in the shell, which need raw terminal mode that std doesn't offer | Shell users report the missing editing in an issue |
| Hardware CRC-32C, which needs `unsafe` or a CPU baseline (ADR-0005) | A profile shows CRC-32C above 10% of a budget benchmark's time |
| Parallel execution inside one query | M9.7 misses a scan or aggregate budget that more threads would meet |
| Page compression | A database over 10 GiB is reported, with an issue asking for smaller files |
| Encryption at rest, which needs cryptography from outside the project | An issue asks for encrypted database files |
| Mutation testing, since `cargo-mutants` is third party | Coverage meets its floor and a first-party mutation tool exists, or the user approves one |
| A check for breaking API changes, since `cargo-semver-checks` is third party | M14.5 starts |
