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

//! The logging hook: how library crates report diagnostics without printing.
//!
//! hardshellDB's library crates never write to stdout or stderr, because they run inside other
//! people's programs. They log through the macros here, [`error!`], [`warn!`], [`info!`],
//! [`debug!`], and [`trace!`], which take `format!` arguments. Each makes a [`Record`] with its
//! [`Level`], its target (the module path of the code that logged it), and its message.
//!
//! The hook is silent until the application installs a [`Sink`] with [`set_sink`]. With no
//! sink, every macro returns after one atomic load: it evaluates none of its arguments and
//! formats nothing. With a sink, records above the sink's maximum level are skipped the same
//! way, before formatting. There is one sink for the whole process.
//!
//! The `hardshell` shell and the `hardshelldb` server call [`forward_to_nadir`], which installs
//! a sink that hands each record to `nadir-core`'s logger. An application that embeds
//! hardshellDB can install a sink of its own that forwards to whatever logger it uses.
//!
//! # Examples
//!
//! ```
//! use std::sync::{Arc, Mutex};
//!
//! use hardshell_core::log::{self, Level, Record, Sink};
//!
//! /// Keeps every message it receives.
//! #[derive(Default)]
//! struct Collect(Mutex<Vec<String>>);
//!
//! impl Sink for Collect {
//!     fn log(&self, record: &Record<'_>) {
//!         let line = format!("{} {}", record.level, record.args);
//!         self.0.lock().unwrap().push(line);
//!     }
//! }
//!
//! let sink = Arc::new(Collect::default());
//! log::set_sink(sink.clone(), Level::Info);
//! log::info!("opened {} pages", 12);
//! log::debug!("skipped: above the sink's maximum level");
//! log::remove_sink();
//! log::warn!("skipped: no sink");
//!
//! let lines = sink.0.lock().unwrap();
//! assert_eq!(*lines, ["INFO opened 12 pages"]);
//! ```

use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

/// How severe a record is. A lower level is more severe, so `Level::Error < Level::Trace`, and
/// a sink with a maximum level receives that level and every level before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// An operation failed.
    Error,
    /// Something unexpected happened, and the operation went on.
    Warn,
    /// A notable event in normal operation, such as opening a database.
    Info,
    /// Detail that helps when debugging.
    Debug,
    /// The finest detail, possibly several records for each statement.
    Trace,
}

impl Level {
    /// Returns the level's name in capitals, as log lines show it, such as `"WARN"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Level::Error => "ERROR",
            Level::Warn => "WARN",
            Level::Info => "INFO",
            Level::Debug => "DEBUG",
            Level::Trace => "TRACE",
        }
    }

    /// The level's rank in [`MAX_RANK`]: 1 for `Error` up to 5 for `Trace`, with 0 meaning off.
    const fn rank(self) -> u8 {
        match self {
            Level::Error => 1,
            Level::Warn => 2,
            Level::Info => 3,
            Level::Debug => 4,
            Level::Trace => 5,
        }
    }

    const fn to_nadir(self) -> nadir_core::log::Level {
        match self {
            Level::Error => nadir_core::log::Level::Error,
            Level::Warn => nadir_core::log::Level::Warn,
            Level::Info => nadir_core::log::Level::Info,
            Level::Debug => nadir_core::log::Level::Debug,
            Level::Trace => nadir_core::log::Level::Trace,
        }
    }
}

impl fmt::Display for Level {
    /// Writes [`Level::as_str`], honoring the formatter's width and alignment.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.as_str())
    }
}

/// One log record, as a [`Sink`] receives it.
#[derive(Clone, Copy, Debug)]
pub struct Record<'a> {
    /// How severe the record is.
    pub level: Level,
    /// The module path of the code that logged it, such as `hardshell_storage::pager`.
    pub target: &'static str,
    /// The message, not yet formatted. A sink formats it with `{}` or `write_fmt`.
    pub args: fmt::Arguments<'a>,
}

