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

//! Variable-length integers (varints): a format that stores small numbers in fewer bytes, used
//! for lengths and counts inside pages.
//!
//! The format is unsigned LEB128 (little-endian base 128). Each byte holds seven bits of the
//! value, least significant group first, and its high bit says whether another byte follows. A
//! `u64` takes 1 to [`MAX_LEN`] bytes: 0 to 127 take one byte, and 300 takes two, `0xAC 0x02`.
//!
//! Signed values are first mapped with zigzag encoding, which interleaves negative and positive
//! numbers (0, −1, 1, −2, … become 0, 1, 2, 3, …), so a number near zero stays short whatever
//! its sign. Without it, −1 would take all 10 bytes.
//!
//! Decoding is strict, because varints are read from files that may be damaged or hostile. Each
//! value has exactly one encoding, the shortest one, and every other input fails with a
//! [`VarintError`] that says why. Decoding reads at most [`MAX_LEN`] bytes and never past the end
//! of its input.
//!
//! Varints don't keep numeric order when compared as bytes: 128 encodes as `0x80 0x01`, which
//! sorts before 1's `0x01`. Keys that must sort use the order-preserving encoding in
//! `hardshell-types` instead.
//!
//! # Examples
//!
//! ```
//! use hardshell_core::varint::{self, VarintError};
//!
//! let mut out = Vec::new();
//! assert_eq!(varint::encode_u64(300, &mut out), 2);
//! assert_eq!(varint::encode_i64(-1, &mut out), 1);
//! assert_eq!(out, [0xAC, 0x02, 0x01]);
//!
//! // Decoding returns the value and the number of bytes it used, so the caller knows where the
//! // next field starts.
//! assert_eq!(varint::decode_u64(&out), Ok((300, 2)));
//! assert_eq!(varint::decode_i64(&out[2..]), Ok((-1, 1)));
//!
//! // Zero written in two bytes is rejected: only the shortest encoding is valid.
//! assert_eq!(varint::decode_u64(&[0x80, 0x00]), Err(VarintError::Overlong));
//! ```

use std::fmt;

use crate::{SqlError, SqlState};

/// The most bytes one varint takes: a `u64` holds 64 bits, and ten 7-bit groups are the fewest
/// that cover them.
pub const MAX_LEN: usize = 10;

/// The bit that says another byte follows.
const CONTINUATION: u8 = 0x80;

/// The bits of a byte that hold the value.
const GROUP: u8 = 0x7F;

/// Appends the encoding of `value` to `out`, and returns the number of bytes appended, from 1 to
/// [`MAX_LEN`].
///
/// # Examples
///
/// ```
/// use hardshell_core::varint;
///
/// let mut out = vec![0xFF];
/// assert_eq!(varint::encode_u64(127, &mut out), 1);
/// assert_eq!(varint::encode_u64(128, &mut out), 2);
/// assert_eq!(out, [0xFF, 0x7F, 0x80, 0x01]);
/// ```
pub fn encode_u64(mut value: u64, out: &mut Vec<u8>) -> usize {
    let mut len = 1;
    loop {
        let [low, ..] = value.to_le_bytes();
        let group = low & GROUP;
        value >>= 7;
        if value == 0 {
            out.push(group);
            return len;
        }
        out.push(group | CONTINUATION);
        len += 1;
    }
}

/// Decodes the varint at the start of `input`, and returns its value and the number of bytes it
/// takes. Bytes after the varint are left unread.
///
/// # Errors
///
/// - [`VarintError::Truncated`] if `input` ends before the varint's last byte.
/// - [`VarintError::Overlong`] if the varint takes more bytes than its value needs.
/// - [`VarintError::Overflow`] if the varint goes past 64 bits.
///
/// # Examples
///
/// ```
/// use hardshell_core::varint::{self, VarintError};
///
/// assert_eq!(varint::decode_u64(&[0xAC, 0x02, 0x07]), Ok((300, 2)));
/// assert_eq!(varint::decode_u64(&[0xAC]), Err(VarintError::Truncated));
/// ```
pub fn decode_u64(input: &[u8]) -> Result<(u64, usize), VarintError> {
    let mut value: u64 = 0;
    let mut shift: u32 = 0;
    for (index, &byte) in input.iter().take(MAX_LEN).enumerate() {
        // The 10th byte holds bit 63 alone. Any other bit, or a continuation bit, would carry
        // the value past 64 bits.
        if index == MAX_LEN - 1 && byte > 1 {
            return Err(VarintError::Overflow);
        }
        value |= u64::from(byte & GROUP) << shift;
        if byte & CONTINUATION == 0 {
            // A last byte of zero adds nothing, so a shorter encoding of the value exists.
            if byte == 0 && index > 0 {
                return Err(VarintError::Overlong);
            }
            return Ok((value, index + 1));
        }
        shift += 7;
    }
    // Every byte read said another one follows. The 10th never does (it fails above), so the
    // input ended first.
    Err(VarintError::Truncated)
}

