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

//! `hardshell-os` will be the only hardshellDB crate that touches the operating system's files and
//! clocks. It will define the `Vfs` interface (a virtual file system: the file operations the
//! engine needs, and nothing else) and the `Clock` interface, each with a real implementation over
//! Rust's standard library and, behind a `testing` feature, fakes that tests use in their place.
//!
//! Its first code lands in M1.1. The design is in `docs/subsystems/os.md` in the hardshellDB
//! repository.

#![forbid(unsafe_code)]
#![doc(test(attr(forbid(unsafe_code))))]

// The README's examples are compiled as doc tests too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
