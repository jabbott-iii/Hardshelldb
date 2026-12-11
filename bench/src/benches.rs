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

//! Every benchmark, in [`BENCHES`], in the order a run measures them.
//!
//! The first ones measure costs that ADR-0014 (software CRC-32C on every page) and ADR-0006
//! (overflow checks stay on in release builds) accept, and the storage device's sync time, which
//! the durable commit budget is stated against. Later tasks add the benchmarks of each budget
//! ("Budgets as benchmarks" in `docs/subsystems/bench.md`).

use std::fs::{File, OpenOptions};
use std::hint::black_box;
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;

use hardshell_core::{crc32c, varint};

use crate::error::BenchError;
use crate::harness::{Bench, Context, Mode, Unit, Workload};
use crate::workloads::{encode_all, random_bytes, small_values, varint_values};

/// Every benchmark, in the order a run measures them.
pub const BENCHES: &[Bench] = &[
    Bench {
        name: "crc32c/4k",
        mode: Mode::Throughput(Unit::Bytes),
        setup: crc32c_4k,
    },
    Bench {
        name: "varint/encode",
        mode: Mode::Throughput(Unit::Values),
        setup: varint_encode,
    },
    Bench {
        name: "varint/decode",
        mode: Mode::Throughput(Unit::Values),
        setup: varint_decode,
    },
    Bench {
        name: "overflow/checked-sum",
        mode: Mode::Throughput(Unit::Values),
        setup: checked_sum,
    },
    Bench {
        name: "overflow/wrapping-sum",
        mode: Mode::Throughput(Unit::Values),
        setup: wrapping_sum,
    },
    Bench {
        name: "device/fdatasync-4k",
        mode: Mode::Latency,
        setup: fdatasync_4k,
    },
];

/// The size of a page, the unit that the checksum and the sync benchmarks work on.
const PAGE: usize = 4096;

/// How many values one operation of a value benchmark processes.
const BATCH: usize = 4096;

/// [`PAGE`] and [`BATCH`] as the work an operation reports. 4,096 fits both types exactly.
const PAGE_WORK: u64 = PAGE as u64;
const BATCH_WORK: u64 = BATCH as u64;

/// `crc32c/4k`: the CRC-32C of a 4 KiB page of random bytes, the work of verifying one page.
fn crc32c_4k(context: &Context) -> Result<Box<dyn Workload>, BenchError> {
    struct Crc {
        page: Vec<u8>,
    }
    impl Workload for Crc {
        fn run_once(&mut self) -> Result<u64, BenchError> {
            black_box(crc32c(black_box(&self.page)));
            Ok(PAGE_WORK)
        }
    }
    Ok(Box::new(Crc {
        page: random_bytes(&mut context.rng("crc32c/4k"), PAGE),
    }))
}

/// `varint/encode`: encoding 4,096 values whose encodings take 1 to 10 bytes, evenly.
fn varint_encode(context: &Context) -> Result<Box<dyn Workload>, BenchError> {
    struct Encode {
        values: Vec<u64>,
        out: Vec<u8>,
    }
    impl Workload for Encode {
        fn run_once(&mut self) -> Result<u64, BenchError> {
            self.out.clear();
            for &value in black_box(&self.values) {
                varint::encode_u64(value, &mut self.out);
            }
            black_box(&self.out);
            Ok(BATCH_WORK)
        }
    }
    let values = varint_values(&mut context.rng("varint/encode"), BATCH);
    let out = Vec::with_capacity(BATCH * varint::MAX_LEN);
    Ok(Box::new(Encode { values, out }))
}

/// `varint/decode`: decoding the encodings of 4,096 values that take 1 to 10 bytes, evenly,
/// read one after another from one buffer, as a page's fields are.
fn varint_decode(context: &Context) -> Result<Box<dyn Workload>, BenchError> {
    struct Decode {
        bytes: Vec<u8>,
    }
    impl Workload for Decode {
        fn run_once(&mut self) -> Result<u64, BenchError> {
            let mut rest = black_box(self.bytes.as_slice());
            let mut sum = 0_u64;
            while !rest.is_empty() {
                let (value, len) = varint::decode_u64(rest)
                    .expect("the setup wrote valid encodings, and nothing changes them");
                sum = sum.wrapping_add(value);
                rest = rest.get(len..).unwrap_or_default();
            }
            black_box(sum);
            Ok(BATCH_WORK)
        }
    }
    let values = varint_values(&mut context.rng("varint/decode"), BATCH);
    Ok(Box::new(Decode {
        bytes: encode_all(&values),
    }))
}

/// The values the two overflow benchmarks add up.
struct Sum {
    values: Vec<u64>,
}

/// `overflow/checked-sum`: adding up 4,096 values with `+`, which checks for overflow in every
/// build of this workspace, release builds included (ADR-0006). Compare it with
/// `overflow/wrapping-sum`: a check on every addition keeps the compiler from adding several
/// values at once with vector instructions, so this pair shows the most the checks can cost in
/// a tight loop. The engine as a whole pays far less, which M9.7 measures.
fn checked_sum(context: &Context) -> Result<Box<dyn Workload>, BenchError> {
    struct Checked(Sum);
    impl Workload for Checked {
        fn run_once(&mut self) -> Result<u64, BenchError> {
            let mut sum = 0_u64;
            for &value in black_box(&self.0.values) {
                // The values are below 2³², so 4,096 of them never overflow.
                sum += value;
            }
            black_box(sum);
            Ok(BATCH_WORK)
        }
    }
    Ok(Box::new(Checked(Sum {
        values: small_values(&mut context.rng("overflow/checked-sum"), BATCH),
    })))
}

