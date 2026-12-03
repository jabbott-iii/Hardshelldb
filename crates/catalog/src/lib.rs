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

//! `hardshell-catalog` will keep the database's description of itself: which schemas, tables,
//! columns, indexes, constraints, views, and sequences exist, and, in the server, which roles and
//! databases exist. It will store that description in system tables inside the database file, so a
//! schema change commits or rolls back with the transaction that made it.
//!
//! Its first code lands in M6.1. The design is in `docs/subsystems/catalog.md` in the hardshellDB
//! repository.

#![forbid(unsafe_code)]
#![doc(test(attr(forbid(unsafe_code))))]

// The README's examples are compiled as doc tests too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