/// Where the process's log records go. An application implements it to forward records to its
/// own logger.
///
/// A sink may be called from any thread, and from several at once. The hook doesn't hold a lock
/// while it calls the sink, so a sink may call [`set_sink`] or [`remove_sink`]. A sink that logs
/// through this module's macros calls itself again, so it must stop that recursion itself.
pub trait Sink: Send + Sync {
    /// Receives one record at or below the sink's maximum level.
    fn log(&self, record: &Record<'_>);
}

/// The process's sink and its maximum level, or `None` when logging is off.
static SINK: RwLock<Option<(Arc<dyn Sink>, Level)>> = RwLock::new(None);

/// The rank of the sink's maximum level, or 0 when there is no sink: the one value the macros
/// read before deciding to build a record.
static MAX_RANK: AtomicU8 = AtomicU8::new(0);

/// Installs `sink` as the process's sink, replacing any earlier one, and sends it the records at
/// `max_level` and every more severe level.
pub fn set_sink(sink: Arc<dyn Sink>, max_level: Level) {
    let earlier = replace_sink(Some((sink, max_level)), max_level.rank());
    // The earlier sink is dropped here, after the lock is released, so its `Drop` may log.
    drop(earlier);
}

/// Removes the process's sink, which turns logging off. Does nothing when there is no sink.
pub fn remove_sink() {
    let earlier = replace_sink(None, 0);
    drop(earlier);
}

/// Puts `new` in the slot and publishes its rank, and returns what the slot held.
fn replace_sink(new: Option<(Arc<dyn Sink>, Level)>, rank: u8) -> Option<(Arc<dyn Sink>, Level)> {
    // A panic can't happen while the lock is held, but if one did, the slot would still hold a
    // whole value, so a poisoned lock is safe to use.
    let mut slot = SINK.write().unwrap_or_else(PoisonError::into_inner);
    // Stored under the lock, so two calls racing each other leave a rank that matches the sink
    // that won. `Relaxed` is enough because the rank is only a filter: `log` checks each record
    // against the level stored with the sink itself.
    MAX_RANK.store(rank, Ordering::Relaxed);
    std::mem::replace(&mut *slot, new)
}

/// Returns whether a record at `level` would reach the sink: `false` when there is no sink, or
/// when `level` is above the sink's maximum level.
///
/// The macros check this themselves, before they evaluate their arguments. Call it only to skip
/// work done purely to build a log message.
pub fn enabled(level: Level) -> bool {
    // `Relaxed` is enough: a record that races with `set_sink` may be skipped or let through,
    // and `log` checks the level again against the sink it finds.
    level.rank() <= MAX_RANK.load(Ordering::Relaxed)
}

/// Sends `record` to the sink, if there is one and the record's level is at or below the sink's
/// maximum level. The macros call this after checking [`enabled`]; call it directly only to
/// pass on a record that came from somewhere else.
pub fn log(record: &Record<'_>) {
    // The level is checked against the one stored with the sink, not against `MAX_RANK`, so a
    // sink never receives a record above its level, even one whose macro checked `enabled`
    // just before another thread installed a sink with a lower level.
    //
    // Clone the `Arc` and release the lock before calling the sink, so a sink that calls
    // `set_sink` or `remove_sink` doesn't deadlock, and a slow sink doesn't hold up others.
    let current = SINK
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|(sink, max_level)| (Arc::clone(sink), *max_level));
    if let Some((sink, max_level)) = current
        && record.level <= max_level
    {
        sink.log(record);
    }
}

/// Installs a sink that forwards every record to `nadir-core`'s logger, for the `hardshell`
/// shell and the `hardshelldb` server, with `max_level` as the maximum level of both.
///
/// `nadir-core`'s logger writes each record as a line with the time in UTC, the level, the
/// target, and the message. It writes to stderr, which it does by default, and keeps the most
/// recent lines in memory. Each forwarded record keeps the target of the code that logged it.
///
/// This replaces any earlier sink, and sets the default level of `nadir-core`'s logger to
/// `max_level`, so the records this hook sends aren't filtered out again there.
pub fn forward_to_nadir(max_level: Level) {
    nadir_core::log::set_level(max_level.to_nadir());
    set_sink(Arc::new(NadirSink), max_level);
}

/// The sink that [`forward_to_nadir`] installs.
struct NadirSink;

impl Sink for NadirSink {
    fn log(&self, record: &Record<'_>) {
        // `nadir-core`'s macros would record this module as the target. Its `__log` function,
        // which those macros call, takes the target as an argument, so the record keeps the
        // target of the code that logged it. `__log` is hidden from `nadir-core`'s docs, so
        // `tests/log_forward.rs` checks that it still behaves this way.
        nadir_core::log::__log(record.level.to_nadir(), record.target, record.args);
    }
}

/// Logs a record at `$level` with `format!` arguments, if the level is enabled. The five level
/// macros call this.
#[doc(hidden)]
#[macro_export]
macro_rules! __hardshell_core_log {
    ($level:expr, $($arg:tt)+) => {{
        let level: $crate::log::Level = $level;
        if $crate::log::enabled(level) {
            $crate::log::log(&$crate::log::Record {
                level,
                target: ::core::module_path!(),
                args: ::core::format_args!($($arg)+),
            });
        }
    }};
}

