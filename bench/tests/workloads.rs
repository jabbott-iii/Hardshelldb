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

//! Invariant 4 in `docs/subsystems/bench.md`: the same seed generates the same workload on
//! every run and every machine.

#![forbid(unsafe_code)]

use hardshell_bench::harness::{Context, SEED};
use hardshell_bench::workloads::{encode_all, random_bytes, small_values, varint_values};
use hardshell_core::rng::Pcg32;

/// Runs `generate` twice from the same seed, and once from another.
fn twice<T>(generate: impl Fn(&mut Pcg32) -> T) -> (T, T, T) {
    (
        generate(&mut Pcg32::new(SEED, 7)),
        generate(&mut Pcg32::new(SEED, 7)),
        generate(&mut Pcg32::new(SEED + 1, 7)),
    )
}

#[test]
fn random_bytes_repeat_from_one_seed() {
    let (first, again, other) = twice(|rng| random_bytes(rng, 4096));
    assert_eq!(first, again);
    assert_ne!(first, other);
}

#[test]
fn varint_values_repeat_from_one_seed() {
    let (first, again, other) = twice(|rng| varint_values(rng, 4096));
    assert_eq!(first, again);
    assert_ne!(first, other);
    assert_eq!(encode_all(&first), encode_all(&again));
}

#[test]
fn small_values_repeat_from_one_seed() {
    let (first, again, other) = twice(|rng| small_values(rng, 4096));
    assert_eq!(first, again);
    assert_ne!(first, other);
}

#[test]
fn the_seed_is_fixed() {
    assert_eq!(SEED, 0);
}

#[test]
fn the_same_benchmark_gets_the_same_numbers_from_any_context() {
    // The data folder doesn't change a benchmark's numbers: only the seed and the name do.
    let here = Context::new("/one");
    let there = Context::new("/two");
    let draw = |context: &Context| random_bytes(&mut context.rng("crc32c/4k"), 64);
    assert_eq!(draw(&here), draw(&there));
}

#[test]
fn the_first_bytes_of_crc32c_4k_never_change() {
    // Changing these bytes changes what `crc32c/4k` measures, which would make its baseline a
    // comparison of different work. The values were computed on 2026-12-10 by an independent
    // Python version of the bitwise CRC-32C, for the stream (3,076,200,489, the CRC-32C of the
    // name), and of PCG32, which gives the reference sequence for seed 42 and stream 54 that
    // `hardshell_core::rng`'s tests check.
    let bytes = random_bytes(&mut Context::new("/").rng("crc32c/4k"), 8);
    assert_eq!(bytes, [0, 51, 240, 172, 80, 69, 34, 214]);
}
