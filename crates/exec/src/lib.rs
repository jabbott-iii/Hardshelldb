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

//! `hardshell-exec` will run the plans that `hardshell-plan` chooses. It will build a tree of
//! operators from a plan, pull rows through it in batches, evaluate expressions and functions,
//! apply inserts, updates, and deletes with their constraints, and stop each statement that goes
//! over its memory or time limit.
//!
//! Its first code lands in M6.3. The design is in `docs/subsystems/exec.md` in the hardshellDB
//! repository.

#![forbid(unsafe_code)]
#![doc(test(attr(forbid(unsafe_code))))]

// The README's examples are compiled as doc tests too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