/// Logs at [`Level::Error`](crate::log::Level::Error), with `format!` arguments.
#[doc(hidden)]
#[macro_export]
macro_rules! __hardshell_core_log_error {
    ($($arg:tt)+) => {
        $crate::__hardshell_core_log!($crate::log::Level::Error, $($arg)+)
    };
}

/// Logs at [`Level::Warn`](crate::log::Level::Warn), with `format!` arguments.
#[doc(hidden)]
#[macro_export]
macro_rules! __hardshell_core_log_warn {
    ($($arg:tt)+) => {
        $crate::__hardshell_core_log!($crate::log::Level::Warn, $($arg)+)
    };
}

/// Logs at [`Level::Info`](crate::log::Level::Info), with `format!` arguments.
#[doc(hidden)]
#[macro_export]
macro_rules! __hardshell_core_log_info {
    ($($arg:tt)+) => {
        $crate::__hardshell_core_log!($crate::log::Level::Info, $($arg)+)
    };
}

/// Logs at [`Level::Debug`](crate::log::Level::Debug), with `format!` arguments.
#[doc(hidden)]
#[macro_export]
macro_rules! __hardshell_core_log_debug {
    ($($arg:tt)+) => {
        $crate::__hardshell_core_log!($crate::log::Level::Debug, $($arg)+)
    };
}

/// Logs at [`Level::Trace`](crate::log::Level::Trace), with `format!` arguments.
#[doc(hidden)]
#[macro_export]
macro_rules! __hardshell_core_log_trace {
    ($($arg:tt)+) => {
        $crate::__hardshell_core_log!($crate::log::Level::Trace, $($arg)+)
    };
}

// `#[macro_export]` can only place a macro at the crate root, so the macros are defined there
// under hidden names and published here under their real ones.
#[doc(inline)]
pub use crate::{
    __hardshell_core_log_debug as debug, __hardshell_core_log_error as error,
    __hardshell_core_log_info as info, __hardshell_core_log_trace as trace,
    __hardshell_core_log_warn as warn,
};

#[cfg(test)]
mod tests {
    use std::fmt;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use super::{Level, Record, Sink, enabled, log, remove_sink, set_sink};

