# Contributing to hardshellDB

hardshellDB is built one roadmap task at a time. It holds other people's
data, so the bar for changes to storage, durability and SQL semantics is
high: every change comes with the tests that prove it, and nothing is
claimed that was not run.

The commands below arrive with the roadmap tasks named beside them.
`AGENTS.md` and the "Status" section of `README.md` say what exists.

## Contribution workflow

1. Find the work in [`docs/roadmap.md`](docs/roadmap.md). The next task is
   the first unchecked one whose `Depends` are all checked. For anything
   not on the roadmap, open an issue first: new SQL surface, new
   dependencies and format changes need a decision before code.
2. Read the docs that [`AGENTS.md`](AGENTS.md) → "Read before working"
   lists for the crates you will touch, and any ADR the task relies on in
   [`docs/decisions.md`](docs/decisions.md). A `Proposed` ADR must be
   accepted before code depends on it.
3. Make the smallest complete change that meets the task's acceptance
   criteria.
4. Run the task's `Verify` commands and `cargo --locked xtask ci`.
5. Open a pull request that says which task it completes, what you ran and
   what you could not run (for example a check that needs another OS). The
   pull request template asks for each of these.

## Ground rules

These are summarized from `AGENTS.md`, which is authoritative.

- **First-party crates only.** The build holds the workspace's crates and
  `nadir-core`, from the same author; no third-party crate is approved
  (ADR-0004, [`docs/02-dependency-policy.md`](docs/02-dependency-policy.md)).
  If you think one is needed, open an issue with the evaluation the policy
  describes.
- **One-way layering.** A crate depends only on the crates its row in the
  dependency matrix allows ([`docs/01-architecture.md`](docs/01-architecture.md)).
- **No `unsafe`.** Every crate forbids it, tests included, and no
  exception is planned (ADR-0005).
- **Durability first.** The main file changes only by checkpoint; commits
  are acknowledged only after their sync; a failed sync is never retried.
  Storage changes run the crash campaign.
- **Hostile input never panics.** SQL text, database files, CSV and wire
  messages are parsed with bounds and limits, and fuzzed.
- **PostgreSQL semantics** for supported SQL, with SQLSTATE codes;
  everything else is rejected with `0A000`
  ([`docs/sql-reference.md`](docs/sql-reference.md)).
- **Honest verification.** Say what you ran, with results, and what you did
  not run.

## Development setup

