# 05 — Release

This document describes how hardshellDB will be built for release, how versions are numbered,
what each version promises about the file format and the API, how releases are packaged, and the
checklist each release follows. M14.6 builds the release pipeline, and M14.8 runs the first
release candidate.

## Build profiles

M0.1 sets the profiles in the workspace's `Cargo.toml`, and M0.7 measures what each choice costs.

| Profile | Used for | Settings |
| :- | :- | :- |
| `dev` | Everyday builds and tests | Cargo's defaults: debug assertions and overflow checks on |
| `release` | Shipped libraries and binaries | `opt-level = 3`, `overflow-checks = true` (ADR-0006), `codegen-units = 1`, and `lto = "thin"`; panics unwind |
| `xtask` | `cargo xtask` and the fuzz targets it builds | Optimized like `release`, with debug assertions and overflow checks on, so a fuzz run tries more inputs and still catches bugs |

Panics unwind, so a panic in one server connection's thread ends that connection, not the
server. `subsystems/server.md` describes how the server contains one.

## Versions

- Versions follow Semantic Versioning. All workspace crates share one version, set in
  `[workspace.package]`.
- Before 1.0, versions are `0.y.z`, and any release may change the API, the SQL surface, or the
  file format. The changelog says which.
- From 1.0, a breaking change to the `hardshellite` API, the file format, or supported SQL
  behavior needs a new major version and an ADR, as `.claude/rules/commits.md` defines a
  breaking change.
- The minimum supported Rust version (MSRV) is 1.100, set as `rust-version` in
  `[workspace.package]`, and `rust-toolchain.toml` pins 1.100.1 for every build (chosen in M0.1
  on 2026-12-02). Raising the MSRV is a change of its own, noted in the changelog.

## The file format promise

- Before M14.1, the file format may change in any commit, and nothing reads an older format. M13
  may change it for concurrent writers (ADR-0007, one writer first).
- M14.1 freezes format version 1. From then on, every 1.x release opens every file that any 1.x
  release wrote, and writes files that every later 1.x release opens.
- The file header records the format version and the page size (ADR-0012). A file with an
  unknown version fails to open with SQLSTATE `XX001` (`data_corrupted`) or a clearer code that
  M14.1 chooses, and is never modified.
- A server database file has the same format as an embedded file (ADR-0021).

## Packaging

- **Crates:** `hardshellite` and every library crate it depends on are published to crates.io,
  because a published crate can only depend on published crates. Each has a README, as
  `.claude/rules/rust.md` describes.
- **Binaries:** `hardshell` and `hardshelldb` are built for the six targets in
  `docs/03-platforms.md` and attached to a GitHub release as archives, each with a SHA-256
  checksum file. M14.6 adds build provenance attestations, which show that GitHub Actions built
  each archive from a given commit, if the actions that make them come from the `actions`
  organization (`.claude/rules/dependencies.md`).
- **Server packaging:** M12.6 adds what an operator needs: an example `hardshelldb.conf`, service
  definitions for systemd on Linux and launchd on macOS, and a Windows service guide.

## Crash reports and telemetry

hardshellDB sends nothing over the network on its own: no telemetry and no crash uploads. The
shell and the server log through `nadir-core`'s logger to stderr or rotating files (ADR-0004);
a crash report is whatever a user attaches to a bug report, as `SECURITY.md` describes.

## Release checklist

M14.6 turns this list into the release workflow; until then it is the plan.

1. Every milestone gate up to the release is passed, with its evidence in `docs/roadmap.md`.
2. `cargo --locked xtask ci` passes on all six targets for the release commit.
3. The long fuzz and crash campaigns (M14.4) passed on the release commit or one with the same
   storage and parser code.
4. Every budget in `docs/00-overview.md` holds on the reference machine (M9.7).
5. The changelog lists every change since the last release, with breaking changes and their
   ADRs first.
6. `cargo package --list` for each published crate shows its README and license, and nothing
   private or generated.
7. A person reviews and pushes the version tag; agents never tag or push
   (`.claude/rules/commits.md`).
8. The release workflow builds the archives and checksums, and a person checks one archive per
   OS by installing it.
9. `SECURITY.md` lists the new version as supported.
