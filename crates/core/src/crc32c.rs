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

//! The CRC-32C checksum that every page and every WAL frame carries (ADR-0014, CRC-32C on every
//! page and frame).
//!
//! A cyclic redundancy check (CRC) treats its input as one long binary number, divides it by a
//! fixed polynomial, and keeps the 32-bit remainder. CRC-32C uses the Castagnoli polynomial,
//! which detects more error patterns at the lengths a database writes than the IEEE 802.3
//! polynomial of PNG and zlib does. The two give different values, so they can't be swapped.
//!
//! This version is software only, with no `unsafe` and no CPU-specific instructions (ADR-0005,
//! no `unsafe` code). It uses the slice-by-8 method: eight lookup tables of 256 entries each let
//! it process eight bytes per step instead of one. A `const fn` builds the tables at compile
//! time, so nothing runs at startup to build them.

/// The Castagnoli polynomial `0x1EDC6F41`, with its bits reversed, because CRC-32C processes
/// each byte least significant bit first.
const POLYNOMIAL: u32 = 0x82F6_3B78;

/// The slice-by-8 tables. Entry `TABLES[k][b]` is the CRC state that byte `b` leaves after it
/// and `k` zero bytes have been processed, starting from a state of zero.
const TABLES: [[u32; 256]; 8] = make_tables();

/// Advances a CRC state over one zero byte, one bit at a time: the definition that the tables
/// speed up.
const fn shift_byte(mut crc: u32) -> u32 {
    let mut bit = 0;
    while bit < 8 {
        crc = if crc & 1 == 1 {
            (crc >> 1) ^ POLYNOMIAL
        } else {
            crc >> 1
        };
        bit += 1;
    }
    crc
}

/// Builds [`TABLES`]. Each table is the one before it shifted over one more zero byte.
const fn make_tables() -> [[u32; 256]; 8] {
    let mut tables = [[0; 256]; 8];
    // Two counters instead of one, because `From` can't be called in a `const fn`, and an `as`
    // conversion is what `rust.md` asks code to avoid.
    let mut index: usize = 0;
    let mut byte: u32 = 0;
    while index < 256 {
        let mut crc = byte;
        let mut k = 0;
        while k < 8 {
            crc = shift_byte(crc);
            tables[k][index] = crc;
            k += 1;
        }
        index += 1;
        byte += 1;
    }
    tables
}

/// Returns the CRC-32C of `bytes`.
///
/// It gives the same result as feeding `bytes` to a [`Crc32c`] in any number of pieces. The
/// CRC-32C of no bytes is 0.
///
/// # Examples
///
/// ```
/// use hardshell_core::crc32c;
///
/// // The standard check value: the CRC-32C of the ASCII digits 1 to 9.
/// assert_eq!(crc32c(b"123456789"), 0xE306_9283);
/// ```
pub fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc = Crc32c::new();
    crc.update(bytes);
    crc.finish()
}

/// A CRC-32C computed over data that arrives in pieces, such as a WAL frame's header and the
/// page image that follows it.
///
/// [`finish`](Crc32c::finish) borrows the state rather than consuming it, so a caller can read
/// the CRC of the data so far and then keep adding to it.
///
/// # Examples
///
/// ```
/// use hardshell_core::{Crc32c, crc32c};
///
/// let mut crc = Crc32c::new();
/// crc.update(b"1234");
/// crc.update(b"56789");
/// assert_eq!(crc.finish(), crc32c(b"123456789"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Crc32c {
    /// The running state, with every bit inverted, as CRC-32C starts and ends.
    state: u32,
}

impl Crc32c {
    /// Starts a CRC-32C over no bytes.
    pub fn new() -> Crc32c {
        Crc32c { state: !0 }
    }

    /// Adds `bytes` to the data the CRC covers.
    pub fn update(&mut self, bytes: &[u8]) {
        let mut crc = self.state;
        let (blocks, rest) = bytes.as_chunks::<8>();
        for &[b0, b1, b2, b3, b4, b5, b6, b7] in blocks {
            // The state lines up with the first four bytes. Each byte then looks up how far
            // the rest of the block shifts it, and the eight lookups combine with XOR.
            let [s0, s1, s2, s3] = (crc ^ u32::from_le_bytes([b0, b1, b2, b3])).to_le_bytes();
            crc = TABLES[7][usize::from(s0)]
                ^ TABLES[6][usize::from(s1)]
                ^ TABLES[5][usize::from(s2)]
                ^ TABLES[4][usize::from(s3)]
                ^ TABLES[3][usize::from(b4)]
                ^ TABLES[2][usize::from(b5)]
                ^ TABLES[1][usize::from(b6)]
                ^ TABLES[0][usize::from(b7)];
        }
        for &byte in rest {
            let [low, ..] = crc.to_le_bytes();
            crc = TABLES[0][usize::from(low ^ byte)] ^ (crc >> 8);
        }
        self.state = crc;
    }

