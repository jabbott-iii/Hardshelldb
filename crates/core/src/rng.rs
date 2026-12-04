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

//! Seeded random numbers that are the same on every OS: [`Pcg32`].
//!
//! Test data, generated workloads, fault schedules, and the fuzzer all need random numbers that
//! a seed can replay exactly, on any of the six targets. This module wraps `nadir-core`'s PCG32
//! generator, so the rest of the workspace never names a `nadir-core` type, and adds the 64-bit
//! draws and byte fills that hardshellDB uses.
//!
//! The numbers are predictable by design. Never use them for secrets, keys, or anything an
//! attacker must not guess.

/// A PCG32 random number generator: a small, fast generator whose output depends only on its
/// seed and stream.
///
/// PCG32 (the PCG-XSH-RR 64/32 variant of the permuted congruential generators) keeps 64 bits of
/// state and returns 32 bits per step. The same seed and stream give the same sequence on every
/// OS and CPU, which is what replaying a failing test or a crash campaign needs.
///
/// It isn't `Copy`, so a generator can't be duplicated by accident and hand out the same numbers
/// twice. Call `clone` when a copy is what you want.
///
/// # Examples
///
/// ```
/// use hardshell_core::rng::Pcg32;
///
/// let mut rng = Pcg32::new(42, 54);
/// let die = rng.below(6) + 1;
/// assert!((1..=6).contains(&die));
///
/// // The same seed and stream replay the same numbers.
/// let mut first = Pcg32::new(7, 0);
/// let mut again = Pcg32::new(7, 0);
/// assert_eq!(first.next_u64(), again.next_u64());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pcg32(nadir_core::Pcg32);

impl Pcg32 {
    /// Creates a generator from a seed and a stream number.
    ///
    /// Generators with the same seed but different streams give unrelated sequences, so one
    /// seed can feed several independent generators, one stream each. The top bit of `stream`
    /// is ignored.
    pub const fn new(seed: u64, stream: u64) -> Pcg32 {
        Pcg32(nadir_core::Pcg32::new(seed, stream))
    }

    /// Wraps a generator that `nadir-core` created, such as the one its property-test harness
    /// hands to each case.
    pub(crate) fn from_nadir(inner: nadir_core::Pcg32) -> Pcg32 {
        Pcg32(inner)
    }

    /// Returns the `nadir-core` generator inside, in the state this one has reached.
    pub(crate) fn into_nadir(self) -> nadir_core::Pcg32 {
        self.0
    }

    /// Returns the next 32 random bits.
    pub fn next_u32(&mut self) -> u32 {
        self.0.next_u32()
    }

    /// Returns the next 64 random bits: two 32-bit steps, the first one in the high half.
    pub fn next_u64(&mut self) -> u64 {
        let high = self.next_u32();
        let low = self.next_u32();
        (u64::from(high) << 32) | u64::from(low)
    }

