# 03 — Platforms

hardshellDB supports six targets (ADR-0003, Linux, macOS, and Windows on x86_64 and aarch64). This
document says what each needs, how the engine's file handling depends on the OS, and what is
checked on every target. M1.2 checks the file behavior below on each OS and records what it
finds here; until then, the per-OS rules are the design, not measurements.

## Targets

| Target | OS | CI runner | Build needs |
| :- | :- | :- | :- |
| `x86_64-unknown-linux-gnu` | Linux | GitHub-hosted, chosen in M0.8 | rustup and `cc` |
| `aarch64-unknown-linux-gnu` | Linux | GitHub-hosted, chosen in M0.8 | rustup and `cc` |
| `x86_64-apple-darwin` | macOS | GitHub-hosted, chosen in M0.8 | rustup and the Xcode command-line tools |
| `aarch64-apple-darwin` | macOS (Apple silicon) | GitHub-hosted, chosen in M0.8 | rustup and the Xcode command-line tools |
| `x86_64-pc-windows-msvc` | Windows | GitHub-hosted, chosen in M0.8 | rustup, the MSVC build tools, and the Windows SDK |
| `aarch64-pc-windows-msvc` | Windows | GitHub-hosted, chosen in M0.8 | rustup, the MSVC build tools, and the Windows SDK |

Every target is 64-bit and little-endian, so the file format stores integers little-endian and
reads them the same way everywhere. Work starts on Linux, where Claude Code sessions run; CI
checks the other five targets on every change from M0.8.

## Supported file systems

| OS | Supported | Unsupported |
| :- | :- | :- |
| Linux | ext4, XFS, and Btrfs on local disks | NFS, SMB, FUSE file systems, and FAT or exFAT |
| macOS | APFS on local disks | Network volumes, FAT or exFAT, and cloud-synced folders such as iCloud Drive |
| Windows | NTFS on local disks | Network shares, FAT or exFAT, and cloud-synced folders such as OneDrive |

Network and cloud-synced storage can reorder or drop writes, and their locks don't reliably keep
a second process out, so the engine can't keep its promises there (ADR-0011, one process owns a
database file). `SECURITY.md` puts data loss on them out of scope.

## File handling on each OS

The engine reaches files only through `hardshell-os`'s `Vfs` (`subsystems/os.md`), and `StdVfs`
uses only safe std APIs (ADR-0005, no `unsafe` code).

| Operation | Linux and macOS (planned) | Windows (planned) |
| :- | :- | :- |
| Read or write at an offset | `std::os::unix::fs::FileExt::read_exact_at` and `write_all_at` | `std::os::windows::fs::FileExt::seek_read` and `seek_write`, which also move the file cursor; the engine never uses the cursor |
| Make data durable | `File::sync_data` for the WAL and data, and `File::sync_all` when the file's size changes | `File::sync_data` and `File::sync_all` |
| Exclusive lock on the database file | `File::try_lock`, held while the database is open | `File::try_lock` |
| Make a new or deleted file durable | Sync the parent directory after creating or deleting the WAL | M1.2 records whether this is needed and possible with std |

M1.2 answers these questions on each OS and records the answers here:

1. Which system call `sync_data` and `sync_all` make. On macOS, `fsync` alone doesn't force data
   to the storage device; `F_FULLFSYNC` does. M1.2 checks which one std uses, and if std doesn't
   use `F_FULLFSYNC`, the task stops for a decision, because the fix may need an OS call that std
   doesn't wrap (ADR-0005).
2. Whether a parent directory can be opened and synced with std on Windows, and whether NTFS
   needs it.
3. How `File::try_lock` behaves when a second process, and a second handle in the same process,
   try to open the same database.
4. The measured `fdatasync` time on the reference machine's device, which the durable commit
   budget is relative to (`docs/00-overview.md`).

## Paths

- A database at `path` uses one more file next to it: `path` with `-wal` appended. Both must be
  on the same file system.
- The caller chooses the path. The engine never builds a path from SQL text; SQL can't name files
  except through features that a role must be granted, such as server-side `COPY` (M11.7,
  M12.2).
- Temporary files for spilling (M9.4) go through the same `Vfs`, next to the database, and are
  deleted when the statement ends; any that a crash leaves behind are deleted at the next open
  (`subsystems/exec.md`).

## Checked on every target

From M0.8, CI runs the full gate, `cargo --locked xtask ci`, on all six targets. Beyond the unit
tests, these checks matter most for platform behavior:

- Pages written and synced read back identically after the database is reopened (M1.2).
- A second open of a locked database fails with SQLSTATE `55P03` (`lock_not_available`) (M1.2).
- The crash campaign under `FaultVfs`, a short run on every change (M2.6).
- The process-kill test, which kills a real process during commits and checks the database
  after reopening (M2.7).
- Every fuzz target, a short run on every change (M0.6).
