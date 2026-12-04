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

//! The fuzz targets: one for each parser or decoder of outside data, each feeding an input to
//! the code under test and checking what it did.
//!
//! The task that builds a parser registers its target in [`TARGETS`] and adds its seed inputs
//! to `fuzz/corpus/<name>/`, in the same change (`docs/subsystems/xtask.md`).

use hardshell_core::rng::Pcg32;
use hardshell_core::varint::{self, VarintError};

/// One fuzz target.
#[derive(Debug)]
pub(crate) struct Target {
    /// The target's name, as `--target` takes it and as the folders under `fuzz/` are named.
    pub(crate) name: &'static str,
    /// Feeds one input to the code under test. Returns `Ok` when the code accepted or rejected
    /// the input correctly, and `Err` with what went wrong when it broke a rule the target
    /// checks. A panic is caught and reported by the fuzzer.
    pub(crate) run: fn(&[u8]) -> Result<(), String>,
    /// The target's own mutation, which knows the input's format, if it has one.
    pub(crate) mutate: Option<fn(&mut Pcg32, &mut Vec<u8>)>,
    /// The longest input that mutation makes. Corpus files are replayed whole, however long.
    pub(crate) max_len: usize,
}

/// Every registered target, in the order a run without `--target` fuzzes them.
pub(crate) static TARGETS: &[Target] = &[VARINT];

/// Returns the registered target named `name`.
pub(crate) fn find(name: &str) -> Option<&'static Target> {
    TARGETS.iter().find(|target| target.name == name)
}

/// The variable-length integer decoder in `hardshell_core::varint`, which reads lengths and
/// counts from inside pages.
const VARINT: Target = Target {
    name: "varint",
    run: fuzz_varint,
    mutate: Some(mutate_varint),
    // A varint takes at most 10 bytes; the rest checks that the decoder leaves later bytes
    // alone.
    max_len: 32,
};

/// Decodes `input` as an unsigned and as a signed varint, and checks the two results.
fn fuzz_varint(input: &[u8]) -> Result<(), String> {
    judge_varint(input, varint::decode_u64(input), varint::decode_i64(input))
}

/// Checks what the two decoders made of `input`: both reject it with the same error, or both
/// accept the same bytes, which are the one encoding of each value.
fn judge_varint(
    input: &[u8],
    unsigned: Result<(u64, usize), VarintError>,
    signed: Result<(i64, usize), VarintError>,
) -> Result<(), String> {
    match (unsigned, signed) {
        (Ok((value, len)), Ok((signed_value, signed_len))) => {
            if len != signed_len {
                return Err(format!(
                    "decode_u64 and decode_i64 report different lengths: {len} and {signed_len}"
                ));
            }
            if len > varint::MAX_LEN {
                return Err(format!(
                    "decode_u64 reports a length of {len}, over the limit of {}",
                    varint::MAX_LEN
                ));
            }
            let Some(read) = input.get(..len) else {
                return Err(format!(
                    "decode_u64 reports a length of {len} for a {}-byte input",
                    input.len()
                ));
            };
            let mut again = Vec::with_capacity(varint::MAX_LEN);
            varint::encode_u64(value, &mut again);
            if again != read {
                return Err(format!(
                    "{value} was read from {read:02x?} but encodes as {again:02x?}"
                ));
            }
            again.clear();
            varint::encode_i64(signed_value, &mut again);
            if again != read {
                return Err(format!(
                    "{signed_value} was read from {read:02x?} but encodes as {again:02x?}"
                ));
            }
            Ok(())
        }
        (Err(error), Err(signed_error)) if error == signed_error => Ok(()),
        (unsigned, signed) => Err(format!(
            "decode_u64 gave {unsigned:?} but decode_i64 gave {signed:?}"
        )),
    }
}

