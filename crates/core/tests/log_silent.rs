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

//! Checks that the logging hook stays silent until an application installs a sink.
//!
//! The test runs this program again as a child process, which logs at every level without
//! installing a sink, and checks that the child writes nothing to stdout or stderr. A process of
//! its own is the only way to see everything the hook might print, and to be sure no other test
//! installed a sink first. The test harness prints to stdout itself, so this program has its own
//! `main` (`harness = false` in `Cargo.toml`).

#![forbid(unsafe_code)]

use std::fmt;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use hardshell_core::log::{self, Level};

/// The argument that makes this program the child.
const CHILD: &str = "--log-silent-child";

/// Counts how many times it is formatted.
struct Counted<'a>(&'a AtomicUsize);

impl fmt::Display for Counted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fetch_add(1, Ordering::SeqCst);
        f.write_str("counted")
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some(CHILD) {
        log_without_a_sink();
    } else {
        child_writes_nothing();
    }
}

/// The child: logs at every level with no sink, and panics, which writes to stderr, if any
/// level is enabled or any message is formatted.
fn log_without_a_sink() {
    let formatted = AtomicUsize::new(0);
    log::error!("{}", Counted(&formatted));
    log::warn!("{}", Counted(&formatted));
    log::info!("{}", Counted(&formatted));
    log::debug!("{}", Counted(&formatted));
    log::trace!("{}", Counted(&formatted));
    assert_eq!(
        formatted.load(Ordering::SeqCst),
        0,
        "a message was formatted"
    );
    for level in [
        Level::Error,
        Level::Warn,
        Level::Info,
        Level::Debug,
        Level::Trace,
    ] {
        assert!(!log::enabled(level), "{level:?} is enabled with no sink");
    }
}

/// The parent: runs the child and checks its exit status and output.
fn child_writes_nothing() {
    let program = std::env::current_exe().expect("the test knows its own path");
    let output = Command::new(program)
        .arg(CHILD)
        .output()
        .expect("the child runs");
    assert!(output.status.success(), "the child failed: {output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "",
        "the child wrote to stdout"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "the child wrote to stderr"
    );
}
