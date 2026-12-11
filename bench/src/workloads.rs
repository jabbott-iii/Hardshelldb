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

//! The generators of the benchmarks' data. Each draws only from the generator it is given, so
//! the same seed gives the same data on every run and every machine (invariant 4 in
//! `docs/subsystems/bench.md`).

use hardshell_core::rng::Pcg32;
use hardshell_core::varint;

/// `len` random bytes.
pub fn random_bytes(rng: &mut Pcg32, len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    rng.fill(&mut bytes);
    bytes
}

/// `count` values whose varint encodings are spread evenly over the ten lengths, 1 to
/// [`varint::MAX_LEN`] bytes, so decoding exercises every length equally.
///
/// An encoding of `n` bytes holds 7 × `n` bits, so a value takes `n` bytes when it is at least
/// 2⁷⁽ⁿ⁻¹⁾ and, for `n` below 10, below 2⁷ⁿ. Ten bytes hold every value from 2⁶³ up.
pub fn varint_values(rng: &mut Pcg32, count: usize) -> Vec<u64> {
    (0..count)
        .map(|_| {
            // `below(10)` is under 10, so the length is 1 to 10.
            let len = u32::try_from(rng.below(10)).unwrap_or(0) + 1;
            let low = if len == 1 {
                0
            } else {
                1_u64 << (7 * (len - 1))
            };
            let span = if len == 10 {
                1_u64 << 63
            } else {
                (1_u64 << (7 * len)) - low
            };
            low + rng.below(span)
        })
        .collect()
}

/// The varint encodings of `values`, one after another.
pub fn encode_all(values: &[u64]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(values.len().saturating_mul(varint::MAX_LEN));
    for &value in values {
        varint::encode_u64(value, &mut bytes);
    }
    bytes
}

/// `count` values below 2³², so adding up to 2³² of them never overflows a `u64`.
pub fn small_values(rng: &mut Pcg32, count: usize) -> Vec<u64> {
    (0..count).map(|_| u64::from(rng.next_u32())).collect()
}

#[cfg(test)]
mod tests {
    use hardshell_core::rng::Pcg32;
    use hardshell_core::varint;

    use super::{encode_all, random_bytes, small_values, varint_values};

    #[test]
    fn varint_values_cover_every_length_evenly() {
        let values = varint_values(&mut Pcg32::new(1, 2), 10_000);
        let mut counts = [0_usize; varint::MAX_LEN];
        for &value in &values {
            let len = varint::encode_u64(value, &mut Vec::new());
            counts[len - 1] += 1;
        }
        // Each of the ten lengths gets about 1,000 of the 10,000 values.
        for (len, &count) in counts.iter().enumerate() {
            assert!((800..1_200).contains(&count), "length {}: {count}", len + 1);
        }
    }

    #[test]
    fn encode_all_concatenates_the_encodings() {
        assert_eq!(encode_all(&[1, 300, 0]), [0x01, 0xAC, 0x02, 0x00]);
        assert_eq!(encode_all(&[]), Vec::<u8>::new());
    }

    #[test]
    fn small_values_stay_below_two_to_the_32() {
        let values = small_values(&mut Pcg32::new(3, 4), 1_000);
        assert_eq!(values.len(), 1_000);
        assert!(values.iter().all(|&value| value < 1 << 32));
        assert!(values.iter().any(|&value| value >= 1 << 31));
    }

    #[test]
    fn random_bytes_has_the_length_asked_for() {
        assert_eq!(random_bytes(&mut Pcg32::new(5, 6), 4096).len(), 4096);
        assert!(random_bytes(&mut Pcg32::new(5, 6), 0).is_empty());
    }
}