/// Appends the zigzag encoding of `value` to `out`, and returns the number of bytes appended,
/// from 1 to [`MAX_LEN`].
///
/// # Examples
///
/// ```
/// use hardshell_core::varint;
///
/// let mut out = Vec::new();
/// varint::encode_i64(-2, &mut out);
/// varint::encode_i64(2, &mut out);
/// assert_eq!(out, [0x03, 0x04]);
/// ```
pub fn encode_i64(value: i64, out: &mut Vec<u8>) -> usize {
    encode_u64(zigzag(value), out)
}

/// Decodes the zigzag-encoded varint at the start of `input`, and returns its value and the
/// number of bytes it takes. Bytes after the varint are left unread.
///
/// # Errors
///
/// The same as [`decode_u64`]: zigzag encoding maps every `u64` to exactly one `i64`, so it adds
/// no way to fail.
///
/// # Examples
///
/// ```
/// use hardshell_core::varint;
///
/// assert_eq!(varint::decode_i64(&[0x03]), Ok((-2, 1)));
/// ```
pub fn decode_i64(input: &[u8]) -> Result<(i64, usize), VarintError> {
    let (value, len) = decode_u64(input)?;
    Ok((unzigzag(value), len))
}

/// Maps 0, −1, 1, −2, … to 0, 1, 2, 3, …: the sign moves from the top bit to the bottom one.
fn zigzag(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)).cast_unsigned()
}

/// Undoes [`zigzag`].
fn unzigzag(value: u64) -> i64 {
    (value >> 1).cast_signed() ^ -((value & 1).cast_signed())
}

/// Why bytes aren't a valid varint.
///
/// Varints are read from inside pages, so each error means stored data is damaged, and each
/// reports [`SqlState::DATA_CORRUPTED`]. The three variants cover every way a byte string can
/// fail to start with a valid varint, so the enum is complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VarintError {
    /// The input ends while its last byte read still says another byte follows.
    Truncated,
    /// The varint takes more bytes than its value needs, such as `0x80 0x00` for 0. Accepting
    /// these would give one value two encodings.
    Overlong,
    /// The varint goes past 64 bits: its 10th byte holds a bit above bit 63, or says that an
    /// 11th byte follows.
    Overflow,
}

impl fmt::Display for VarintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            VarintError::Truncated => "varint ends before its last byte",
            VarintError::Overlong => "varint takes more bytes than its value needs",
            VarintError::Overflow => "varint goes past 64 bits",
        })
    }
}

impl std::error::Error for VarintError {}

