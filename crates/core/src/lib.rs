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

//! `hardshell-core` will hold the small pieces that every other hardshellDB crate needs: the error
//! conventions and SQLSTATE codes (PostgreSQL's five-character error codes), the CRC-32C checksum,
//! variable-length integers, a logging hook that stays silent until an application installs a
//! callback, and wrappers over `nadir-core` for random numbers, property tests, argument parsing,
//! and timestamps. It is layer 0 of the workspace, so it depends on nothing but `std` and
//! `nadir-core`.
//!
//! Its first code lands in M0.2. The design is in `docs/subsystems/core.md` in the hardshellDB
//! repository.

#![forbid(unsafe_code)]
#![doc(test(attr(forbid(unsafe_code))))]

// The README's examples are compiled as doc tests too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
