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

//! Checks that `forward_to_nadir` hands each record to `nadir-core`'s logger with the target of
//! the code that logged it.
//!
//! The forwarding sink calls `nadir_core::log::__log`, which `nadir-core` hides from its docs,
//! so these tests are what notices if a new version of `nadir-core` changes it. They read the
//! lines back from the logger's in-memory buffer.

#![forbid(unsafe_code)]

use std::sync::{Mutex, MutexGuard, PoisonError};

use hardshell_core::log::{self, Level};

/// The loggers are global, so the tests take turns.
static TURN: Mutex<()> = Mutex::new(());

fn take_turn() -> MutexGuard<'static, ()> {
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    // Keep the test's output clean; the lines are read from the in-memory buffer instead.
    nadir_core::log::set_stderr(false);
    turn
}

/// The lines `nadir-core`'s logger received after `cursor`, without the time stamp in front.
fn lines_since(cursor: u64) -> Vec<String> {
    let mut lines = Vec::new();
    nadir_core::log::since(cursor, |line| {
        let (_time, rest) = line
            .split_once(' ')
            .expect("each line starts with the time");
        lines.push(rest.to_string());
    });
    lines
}

/// The number of lines the logger has received so far, to read on from.
fn cursor() -> u64 {
    nadir_core::log::since(u64::MAX, |_| {})
}

/// Code in a module of its own, so its records carry a target other than the test's.
mod pager {
    use hardshell_core::log;

    pub(crate) fn log_every_level(page: u32) {
        log::error!("page {page}: error");
        log::warn!("page {page}: warn");
        log::info!("page {page}: info");
        log::debug!("page {page}: debug");
        log::trace!("page {page}: trace");
    }
}

#[test]
fn forwards_each_level_with_the_records_target() {
    let _turn = take_turn();
    log::forward_to_nadir(Level::Trace);
    let start = cursor();
    pager::log_every_level(7);
    log::remove_sink();
    assert_eq!(
        lines_since(start),
        [
            "ERROR log_forward::pager: page 7: error",
            "WARN  log_forward::pager: page 7: warn",
            "INFO  log_forward::pager: page 7: info",
            "DEBUG log_forward::pager: page 7: debug",
            "TRACE log_forward::pager: page 7: trace",
        ]
    );
}

#[test]
fn forwards_only_records_up_to_the_max_level() {
    let _turn = take_turn();
    log::forward_to_nadir(Level::Warn);
    let start = cursor();
    pager::log_every_level(8);
    log::remove_sink();
    pager::log_every_level(9);
    assert_eq!(
        lines_since(start),
        [
            "ERROR log_forward::pager: page 8: error",
            "WARN  log_forward::pager: page 8: warn",
        ]
    );
}

#[test]
fn sets_nadirs_level_so_debug_records_get_through() {
    let _turn = take_turn();
    // `nadir-core`'s logger starts at `Info`; forwarding at `Debug` must lower it.
    nadir_core::log::set_level(nadir_core::log::Level::Info);
    log::forward_to_nadir(Level::Debug);
    let start = cursor();
    log::debug!("cache warmed");
    log::remove_sink();
    assert_eq!(lines_since(start), ["DEBUG log_forward: cache warmed"]);
}