impl SqlError for VarintError {
    fn sqlstate(&self) -> SqlState {
        match self {
            VarintError::Truncated | VarintError::Overlong | VarintError::Overflow => {
                SqlState::DATA_CORRUPTED
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::{MAX_LEN, VarintError, decode_i64, decode_u64, encode_i64, encode_u64};
    use crate::rng::Pcg32;
    use crate::testing::check;
    use crate::{SqlError, SqlState};

    /// A random value of a random width. Shifting by a random amount spreads the values over
    /// every width; most uniform 64-bit values would take all 10 bytes.
    fn random_width_value(rng: &mut Pcg32) -> u64 {
        rng.next_u64() >> rng.below(64)
    }

    fn encoded_u64(value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        let len = encode_u64(value, &mut out);
        assert_eq!(len, out.len(), "value {value}");
        out
    }

    fn encoded_i64(value: i64) -> Vec<u8> {
        let mut out = Vec::new();
        let len = encode_i64(value, &mut out);
        assert_eq!(len, out.len(), "value {value}");
        out
    }

    /// The number of bytes a value needs, worked out from its highest set bit rather than by
    /// encoding it.
    fn width(value: u64) -> usize {
        let bits = 64 - usize::try_from(value.leading_zeros()).unwrap();
        bits.div_ceil(7).max(1)
    }

    /// A second decoder, written differently from the real one so a mistake in either fails the
    /// tests: it finds the last byte first, adds up the groups in 128 bits, and then judges the
    /// whole encoding.
    fn model_decode(input: &[u8]) -> Result<(u64, usize), VarintError> {
        let Some(end) = input.iter().position(|&byte| byte < 0x80) else {
            return Err(if input.len() >= MAX_LEN {
                VarintError::Overflow
            } else {
                VarintError::Truncated
            });
        };
        let len = end + 1;
        if len > MAX_LEN {
            return Err(VarintError::Overflow);
        }
        let wide = input[..len]
            .iter()
            .rev()
            .fold(0_u128, |acc, &byte| (acc << 7) | u128::from(byte & 0x7F));
        let Ok(value) = u64::try_from(wide) else {
            return Err(VarintError::Overflow);
        };
        if len > 1 && input[end] == 0 {
            return Err(VarintError::Overlong);
        }
        Ok((value, len))
    }

    /// Checks `input` against the model, and checks that an accepted varint is the one encoding
    /// of its value.
    fn check_against_model(input: &[u8]) {
        let decoded = decode_u64(input);
        assert_eq!(decoded, model_decode(input), "input {input:02x?}");
        if let Ok((value, len)) = decoded {
            assert_eq!(encoded_u64(value), input[..len], "input {input:02x?}");
        }
        let signed = decode_i64(input).map(|(_, len)| len);
        assert_eq!(signed, decoded.map(|(_, len)| len), "input {input:02x?}");
    }

    #[test]
    fn encodes_known_values() {
        assert_eq!(encoded_u64(0), [0x00]);
        assert_eq!(encoded_u64(1), [0x01]);
        assert_eq!(encoded_u64(127), [0x7F]);
        assert_eq!(encoded_u64(128), [0x80, 0x01]);
        assert_eq!(encoded_u64(300), [0xAC, 0x02]);
        assert_eq!(encoded_u64(16_383), [0xFF, 0x7F]);
        assert_eq!(encoded_u64(16_384), [0x80, 0x80, 0x01]);
        assert_eq!(
            encoded_u64(1 << 63),
            [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01]
        );
        assert_eq!(
            encoded_u64(u64::MAX),
            [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]
        );
    }

    #[test]
    fn zigzag_keeps_small_magnitudes_short() {
        assert_eq!(encoded_i64(0), [0x00]);
        assert_eq!(encoded_i64(-1), [0x01]);
        assert_eq!(encoded_i64(1), [0x02]);
        assert_eq!(encoded_i64(-2), [0x03]);
        assert_eq!(encoded_i64(63), [0x7E]);
        assert_eq!(encoded_i64(-64), [0x7F]);
        assert_eq!(encoded_i64(64), [0x80, 0x01]);
        assert_eq!(encoded_i64(i64::MAX), encoded_u64(u64::MAX - 1));
        assert_eq!(encoded_i64(i64::MIN), encoded_u64(u64::MAX));
    }

    #[test]
    fn encode_appends_and_returns_its_length() {
        let mut out = vec![0xAA];
        assert_eq!(encode_u64(300, &mut out), 2);
        assert_eq!(encode_i64(-1, &mut out), 1);
        assert_eq!(out, [0xAA, 0xAC, 0x02, 0x01]);
    }

    #[test]
    fn round_trips_every_width() {
        for len in 1..=MAX_LEN {
            let lowest = if len == 1 { 0 } else { 1 << (7 * (len - 1)) };
            let highest = if len == MAX_LEN {
                u64::MAX
            } else {
                (1 << (7 * len)) - 1
            };
            for value in [lowest, highest] {
                let bytes = encoded_u64(value);
                assert_eq!(bytes.len(), len, "value {value}");
                assert_eq!(decode_u64(&bytes), Ok((value, len)), "value {value}");
            }
        }

        check(
            "u64 varints round-trip",
            10_000,
            random_width_value,
            |&value| {
                let bytes = encoded_u64(value);
                assert_eq!(bytes.len(), width(value), "value {value}");
                assert_eq!(
                    decode_u64(&bytes),
                    Ok((value, bytes.len())),
                    "value {value}"
                );
                Ok(())
            },
        );
    }

    #[test]
    fn round_trips_signed_values() {
        for value in [0, 1, -1, 63, -64, 64, -65, i64::MAX, i64::MIN, i64::MIN + 1] {
            let bytes = encoded_i64(value);
            assert_eq!(
                decode_i64(&bytes),
                Ok((value, bytes.len())),
                "value {value}"
            );
        }

        check(
            "i64 varints round-trip",
            10_000,
            |rng| {
                let magnitude = random_width_value(rng).cast_signed();
                if rng.below(2) == 0 {
                    magnitude
                } else {
                    !magnitude
                }
            },
            |&value| {
                let bytes = encoded_i64(value);
                assert!((1..=MAX_LEN).contains(&bytes.len()), "value {value}");
                assert_eq!(
                    decode_i64(&bytes),
                    Ok((value, bytes.len())),
                    "value {value}"
                );
                Ok(())
            },
        );
    }

    #[test]
    fn decode_stops_after_the_last_byte() {
        assert_eq!(decode_u64(&[0xAC, 0x02, 0xFF]), Ok((300, 2)));
        assert_eq!(decode_i64(&[0x03, 0x80]), Ok((-2, 1)));
    }

    #[test]
    fn accepts_values_in_the_10th_byte() {
        let top_bit = [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01];
        let all_bits = [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01];
        assert_eq!(decode_u64(&top_bit), Ok((1 << 63, 10)));
        assert_eq!(decode_u64(&all_bits), Ok((u64::MAX, 10)));
        assert_eq!(decode_i64(&all_bits), Ok((i64::MIN, 10)));
    }

    #[test]
    fn rejects_truncated() {
        let inputs: [&[u8]; 4] = [&[], &[0x80], &[0xFF, 0xFF], &[0xFF; 9]];
        for input in inputs {
            assert_eq!(
                decode_u64(input),
                Err(VarintError::Truncated),
                "input {input:02x?}"
            );
            assert_eq!(
                decode_i64(input),
                Err(VarintError::Truncated),
                "input {input:02x?}"
            );
        }
    }

    #[test]
    fn rejects_overlong() {
        let inputs: [&[u8]; 4] = [
            &[0x80, 0x00],
            &[0xFF, 0x00],
            &[0x81, 0x80, 0x00],
            &[0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x00],
        ];
        for input in inputs {
            assert_eq!(
                decode_u64(input),
                Err(VarintError::Overlong),
                "input {input:02x?}"
            );
            assert_eq!(
                decode_i64(input),
                Err(VarintError::Overlong),
                "input {input:02x?}"
            );
        }
    }

    #[test]
    fn rejects_overflow() {
        let inputs: [&[u8]; 4] = [
            // A value bit above bit 63.
            &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x02],
            &[0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x7F],
            // A 10th byte that says an 11th follows, whether or not the input has one.
            &[
                0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x81, 0x00,
            ],
            &[0xFF; 10],
        ];
        for input in inputs {
            assert_eq!(
                decode_u64(input),
                Err(VarintError::Overflow),
                "input {input:02x?}"
            );
            assert_eq!(
                decode_i64(input),
                Err(VarintError::Overflow),
                "input {input:02x?}"
            );
        }
    }

    #[test]
    fn matches_the_model_on_every_input_up_to_two_bytes() {
        check_against_model(&[]);
        for first in 0..=u8::MAX {
            check_against_model(&[first]);
            for second in 0..=u8::MAX {
                check_against_model(&[first, second]);
            }
        }
    }

    #[test]
    fn matches_the_model_on_random_inputs() {
        check(
            "the decoder matches the model",
            100_000,
            |rng| {
                let len = rng.below(u64::try_from(MAX_LEN + 3).unwrap());
                let mut input = Vec::new();
                for _ in 0..len {
                    // Three bytes in four say another follows, so long and overflowing
                    // encodings are common; uniform bytes would end most inputs after one or
                    // two.
                    let [byte, ..] = rng.next_u32().to_le_bytes();
                    input.push(if rng.below(4) == 0 {
                        byte & 0x7F
                    } else {
                        byte | 0x80
                    });
                }
                input
            },
            |input| {
                check_against_model(input);
                Ok(())
            },
        );
    }

    #[test]
    fn errors_format_as_one_lowercase_line() {
        assert_eq!(
            VarintError::Truncated.to_string(),
            "varint ends before its last byte"
        );
        assert_eq!(
            VarintError::Overlong.to_string(),
            "varint takes more bytes than its value needs"
        );
        assert_eq!(
            VarintError::Overflow.to_string(),
            "varint goes past 64 bits"
        );
    }

    #[test]
    fn errors_report_data_corrupted() {
        for err in [
            VarintError::Truncated,
            VarintError::Overlong,
            VarintError::Overflow,
        ] {
            assert_eq!(err.sqlstate(), SqlState::DATA_CORRUPTED, "{err:?}");
            assert!(err.source().is_none(), "{err:?}");
        }
    }
}
