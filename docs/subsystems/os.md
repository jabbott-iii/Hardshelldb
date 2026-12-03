# Subsystem: `hardshell-os`

`hardshell-os` is the only crate that touches the operating system's files and clocks. It will
define the `Vfs` interface (a virtual file system: the file operations the engine needs, and
nothing else) and the `Clock` interface, with one real implementation of each on top of Rust's
standard library and, behind the `testing` feature, fakes that keep files in memory and simulate
I/O errors and power loss. It will guarantee that every operation the storage engine relies on for
durability (positional reads and writes, syncs, and an exclusive lock) behaves the same way on
all six targets, or that `docs/03-platforms.md` records where it doesn't. ADR-0005 (no `unsafe`
code) limits it to what std offers, ADR-0011 (one process owns a database file) sets its locking,
and ADR-0003 (the six targets) sets where it must run.

## Why a file interface

The storage engine's hardest promise is that committed data survives a crash. Testing that on a
real disk would mean cutting power thousands of times. With every file operation going through
`Vfs`, the crash campaign (M2.6) runs the real storage code on `FaultVfs`, which decides after
each simulated crash which unsynced writes reached the "disk", from a seed that replays the same
crash every time.

The interface is small on purpose: each method is one the storage engine needs, so each is one
that `StdVfs`, `MemVfs`, and `FaultVfs` must implement identically. It uses trait objects
(`Arc<dyn Vfs>`) rather than generics. A virtual call costs nanoseconds next to a system call that
costs microseconds, and trait objects keep the storage crates from being compiled once per file
system, which helps the footprint budget in `docs/00-overview.md`.

Everything here uses safe std APIs. On Linux with rustc 1.99.0, `File::try_lock`,
`FileExt::write_all_at`, `FileExt::read_exact_at`, and `File::sync_data` all worked under
`#![forbid(unsafe_code)]` on 2026-12-02 (ADR-0005). No memory mapping is used (ADR-0006).

## Files and the `Vfs` trait

Planned in M1.1. A database is two files: the main file and its WAL (write-ahead log) beside it, at
`<path>-wal` (ADR-0013). Spill files, where large sorts and hash joins write data that doesn't
fit in `work_mem` (M9.4), are a third kind, opened with `OpenMode::Temp`.

Planned in M1.1; the code settles the details.

```rust
pub trait Vfs: Send + Sync {
    fn open(&self, path: &Path, mode: OpenMode) -> io::Result<Box<dyn VfsFile>>;
    fn delete(&self, path: &Path) -> io::Result<()>;
    fn exists(&self, path: &Path) -> io::Result<bool>;
    /// Makes the creation or deletion of files in `dir` durable, where the OS needs that.
    fn sync_dir(&self, dir: &Path) -> io::Result<()>;
}

pub enum OpenMode { CreateNew, OpenExisting, OpenOrCreate, Temp }

pub trait VfsFile: Send + Sync {
    fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> io::Result<()>;
    fn write_all_at(&self, buf: &[u8], offset: u64) -> io::Result<()>;
    fn len(&self) -> io::Result<u64>;
    fn set_len(&self, len: u64) -> io::Result<()>;
    /// Durable file contents; metadata only where needed to read them back.
    fn sync_data(&self) -> io::Result<()>;
    /// Durable file contents and all metadata.
    fn sync_all(&self) -> io::Result<()>;
    /// Takes the exclusive lock, or fails at once if another handle holds it.
    fn try_lock_exclusive(&self) -> Result<(), LockError>;
}
```

All methods take `&self`, so many threads can read one file at the same time. A read that ends
past the end of the file fails with `io::ErrorKind::UnexpectedEof`; it never returns a short
buffer. The trait never exposes a file cursor, so no caller depends on one.

## `StdVfs`: real files

Planned in M1.1 for Linux and in M1.2 for macOS and Windows. `StdVfs` maps each method to std:

| Method | Linux and macOS | Windows |
| :- | :- | :- |
| `read_exact_at`, `write_all_at` | `std::os::unix::fs::FileExt` | `std::os::windows::fs::FileExt::seek_read` and `seek_write`, in a loop until the whole buffer is done |
| `sync_data`, `sync_all` | `File::sync_data`, `File::sync_all` | The same std methods |
| `try_lock_exclusive` | `File::try_lock` (std documents it as `flock` with `LOCK_EX`) | `File::try_lock` (`LockFileEx`, exclusive) |
| `sync_dir` | Open the directory and call `sync_all` | No operation, if M1.2 confirms that NTFS makes the change durable without it |

Three points need checking per OS in M1.2, which records each result in
`docs/03-platforms.md`:

- **macOS syncs.** Apple's `fsync` alone doesn't make the drive flush its write cache; only
  `fcntl(F_FULLFSYNC)` does. M1.2 must confirm, from std's source for the pinned toolchain, that
  `sync_data` and `sync_all` on macOS issue `F_FULLFSYNC`. If they don't, the safe API can't give
  `durability = Full` on macOS, and the fix needs a decision record under ADR-0005.
- **Windows positional I/O.** `seek_read` and `seek_write` move the file cursor as a side effect.
  No caller uses the cursor, so that is harmless. M1.2 measures whether concurrent `seek_read`
  calls on one handle run in parallel; if they don't, `StdVfs` opens a small pool of read handles
  for each file, so the read-scaling budget can hold.
