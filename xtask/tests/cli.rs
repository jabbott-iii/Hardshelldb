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

//! Runs the built `xtask` binary the way people run it, and checks its exit status and what it
//! prints.

#![forbid(unsafe_code)]

use std::process::{Command, Output};

fn xtask(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .output()
        .expect("the xtask binary runs")
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("xtask prints UTF-8")
}

#[test]
fn a_check_that_passes_exits_with_0() {
    let output = xtask(&["headers"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(output.stdout), "headers: ok\n");
    assert_eq!(text(output.stderr), "");
}

#[test]
fn help_prints_the_usage_and_exits_with_0() {
    let output = xtask(&["help"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(text(output.stdout).starts_with("usage: cargo xtask <command>\n"));
}

#[test]
fn a_missing_command_exits_with_2_and_the_usage() {
    let output = xtask(&[]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(output.stdout), "");
    let stderr = text(output.stderr);
    assert!(
        stderr.starts_with("error: no command given\n\nusage: cargo xtask <command>\n"),
        "{stderr}"
    );
}

#[test]
fn an_unknown_command_exits_with_2() {
    let output = xtask(&["frobnicate"]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = text(output.stderr);
    assert!(
        stderr.starts_with("error: unknown command `frobnicate`\n\nusage: cargo xtask <command>\n"),
        "{stderr}"
    );
}

#[test]
fn an_unknown_option_exits_with_2() {
    let output = xtask(&["deps", "--frobnicate"]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = text(output.stderr);
    assert!(
        stderr.starts_with(
            "error: invalid command line: unexpected argument `--frobnicate`\n\nusage: "
        ),
        "{stderr}"
    );
}