You need [rustup](https://rustup.rs). `rust-toolchain.toml` pins the
toolchain, Rust 1.100.1, and rustup installs it the first time you run
`cargo` in the repository. No system packages are needed: the engine uses
Rust's standard library and `nadir-core`, which Cargo downloads.

| System | You need |
| :- | :- |
| Linux | A C linker (`cc`), as for any Rust project |
| macOS | The Xcode command-line tools |
| Windows | The MSVC build tools and the Windows SDK |
| Optional, from M9.6 | `psql` and a PostgreSQL server, for `cargo xtask diff-pg` |

## Commands

| Command | What it does | From |
| :- | :- | :- |
| `cargo --locked xtask ci` | The full gate for a pull request: rustfmt, Clippy, the tests, the API docs, and the project checks | M0.5 |
| `cargo xtask fuzz-smoke --secs 60 [--target T]` | Mutation fuzzing of the parsers and decoders | M0.6 |
| `cargo xtask bench [filter]` | Benchmarks against the stored baseline and the budgets | M0.7 |
| `cargo xtask docs` | Checks the roadmap, the decision log, and the feature list | M0.9 |
| `cargo xtask coverage` | Line and branch coverage | M0.10 |
| `cargo xtask crash --iterations N` | Crash campaigns under the fault-injecting file system | M2.6 |
| `cargo test -p hardshellite --test slt` | SQL logic tests in `tests/slt/` | M6.7 |

Run the full gate with `--locked`, so Cargo builds from `Cargo.lock` as
committed instead of updating it first:

```bash
cargo --locked xtask ci
```

A passing run ends with a table that lists each step (`fmt`, `clippy`,
`test`, `doc`, `deps`, `layers`, `unsafe-audit`, `headers`,
`release-no-testing`, and, from M0.9, `docs`) with the result `ok`.

[`docs/04-quality.md`](docs/04-quality.md) describes each harness and the
CI jobs, and [`docs/subsystems/xtask.md`](docs/subsystems/xtask.md) each
command.

## Coding conventions

- Rust edition 2024, the pinned stable toolchain.
- Each crate has its own error enum; every error maps to a SQLSTATE code.
- No `unwrap()` in library code; `expect("why")` only for true invariants.
- No printing from library crates; log through the `hardshell_core::log`
  hook, which stays silent until the application installs a callback.
- Every `pub` item has a doc comment.
- Every source file starts with the Apache-2.0 header from `LICENSE`'s
  appendix (ADR-0020).

## Tests

- Unit tests beside the code; integration tests in each crate's `tests/`.
- SQL behavior in `tests/slt/<area>/<feature>.slt`, matched by SQLSTATE
  codes, never message text.
- A new parser or decoder registers a fuzz target in
  `xtask/src/fuzz_targets.rs`, with seeds in `fuzz/corpus/<target>/`.
- A storage change answers the "Storage changes" checklist in "Review
  checklists" in `docs/04-quality.md`.

## Documentation

Each kind of change updates these documents, in the same change:

| Change | Update |
| :- | :- |
| Behavior or design | The crate's spec in `docs/subsystems/` |
| SQL | `docs/sql-reference.md`, and the parser's spec |
| A decision made or changed | `docs/decisions.md`: a new ADR, and every document that states the old decision |
| A roadmap task done | Its box in `docs/roadmap.md`, its feature in `docs/features.jsonc`, the status paragraph at the top of `AGENTS.md`, and the "Status" section of `README.md`, so they all agree |
| A new command, module, or rule | The agent guide: the "Read before working" table, the workspace map, and the commands in `AGENTS.md`, and the tables in `CLAUDE.md` |
| A check or the workflow | This guide, `docs/04-quality.md`, and the issue and pull request templates |
| A new input from outside the program, or a trust boundary | `docs/threat-model.md` |
| How the engine uses an OS | `docs/03-platforms.md` |
| A dependency, or how a need is met | The register in `docs/02-dependency-policy.md` |

Tick a roadmap task only when its acceptance criteria are met and its
verification commands passed.

[`.claude/rules/writing.md`](.claude/rules/writing.md) says how to write
docs, READMEs, and Rust doc comments: for a student and a senior engineer
at once, explaining each term a student might not know, and in American
English. [`.claude/rules/roadmap-and-docs.md`](.claude/rules/roadmap-and-docs.md)
says how the roadmap, the ADRs, and the specs are kept.

## Commits and pull requests

- One roadmap task (or one issue) per pull request.
- One logical change per commit.
- Commit messages follow
  [Conventional Commits](https://www.conventionalcommits.org/):
  `type(scope): summary` in the imperative, with the roadmap task's ID at
  the end when there is one
  (`feat(storage): add the buffer pool and pager (M1.5)`), a blank line,
  then what changed and why.
  [`.claude/rules/commits.md`](.claude/rules/commits.md) lists the types
  and scopes.
- Dependency upgrades, toolchain bumps and format changes are their own
  pull requests.
- The pull request template holds the definition-of-done checklist from
  `AGENTS.md`. Fill in what you ran, with its results, and what you could
  not run.
- `cargo --locked xtask ci` must pass, and CodeQL code scanning runs on
  every pull request. From M0.8, the task that adds the CI workflow, CI
  also runs the gate on Linux, macOS and Windows.
- `CODEOWNERS` asks the maintainer to review every pull request.

## Coding agents

Agents follow [`AGENTS.md`](AGENTS.md). Claude Code also loads
[`CLAUDE.md`](CLAUDE.md), the rules in `.claude/rules/`, and the project
skills in `.claude/skills/`, which `CLAUDE.md` lists. Several of them are
copies from [Doctrina](https://github.com/jabbott-iii/Doctrina), a shared
library of rules and skills. Agents stage and commit only when the person
working with them asks, and never push, rebase, merge, or tag, so a human
reviews every change before it reaches GitHub.

## Bugs and feature requests

Open an issue from a form under **Issues** → **New issue**: the bug report,
or the feature request for anything not on the roadmap.

Ask questions in [Discussions](https://github.com/jabbott-iii/hardshellDB/discussions),
which the **New issue** chooser also links to.

## Security issues

Do not open a public issue for a vulnerability. Follow
[`SECURITY.md`](SECURITY.md).

## License

By contributing, you agree that your contributions are licensed under the
Apache License 2.0, as stated in section 5 of [`LICENSE`](LICENSE).