/// `overflow/wrapping-sum`: the same additions as `overflow/checked-sum`, with
/// `wrapping_add`, which never checks.
fn wrapping_sum(context: &Context) -> Result<Box<dyn Workload>, BenchError> {
    struct Wrapping(Sum);
    impl Workload for Wrapping {
        fn run_once(&mut self) -> Result<u64, BenchError> {
            let mut sum = 0_u64;
            for &value in black_box(&self.0.values) {
                sum = sum.wrapping_add(value);
            }
            black_box(sum);
            Ok(BATCH_WORK)
        }
    }
    // The same values as the checked sum, so the two differ only in the check.
    Ok(Box::new(Wrapping(Sum {
        values: small_values(&mut context.rng("overflow/checked-sum"), BATCH),
    })))
}

/// `device/fdatasync-4k`: writing a 4 KiB page at the start of a file in the data folder, then
/// `File::sync_data`, which waits until the storage device has the data (`fdatasync` on Linux).
/// A durable commit can't be faster than this, so the durable commit budget is stated against
/// it (`docs/00-overview.md`).
fn fdatasync_4k(context: &Context) -> Result<Box<dyn Workload>, BenchError> {
    struct Sync {
        file: File,
        path: PathBuf,
        page: Vec<u8>,
        count: u64,
    }
    impl Workload for Sync {
        fn run_once(&mut self) -> Result<u64, BenchError> {
            // Each write changes the page, so no layer below can skip it as unchanged.
            self.count = self.count.wrapping_add(1);
            for (byte, new) in self.page.iter_mut().zip(self.count.to_le_bytes()) {
                *byte = new;
            }
            let failed =
                |error| BenchError::io(format!("failed to write `{}`", self.path.display()), error);
            self.file.seek(SeekFrom::Start(0)).map_err(failed)?;
            self.file.write_all(&self.page).map_err(failed)?;
            self.file.sync_data().map_err(failed)?;
            Ok(1)
        }
    }
    let path = context.data_dir().join("device-fdatasync-4k.dat");
    let failed = |error| BenchError::io(format!("failed to create `{}`", path.display()), error);
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .map_err(failed)?;
    let page = random_bytes(&mut context.rng("device/fdatasync-4k"), PAGE);
    // The first write allocates the file's block, and syncing all of it settles the file's
    // size and other metadata, so each measured sync writes only the page.
    file.write_all(&page).map_err(failed)?;
    file.sync_all().map_err(failed)?;
    Ok(Box::new(Sync {
        file,
        path,
        page,
        count: 0,
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;

    use super::BENCHES;
    use crate::harness::{Context, Mode, Unit, smoke};
    use crate::test_dir::TestDir;

    #[test]
    fn the_benchmarks_are_the_ones_in_the_spec() {
        let benches: Vec<(&str, Mode)> = BENCHES.iter().map(|b| (b.name, b.mode)).collect();
        assert_eq!(
            benches,
            [
                ("crc32c/4k", Mode::Throughput(Unit::Bytes)),
                ("varint/encode", Mode::Throughput(Unit::Values)),
                ("varint/decode", Mode::Throughput(Unit::Values)),
                ("overflow/checked-sum", Mode::Throughput(Unit::Values)),
                ("overflow/wrapping-sum", Mode::Throughput(Unit::Values)),
                ("device/fdatasync-4k", Mode::Latency),
            ]
        );
        let names: BTreeSet<&str> = BENCHES.iter().map(|bench| bench.name).collect();
        assert_eq!(names.len(), BENCHES.len(), "names are unique");
    }

    #[test]
    fn every_benchmark_runs_in_smoke_mode() {
        let dir = TestDir::new("smoke");
        let context = Context::new(dir.path());
        for bench in BENCHES {
            smoke(bench, &context).unwrap_or_else(|error| panic!("{}: {error}", bench.name));
        }
    }

    #[test]
    fn every_operation_reports_its_work() {
        let dir = TestDir::new("work");
        let context = Context::new(dir.path());
        let work: Vec<(&str, u64)> = BENCHES
            .iter()
            .map(|bench| {
                let mut workload = (bench.setup)(&context).unwrap();
                (bench.name, workload.run_once().unwrap())
            })
            .collect();
        assert_eq!(
            work,
            [
                ("crc32c/4k", 4096),
                ("varint/encode", 4096),
                ("varint/decode", 4096),
                ("overflow/checked-sum", 4096),
                ("overflow/wrapping-sum", 4096),
                ("device/fdatasync-4k", 1),
            ]
        );
    }

    #[test]
    fn fdatasync_writes_one_page_to_the_data_folder() {
        let dir = TestDir::new("fdatasync");
        let context = Context::new(dir.path());
        let bench = BENCHES
            .iter()
            .find(|bench| bench.name == "device/fdatasync-4k")
            .unwrap();
        let mut workload = (bench.setup)(&context).unwrap();
        workload.run_once().unwrap();
        workload.run_once().unwrap();
        let bytes = fs::read(dir.path().join("device-fdatasync-4k.dat")).unwrap();
        assert_eq!(bytes.len(), 4096);
        // The second write numbered the page 2, in its first eight bytes.
        assert_eq!(bytes[..8], 2_u64.to_le_bytes());
    }

    #[test]
    fn fdatasync_reports_a_missing_data_folder() {
        let dir = TestDir::new("fdatasync-missing");
        let missing = dir.path().join("missing");
        let context = Context::new(&missing);
        let bench = BENCHES
            .iter()
            .find(|bench| bench.name == "device/fdatasync-4k")
            .unwrap();
        let error = (bench.setup)(&context).err().unwrap();
        let expected = format!(
            "failed to create `{}`",
            missing.join("device-fdatasync-4k.dat").display()
        );
        assert_eq!(error.to_string(), expected);
    }
}
