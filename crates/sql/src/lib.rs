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

//! `hardshell-sql` will turn SQL text into a syntax tree (an abstract syntax tree, or AST: the
//! statement's clauses and expressions as a tree of typed nodes, without its whitespace and
//! comments), and a syntax tree back into SQL text. Its lexer and parser will be written by hand,
//! with limits on length and nesting, so no input makes it panic or overflow the stack.
//!
//! Its first code lands in M5.1. The design is in `docs/subsystems/sql.md` in the hardshellDB
//! repository.

#![forbid(unsafe_code)]
#![doc(test(attr(forbid(unsafe_code))))]

// The README's examples are compiled as doc tests too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
