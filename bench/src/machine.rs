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

//! The machine a run measures on: [`Machine`], its ID, and whether it is the reference machine
//! that the budgets are stated for.
//!
//! On Linux, [`Machine::detect`] reads the CPU, the RAM, the storage device, and the file system
//! from `/proc` and `/sys`. On other systems it knows only the OS and the `rustc` version, so the
//! machine has no ID: it has no baseline, and its budgets aren't checked.

use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

/// The ID of the reference machine in `docs/00-overview.md`: an Intel Core i7-11800H with 8
/// cores and 16 threads, and 16 GB of RAM. The budgets are checked only on a machine with this
/// ID.
pub const REFERENCE_ID: &str = "11th-gen-intel-core-i7-11800h-8c16t-16gib";

/// What a run knows about the machine it measures on. A field is `None` when it couldn't be
/// read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Machine {
    /// The CPU's model name, such as `11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz`.
    pub cpu_model: Option<String>,
    /// The number of physical cores.
    pub cores: Option<u32>,
    /// The number of hardware threads, which is twice the cores on a CPU with two threads per
    /// core.
    pub threads: Option<u32>,
    /// The RAM the OS can use, in bytes, which is a little less than what is installed.
    pub ram_bytes: Option<u64>,
    /// The storage device that holds the data folder: its model and kind, and the layers in
    /// between, such as an encrypted volume and a partition.
    pub storage: Option<String>,
    /// The file system of the data folder, such as `ext4`.
    pub file_system: Option<String>,
    /// The OS and its version.
    pub os: Option<String>,
    /// What `rustc --version` prints.
    pub rustc: Option<String>,
}

impl Machine {
    /// Describes the machine this process runs on, with the storage device and file system
    /// that hold `data_dir`.
    pub fn detect(data_dir: &Path) -> Machine {
        let mut machine = detect_system(data_dir);
        machine.rustc = rustc_version();
        machine
    }

    /// The machine's ID, which names its baseline file: its CPU model, core and thread counts,
    /// and RAM rounded up to whole gibibytes (GiB, 2³⁰ bytes), such as
    /// `11th-gen-intel-core-i7-11800h-8c16t-16gib`. Returns `None` when any of them is unknown.
    ///
    /// The model drops the `(R)` and `(TM)` marks and the clock speed after `@`, and keeps its
    /// letters and digits in lowercase, joined by `-`. The RAM is rounded up because the OS
    /// keeps a little of what is installed for itself.
    pub fn id(&self) -> Option<String> {
        let model = slug(self.cpu_model.as_deref()?)?;
        let cores = self.cores?;
        let threads = self.threads?;
        let gib = self.ram_bytes?.div_ceil(1 << 30);
        Some(format!("{model}-{cores}c{threads}t-{gib}gib"))
    }

    /// Whether this is the reference machine, the one the budgets are stated for.
    pub fn is_reference(&self) -> bool {
        self.id().as_deref() == Some(REFERENCE_ID)
    }

    /// The CPU and RAM on one line, as a baseline file's header records them:
    /// `11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz, 8 cores, 16 threads, 15.3 GiB`.
    pub fn summary(&self) -> String {
        format!(
            "{}, {} cores, {} threads, {}",
            known(self.cpu_model.as_deref()),
            known(self.cores),
            known(self.threads),
            self.ram_bytes.map_or_else(|| "unknown".to_owned(), gib),
        )
    }