    /// Returns a number from 0 up to but not including `bound`, with every number equally
    /// likely.
    ///
    /// Taking the remainder of a random number alone would favor small results whenever
    /// `bound` doesn't divide 2⁶⁴. This method draws again in that case instead (rejection
    /// sampling), so it uses more than one 64-bit draw for some bounds.
    ///
    /// # Panics
    ///
    /// Panics if `bound` is 0, because no number is below it.
    pub fn below(&mut self, bound: u64) -> u64 {
        assert!(bound > 0, "`Pcg32::below` needs a bound above 0");
        // 2⁶⁴ mod `bound`: the draws below it are the ones that would make some results more
        // likely than others, so they are drawn again. Each draw is rejected with a probability
        // under one half, so the loop ends quickly.
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let value = self.next_u64();
            if value >= threshold {
                return value % bound;
            }
        }
    }

    /// Fills `out` with random bytes.
    ///
    /// Each group of four bytes is one 32-bit step in little-endian order. A last group shorter
    /// than four bytes takes the first bytes of one more step, and the rest of that step is
    /// discarded.
    pub fn fill(&mut self, out: &mut [u8]) {
        for group in out.chunks_mut(4) {
            let bytes = self.next_u32().to_le_bytes();
            // `chunks_mut(4)` never yields more than four bytes, so the source is long enough.
            for (byte, random) in group.iter_mut().zip(bytes) {
                *byte = random;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Pcg32;

    // The first six values for seed 42 and stream 54 are "Round 1" of
    // `test-high/expected/check-pcg32.out` in the PCG authors' `pcg-c` repository, the output
    // of their reference implementation. The other expected values were computed on 2026-12-04
    // by an independent PCG32 written in Python, which also gives those six values.

    #[test]
    fn sequence_is_fixed() {
        let mut rng = Pcg32::new(42, 54);
        let values: Vec<u32> = (0..6).map(|_| rng.next_u32()).collect();
        assert_eq!(
            values,
            [
                0xA15C_02B7,
                0x7B47_F409,
                0xBA1D_3330,
                0x83D2_F293,
                0xBFA4_784B,
                0xCBED_606E
            ]
        );
    }

    #[test]
    fn next_u64_puts_the_first_step_high() {
        let mut rng = Pcg32::new(0, 0);
        let values: Vec<u64> = (0..3).map(|_| rng.next_u64()).collect();
        assert_eq!(
            values,
            [
                0xE4C1_4788_379C_6516,
                0x5C4A_B3BB_601D_23E0,
                0x1C38_2B8C_D1FA_AB16
            ]
        );
    }

    #[test]
    fn below_matches_the_model() {
        let mut rng = Pcg32::new(7, 1);
        let small: Vec<u64> = (0..10).map(|_| rng.below(10)).collect();
        assert_eq!(small, [6, 3, 3, 1, 2, 7, 9, 9, 1, 9]);
    }

    /// With a bound just above 2⁶³, about half the draws are rejected, so a version without
    /// rejection gives different values.
    #[test]
    fn below_rejects_draws_that_would_bias_it() {
        let mut rng = Pcg32::new(7, 1);
        let bound = (1 << 63) + 1;
        let values: Vec<u64> = (0..6).map(|_| rng.below(bound)).collect();
        assert_eq!(
            values,
            [
                0x040D_99CA_12C7_57DD,
                0x740A_476F_CE74_EC07,
                0x6B8D_F657_C785_8DE2,
                0x6009_0CE5_F0F9_2DC8,
                0x6C3C_1A3A_9051_F849,
                0x0230_E943_A7C9_5A13
            ]
        );
    }

    #[test]
    fn below_stays_under_the_bound() {
        let mut rng = Pcg32::new(1, 2);
        for bound in [1, 2, 3, 7, 1 << 32, (1 << 63) + 1, u64::MAX] {
            for _ in 0..1_000 {
                let value = rng.below(bound);
                assert!(value < bound, "{value} from bound {bound}");
            }
        }
    }

    #[test]
    #[should_panic(expected = "`Pcg32::below` needs a bound above 0")]
    fn below_panics_on_zero() {
        Pcg32::new(1, 2).below(0);
    }

    #[test]
    fn fill_matches_the_model() {
        let mut rng = Pcg32::new(9, 3);
        let mut bytes = [0; 7];
        rng.fill(&mut bytes);
        assert_eq!(bytes, [0xEC, 0xA3, 0x63, 0x72, 0x7C, 0xA8, 0x85]);
    }

    #[test]
    fn fill_takes_one_step_per_group_of_four() {
        for len in 0..=9 {
            let mut rng = Pcg32::new(9, 3);
            let mut expected = Vec::new();
            let mut model = rng.clone();
            while expected.len() < len {
                expected.extend(model.next_u32().to_le_bytes());
            }
            expected.truncate(len);

            let mut bytes = vec![0; len];
            rng.fill(&mut bytes);
            assert_eq!(bytes, expected, "length {len}");
            assert_eq!(rng, model, "state after filling {len} bytes");
        }
    }

    #[test]
    fn streams_give_different_sequences() {
        let mut first = Pcg32::new(42, 1);
        let mut second = Pcg32::new(42, 2);
        let first: Vec<u32> = (0..4).map(|_| first.next_u32()).collect();
        let second: Vec<u32> = (0..4).map(|_| second.next_u32()).collect();
        assert_ne!(first, second);
    }

    #[test]
    fn nadir_conversions_keep_the_state() {
        let mut rng = Pcg32::new(5, 6);
        rng.next_u32();
        let mut expected = rng.clone();
        let mut round_trip = Pcg32::from_nadir(rng.into_nadir());
        assert_eq!(round_trip.next_u64(), expected.next_u64());
    }
}
