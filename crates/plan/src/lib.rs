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

//! `hardshell-plan` will turn a syntax tree into a plan the executor can run. It will bind every
//! name to a catalog object, give every expression a type, rewrite the query into a simpler
//! equivalent, and choose how to run it: which index to read, in what order to join tables, and
//! which join and aggregate methods to use.
//!
//! Its first code lands in M6.2. The design is in `docs/subsystems/plan.md` in the hardshellDB
//! repository.

#![forbid(unsafe_code)]
#![doc(test(attr(forbid(unsafe_code))))]

// The README's examples are compiled as doc tests too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