/// Replaces the start of `input` with bytes shaped like a varint: a valid one of a random
/// width, an overlong one, or a run of bytes that each say another byte follows, which ends up
/// truncated or past 64 bits. The rest of `input` stays after it.
fn mutate_varint(rng: &mut Pcg32, input: &mut Vec<u8>) {
    let mut head = Vec::with_capacity(varint::MAX_LEN + 2);
    match rng.below(3) {
        0 => {
            varint::encode_u64(random_width_value(rng), &mut head);
        }
        1 => {
            // The last byte of a valid varint, told that another follows, then one or two
            // bytes that add nothing: a longer encoding of the same value.
            varint::encode_u64(random_width_value(rng), &mut head);
            if let Some(last) = head.last_mut() {
                *last |= 0x80;
            }
            if rng.below(2) == 0 {
                head.push(0x80);
            }
            head.push(0x00);
        }
        _ => {
            for _ in 0..=rng.below(11) {
                let [byte, ..] = rng.next_u32().to_le_bytes();
                head.push(byte | 0x80);
            }
        }
    }
    let end = head.len().min(input.len());
    input.splice(..end, head);
}

/// A random value of a random width. Shifting by a random amount spreads the values over every
/// width; most uniform 64-bit values would take all 10 bytes.
fn random_width_value(rng: &mut Pcg32) -> u64 {
    rng.next_u64() >> rng.below(64)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use hardshell_core::rng::Pcg32;
    use hardshell_core::varint::{self, VarintError};

    use super::{TARGETS, find, judge_varint, mutate_varint};
    use crate::fuzz_inputs::Inputs;
    use crate::workspace;

    #[test]
    fn targets_have_unique_names_and_corpus_folders() {
        let root = workspace::root();
        let mut names: Vec<&str> = TARGETS.iter().map(|target| target.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), TARGETS.len());
        for target in TARGETS {
            let folder = root.join("fuzz").join("corpus").join(target.name);
            assert!(folder.is_dir(), "{} has no corpus folder", target.name);
        }
    }

    #[test]
    fn find_returns_a_registered_target() {
        assert_eq!(find("varint").map(|target| target.name), Some("varint"));
        assert!(find("no-such-target").is_none());
    }

    /// Each seed's name says what the decoder makes of it, so a seed that was written wrong, or
    /// changed on its way through Git, fails here.
    #[test]
    fn varint_seeds_are_what_their_names_say() {
        let folder = workspace::root().join("fuzz/corpus/varint");
        let mut seen = Vec::new();
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
            let bytes = fs::read(&path).unwrap();
            let decoded = varint::decode_u64(&bytes);
            let (kind, number) = name.split_once('-').unwrap();
            let number: usize = number.parse().unwrap();
            match kind {
                "valid" => assert_eq!(decoded.map(|(_, len)| len), Ok(number), "{name}"),
                "trailing" => assert!(
                    matches!(decoded, Ok((_, len)) if len < bytes.len()),
                    "{name}"
                ),
                "truncated" => assert_eq!(decoded, Err(VarintError::Truncated), "{name}"),
                "overlong" => assert_eq!(decoded, Err(VarintError::Overlong), "{name}"),
                "overflow" => assert_eq!(decoded, Err(VarintError::Overflow), "{name}"),
                _ => panic!("unexpected seed {name}"),
            }
            seen.push(name);
        }
        seen.sort();
        let mut expected: Vec<String> = (1..=10).map(|width| format!("valid-{width:02}")).collect();
        for kind in ["overflow", "overlong", "truncated"] {
            expected.extend((1..=4).map(|number| format!("{kind}-{number}")));
        }
        expected.push("trailing-1".to_owned());
        expected.sort();
        assert_eq!(seen, expected);
    }

    #[test]
    fn varint_passes_its_corpus_and_mutations() {
        let target = find("varint").unwrap();
        let corpus = crate::fuzz::load_corpus(&workspace::root(), target.name).unwrap();
        let mut inputs = Inputs::new(target, corpus, 7);
        let mut input = Vec::new();
        while inputs.next_corpus(&mut input) {
            assert_eq!((target.run)(&input), Ok(()), "input {input:02x?}");
        }
        for _ in 0..100_000 {
            inputs.mutate(&mut input);
            assert_eq!((target.run)(&input), Ok(()), "input {input:02x?}");
        }
    }

    #[test]
    fn judge_accepts_agreeing_decoders() {
        assert_eq!(
            judge_varint(&[0xAC, 0x02, 0xFF], Ok((300, 2)), Ok((150, 2))),
            Ok(())
        );
        assert_eq!(
            judge_varint(
                &[0x80],
                Err(VarintError::Truncated),
                Err(VarintError::Truncated)
            ),
            Ok(())
        );
    }

    #[test]
    fn judge_rejects_a_wrong_value() {
        assert_eq!(
            judge_varint(&[0xAC, 0x02], Ok((301, 2)), Ok((150, 2))),
            Err("301 was read from [ac, 02] but encodes as [ad, 02]".to_owned())
        );
        assert_eq!(
            judge_varint(&[0xAC, 0x02], Ok((300, 2)), Ok((-150, 2))),
            Err("-150 was read from [ac, 02] but encodes as [ab, 02]".to_owned())
        );
    }

    #[test]
    fn judge_rejects_a_wrong_length() {
        assert_eq!(
            judge_varint(&[0x01, 0x02], Ok((1, 2)), Ok((-1, 2))),
            Err("1 was read from [01, 02] but encodes as [01]".to_owned())
        );
        assert_eq!(
            judge_varint(&[0x01], Ok((1, 1)), Ok((-1, 2))),
            Err("decode_u64 and decode_i64 report different lengths: 1 and 2".to_owned())
        );
        assert_eq!(
            judge_varint(&[0x81], Ok((1, 2)), Ok((-1, 2))),
            Err("decode_u64 reports a length of 2 for a 1-byte input".to_owned())
        );
        let long = [0x80; 12];
        assert_eq!(
            judge_varint(&long, Ok((0, 11)), Ok((0, 11))),
            Err("decode_u64 reports a length of 11, over the limit of 10".to_owned())
        );
    }

    #[test]
    fn judge_rejects_decoders_that_disagree() {
        assert_eq!(
            judge_varint(&[0x80, 0x00], Err(VarintError::Overlong), Ok((0, 2))),
            Err("decode_u64 gave Err(Overlong) but decode_i64 gave Ok((0, 2))".to_owned())
        );
        assert_eq!(
            judge_varint(
                &[0x80, 0x00],
                Err(VarintError::Overlong),
                Err(VarintError::Truncated)
            ),
            Err("decode_u64 gave Err(Overlong) but decode_i64 gave Err(Truncated)".to_owned())
        );
    }

    /// The target's own mutation reaches every outcome of the decoder, from random inputs.
    #[test]
    fn varint_mutation_reaches_every_outcome() {
        let mut rng = Pcg32::new(3, 0);
        let mut outcomes = [0_u32; 4];
        for _ in 0..1_000 {
            let mut input = vec![0; usize::try_from(rng.below(4)).unwrap()];
            rng.fill(&mut input);
            mutate_varint(&mut rng, &mut input);
            assert!(!input.is_empty());
            let slot = match varint::decode_u64(&input) {
                Ok(_) => 0,
                Err(VarintError::Truncated) => 1,
                Err(VarintError::Overlong) => 2,
                Err(VarintError::Overflow) => 3,
            };
            outcomes[slot] += 1;
        }
        assert!(outcomes.iter().all(|&count| count > 0), "{outcomes:?}");
    }

    /// The longest start the mutation writes is 12 bytes, so a longer input keeps its length
    /// and its last bytes.
    #[test]
    fn varint_mutation_replaces_only_the_start() {
        let mut rng = Pcg32::new(1, 0);
        for _ in 0..1_000 {
            let mut input = vec![0x11; 14];
            mutate_varint(&mut rng, &mut input);
            assert_eq!(input.len(), 14, "input {input:02x?}");
            assert_eq!(input[12..], [0x11, 0x11], "input {input:02x?}");
        }
    }
}
