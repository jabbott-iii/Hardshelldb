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

//! Property tests: [`check`] and [`check_sized`].
//!
//! A property test states something that holds for every input, such as "decoding an encoded
//! value returns the value", and checks it on many inputs drawn from a seeded [`Pcg32`]. This
//! module wraps `nadir-core`'s harness, so the rest of the workspace never names a `nadir-core`
//! type.
//!
//! Runs are reproducible. Each case's input depends only on the seed, the property's name, and
//! the case number. The seed is fixed unless the environment variable [`SEED_VAR`]
//! (`NADIR_SEED`) is set, so an ordinary test run checks the same inputs every time. A failure
//! panics with a report that names the seed, the case, the input, and the reason, and ends with
//! the command that replays it:
//!
//! ```text
//! property `round trip` failed at case 17 of 1000 (seed 0x4e41444952200001)
//!   error: decoded 5, expected 6
//!   input: 6
//!   to reproduce, run the test again with NADIR_SEED=0x4e41444952200001
//! ```
//!
//! Setting `NADIR_SEED` to another value tries other inputs. The variable chooses test inputs
//! only; it never changes how the code under test behaves.
//!
//! # Examples
//!
//! ```
//! use hardshell_core::testing::check;
//!
//! check(
//!     "addition commutes",
//!     500,
//!     |rng| (rng.below(1_000), rng.below(1_000)),
//!     |&(a, b)| {
//!         if a + b == b + a {
//!             Ok(())
//!         } else {
//!             Err(format!("{a} + {b} != {b} + {a}"))
//!         }
//!     },
//! );
//! ```

use std::fmt::Debug;
use std::mem;

use crate::rng::Pcg32;

/// The environment variable that replaces the fixed seed: a `u64`, in decimal or in hexadecimal
/// with a `0x` prefix. Its value is `NADIR_SEED`, because the harness inside reads it.
pub const SEED_VAR: &str = nadir_core::testing::SEED_VAR;

/// The largest size that [`check_sized`] passes to its generator.
pub const MAX_SIZE: u32 = nadir_core::testing::MAX_SIZE;

/// Checks that `property` holds for `cases` inputs made by `generate`.
///
/// `generate` makes one input from the case's own generator. `property` returns `Err` with an
/// explanation when the input breaks it, and may also panic, for example in an `assert_eq!`.
/// Each case draws from its own stream, so an input doesn't depend on how many numbers earlier
/// cases drew.
///
/// # Panics
///
/// Panics at the first case that fails, or whose generator panics, with the report described
/// in the [module docs](self). Also panics if [`SEED_VAR`] is set to something that isn't a
/// `u64`.
pub fn check<T: Debug>(
    name: &str,
    cases: u32,
    generate: impl Fn(&mut Pcg32) -> T,
    property: impl Fn(&T) -> Result<(), String>,
) {
    nadir_core::testing::check(
        name,
        cases,
        |rng| with_wrapper(rng, |rng| generate(rng)),
        property,
    );
}

/// Like [`check`], for inputs with a natural size, such as a list of operations.
///
/// `generate` also gets a size from 0 to [`MAX_SIZE`], and should make an input about that
/// large. The sizes grow over the run, from 0 in the first case to `MAX_SIZE` in the last. When
/// a case fails, the harness runs that case again at every smaller size and reports the
/// smallest that still fails, so the report shows a smaller input when a smaller size makes
/// one.
///
/// # Panics
///
/// As for [`check`]; the report also gives the size at which the case failed first and the
/// size it shrank to.
pub fn check_sized<T: Debug>(
    name: &str,
    cases: u32,
    generate: impl Fn(&mut Pcg32, u32) -> T,
    property: impl Fn(&T) -> Result<(), String>,
) {
    nadir_core::testing::check_sized(
        name,
        cases,
        |rng, size| with_wrapper(rng, |rng| generate(rng, size)),
        property,
    );
}

