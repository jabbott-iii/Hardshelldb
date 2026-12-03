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

//! `hardshell-wire` will decode and encode the messages of version 3.0 of PostgreSQL's
//! frontend/backend protocol: the bytes that `psql` and PostgreSQL drivers exchange with a server.
//! It will read from and write to byte buffers, never from a socket, so it can be tested and fuzzed
//! without a network.
//!
//! Its first code lands in M11.2. The design is in `docs/subsystems/wire.md` in the hardshellDB
//! repository.

#![forbid(unsafe_code)]
#![doc(test(attr(forbid(unsafe_code))))]

// The README's examples are compiled as doc tests too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