    /// Everything known about the machine, one field per line, as `cargo xtask bench --machine`
    /// prints it. `data_dir` is the folder whose storage and file system it names.
    pub fn describe(&self, data_dir: &Path) -> String {
        let id = match self.id() {
            Some(id) if self.is_reference() => format!("{id}, the reference machine"),
            Some(id) => format!("{id}, not the reference machine ({REFERENCE_ID})"),
            None => "none, because the CPU model, core count, or RAM is unknown".to_owned(),
        };
        let mut text = String::new();
        // Writing to a `String` can't fail.
        let _ = writeln!(text, "id: {id}");
        let _ = writeln!(
            text,
            "cpu: {}, {} cores, {} threads",
            known(self.cpu_model.as_deref()),
            known(self.cores),
            known(self.threads)
        );
        let ram = self.ram_bytes.map_or_else(|| "unknown".to_owned(), gib);
        let _ = writeln!(text, "ram: {ram}");
        let _ = writeln!(text, "storage: {}", known(self.storage.as_deref()));
        let _ = writeln!(
            text,
            "file system: {}, holding {}",
            known(self.file_system.as_deref()),
            data_dir.display()
        );
        let _ = writeln!(text, "os: {}", known(self.os.as_deref()));
        let _ = writeln!(text, "rustc: {}", known(self.rustc.as_deref()));
        text
    }
}

/// The value, or `unknown`.
fn known<T: ToString>(value: Option<T>) -> String {
    value.map_or_else(|| "unknown".to_owned(), |value| value.to_string())
}

/// `bytes` in gibibytes, to one decimal place: `15.3 GiB`.
fn gib(bytes: u64) -> String {
    format!(
        "{:.1} GiB",
        crate::stats::as_f64(bytes) / f64::from(1_u32 << 30)
    )
}

/// The CPU model as it appears in a machine ID, or `None` if nothing is left of it.
fn slug(model: &str) -> Option<String> {
    let model = model.split(" @ ").next().unwrap_or(model);
    let model = ["(R)", "(r)", "(TM)", "(tm)"]
        .iter()
        .fold(model.to_owned(), |model, mark| model.replace(mark, " "));
    let mut slug = String::new();
    for ch in model.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    (!slug.is_empty()).then(|| slug.to_owned())
}

/// What `rustc --version` prints, which names the toolchain that `rust-toolchain.toml` pins
/// when run inside the workspace.
fn rustc_version() -> Option<String> {
    let output = Command::new("rustc").arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(target_os = "linux")]
fn detect_system(data_dir: &Path) -> Machine {
    linux::detect(data_dir)
}

#[cfg(not(target_os = "linux"))]
fn detect_system(_data_dir: &Path) -> Machine {
    Machine {
        os: Some(std::env::consts::OS.to_owned()),
        ..Machine::default()
    }
}

/// Reading the machine from Linux's `/proc` and `/sys`. The parsers take the files' text, so
/// the tests run on every OS.
#[cfg(any(target_os = "linux", test))]
mod linux {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    use super::Machine;

    /// The layers of block devices followed from the data folder down to the disks, at most,
    /// so a loop in `/sys` can't hang the run.
    const MAX_DEPTH: usize = 8;

    /// Reads the machine from `/proc`, `/sys`, and `/etc/os-release`.
    #[cfg(target_os = "linux")]
    pub(super) fn detect(data_dir: &Path) -> Machine {
        use std::os::unix::fs::MetadataExt;

        let read = |path: &str| fs::read_to_string(path).ok();
        let cpu = read("/proc/cpuinfo")
            .map(|text| cpu(&text))
            .unwrap_or_default();
        let device = fs::metadata(data_dir)
            .ok()
            .map(|metadata| device_numbers(metadata.dev()));
        Machine {
            cpu_model: cpu.model,
            cores: cpu.cores,
            threads: cpu.threads,
            ram_bytes: read("/proc/meminfo").and_then(|text| ram_bytes(&text)),
            storage: device.and_then(|(major, minor)| storage(Path::new("/sys"), major, minor)),
            file_system: device.and_then(|(major, minor)| {
                read("/proc/self/mountinfo").and_then(|text| file_system(&text, major, minor))
            }),
            os: os(
                read("/etc/os-release").as_deref(),
                read("/proc/sys/kernel/osrelease").as_deref(),
            ),
            rustc: None,
        }
    }

    /// What `/proc/cpuinfo` says about the CPU.
    #[derive(Debug, Default, PartialEq, Eq)]
    pub(super) struct Cpu {
        pub(super) model: Option<String>,
        pub(super) cores: Option<u32>,
        pub(super) threads: Option<u32>,
    }

