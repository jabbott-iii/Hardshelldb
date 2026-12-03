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

//! `xtask` will be hardshellDB's own build tool, run as `cargo xtask <command>` through the alias
//! in `.cargo/config.toml`. It will hold the full gate that a change must pass, the checks of the
//! project's own rules, the fuzzer, the crash and concurrency campaigns, and coverage.
//!
//! Until M0.5 builds its first checks, the binary does nothing. The design is in
//! `docs/subsystems/xtask.md` in the hardshellDB repository.

#![forbid(unsafe_code)]

fn main() {}
