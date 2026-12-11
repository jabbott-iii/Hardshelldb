// Copyright 2026 Joseph Anthony Abbott III
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! `hardshell-core` holds the small pieces that every other hardshellDB crate needs: the SQLSTATE
//! codes (PostgreSQL's five-character error codes) and the trait every error in the workspace
//! implements to report one, the CRC-32C checksum that guards pages on disk, the
//! variable-length integers that pages use for lengths and counts, the logging hook that library
//! crates report through, seeded random numbers, property tests, argument parsing, and UTC
//! dates.
//!
//! It is layer 0 of the workspace: it depends on nothing but `std` and `nadir-core`, and every
//! other crate may depend on it. `nadir-core` appears only here, behind the modules [`rng`],
//! [`testing`], [`args`], [`log`], and [`time`], so the rest of the workspace never names one of
//! its types. Applications don't use this crate directly; they reach its types through
//! `hardshellite`, the embedded library. The design is in `docs/subsystems/core.md` in the
//! hardshellDB repository.
//!
//! # The parts
//!
//! - Errors:
//!   - [`SqlState`]: a SQLSTATE code, with one constant for each code hardshellDB reports, such
//!     as [`SqlState::DATA_CORRUPTED`].
//!   - [`SqlError`]: the trait every error enum in the workspace implements, and the rules those
//!     enums follow: one lowercase line, the original error kept as the source, and a SQLSTATE
//!     for every variant.
//! - Formats on disk, which never change once a file uses them:
//!   - [`crc32c()`] and [`Crc32c`]: the CRC-32C of a slice, or of data that arrives in pieces.
//!   - [`varint`]: variable-length integers, with a strict decoder that rejects every byte string
//!     that isn't the one encoding of a value, without panicking.
//! - Diagnostics:
//!   - [`log`]: the macros that library crates log through, silent until the application
//!     installs a [`log::Sink`].
//! - For tests and tools:
//!   - [`rng::Pcg32`]: random numbers that a seed replays exactly on every OS. Never for secrets.
//!   - [`testing::check`]: property tests that report the seed of a failure, so it can be
//!     replayed.
//!   - [`args::Args`]: command-line parsing for the shell, the server, and `xtask`.
//!   - [`time::UtcDateTime`]: the UTC date, such as the day a benchmark baseline was saved.
//!
//! # Example
//!
//! A caller that gets an error from any hardshellDB crate can tell what went wrong by its code:
//!
//! ```
//! use hardshell_core::{SqlError, SqlState};
//!
//! fn should_retry(err: &dyn SqlError) -> bool {
//!     err.sqlstate() == SqlState::SERIALIZATION_FAILURE
//! }
//! # #[derive(Debug)]
//! # struct Conflict;
//! # impl std::fmt::Display for Conflict {
//! #     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
//! #         f.write_str("could not serialize access")
//! #     }
//! # }
//! # impl std::error::Error for Conflict {}
//! # impl SqlError for Conflict {
//! #     fn sqlstate(&self) -> SqlState {
//! #         SqlState::SERIALIZATION_FAILURE
//! #     }
//! # }
//! # assert!(should_retry(&Conflict));
//! ```
//!
//! Match errors by their code, never by their message text, which may change.

#![forbid(unsafe_code)]
#![doc(test(attr(forbid(unsafe_code))))]

pub mod args;
mod crc32c;
pub mod log;
pub mod rng;
mod sqlstate;
pub mod testing;
pub mod time;
pub mod varint;

pub use crc32c::{Crc32c, crc32c};
pub use sqlstate::{SqlError, SqlState};

// The README's examples are compiled as doc tests too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