    /// Reads `/proc/cpuinfo`: one block per hardware thread, each starting with its
    /// `processor` line. The model is the first `model name`. The cores are the distinct pairs
    /// of `physical id` and `core id`, and are unknown if any thread lacks either.
    pub(super) fn cpu(text: &str) -> Cpu {
        let mut model = None;
        let mut threads: Vec<(Option<String>, Option<String>)> = Vec::new();
        for line in text.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "processor" => threads.push((None, None)),
                "model name" if model.is_none() && !value.is_empty() => {
                    model = Some(value.to_owned());
                }
                "physical id" => {
                    if let Some(thread) = threads.last_mut() {
                        thread.0 = Some(value.to_owned());
                    }
                }
                "core id" => {
                    if let Some(thread) = threads.last_mut() {
                        thread.1 = Some(value.to_owned());
                    }
                }
                _ => {}
            }
        }
        let cores: Option<BTreeSet<(String, String)>> = threads
            .iter()
            .map(|(physical, core)| Some((physical.clone()?, core.clone()?)))
            .collect();
        Cpu {
            model,
            cores: cores
                .filter(|cores| !cores.is_empty())
                .and_then(|cores| u32::try_from(cores.len()).ok()),
            threads: u32::try_from(threads.len()).ok().filter(|&count| count > 0),
        }
    }

    /// The RAM in bytes, from the `MemTotal` line of `/proc/meminfo`, which counts in units of
    /// 1,024 bytes that it labels `kB`.
    pub(super) fn ram_bytes(text: &str) -> Option<u64> {
        let line = text.lines().find(|line| line.starts_with("MemTotal:"))?;
        let mut fields = line.split_whitespace().skip(1);
        let kib: u64 = fields.next()?.parse().ok()?;
        if fields.next() != Some("kB") {
            return None;
        }
        kib.checked_mul(1024)
    }

    /// The OS, from `PRETTY_NAME` in `/etc/os-release`, and the kernel's version, from
    /// `/proc/sys/kernel/osrelease`: `Pop!_OS 24.04 LTS, Linux 7.2.15-76070215-generic`.
    pub(super) fn os(os_release: Option<&str>, kernel: Option<&str>) -> Option<String> {
        let name = os_release.and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("PRETTY_NAME="))
                .map(|value| value.trim().trim_matches('"').to_owned())
                .filter(|value| !value.is_empty())
        });
        let kernel = kernel
            .map(str::trim)
            .filter(|kernel| !kernel.is_empty())
            .map(|kernel| format!("Linux {kernel}"));
        match (name, kernel) {
            (Some(name), Some(kernel)) => Some(format!("{name}, {kernel}")),
            (name, kernel) => name.or(kernel),
        }
    }

    /// Splits a Linux device number (`st_dev`) into its major and minor numbers, as glibc's
    /// `major` and `minor` do: the major number is bits 8–19 and 44–63, and the minor number
    /// bits 0–7 and 20–43.
    pub(super) fn device_numbers(dev: u64) -> (u32, u32) {
        let major = ((dev & 0x0000_0000_000f_ff00) >> 8) | ((dev & 0xffff_f000_0000_0000) >> 32);
        let minor = (dev & 0x0000_0000_0000_00ff) | ((dev & 0x0000_0fff_fff0_0000) >> 12);
        // The masks leave each at most 32 bits wide.
        (
            u32::try_from(major).unwrap_or(u32::MAX),
            u32::try_from(minor).unwrap_or(u32::MAX),
        )
    }

    /// The file system of the device `major`:`minor`, from `/proc/self/mountinfo`. Each line
    /// holds the device in its third field and the file system's type after a lone `-`.
    pub(super) fn file_system(mountinfo: &str, major: u32, minor: u32) -> Option<String> {
        let device = format!("{major}:{minor}");
        mountinfo.lines().find_map(|line| {
            let fields: Vec<&str> = line.split(' ').collect();
            if fields.get(2) != Some(&device.as_str()) {
                return None;
            }
            let separator = fields.iter().position(|&field| field == "-")?;
            fields
                .get(separator + 1)
                .filter(|kind| !kind.is_empty())
                .map(|&kind| kind.to_owned())
        })
    }

    /// The disks under the block device `major`:`minor`, read from the `/sys` at `sys`, with the
    /// layers in between: `KINGSTON OM8PDP3512B-AI1 (solid state), reached through dm-1, dm-0,
    /// nvme0n1p3`. Returns `None` when the device isn't a block device, as for a file system
    /// in memory.
    pub(super) fn storage(sys: &Path, major: u32, minor: u32) -> Option<String> {
        let start = fs::canonicalize(sys.join(format!("dev/block/{major}:{minor}"))).ok()?;
        let mut layers = Vec::new();
        let mut disks = Vec::new();
        walk(sys, &start, 0, &mut layers, &mut disks);
        if disks.is_empty() {
            return None;
        }
        let mut text = disks.join(", ");
        if !layers.is_empty() {
            text.push_str(", reached through ");
            text.push_str(&layers.join(", "));
        }
        Some(text)
    }

    /// Follows the block device at `node` down to its disks. A partition leads to the disk that
    /// holds it, the folder above it in `/sys`. A device mapper volume, such as an encrypted or
    /// a logical volume, lists the devices it is built on in `slaves/`.
    fn walk(
        sys: &Path,
        node: &Path,
        depth: usize,
        layers: &mut Vec<String>,
        disks: &mut Vec<String>,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        let Some(name) = node.file_name().and_then(|name| name.to_str()) else {
            return;
        };
        if node.join("partition").is_file() {
            layers.push(name.to_owned());
            if let Some(disk) = node.parent() {
                walk(sys, disk, depth + 1, layers, disks);
            }
            return;
        }
        let mut below: Vec<String> = fs::read_dir(node.join("slaves"))
            .map(|entries| {
                entries
                    .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        if below.is_empty() {
            disks.push(disk(node, name));
            return;
        }
        below.sort();
        layers.push(name.to_owned());
        for device in below {
            if let Ok(path) = fs::canonicalize(sys.join("class/block").join(device)) {
                walk(sys, &path, depth + 1, layers, disks);
            }
        }
    }

    /// A disk's model and kind: `KINGSTON OM8PDP3512B-AI1 (solid state)`. A disk without a
    /// model is named by its device name.
    fn disk(node: &Path, name: &str) -> String {
        let model = fs::read_to_string(node.join("device/model"))
            .ok()
            .map(|model| model.trim().to_owned())
            .filter(|model| !model.is_empty())
            .unwrap_or_else(|| name.to_owned());
        let rotational = fs::read_to_string(node.join("queue/rotational")).ok();
        let kind = match rotational.as_deref().map(str::trim) {
            Some("0") => "solid state",
            Some("1") => "spinning disk",
            _ => "unknown kind",
        };
        format!("{model} ({kind})")
    }

    #[cfg(test)]
    mod tests {
        use super::{Cpu, cpu, device_numbers, file_system, os, ram_bytes};

        /// Two blocks of the reference machine's `/proc/cpuinfo`, cut to the lines that matter:
        /// the 16 threads repeat this shape with core IDs 0 to 7.
        fn reference_cpuinfo() -> String {
            let mut text = String::new();
            for thread in 0..16 {
                text.push_str(&format!(
                    "processor\t: {thread}\nvendor_id\t: GenuineIntel\nmodel name\t: 11th Gen \
                     Intel(R) Core(TM) i7-11800H @ 2.30GHz\nphysical id\t: 0\nsiblings\t: \
                     16\ncore id\t\t: {}\ncpu cores\t: 8\n\n",
                    thread % 8
                ));
            }
            text
        }

        #[test]
        fn cpu_counts_threads_and_distinct_cores() {
            assert_eq!(
                cpu(&reference_cpuinfo()),
                Cpu {
                    model: Some("11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz".to_owned()),
                    cores: Some(8),
                    threads: Some(16),
                }
            );
        }

        #[test]
        fn cpu_without_core_ids_has_unknown_cores() {
            // Linux on aarch64 lists no model name, physical ID, or core ID.
            let text = "processor\t: 0\nBogoMIPS\t: 48.00\nCPU part\t: 0xd0c\n\n\
                        processor\t: 1\nBogoMIPS\t: 48.00\nCPU part\t: 0xd0c\n";
            assert_eq!(
                cpu(text),
                Cpu {
                    model: None,
                    cores: None,
                    threads: Some(2),
                }
            );
        }

        #[test]
        fn cpu_of_nothing_is_unknown() {
            assert_eq!(cpu(""), Cpu::default());
        }

        #[test]
        fn ram_reads_mem_total_in_kibibytes() {
            let text = "MemTotal:       16063108 kB\nMemFree:         1234 kB\n";
            assert_eq!(ram_bytes(text), Some(16_063_108 * 1024));
        }

        #[test]
        fn ram_rejects_a_line_it_doesnt_understand() {
            assert_eq!(ram_bytes("MemFree: 1 kB\n"), None);
            assert_eq!(ram_bytes("MemTotal: many kB\n"), None);
            assert_eq!(ram_bytes("MemTotal: 16 MB\n"), None);
            assert_eq!(ram_bytes("MemTotal: 18446744073709551615 kB\n"), None);
        }

        #[test]
        fn os_joins_the_name_and_the_kernel() {
            let release = "NAME=\"Pop!_OS\"\nVERSION=\"24.04 LTS\"\nPRETTY_NAME=\"Pop!_OS 24.04 \
                           LTS\"\nID=pop\n";
            assert_eq!(
                os(Some(release), Some("7.2.15-76070215-generic\n")),
                Some("Pop!_OS 24.04 LTS, Linux 7.2.15-76070215-generic".to_owned())
            );
            assert_eq!(os(None, Some("6.1.0\n")), Some("Linux 6.1.0".to_owned()));
            assert_eq!(
                os(Some("PRETTY_NAME=Debian\n"), None),
                Some("Debian".to_owned())
            );
            assert_eq!(os(Some("NAME=x\n"), Some("")), None);
        }

        #[test]
        fn device_numbers_split_as_glibc_does() {
            // makedev(259, 3): an NVMe partition.
            assert_eq!(device_numbers((259 << 8) | 3), (259, 3));
            // makedev(8, 300): a minor number above 255 continues at bit 20.
            assert_eq!(device_numbers(44 | (8 << 8) | (256 << 12)), (8, 300));
            // makedev(4096, 0): a major number above 4,095 continues at bit 44.
            assert_eq!(device_numbers(1 << 44), (4096, 0));
            // makedev(0, 1 << 24): the minor number's high part ends at bit 43.
            assert_eq!(device_numbers(1 << 36), (0, 1 << 24));
            // makedev(u32::MAX, u32::MAX): every bit set.
            assert_eq!(device_numbers(u64::MAX), (u32::MAX, u32::MAX));
        }

        #[test]
        fn file_system_matches_the_device() {
            let mountinfo = "\
26 1 0:24 / /sys rw,nosuid shared:7 - sysfs sysfs rw
29 1 252:1 / / rw,relatime shared:1 - ext4 /dev/mapper/data-root rw,errors=remount-ro
40 29 259:1 / /boot/efi rw,relatime shared:31 - vfat /dev/nvme0n1p1 rw
";
            assert_eq!(file_system(mountinfo, 252, 1), Some("ext4".to_owned()));
            assert_eq!(file_system(mountinfo, 259, 1), Some("vfat".to_owned()));
            assert_eq!(file_system(mountinfo, 8, 1), None);
            assert_eq!(file_system("29 1 252:1 / / rw\n", 252, 1), None);
        }

        #[cfg(unix)]
        mod sys {
            use std::fs;
            use std::os::unix::fs::symlink;
            use std::path::Path;

            use super::super::storage;
            use crate::test_dir::TestDir;

            /// Makes a block device folder at `devices/<path>`, linked from `class/block` and,
            /// when it has device numbers, from `dev/block`.
            fn device(sys: &Path, path: &str, numbers: Option<&str>) {
                let dir = sys.join("devices").join(path);
                fs::create_dir_all(&dir).unwrap();
                let name = dir.file_name().unwrap().to_owned();
                fs::create_dir_all(sys.join("class/block")).unwrap();
                symlink(&dir, sys.join("class/block").join(name)).unwrap();
                if let Some(numbers) = numbers {
                    fs::create_dir_all(sys.join("dev/block")).unwrap();
                    symlink(&dir, sys.join("dev/block").join(numbers)).unwrap();
                }
            }

            fn write(sys: &Path, path: &str, text: &str) {
                fs::write(sys.join("devices").join(path), text).unwrap();
            }

            #[test]
            fn storage_follows_volumes_and_partitions_to_the_disk() {
                let dir = TestDir::new("sys-stack");
                let sys = dir.path();
                device(sys, "nvme0n1", None);
                fs::create_dir_all(sys.join("devices/nvme0n1/device")).unwrap();
                fs::create_dir_all(sys.join("devices/nvme0n1/queue")).unwrap();
                write(sys, "nvme0n1/device/model", "KINGSTON OM8PDP3512B-AI1   \n");
                write(sys, "nvme0n1/queue/rotational", "0\n");
                device(sys, "nvme0n1/nvme0n1p3", Some("259:3"));
                write(sys, "nvme0n1/nvme0n1p3/partition", "3\n");
                device(sys, "virtual/dm-0", Some("252:0"));
                fs::create_dir_all(sys.join("devices/virtual/dm-0/slaves")).unwrap();
                write(sys, "virtual/dm-0/slaves/nvme0n1p3", "");
                device(sys, "virtual/dm-1", Some("252:1"));
                fs::create_dir_all(sys.join("devices/virtual/dm-1/slaves")).unwrap();
                write(sys, "virtual/dm-1/slaves/dm-0", "");
                assert_eq!(
                    storage(sys, 252, 1).as_deref(),
                    Some(
                        "KINGSTON OM8PDP3512B-AI1 (solid state), reached through dm-1, dm-0, \
                         nvme0n1p3"
                    )
                );
                assert_eq!(
                    storage(sys, 259, 3).as_deref(),
                    Some("KINGSTON OM8PDP3512B-AI1 (solid state), reached through nvme0n1p3")
                );
            }

            #[test]
            fn storage_names_a_disk_without_a_model_by_its_device() {
                let dir = TestDir::new("sys-plain");
                let sys = dir.path();
                device(sys, "sda", Some("8:0"));
                fs::create_dir_all(sys.join("devices/sda/queue")).unwrap();
                write(sys, "sda/queue/rotational", "1\n");
                device(sys, "vdb", Some("254:16"));
                assert_eq!(storage(sys, 8, 0).as_deref(), Some("sda (spinning disk)"));
                assert_eq!(storage(sys, 254, 16).as_deref(), Some("vdb (unknown kind)"));
            }

            #[test]
            fn storage_of_a_device_not_in_sys_is_unknown() {
                let dir = TestDir::new("sys-none");
                // A file system in memory, such as tmpfs, has device numbers with no block
                // device behind them.
                assert_eq!(storage(dir.path(), 0, 42), None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Machine, REFERENCE_ID, slug};

    fn reference() -> Machine {
        Machine {
            cpu_model: Some("11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz".to_owned()),
            cores: Some(8),
            threads: Some(16),
            ram_bytes: Some(16_063_108 * 1024),
            storage: Some("KINGSTON OM8PDP3512B-AI1 (solid state)".to_owned()),
            file_system: Some("ext4".to_owned()),
            os: Some("Pop!_OS 24.04 LTS, Linux 7.2.15-76070215-generic".to_owned()),
            rustc: Some("rustc 1.100.1 (20ddd0171 2026-11-25)".to_owned()),
        }
    }

    #[test]
    fn slug_drops_marks_and_the_clock_speed() {
        assert_eq!(
            slug("11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz").as_deref(),
            Some("11th-gen-intel-core-i7-11800h")
        );
        assert_eq!(
            slug("AMD Ryzen 9 7950X 16-Core Processor").as_deref(),
            Some("amd-ryzen-9-7950x-16-core-processor")
        );
        assert_eq!(slug("  (R) @ 3GHz").as_deref(), None);
        assert_eq!(slug("Ünïcode").as_deref(), Some("n-code"));
    }

    #[test]
    fn id_rounds_the_ram_up_to_whole_gibibytes() {
        assert_eq!(reference().id().as_deref(), Some(REFERENCE_ID));
        let exact = Machine {
            ram_bytes: Some(16 << 30),
            ..reference()
        };
        assert_eq!(exact.id().as_deref(), Some(REFERENCE_ID));
        let over = Machine {
            ram_bytes: Some((16 << 30) + 1),
            ..reference()
        };
        assert_eq!(
            over.id().as_deref(),
            Some("11th-gen-intel-core-i7-11800h-8c16t-17gib")
        );
    }

    #[test]
    fn id_needs_the_cpu_and_the_ram() {
        for machine in [
            Machine {
                cpu_model: None,
                ..reference()
            },
            Machine {
                cores: None,
                ..reference()
            },
            Machine {
                threads: None,
                ..reference()
            },
            Machine {
                ram_bytes: None,
                ..reference()
            },
            Machine::default(),
        ] {
            assert_eq!(machine.id(), None, "{machine:?}");
            assert!(!machine.is_reference());
        }
    }

    #[test]
    fn summary_puts_the_cpu_and_ram_on_one_line() {
        assert_eq!(
            reference().summary(),
            "11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz, 8 cores, 16 threads, 15.3 GiB"
        );
        assert_eq!(
            Machine::default().summary(),
            "unknown, unknown cores, unknown threads, unknown"
        );
    }

    #[test]
    fn describe_lists_every_field() {
        assert_eq!(
            reference().describe(Path::new("/data")),
            "\
id: 11th-gen-intel-core-i7-11800h-8c16t-16gib, the reference machine
cpu: 11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz, 8 cores, 16 threads
ram: 15.3 GiB
storage: KINGSTON OM8PDP3512B-AI1 (solid state)
file system: ext4, holding /data
os: Pop!_OS 24.04 LTS, Linux 7.2.15-76070215-generic
rustc: rustc 1.100.1 (20ddd0171 2026-11-25)
"
        );
    }

    #[test]
    fn describe_says_which_machine_isnt_the_reference() {
        let other = Machine {
            threads: Some(8),
            ..reference()
        };
        let text = other.describe(Path::new("/data"));
        assert!(text.starts_with(&format!(
            "id: 11th-gen-intel-core-i7-11800h-8c8t-16gib, not the reference machine \
             ({REFERENCE_ID})\n"
        )));
        let unknown = Machine::default().describe(Path::new("/data"));
        assert!(unknown.starts_with(
            "id: none, because the CPU model, core count, or RAM is unknown\ncpu: unknown, \
             unknown cores, unknown threads\nram: unknown\nstorage: unknown\n"
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn detect_reads_this_linux_machine() {
        let machine = Machine::detect(&std::env::temp_dir());
        // Every Linux machine has threads, RAM, and a kernel version, whatever its CPU.
        assert!(machine.threads.is_some_and(|threads| threads > 0));
        assert!(machine.ram_bytes.is_some_and(|bytes| bytes > 0));
        assert!(
            machine
                .os
                .as_deref()
                .is_some_and(|os| os.contains("Linux "))
        );
        assert!(machine.file_system.is_some());
    }
}
