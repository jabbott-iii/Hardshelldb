# Security policy

## Supported versions

hardshellDB has no releases yet. Until the first release,
only `main` is supported. From the first release on, this table lists the
supported versions (`docs/05-release.md`).

| Version | Supported |
| :- | :- |
| `main` | :white_check_mark: |
| Releases | None yet |

## Reporting a vulnerability

Report vulnerabilities privately, through GitHub's private vulnerability
reporting:

1. On the repository's **Security and quality** tab, select **Report a
   vulnerability**, or go to
   <https://github.com/jabbott-iii/hardshellDB/security/advisories/new>.
2. Fill in the form. Only you, the maintainer, and collaborators the
   maintainer adds can see it.

Do not report a vulnerability in a public issue, discussion, pull request
or commit message.

Include as much of this as you can:

- The commit (`git rev-parse HEAD`) or release version.
- The OS, its version, the CPU architecture and the filesystem.
- The input that triggers it: the SQL, a small database or WAL file, a CSV
  file, or a capture of wire messages, attached to the private report.
- What happens (panic, hang, memory growth, wrong result, lost data) and
  what you expected.
- The fuzz target and seed, if a fuzzer found it.

Test only on systems and data you own. Never test against someone else's
application, server, or database files.

## What to expect

- An acknowledgment within 7 days.
- An assessment within 30 days: whether it is a vulnerability, its
  severity, and a plan.
- Fixes land on `main` and reach users in the next release. The advisory
  is published when the fix is available, crediting you unless you prefer
  otherwise.
- The advisory is a GitHub security advisory, and GitHub can give it a
  Common Vulnerabilities and Exposures (CVE) ID, so tools that scan for
  known vulnerabilities can find it.

## Scope

hardshellDB treats these as hostile input, and a failure to handle them
safely is a vulnerability:

- **SQL text** passed to the engine, including from an application's users.
- **Database and WAL files**, including files from other people or damaged
  ones. Opening one must not crash, hang, exhaust memory, or write outside
  the database's own files.
- **CSV input** to the shell's import, and to the server's `COPY` (from
  M11).
- **Wire-protocol messages** to `hardshelldb` (from M11), before and after
  authentication.

In scope:

- A panic, hang, stack overflow, or unbounded memory or disk use caused by
  any of the inputs above.
- Lost or corrupted committed data after a process crash or power loss, on
  a supported OS and filesystem, with `durability = Full`
  (`docs/03-platforms.md`).
- A query returning another transaction's uncommitted data.
- Reading or writing files other than the database's own through SQL.
- Authentication or authorization bypass in `hardshelldb` (from M11).

Out of scope:

- Storage devices or virtual machines that acknowledge flushes they did
  not perform.
- Network filesystems, cloud-synced folders and the other unsupported
  setups in `docs/03-platforms.md`.
- Data lost with `durability = Relaxed`, which trades recent commits for
  speed by design (it must still never corrupt).
- Several processes opening one file by bypassing the engine's lock.
- Denial of service by an application that legitimately runs expensive SQL
  without `statement_timeout` or `work_mem` limits.
- A vulnerability in Rust's standard library or toolchain, which goes to
  the [Rust security policy](https://www.rust-lang.org/policies/security).

The threat model is in [`docs/threat-model.md`](docs/threat-model.md);
roadmap task M14.7 reviews it against the code before 1.0.

## How the code is kept safe

- No third-party crates: only the workspace's own and `nadir-core`, which
  has no dependencies of its own (ADR-0004,
  `docs/02-dependency-policy.md`).
- No `unsafe` code in any crate, tests included (ADR-0005).
- Every page and WAL frame will carry a CRC-32C checksum (ADR-0014).
  M1.4 adds it to the page format, and M2.1 to the WAL frame format.
- Each parser and decoder gets a fuzz target for `cargo xtask fuzz-smoke`.
  CI runs them on every change from M0.8, the task that adds the CI
  workflow. Crash campaigns under a fault-injecting file system arrive in
  M2.6 (`docs/04-quality.md`).
- CI actions are pinned by commit SHA, and each workflow gives its token no
  permissions by default, granting each job only what it needs.
