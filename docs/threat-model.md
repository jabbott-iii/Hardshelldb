# Threat model

This document lists what hardshellDB protects, who and what it treats as untrusted, where those
untrusted inputs enter, and how each threat is met, with the task that builds each defense. It is
the design's first threat model; M14.7 reviews it against the code before 1.0. How to report a
vulnerability, and what is in and out of scope for reports, is in `SECURITY.md`.

## What it protects

| Asset | Why it matters |
| :- | :- |
| Committed data | Losing or corrupting it is the worst failure a database can have |
| The confidentiality of data | A user or role must not read data it has no right to, including other transactions' uncommitted changes |
| The host's files | SQL must not read or write files other than the database's own, except through privileges granted for that purpose |
| Availability | One bad input or one client must not crash, hang, or exhaust the process |
| Server credentials | Password verifiers and TLS private keys must not leak (M11.9) |
| The crates on crates.io | Users who add a `hardshell*` crate must get the code this repository published, from a tag the maintainer pushed |

## Who and what is untrusted

- **The users of an application** that embeds `hardshellite` and passes their text into SQL.
  Applications should use parameters (`$1`), but the engine must stay safe even when they don't.
- **Anyone who supplies a database or WAL file**: a file downloaded, received from another
  person, or damaged by a failing disk.
- **Anyone who supplies a CSV file** for the shell's import (M8.4) or the server's `COPY`
  (M11.7).
- **Network clients of `hardshelldb`**, before they authenticate, and after, up to the
  privileges of their role.
- **Local users of the same machine**, who may try to read the database files or the server's
  credentials.

Trusted: the application that embeds the library (it already runs with the same rights as the
engine), the operator who writes `hardshelldb.conf`, the OS, the Rust toolchain, and `nadir-core`
(ADR-0004, first-party dependencies only).

## Where untrusted input enters

| Entry point | Parsed by | Limits | Fuzz target |
| :- | :- | :- | :- |
| SQL text | `hardshell-sql` lexer and parser | `max_statement_length`, `max_nesting_depth` (ADR-0016) | `sql` (M5.5) |
| Text input of values, such as `'2026-13-45'::date` | `hardshell-types` | Length and range checks per type | `value-text` (M4.4) |
| Database file header and pages | `hardshell-storage`, `hardshell-btree` | Checksums, page-number bounds, tree depth, cycle detection | `db-open` (M1.4), `btree-open` (M3.5) |
| WAL file | `hardshell-storage` recovery | Checksums and salts on every frame; replay stops at the first invalid frame | `wal-recover` (M2.5) |
| Variable-length integers inside pages | `hardshell_core::varint` | At most `varint::MAX_LEN` (10) bytes per value, never past the end of the input | `varint` (M0.6) |
| Encoded rows | `hardshell-types` | Column counts and lengths checked against the page | `row-decode` (M4.6) |
| CSV | `hardshell-core` CSV codec | Field and record size limits | `csv` (M8.1) |
| Wire-protocol messages | `hardshell-wire` | A length limit for every message type, checked before allocating | `wire` (M11.2) |
| `hardshelldb.conf` | `hardshelldb` | Line and value length limits | `config` (M11.3) |

## Threats and defenses

| Threat | Defense | Task |
| :- | :- | :- |
| Crafted input causes memory corruption | No `unsafe` code in any crate, checked by `cargo xtask unsafe-audit` (ADR-0005) | M0.5 |
| Crafted input causes a panic, which ends a statement or a connection | No indexing, `unwrap`, or unchecked arithmetic on input-derived values; every parser fuzzed | M0.6 onward |
| Deep nesting overflows the stack, which aborts the whole process | Depth limits in the parser, the binder, and any recursive walk; `54001` | M5.2, M6.2 |
| A claimed length makes the engine allocate gigabytes | Every size is checked against a limit and the remaining input before allocating | Each parser's task |
| A cycle in a damaged file makes a loop run forever | Every loop that follows page links is bounded by the file's page count | M1.6, M3.5 |
| A damaged page spreads wrong data | CRC-32C verified on every page read from disk; `XX001` (ADR-0014) | M1.4 |
| A crash or power loss loses committed data | WAL with sync before commit returns, checkpoint-only main file, crash campaigns (ADR-0013) | M2 |
| A failed sync is retried and reports lost data as saved | A failed sync poisons the handle (ADR-0014) | M2.5 |
| A second process corrupts a file by writing at the same time | Exclusive file lock; `55P03` (ADR-0011) | M1.1 |
| An expensive query exhausts memory or runs forever | `work_mem` per operation, spilling, `statement_timeout`, cancellation (ADR-0006) | M6.5, M9.4, M11.8 |
| Values chosen to collide flood a hash table | Keyed `RandomState` for hash joins and aggregates (ADR-0006) | M7.1, M7.2 |
| SQL reads or writes host files | No SQL feature names a file except server-side `COPY` to or from a file, which needs a privilege | M11.7, M12.2 |
| A reader sees uncommitted data | Snapshots fixed at the WAL position when the transaction starts (ADR-0007) | M2.2 |
| A network attacker reads or alters traffic | TLS, as M11.1 decides (ADR-0010) | M11.9 |
| A client guesses or replays a password | SCRAM-SHA-256, which never sends the password; failures return `28P01` without saying whether the role exists | M11.9 |
| Too many connections exhaust threads | `max_connections`; `53300` (ADR-0015) | M11.4 |
| A role reads or changes data without a privilege | Privilege checks in the planner; `42501` | M12.2 |
| A client connects from an address it shouldn't | Connection rules by role, database, and address | M12.3 |
| A local user reads database files or keys | The server creates its data directory and files readable only by its own OS user; M12.6 documents the permissions | M11.3, M12.6 |
| A compromised dependency ships malicious code | No third-party crates; `cargo xtask deps`; actions pinned by SHA (ADR-0004) | M0.5, M0.8 |
| A known vulnerability goes unnoticed in the code | CodeQL code scanning with the `security-extended` queries on every change | `.github/workflows/codeql.yml` |
| A stolen crates.io token, or a tag pushed by someone else, publishes a malicious version | The token is limited to publishing `hardshell*` crates, and only jobs that run for a `v*` tag can read it; a tag ruleset lets only the maintainer create `v*` tags and blocks moving or deleting them (ADR-0022, "Publishing the crates" in `docs/05-release.md`) | M0.11 |

## Out of scope

`SECURITY.md` lists what is out of scope for vulnerability reports, such as storage devices that
acknowledge flushes they didn't perform, unsupported file systems, and data lost with
`durability = Relaxed`. The same limits apply to this model.

## Open questions

- Which TLS and SCRAM-SHA-256 implementation the server uses, and how it is kept up to date
  (M11.1).
- Whether database files need encryption at rest, which would need cryptography from outside the
  project (a backlog item in `docs/roadmap.md`).