- **Directory syncs.** Creating or deleting the WAL is durable on Linux only after the directory
  is synced. M1.2 records what each OS needs.

The lock is advisory on Linux and macOS: it stops another hardshellDB process, but not a program
that ignores locks, which `SECURITY.md` puts out of scope. Because the lock belongs to the open
file, a second open of the same database in the same process fails too. `LockError::WouldBlock`
becomes SQLSTATE `55P03` (`lock_not_available`) in `hardshell-storage`.

## The clock

Planned in M1.1. Statement timeouts and `now()` need time; tests need to control it.

Planned in M1.1; the code settles the details.

```rust
pub trait Clock: Send + Sync {
    /// Wall-clock time, for SQL's `now()` and for timestamps.
    fn now_utc(&self) -> std::time::SystemTime;
    /// Time that only moves forward, for timeouts, in nanoseconds since an arbitrary start.
    fn monotonic_nanos(&self) -> u64;
}
```

`StdClock` reads `SystemTime::now()` and an `Instant` taken when it was created. `FakeClock`,
behind the `testing` feature, moves only when a test calls `advance`.

## `MemVfs` and `FaultVfs`: the fakes

Planned in M1.3, behind the `testing` feature, which only `[dev-dependencies]` and `xtask` turn on.
`cargo xtask release-no-testing` fails if a release build of `hardshellite`, `hardshell`, or
`hardshelldb` turns it on (M0.5).

**`MemVfs`** keeps each file as bytes in memory, in a `BTreeMap` from path to file, so the
iteration order and therefore every test is deterministic. It implements the lock like
`StdVfs`: a second exclusive lock on a locked file fails.

**`FaultVfs`** wraps a `MemVfs` and keeps two images of each file: the **durable image**, as of
its last successful sync, and the **pending writes** since then, in order. Directory entries are
tracked the same way: a file created or deleted since the last `sync_dir` is pending. A seeded
`Pcg32` (`subsystems/core.md`) drives every choice, so one seed replays one run exactly.

- **Injected errors.** A fault schedule fails chosen operations with an `io::Error`: the n-th
  read, write, or sync, or each one with a given probability. An injected sync failure also
  drops that file's pending writes while a later sync reports success. That models Linux's
  behavior that PostgreSQL ran into in 2018, where a failed `fsync` lets the kernel drop the
  dirty pages, and it is the case that the poisoned-handle rule (ADR-0014) exists for.
- **Power loss.** `crash()` returns the files as a disk might hold them after the power went out:
  each durable image, plus a random subset of the pending writes. Writes are split into 512-byte
  sectors, and each sector independently reaches the disk or doesn't, in any order. A
  `TornSectors` option also lets a sector reach the disk partly, to check that checksums catch a
  torn write. Pending file creations, deletions, and length changes may each be lost.
- **No invented data.** Every byte in a crashed file is either from its durable image or from
  some pending write; `crash()` never makes up bytes.

Planned in M1.3; the code settles the details.

```rust
pub struct FaultVfs { /* MemVfs, images, schedule, Pcg32 */ }

impl FaultVfs {
    pub fn new(seed: u64, schedule: FaultSchedule) -> Self;
    /// The files as they might be found after a power loss now.
    pub fn crash(&self, model: CrashModel) -> MemVfs;
}
```

## Invariants

1. Data written through `StdVfs` and synced reads back unchanged after the file is closed and
   reopened, on all six targets.
2. While one handle holds the exclusive lock on a file, `try_lock_exclusive` on any other handle
   to it, in the same process or another, fails with `LockError::WouldBlock`.
3. `StdVfs` and `MemVfs` give the same results for every sequence of `Vfs` and `VfsFile`
   operations that doesn't involve a crash.
4. After `FaultVfs::crash`, every write that was followed by a successful sync of its file is
   present, every file whose creation was followed by `sync_dir` exists, and every byte is from
   the durable image or a pending write.
5. The same seed and schedule give the same faults and the same crashed files.
6. A read that ends past the end of a file fails with `UnexpectedEof` and fills nothing.

## Tests

| Invariant | Test | Task |
| :- | :- | :- |
| 1 | `tests/std_vfs.rs::synced_writes_survive_reopen`, run by CI on all six targets | M1.1, M1.2 |
| 2 | `tests/std_vfs.rs::second_lock_in_process_fails`, and `second_lock_in_child_process_fails`, which starts the test binary again as a child process that tries the lock | M1.1, M1.2 |
| 3 | `tests/conformance.rs`: one suite of operation sequences, generated by property tests, run against both `StdVfs` (in a temporary directory) and `MemVfs` | M1.1, M1.3 |
| 4 | `tests/fault_vfs.rs::crash_keeps_synced_writes` and `crash_invents_no_bytes`, property tests over random write, sync, and crash sequences | M1.3 |
| 5 | `tests/fault_vfs.rs::same_seed_same_crash` | M1.3 |
| 6 | `tests/conformance.rs::read_past_end_fails` | M1.1 |

`docs/03-platforms.md` records, for each OS, the sync, lock, and directory behavior that M1.2
observed, and the CI job that checks it.
