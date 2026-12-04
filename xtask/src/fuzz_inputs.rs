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

//! The inputs a fuzz run tries: every corpus file in order, then mutations of them.
//!
//! The fuzzer doesn't see which branches an input reached, so the corpus never grows during a
//! run, and each mutated input starts again from a corpus file. The inputs therefore depend only
//! on the seed, the target's name, and the corpus, which is what lets a run be repeated exactly
//! (invariant 7 in `docs/subsystems/xtask.md`).

use hardshell_core::crc32c;
use hardshell_core::rng::Pcg32;

use crate::fuzz_targets::Target;

/// The most mutations stacked on one input.
const MAX_STACK: u64 = 4;

/// The most bytes one insertion adds.
const MAX_INSERT: usize = 8;

/// The most bytes one deletion removes.
const MAX_DELETE: usize = 8;

/// Values that sit on the edges where parsers go wrong: zero and one, powers of two and the
/// numbers beside them, and the limits of signed and unsigned integers. Each is written in 1,
/// 2, 4, or 8 bytes, so `u64::MAX` also stands for −1 in every width.
const INTERESTING: [u64; 29] = [
    0,
    1,
    2,
    7,
    8,
    16,
    32,
    64,
    100,
    127,
    128,
    255,
    256,
    1_000,
    1_024,
    4_096,
    32_767,
    32_768,
    65_535,
    65_536,
    0x7FFF_FFFF,
    0x8000_0000,
    0xFFFF_FFFF,
    0x1_0000_0000,
    0x7FFF_FFFF_FFFF_FFFF,
    0x8000_0000_0000_0000,
    u64::MAX - 1,
    u64::MAX,
    1 << 40,
];

/// The stream of inputs for one target.
#[derive(Debug)]
pub(crate) struct Inputs {
    corpus: Vec<Vec<u8>>,
    /// How many corpus files have been handed out.
    replayed: usize,
    rng: Pcg32,
    mutate: Option<fn(&mut Pcg32, &mut Vec<u8>)>,
    max_len: usize,
}

impl Inputs {
    /// Creates the stream for `target` over `corpus`, in the order given.
    ///
    /// The random numbers come from `seed` and a stream named by the target, so the same seed
    /// gives each target its own inputs, and a target's inputs don't change when another target
    /// is added or removed.
    pub(crate) fn new(target: &Target, corpus: Vec<Vec<u8>>, seed: u64) -> Inputs {
        Inputs {
            corpus,
            replayed: 0,
            rng: Pcg32::new(seed, u64::from(crc32c(target.name.as_bytes()))),
            mutate: target.mutate,
            max_len: target.max_len,
        }
    }

    /// Writes the next corpus file into `out`, replacing what it held, and returns `true`.
    /// Returns `false`, leaving `out` alone, once every corpus file has been handed out.
    pub(crate) fn next_corpus(&mut self, out: &mut Vec<u8>) -> bool {
        let Some(file) = self.corpus.get(self.replayed) else {
            return false;
        };
        out.clear();
        out.extend_from_slice(file);
        self.replayed += 1;
        true
    }

    /// Writes a new mutated input into `out`, replacing what it held: a random corpus file (or
    /// the empty input, when the corpus is empty) with one to four mutations, cut to the
    /// target's longest input.
    pub(crate) fn mutate(&mut self, out: &mut Vec<u8>) {
        out.clear();
        if !self.corpus.is_empty() {
            let pick = index(&mut self.rng, self.corpus.len());
            if let Some(file) = self.corpus.get(pick) {
                out.extend_from_slice(file);
            }
        }
        for _ in 0..=self.rng.below(MAX_STACK) {
            self.mutate_once(out);
        }
        out.truncate(self.max_len);
    }

