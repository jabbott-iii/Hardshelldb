# 05 — Release

This document describes how hardshellDB will be built for release, how versions are numbered,
what each version promises about the file format and the API, how releases are packaged and
published, and the checklist each release follows. `.github/workflows/release.yml` publishes the
crates to crates.io from a version tag (ADR-0022, which reserves the crate names at 0.1.0). M14.6
adds the binaries to that workflow, and M14.8 runs the first release candidate.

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

- **Crates:** every package except `xtask` is published to crates.io at every version, starting
  with 0.1.0, whose crates hold no code and reserve the names (ADR-0022). Applications use
  `hardshellite`; the library crates beneath it are published too, because a published crate can
  depend only on published crates. Each crate has its own README and a copy of `LICENSE`, as
  `.claude/rules/rust.md` describes. "Publishing the crates" below says how.
- **Binaries:** `hardshell` and `hardshelldb` are built for the six targets in
  `docs/03-platforms.md` and attached to a GitHub release as archives, each with a SHA-256
  checksum file. M14.6 adds build provenance attestations, which show that GitHub Actions built
  each archive from a given commit, if the actions that make them come from the `actions`
  organization (`.claude/rules/dependencies.md`).
- **Server packaging:** M12.6 adds what an operator needs: an example `hardshelldb.conf`, service
  definitions for systemd on Linux and launchd on macOS, and a Windows service guide.

## Publishing the crates (`.github/workflows/release.yml`, ADR-0022)

A pushed tag `v<version>` publishes every package except `xtask` to crates.io at that version: 14
crates. `xtask` has `publish = false`, because it is the project's own tool, and the name `xtask`
on crates.io belongs to someone else.

### Making a release

1. If the release needs a new version, raise `version` in `[workspace.package]` in the root
   `Cargo.toml`, and commit the updated `Cargo.lock` with it. Merge the change to `main`.
2. Check out that commit of `main`, then tag it and push the tag:

   ```bash
   make release VERSION=v0.1.0
   ```

   The root `Makefile` first checks what the workflow's gate will, because the tag ruleset keeps
   a pushed tag from being moved or deleted: that `VERSION` is `v` plus `HEAD`'s workspace
   version, and that `HEAD` is on the remote's `main`. `DRY_RUN=1` runs only the checks and prints
   the tag and the push; `REMOTE=` names a remote other than `origin`. Without `make`, it is:

   ```bash
   git tag -a v0.1.0 -m "hardshellDB 0.1.0"
   git push origin v0.1.0
   ```

Only a maintainer pushes a release tag; agents never tag or push (`.claude/rules/commits.md`).
One release runs at a time: a second tag's run waits until the first one finishes.

### The workflow

1. **`gate`** stops the run unless the tag is `v` plus `[workspace.package]`'s version, its commit
   is on `main`, and `cargo fmt --all --check`, Clippy with `-D warnings`, and
   `cargo test --workspace --locked` pass. No CI workflow runs the tests until M0.8, so the gate
   runs them itself.
2. **`crates`**, in the `crates-io` environment, runs `cargo publish --workspace --locked` with
   the `CARGO_REGISTRY_TOKEN` secret. Cargo packages and builds every crate from its package
   before it uploads any, then publishes them in the order of their dependencies. A crate whose
   version crates.io already has is left out, so a failed run can be re-run. crates.io takes 5
   new crates at once, then one every 10 minutes: an attempt that it stops with HTTP status 429
   (too many requests) waits 10 minutes and tries again, up to 15 times. The first release, of 14
   new crates, takes about 90 minutes. Later releases publish new versions of existing crates,
   which crates.io takes 30 at a time.

Re-run the failed job once its cause is fixed. crates.io never takes a version back: a broken
release is mended by the next version, and `cargo yank` keeps new projects from resolving to it.

### Setting it up, once

A maintainer does this in the repository's and crates.io's settings, before the first
`make release`. The repository holds no secret, and the workflow names only this one:

| Secret | Environment | What it is |
| :- | :- | :- |
| `CARGO_REGISTRY_TOKEN` | `crates-io` | A crates.io API token with the scopes `publish-new` and `publish-update` |

1. **The environment** (the repository's **Settings** → **Environments**): create `crates-io`.
   Under **Deployment branches and tags**, allow only tags that match `v*`. A required reviewer
   makes each release wait for approval before anything is published.
2. **Who may tag** (**Settings** → **Rules** → **Rulesets**): a tag ruleset for `v*` that lets
   only the maintainer create tags, and blocks updating and deleting them. The gate checks the
   tag's version and `main`, but it runs as part of the tagged commit's own workflow, so anyone
   who can push a `v*` tag can reach the environment's secret.
3. **The crates.io token** (crates.io's **Account Settings** → **API Tokens**): the scopes
   `publish-new` and `publish-update`, the crates limited to the pattern `hardshell*`, which
   matches all 14 names, and an expiry date. Store it as `CARGO_REGISTRY_TOKEN` in `crates-io`.
   Once all 14 crates exist, crates.io's trusted publishing, which gives a CI job a short-lived
   token instead, could replace it. Its GitHub action is third party, so that change needs the
   user's approval or a token exchange written here (ADR-0022).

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
7. A person reviews the release commit and pushes its version tag with `make release`; agents
   never tag or push (`.claude/rules/commits.md`).
8. The release workflow builds the archives and checksums, and a person checks one archive per
   OS by installing it.
9. `SECURITY.md` lists the new version as supported.