/// Runs `generate` with the harness's generator seen as a [`Pcg32`], and leaves the harness's
/// generator in the state `generate` brought it to.
///
/// Safe Rust can't view a `nadir_core::Pcg32` as the wrapper in place, so the generator moves
/// into the wrapper and back. If `generate` panics, the harness's generator is left at a fixed
/// placeholder state; the harness reports the panic and doesn't use that generator again.
fn with_wrapper<T>(rng: &mut nadir_core::Pcg32, generate: impl FnOnce(&mut Pcg32) -> T) -> T {
    let mut wrapper = Pcg32::from_nadir(mem::replace(rng, nadir_core::Pcg32::new(0, 0)));
    let input = generate(&mut wrapper);
    *rng = wrapper.into_nadir();
    input
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::panic;

    use super::{MAX_SIZE, SEED_VAR, check, check_sized, with_wrapper};
    use crate::rng::Pcg32;

    /// Runs `body`, which must panic, and returns its panic message.
    fn panic_message(body: impl FnOnce() + panic::UnwindSafe) -> String {
        let payload = panic::catch_unwind(body).expect_err("the check should fail");
        match payload.downcast::<String>() {
            Ok(message) => *message,
            Err(payload) => (*payload.downcast::<&str>().unwrap()).to_string(),
        }
    }

    #[test]
    fn runs_every_case_when_the_property_holds() {
        let generated = Cell::new(0);
        let checked = Cell::new(0);
        check(
            "always holds",
            37,
            |rng| {
                generated.set(generated.get() + 1);
                rng.next_u32()
            },
            |_| {
                checked.set(checked.get() + 1);
                Ok(())
            },
        );
        assert_eq!((generated.get(), checked.get()), (37, 37));
    }

    #[test]
    fn failure_reports_the_seed_and_how_to_replay_it() {
        let message = panic_message(|| {
            check(
                "never holds",
                5,
                |rng| rng.below(10),
                |value| Err(format!("{value} is wrong")),
            );
        });
        let lines: Vec<&str> = message.lines().collect();
        assert_eq!(lines.len(), 4, "{message}");
        let seed = lines[0]
            .strip_prefix("property `never holds` failed at case 0 of 5 (seed ")
            .and_then(|rest| rest.strip_suffix(')'))
            .unwrap_or_else(|| panic!("unexpected first line: {message}"));
        let input = lines[2]
            .strip_prefix("  input: ")
            .unwrap_or_else(|| panic!("unexpected input line: {message}"));
        assert_eq!(lines[1], format!("  error: {input} is wrong"));
        // The report prints the seed zero-padded in the first line and unpadded in the last.
        let seed = u64::from_str_radix(seed.strip_prefix("0x").unwrap(), 16).unwrap();
        assert_eq!(
            lines[3],
            format!("  to reproduce, run the test again with {SEED_VAR}={seed:#x}")
        );
    }

    #[test]
    fn a_panicking_property_is_a_failure() {
        let message = panic_message(|| {
            check(
                "panics",
                3,
                |rng| rng.below(10),
                |value| panic!("saw {value}"),
            );
        });
        assert!(
            message.starts_with("property `panics` failed at case 0 of 3 (seed "),
            "{message}"
        );
        let input = message
            .lines()
            .find_map(|line| line.strip_prefix("  input: "))
            .unwrap();
        assert!(
            message.contains(&format!("\n  error: panicked: saw {input}\n")),
            "{message}"
        );
    }

    #[test]
    fn check_sized_grows_the_size_and_reaches_the_maximum() {
        let sizes = Cell::new(Vec::new());
        check_sized(
            "sizes",
            11,
            |_, size| {
                let mut seen = sizes.take();
                seen.push(size);
                sizes.set(seen);
                size
            },
            |_| Ok(()),
        );
        assert_eq!(sizes.take(), [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100]);
        assert_eq!(MAX_SIZE, 100);
    }

    #[test]
    fn check_sized_reports_the_smallest_failing_size() {
        // Three cases get sizes 0, 50, and 100. The second fails, and shrinking finds that 10
        // is the smallest size that still fails.
        let message = panic_message(|| {
            check_sized(
                "small sizes only",
                3,
                |_, size| size,
                |&size| {
                    if size < 10 {
                        Ok(())
                    } else {
                        Err(format!("size {size} is too big"))
                    }
                },
            );
        });
        let lines: Vec<&str> = message.lines().collect();
        assert!(
            lines[0].starts_with("property `small sizes only` failed at case 1 of 3 (seed "),
            "{message}"
        );
        assert_eq!(
            lines[1..4],
            [
                "  error: size 10 is too big",
                "  input: 10",
                "  size: 10 (first failed at size 50)"
            ]
        );
    }

    #[test]
    fn the_wrapper_draws_from_the_harness_generator_and_hands_it_back() {
        let mut harness = nadir_core::Pcg32::new(3, 4);
        let mut model = Pcg32::new(3, 4);
        let drawn = with_wrapper(&mut harness, Pcg32::next_u64);
        assert_eq!(drawn, model.next_u64());
        assert_eq!(Pcg32::from_nadir(harness).next_u32(), model.next_u32());
    }
}