    /// Applies one mutation, chosen at random, to `input`.
    fn mutate_once(&mut self, input: &mut Vec<u8>) {
        let kinds = if self.mutate.is_some() { 6 } else { 5 };
        match self.rng.below(kinds) {
            0 => flip_bit(&mut self.rng, input),
            1 => insert_bytes(&mut self.rng, input),
            2 => delete_bytes(&mut self.rng, input),
            3 => splice(&mut self.rng, input, &self.corpus),
            4 => write_interesting(&mut self.rng, input),
            _ => {
                if let Some(mutate) = self.mutate {
                    mutate(&mut self.rng, input);
                }
            }
        }
    }
}

/// A random index below `bound`, which must be above 0.
fn index(rng: &mut Pcg32, bound: usize) -> usize {
    let bound =
        u64::try_from(bound).expect("a `usize` fits in a `u64` on every target hardshellDB builds");
    usize::try_from(rng.below(bound)).expect("a number below a `usize` bound fits in a `usize`")
}

/// Flips one random bit. The empty input has no bit to flip, so it stays empty.
fn flip_bit(rng: &mut Pcg32, input: &mut [u8]) {
    if input.is_empty() {
        return;
    }
    let bit = index(rng, input.len().saturating_mul(8));
    if let Some(byte) = input.get_mut(bit / 8) {
        *byte ^= 1 << (bit % 8);
    }
}

/// Inserts 1 to [`MAX_INSERT`] random bytes at a random offset, which may be the end.
fn insert_bytes(rng: &mut Pcg32, input: &mut Vec<u8>) {
    let at = index(rng, input.len() + 1);
    let mut bytes = [0; MAX_INSERT];
    let count = 1 + index(rng, MAX_INSERT);
    let bytes = &mut bytes[..count];
    rng.fill(bytes);
    input.splice(at..at, bytes.iter().copied());
}

/// Deletes 1 to [`MAX_DELETE`] bytes from a random offset, never past the end. The empty input
/// has nothing to delete, so it stays empty.
fn delete_bytes(rng: &mut Pcg32, input: &mut Vec<u8>) {
    if input.is_empty() {
        return;
    }
    let at = index(rng, input.len());
    let count = 1 + index(rng, MAX_DELETE.min(input.len() - at));
    input.drain(at..at + count);
}

/// Keeps a random prefix of `input` and appends a random suffix of a random corpus file, so
/// parts of two inputs meet. With no corpus, `input` stays as it is.
fn splice(rng: &mut Pcg32, input: &mut Vec<u8>, corpus: &[Vec<u8>]) {
    if corpus.is_empty() {
        return;
    }
    let Some(other) = corpus.get(index(rng, corpus.len())) else {
        return;
    };
    let cut = index(rng, input.len() + 1);
    let from = index(rng, other.len() + 1);
    input.truncate(cut);
    input.extend_from_slice(other.get(from..).unwrap_or_default());
}

