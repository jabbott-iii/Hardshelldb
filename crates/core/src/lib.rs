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

//! `hardshell-core` holds the small pieces that every other hardshellDB crate needs. Today that
//! is the SQLSTATE codes (PostgreSQL's five-character error codes) and the trait every error in
//! the workspace implements to report one.
//!
//! It is layer 0 of the workspace, so it depends on nothing but `std`, and every other crate may
//! depend on it. Applications don't use it directly; they reach its types through `hardshellite`,
//! the embedded library. The design is in `docs/subsystems/core.md` in the hardshellDB
//! repository, which also plans what comes next: the CRC-32C checksum and variable-length
//! integers in M0.3, and the logging hook and the wrappers over `nadir-core` in M0.4.
//!
//! # The parts
//!
//! - [`SqlState`]: a SQLSTATE code, with one constant for each code hardshellDB reports, such
//!   as [`SqlState::DATA_CORRUPTED`].
//! - [`SqlError`]: the trait every error enum in the workspace implements, and the rules those
//!   enums follow: one lowercase line, the original error kept as the source, and a SQLSTATE for
//!   every variant.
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

mod sqlstate;

pub use sqlstate::{SqlError, SqlState};

// The README's examples are compiled as doc tests too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