    /// The sink is global, so the tests that install one take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn take_turn() -> MutexGuard<'static, ()> {
        TURN.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps each record it receives as its level, target, and formatted message.
    #[derive(Default)]
    struct Collect(Mutex<Vec<(Level, &'static str, String)>>);

    impl Sink for Collect {
        fn log(&self, record: &Record<'_>) {
            let message = record.args.to_string();
            self.0
                .lock()
                .unwrap()
                .push((record.level, record.target, message));
        }
    }

    impl Collect {
        fn records(&self) -> Vec<(Level, &'static str, String)> {
            self.0.lock().unwrap().clone()
        }
    }

    /// Counts how many times it is formatted.
    struct Counted<'a>(&'a AtomicUsize);

    impl fmt::Display for Counted<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            self.0.fetch_add(1, Ordering::SeqCst);
            f.write_str("counted")
        }
    }

    const ALL: [Level; 5] = [
        Level::Error,
        Level::Warn,
        Level::Info,
        Level::Debug,
        Level::Trace,
    ];

    #[test]
    fn levels_order_from_most_severe() {
        let mut sorted = ALL;
        sorted.sort();
        assert_eq!(sorted, ALL);
        assert!(Level::Error < Level::Trace);
    }

    #[test]
    fn levels_have_their_names() {
        let names: Vec<&str> = ALL.iter().map(|level| level.as_str()).collect();
        assert_eq!(names, ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"]);
        assert_eq!(format!("[{:<5}]", Level::Warn), "[WARN ]");
    }

    #[test]
    fn sink_receives_records_up_to_its_level_with_their_target() {
        let _turn = take_turn();
        let sink = Arc::new(Collect::default());
        set_sink(sink.clone(), Level::Info);
        crate::log::error!("e {}", 1);
        crate::log::warn!("w {}", 2);
        crate::log::info!("i {}", 3);
        crate::log::debug!("d {}", 4);
        crate::log::trace!("t {}", 5);
        remove_sink();
        let target = "hardshell_core::log::tests";
        assert_eq!(
            sink.records(),
            [
                (Level::Error, target, "e 1".to_string()),
                (Level::Warn, target, "w 2".to_string()),
                (Level::Info, target, "i 3".to_string()),
            ]
        );
    }

    #[test]
    fn enabled_follows_the_sinks_level() {
        let _turn = take_turn();
        for max_level in ALL {
            set_sink(Arc::new(Collect::default()), max_level);
            for level in ALL {
                assert_eq!(
                    enabled(level),
                    level <= max_level,
                    "{level:?} at {max_level:?}"
                );
            }
        }
        remove_sink();
        for level in ALL {
            assert!(!enabled(level), "{level:?} with no sink");
        }
    }

    #[test]
    fn skipped_records_are_not_formatted_or_evaluated() {
        let _turn = take_turn();
        let formatted = AtomicUsize::new(0);
        let evaluated = AtomicUsize::new(0);
        let evaluate = || {
            evaluated.fetch_add(1, Ordering::SeqCst);
            Counted(&formatted)
        };
        let sink = Arc::new(Collect::default());
        set_sink(sink.clone(), Level::Warn);
        crate::log::info!("{}", evaluate());
        crate::log::trace!("{}", evaluate());
        assert_eq!(evaluated.load(Ordering::SeqCst), 0);
        assert_eq!(formatted.load(Ordering::SeqCst), 0);
        crate::log::warn!("{}", evaluate());
        remove_sink();
        assert_eq!(evaluated.load(Ordering::SeqCst), 1);
        assert_eq!(formatted.load(Ordering::SeqCst), 1);
        assert_eq!(sink.records().len(), 1);
    }

    #[test]
    fn remove_sink_turns_logging_off() {
        let _turn = take_turn();
        let sink = Arc::new(Collect::default());
        set_sink(sink.clone(), Level::Trace);
        remove_sink();
        remove_sink();
        crate::log::error!("dropped");
        assert_eq!(sink.records(), []);
    }

    #[test]
    fn set_sink_replaces_the_earlier_sink() {
        let _turn = take_turn();
        let first = Arc::new(Collect::default());
        let second = Arc::new(Collect::default());
        set_sink(first.clone(), Level::Trace);
        set_sink(second.clone(), Level::Error);
        crate::log::error!("to the second");
        crate::log::warn!("above the second sink's level");
        remove_sink();
        assert_eq!(first.records(), []);
        let messages: Vec<String> = second.records().into_iter().map(|r| r.2).collect();
        assert_eq!(messages, ["to the second"]);
    }

    #[test]
    fn log_checks_the_level_of_a_record_passed_directly() {
        let _turn = take_turn();
        let sink = Arc::new(Collect::default());
        set_sink(sink.clone(), Level::Warn);
        log(&Record {
            level: Level::Debug,
            target: "elsewhere",
            args: format_args!("above the level"),
        });
        log(&Record {
            level: Level::Warn,
            target: "elsewhere",
            args: format_args!("at the level"),
        });
        remove_sink();
        assert_eq!(
            sink.records(),
            [(Level::Warn, "elsewhere", "at the level".to_string())]
        );
    }

    /// Removes the sink the first time it receives a record.
    struct RemoveItself(AtomicUsize);

    impl Sink for RemoveItself {
        fn log(&self, _: &Record<'_>) {
            self.0.fetch_add(1, Ordering::SeqCst);
            remove_sink();
        }
    }

    #[test]
    fn a_sink_may_remove_itself_without_deadlock() {
        let _turn = take_turn();
        let sink = Arc::new(RemoveItself(AtomicUsize::new(0)));
        set_sink(sink.clone(), Level::Trace);
        crate::log::info!("first");
        crate::log::info!("second");
        assert_eq!(sink.0.load(Ordering::SeqCst), 1);
        assert!(!enabled(Level::Error));
    }

    /// Logs when it is dropped.
    struct LogsOnDrop;

    impl Sink for LogsOnDrop {
        fn log(&self, _: &Record<'_>) {}
    }

    impl Drop for LogsOnDrop {
        fn drop(&mut self) {
            crate::log::warn!("dropped the earlier sink");
        }
    }

    #[test]
    fn a_replaced_sink_may_log_as_it_drops() {
        let _turn = take_turn();
        let after = Arc::new(Collect::default());
        set_sink(Arc::new(LogsOnDrop), Level::Trace);
        set_sink(after.clone(), Level::Trace);
        remove_sink();
        let messages: Vec<String> = after.records().into_iter().map(|r| r.2).collect();
        assert_eq!(messages, ["dropped the earlier sink"]);
    }

    #[test]
    fn levels_map_to_nadir_levels() {
        let mapped: Vec<nadir_core::log::Level> =
            ALL.iter().map(|level| level.to_nadir()).collect();
        assert_eq!(
            mapped,
            [
                nadir_core::log::Level::Error,
                nadir_core::log::Level::Warn,
                nadir_core::log::Level::Info,
                nadir_core::log::Level::Debug,
                nadir_core::log::Level::Trace,
            ]
        );
    }
}