/// Overwrites 1, 2, 4, or 8 bytes at a random offset with one of the [`INTERESTING`] values, in
/// little- or big-endian order. An input shorter than the value is first padded with zeros.
fn write_interesting(rng: &mut Pcg32, input: &mut Vec<u8>) {
    let value = INTERESTING[index(rng, INTERESTING.len())];
    let width = [1, 2, 4, 8][index(rng, 4)];
    let bytes = if rng.below(2) == 0 {
        value.to_le_bytes()
    } else {
        // The low `width` bytes of a big-endian value are its last ones; reversing the
        // little-endian bytes puts them first.
        let mut bytes = value.to_le_bytes();
        bytes[..width].reverse();
        bytes
    };
    if input.len() < width {
        input.resize(width, 0);
    }
    let at = index(rng, input.len() - width + 1);
    input[at..at + width].copy_from_slice(&bytes[..width]);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use hardshell_core::rng::Pcg32;

    use super::{
        INTERESTING, Inputs, MAX_DELETE, MAX_INSERT, delete_bytes, flip_bit, insert_bytes, splice,
        write_interesting,
    };
    use crate::fuzz_targets::Target;

    fn accept(_: &[u8]) -> Result<(), String> {
        Ok(())
    }

    const PLAIN: Target = Target {
        name: "plain",
        run: accept,
        mutate: None,
        max_len: 64,
    };

    fn corpus() -> Vec<Vec<u8>> {
        vec![b"first".to_vec(), Vec::new(), b"the third input".to_vec()]
    }

    /// The corpus, then `count` mutated inputs.
    fn log(target: &Target, corpus: Vec<Vec<u8>>, seed: u64, count: usize) -> Vec<Vec<u8>> {
        let mut inputs = Inputs::new(target, corpus, seed);
        let mut input = Vec::new();
        let mut tried = Vec::new();
        while inputs.next_corpus(&mut input) {
            tried.push(input.clone());
        }
        for _ in 0..count {
            inputs.mutate(&mut input);
            tried.push(input.clone());
        }
        tried
    }

    #[test]
    fn the_same_seed_and_corpus_give_the_same_inputs() {
        let first = log(&PLAIN, corpus(), 7, 10_000);
        assert_eq!(first, log(&PLAIN, corpus(), 7, 10_000));
    }

    #[test]
    fn another_seed_gives_other_inputs() {
        let mutated = |seed| log(&PLAIN, corpus(), seed, 1_000).split_off(3);
        assert_ne!(mutated(7), mutated(8));
    }

    #[test]
    fn another_target_name_gives_other_inputs() {
        static RENAMED: Target = Target {
            name: "renamed",
            ..PLAIN
        };
        let mutated = |target| log(target, corpus(), 7, 1_000).split_off(3);
        assert_ne!(mutated(&PLAIN), mutated(&RENAMED));
    }

    #[test]
    fn the_corpus_comes_first_in_its_order() {
        let tried = log(&PLAIN, corpus(), 7, 0);
        assert_eq!(tried, corpus());
    }

    #[test]
    fn next_corpus_leaves_the_buffer_alone_at_the_end() {
        let mut inputs = Inputs::new(&PLAIN, vec![b"only".to_vec()], 0);
        let mut input = b"previous".to_vec();
        assert!(inputs.next_corpus(&mut input));
        assert_eq!(input, b"only");
        assert!(!inputs.next_corpus(&mut input));
        assert_eq!(input, b"only");
    }

    #[test]
    fn mutated_inputs_stay_within_the_longest_input() {
        static SHORT: Target = Target {
            name: "short",
            max_len: 6,
            ..PLAIN
        };
        let tried = log(&SHORT, corpus(), 1, 10_000);
        let longest = tried[3..].iter().map(Vec::len).max().unwrap();
        assert_eq!(longest, 6);
        // Corpus files are replayed whole, even past the limit.
        assert_eq!(tried[2], b"the third input");
    }

    #[test]
    fn an_empty_corpus_starts_from_the_empty_input() {
        let tried = log(&PLAIN, Vec::new(), 3, 1_000);
        assert_eq!(tried.len(), 1_000);
        assert!(tried.iter().any(Vec::is_empty));
        assert!(tried.iter().any(|input| !input.is_empty()));
    }

    #[test]
    fn the_targets_own_mutation_is_used() {
        fn mark(_: &mut Pcg32, input: &mut Vec<u8>) {
            input.push(0xEE);
        }
        static MARKED: Target = Target {
            name: "marked",
            mutate: Some(mark),
            ..PLAIN
        };
        let tried = log(&MARKED, vec![Vec::new()], 5, 1_000);
        assert!(tried.iter().any(|input| input.contains(&0xEE)));
    }

    #[test]
    fn flip_bit_changes_exactly_one_bit() {
        let mut rng = Pcg32::new(1, 0);
        for _ in 0..1_000 {
            let mut input = b"abcdef".to_vec();
            flip_bit(&mut rng, &mut input);
            let changed: u32 = input
                .iter()
                .zip(b"abcdef")
                .map(|(a, b)| (a ^ b).count_ones())
                .sum();
            assert_eq!(changed, 1, "input {input:02x?}");
        }
        let mut empty = Vec::new();
        flip_bit(&mut rng, &mut empty);
        assert!(empty.is_empty());
    }

    #[test]
    fn insert_adds_up_to_eight_bytes_and_keeps_the_rest() {
        let mut rng = Pcg32::new(2, 0);
        let mut counts = [false; MAX_INSERT + 1];
        for _ in 0..1_000 {
            let mut input = b"abcdef".to_vec();
            insert_bytes(&mut rng, &mut input);
            let added = input.len() - 6;
            assert!((1..=MAX_INSERT).contains(&added), "input {input:02x?}");
            counts[added] = true;
            // Removing the inserted run gives back the original, for one of its offsets.
            let restored = (0..=6).any(|at| {
                let mut copy = input.clone();
                copy.drain(at..at + added);
                copy == b"abcdef"
            });
            assert!(restored, "input {input:02x?}");
        }
        assert_eq!(counts[1..], [true; MAX_INSERT]);
        let mut empty = Vec::new();
        insert_bytes(&mut rng, &mut empty);
        assert!((1..=MAX_INSERT).contains(&empty.len()));
    }

    #[test]
    fn delete_removes_up_to_eight_bytes_from_one_place() {
        let mut rng = Pcg32::new(3, 0);
        let original: Vec<u8> = (0..20).collect();
        for _ in 0..1_000 {
            let mut input = original.clone();
            delete_bytes(&mut rng, &mut input);
            let removed = original.len() - input.len();
            assert!((1..=MAX_DELETE).contains(&removed), "input {input:02x?}");
            let at = input
                .iter()
                .zip(&original)
                .take_while(|(a, b)| a == b)
                .count();
            assert_eq!(input[at..], original[at + removed..], "input {input:02x?}");
        }
        let mut short = vec![9];
        delete_bytes(&mut rng, &mut short);
        assert!(short.is_empty());
        delete_bytes(&mut rng, &mut short);
        assert!(short.is_empty());
    }

    #[test]
    fn splice_joins_a_prefix_and_a_corpus_suffix() {
        let mut rng = Pcg32::new(4, 0);
        let corpus = vec![b"0123456789".to_vec()];
        for _ in 0..1_000 {
            let mut input = b"abcdef".to_vec();
            splice(&mut rng, &mut input, &corpus);
            let prefix = input
                .iter()
                .take_while(|byte| byte.is_ascii_lowercase())
                .count();
            assert_eq!(input[..prefix], b"abcdef"[..prefix], "input {input:02x?}");
            assert!(corpus[0].ends_with(&input[prefix..]), "input {input:02x?}");
        }
        let mut input = b"abc".to_vec();
        splice(&mut rng, &mut input, &[]);
        assert_eq!(input, b"abc");
    }

    #[test]
    fn write_interesting_overwrites_in_place() {
        let mut rng = Pcg32::new(5, 0);
        for _ in 0..1_000 {
            let mut input = vec![0xAA; 16];
            write_interesting(&mut rng, &mut input);
            assert_eq!(input.len(), 16);
            let changed: Vec<usize> = (0..16).filter(|&at| input[at] != 0xAA).collect();
            if let (Some(&first), Some(&last)) = (changed.first(), changed.last()) {
                assert!(last - first < 8, "input {input:02x?}");
            }
        }
    }

    #[test]
    fn write_interesting_pads_a_short_input_and_writes_both_orders() {
        let mut rng = Pcg32::new(6, 0);
        let mut widths = BTreeSet::new();
        let (mut little, mut big) = (false, false);
        for _ in 0..10_000 {
            let mut input = Vec::new();
            write_interesting(&mut rng, &mut input);
            let width = input.len();
            widths.insert(width);
            let reversed: Vec<u8> = input.iter().rev().copied().collect();
            let listed = INTERESTING.iter().any(|&value| {
                let low = &value.to_le_bytes()[..width];
                low == input || low == reversed
            });
            assert!(listed, "input {input:02x?}");
            // 32,767 in two bytes is `ff 7f` in little-endian order and `7f ff` in big-endian
            // order, and no other listed value gives either.
            little |= input == [0xFF, 0x7F];
            big |= input == [0x7F, 0xFF];
        }
        assert_eq!(widths, BTreeSet::from([1, 2, 4, 8]));
        assert!(little && big);
    }
}
