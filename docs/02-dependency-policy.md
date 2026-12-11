# 02 — Dependency policy

The policy is `.claude/rules/dependencies.md`. It says what counts as a dependency, when a
package is first party, the order in which to look for a way to do a job, the only reasons a
third-party package can be allowed, and how to ask for one. This document doesn't repeat it. It
keeps what the rule leaves to the project: the decisions about each need, made so far.

In short, for this project (ADR-0004, first-party dependencies only):

- The **Platform** is Rust's toolchain from rustup, each OS's C linker, the three supported
  operating systems, and GitHub Actions from the `actions` and `github` organizations, pinned to
  full commit SHAs.
- The **Allowed publishers** are the crates.io user `jabbott-iii` and the GitHub account
  `jabbott-iii`. A crate from them still passes the rule's owner and source checks before use.
- Every other package is third party. None is approved; the rule's **Approved exceptions** list
  is "none".
- `cargo xtask deps` (M0.5) fails the full gate when the build can use a package that isn't a
  workspace crate or on its allowlist, `xtask/deps-allowlist.txt`, which holds only `nadir-core`
  0.4.

## Build-or-buy register

Each row is one need and how it is met: from the Platform, from an Allowed publisher, built here,
or left undecided until a named task. "Built here" is the default, as the rule's "Before you add
anything" says. A third-party row would also name its approval and its wrapping module.

| Need | Decision | Where | Record or task |
| :- | :- | :- | :- |
| File I/O, syncs, file locks, threads, sockets | Platform: Rust's standard library | `hardshell-os`, `hardshelldb` | ADR-0005, M1.1 |
| Hashing user data in hash joins and aggregates | Platform: std's keyed `RandomState` | `hardshell-exec` | ADR-0006, M7.1 |
| Seeded random numbers for tests and sampling | Allowed publisher: `nadir-core` 0.4 `Pcg32` | `hardshell_core::rng` | ADR-0004, M0.4 |
| Property-test harness | Allowed publisher: `nadir-core` 0.4 `testing` | `hardshell_core::testing` | ADR-0004, M0.4 |
| Command-line argument parsing | Allowed publisher: `nadir-core` 0.4 `cli::Args` | `hardshell_core::args` | ADR-0004, M0.4 |
| UTC timestamps for log lines | Allowed publisher: `nadir-core` 0.4's logger, which stamps each line itself | `hardshell_core::log::forward_to_nadir` | ADR-0004, M0.4 |
| UTC dates in benchmark baselines | Allowed publisher: `nadir-core` 0.4 `civil::DateTime` | `hardshell_core::time` | ADR-0004, M0.7 |
| UTC timestamps in file names | Allowed publisher: `nadir-core` 0.4 `civil::DateTime`, through the wrapper M0.7 built | `hardshell_core::time` | ADR-0004, M12.5 |
| Logging in library crates | Built here: a silent hook with an application callback | `hardshell_core::log` | ADR-0004, M0.4 |
| Logging in the shell and server | Allowed publisher: `nadir-core` 0.4's logger, installed as the hook's callback | `hardshell`, `hardshelldb` | ADR-0004, M8.2, M11.4 |
| Errors and SQLSTATE codes | Built here | `hardshell-core` | M0.2 |
| CRC-32C | Built here, in software (`nadir-core` has only CRC-32 IEEE) | `hardshell-core` | ADR-0014, M0.3 |
| Variable-length integers | Built here | `hardshell-core` | M0.3 |
| CSV reading and writing | Built here | `hardshell-core` | M8.1 |
| SQL lexer and parser | Built here | `hardshell-sql` | ADR-0016, M5 |
| `NUMERIC` arithmetic | Built here | `hardshell-types` | M4.2 |
| Date and time arithmetic | Built here | `hardshell-types` | ADR-0019, M4.3 |
| Benchmark harness | Built here | `hardshell-bench` | M0.7 |
| Checks of dependencies, layers, `unsafe` code, and license headers | Built here (`cargo-deny` is third party) | `xtask` | ADR-0004, M0.5 |
| Reading `cargo metadata` output (JSON) | Built here: `std` has no JSON reader | `xtask` | M0.5 |
| Fuzzer | Built here: a mutation fuzzer run by `cargo xtask fuzz-smoke` | `xtask` | M0.6 |
| SQL logic test runner | Built here | `hardshellite` tests | M6.7 |
| Coverage report | Undecided: rustc's `-C instrument-coverage` with rustup's `llvm-tools` component, if the user counts it as Platform | `xtask` | M0.10 |
| TLS and SCRAM-SHA-256 for the server | Undecided: homemade cryptography is ruled out, so M11.1 evaluates the options | `hardshelldb` | ADR-0010, M11.1 |
| POSIX regular expressions (`~` operators) | Undecided: `tidepool-regex` from the `jabbott-iii` account is planned but empty, and isn't published | — | Backlog in `docs/roadmap.md` |
| IANA time zone data | Undecided: the data would be copied from another project | — | ADR-0019, backlog |
| An async runtime | Not needed | — | ADR-0015 |
| Mutation testing and public-API break checks | Undecided: `cargo-mutants` and `cargo-semver-checks` are third party | — | Backlog |
| GitHub Actions: checkout and CodeQL | Platform: `actions/checkout` and `github/codeql-action`, pinned by SHA | `.github/workflows/` | — |
| Publishing the crates to crates.io | Platform: `cargo publish` with a crates.io API token, and the toolchain installed with rustup; no publishing or toolchain action | `.github/workflows/release.yml` | ADR-0022, M0.11 |

Add a row whenever a task decides how a need is met, in the same change as the decision.