    /// Returns the CRC-32C of every byte added so far.
    pub fn finish(&self) -> u32 {
        !self.state
    }
}

impl Default for Crc32c {
    /// Starts a CRC-32C over no bytes, as [`Crc32c::new`] does.
    fn default() -> Crc32c {
        Crc32c::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{Crc32c, crc32c};
    use crate::rng::Pcg32;
    use crate::testing::check;

    /// Returns a number from 0 up to but not including `bound`.
    fn below(rng: &mut Pcg32, bound: usize) -> usize {
        usize::try_from(rng.below(u64::try_from(bound).unwrap())).unwrap()
    }

    /// Random bytes of a random length from 0 to 300, which covers every remainder after the
    /// eight-byte blocks.
    fn random_bytes(rng: &mut Pcg32) -> Vec<u8> {
        let mut bytes = vec![0; below(rng, 301)];
        rng.fill(&mut bytes);
        bytes
    }

    /// The definition of CRC-32C, one bit at a time, written apart from the tables so a mistake
    /// in either one fails the tests.
    fn bitwise_reference(bytes: &[u8]) -> u32 {
        let mut crc: u32 = 0xFFFF_FFFF;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0x82F6_3B78
                } else {
                    crc >> 1
                };
            }
        }
        crc ^ 0xFFFF_FFFF
    }

    #[test]
    fn matches_check_value() {
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
    }

    /// The examples in RFC 3720 (iSCSI), appendix B.4. The RFC doesn't say in which order it
    /// prints a CRC's bytes; they match read least significant first, so its `aa 36 91 8a` is
    /// the value `0x8A91_36AA`.
    #[test]
    fn matches_rfc3720_vectors() {
        let ascending: Vec<u8> = (0..32).collect();
        let descending: Vec<u8> = (0..32).rev().collect();
        let read_command: [u8; 48] = [
            0x01, 0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x14, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x14,
            0x00, 0x00, 0x00, 0x18, 0x28, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        assert_eq!(crc32c(&[0x00; 32]), 0x8A91_36AA, "32 bytes of zeroes");
        assert_eq!(crc32c(&[0xff; 32]), 0x62A8_AB43, "32 bytes of ones");
        assert_eq!(crc32c(&ascending), 0x46DD_794E, "32 bytes from 00 to 1f");
        assert_eq!(crc32c(&descending), 0x113F_DB5C, "32 bytes from 1f to 00");
        assert_eq!(crc32c(&read_command), 0xD996_3A56, "an iSCSI read command");
    }

    #[test]
    fn empty_input_is_zero() {
        assert_eq!(crc32c(&[]), 0);
        assert_eq!(Crc32c::new().finish(), 0);
    }

    #[test]
    fn matches_bitwise_reference_on_random_inputs() {
        check(
            "crc32c matches the bitwise reference",
            2_000,
            random_bytes,
            |bytes| {
                assert_eq!(
                    crc32c(bytes),
                    bitwise_reference(bytes),
                    "input {bytes:02x?}"
                );
                Ok(())
            },
        );
    }

    #[test]
    fn split_updates_match_one_shot() {
        check(
            "split updates match one shot",
            2_000,
            |rng| {
                let bytes = random_bytes(rng);
                // The lengths of the pieces to pass to `update`, in order, adding up to the
                // whole input. A piece may be empty.
                let mut pieces = Vec::new();
                let mut left = bytes.len();
                while left > 0 {
                    let piece = below(rng, left + 1);
                    pieces.push(piece);
                    left -= piece;
                }
                (bytes, pieces)
            },
            |(bytes, pieces)| {
                let mut crc = Crc32c::new();
                let mut rest = bytes.as_slice();
                for &piece in pieces {
                    let (piece, after) = rest.split_at(piece);
                    crc.update(piece);
                    rest = after;
                }
                assert!(rest.is_empty(), "the pieces cover the input");
                assert_eq!(crc.finish(), crc32c(bytes), "input {bytes:02x?}");
                Ok(())
            },
        );
    }

    #[test]
    fn finish_leaves_the_state_to_continue() {
        let mut crc = Crc32c::new();
        crc.update(b"1234");
        assert_eq!(crc.finish(), crc32c(b"1234"));
        assert_eq!(crc.finish(), crc32c(b"1234"));
        crc.update(b"56789");
        assert_eq!(crc.finish(), 0xE306_9283);
    }

    #[test]
    fn default_matches_new() {
        assert_eq!(Crc32c::default(), Crc32c::new());
    }
}
