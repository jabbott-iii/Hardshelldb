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

//! A seeded random number generator for this crate's property tests, until M0.4 builds the
//! `rng` and `testing` wrappers over `nadir-core`. M0.4 moves the tests onto `testing` and
//! removes this module.
//!
//! It is SplitMix64: each call adds a fixed odd constant to the state and scrambles the sum. A
//! fixed seed gives the same inputs on every run and every target, so a failure always
//! reproduces. It is never for secrets or keys.

/// A SplitMix64 generator.
pub(crate) struct TestRng {
    state: u64,
}

impl TestRng {
    /// Starts a generator from `seed`.
    pub(crate) fn new(seed: u64) -> TestRng {
        TestRng { state: seed }
    }

    /// Returns the next 64 random bits.
    pub(crate) fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Returns a number from 0 up to but not including `bound`. The remainder method favors
    /// small results by at most `bound / 2^64`, which no test here can notice.
    ///
    /// # Panics
    ///
    /// Panics if `bound` is 0.
    pub(crate) fn below(&mut self, bound: usize) -> usize {
        let bound = u64::try_from(bound).unwrap();
        usize::try_from(self.next_u64() % bound).unwrap()
    }

    /// Fills `out` with random bytes.
    pub(crate) fn fill(&mut self, out: &mut [u8]) {
        for byte in out {
            let [low, ..] = self.next_u64().to_le_bytes();
            *byte = low;
        }
    }
}
