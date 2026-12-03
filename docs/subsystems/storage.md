# Subsystem: `hardshell-storage`

`hardshell-storage` will turn two files, the main database file and its write-ahead log (WAL),
into numbered pages that transactions read and write. It will own the file format, the buffer
pool (the cache of pages in memory), the WAL, the single writer lock, snapshots, checkpoints, and
crash recovery. It will guarantee that a transaction committed with `durability = Full` survives a
process crash or a power loss, that no reader ever sees part of a transaction, and that a damaged
page is reported as `XX001` (`data_corrupted`) instead of being used. Five records shaped it:
ADR-0007 (one writer and many snapshot readers), ADR-0011 (one process owns a database file),
ADR-0012 (a single-file page store, page size fixed at creation, little-endian, page 0 the
header), ADR-0013 (a redo-only WAL of whole page images; the main file changes only at a
checkpoint), and ADR-0014 (CRC-32C on every page and frame; a failed sync poisons the handle).

## Why a page-image WAL with one writer

Recovery is where storage engines lose data, so this design keeps recovery as short as possible.
Each committed page image goes to the WAL first; the main file is only ever overwritten by a
checkpoint, from page images that are already durable in the WAL. A crash at any moment therefore
leaves a main file that is either consistent or fixable by copying WAL frames over it, with
nothing to undo. One writer at a time means uncommitted changes never reach a file that a reader
uses, and every transaction is serializable without conflict checks (ADR-0008, serializable is
the only isolation level).

The cost is write volume: changing one row writes a whole page to the WAL, and the page is written
again at the checkpoint. The alternative, logging row-level changes with undo (ARIES-style),
writes less but has far more recovery cases to get right. M9.7 measures whether the page-image WAL
meets the bulk-load budget, and M13.1 revisits the design for concurrent writers.

## The file format

Planned in M1.4. All integers are little-endian (ADR-0012). Pages are numbered from 0 with a `u32`
(`PageId`), so a database holds at most 2^32 − 1 pages: 16 TiB with 4 KiB pages. Page 0 is never
a child or a free page, so `PageId` 0 also means "no page" in pointers.

Every page ends with a 4-byte trailer: the CRC-32C (`subsystems/core.md`) of the page's number
followed by every byte of the page before the trailer. Including the number means a correct page
written to the wrong place fails its check too. Every read from disk, from the main file or the
WAL, verifies the trailer before the page is used (ADR-0006).

Every page except page 0 starts with a 12-byte header:

| Offset | Size | Field |
| :- | :- | :- |
| 0 | 1 | Kind: header, free-list trunk, B+tree internal, B+tree leaf, or overflow |
| 1 | 1 | Flags, zero for now; reserved for M13 |
| 2 | 2 | Reserved, zero |
| 4 | 8 | Commit sequence number of the transaction that last wrote the page |

Page 0, the file header, starts with an 8-byte magic number, `\x89HSD\r\n\x1a\n`, so tools can
recognize the file at offset 0. Like PNG's, its bytes change if a tool rewrites line endings or
strips the high bit, which catches a file damaged in transfer. The 12-byte page header follows at
offset 8, then:

| Offset | Size | Field |
| :- | :- | :- |
| 20 | 4 | Format version: 0 until M14.1 freezes version 1 |
| 24 | 4 | Page size in bytes: a power of two from 4,096 to 65,536 |
| 28 | 4 | Page count |
| 32 | 4 | First free-list trunk page, or 0 |
| 36 | 4 | Number of free pages |
| 40 | 4 | Root page of the system catalog's B+tree (`subsystems/catalog.md`) |
| 44 | 8 | Database ID: random, chosen at creation; the WAL records it |
| 52 | 8 | Last commit sequence number |
| 60 | 8 | Number of checkpoints so far |
| 68 | to the trailer | Reserved, zero; room for M13's fields, such as the next transaction ID |

A file with the wrong magic number fails with `XX001`; a file whose format version this build
doesn't read fails with `0A000` (`feature_not_supported`), naming the version.

## The buffer pool and pager

Planned in M1.5. The buffer pool holds `cache_size / page_size` page buffers (8 MiB, or 2,048 pages
of 4 KiB, by default; never fewer than 16). A committed page version never changes once written,
so a buffer is immutable once loaded, and readers share it without locks; they only pin it, by
holding a reference count, while they use it. Each buffer is keyed by the page and where its
version came from: a WAL frame, named by WAL generation and frame number, or the main file as of a
given checkpoint count. Keying main-file versions by checkpoint count means that a checkpoint
never leaves a stale copy in the cache under a current key.

Eviction uses the CLOCK algorithm. Each buffer has a "recently used" bit that a hit sets with one
atomic store; to free a buffer, a hand sweeps the buffers in a circle, clears set bits, and
evicts the first unpinned buffer whose bit is already clear. CLOCK evicts nearly as well as
least-recently-used (LRU), but a hit needs no lock, while LRU must move the page in a shared list
under a lock on every hit, which would work against the read-scaling budget
(`docs/00-overview.md`). The page table is split into 16 shards by key hash, each with its own
short-held lock. If every buffer is pinned, a request fails with `53200` (`out_of_memory`).
Revisit when M9.7 shows a scan evicting the pages a lookup budget depends on, for example by
moving to 2Q or ARC, which resist scans.

The writer's changed pages don't live in the shared pool: each write transaction keeps its own
private copies. When they pass half of `cache_size`, the oldest ones spill to the WAL as frames
without a commit mark, which readers and recovery ignore.

Planned in M1.5 and M2.3; the code settles the details.

```rust
pub struct Store { /* shared state behind an Arc */ }

impl Store {
    pub fn open(vfs: Arc<dyn Vfs>, path: &Path, config: StoreConfig) -> Result<Store, StorageError>;
    pub fn begin_read(&self) -> Result<ReadTxn, StorageError>;
    /// Waits for the writer lock for up to `lock_timeout`.
    pub fn begin_write(&self) -> Result<WriteTxn, StorageError>;
    pub fn checkpoint(&self) -> Result<CheckpointReport, StorageError>;
    pub fn close(self) -> Result<(), StorageError>;
}

impl ReadTxn {
    pub fn page(&self, id: PageId) -> Result<PageRef, StorageError>;
}

impl WriteTxn {
    pub fn page(&self, id: PageId) -> Result<PageRef, StorageError>;
    pub fn page_mut(&mut self, id: PageId) -> Result<PageMut<'_>, StorageError>;
    pub fn allocate(&mut self, kind: PageKind) -> Result<PageId, StorageError>;
    pub fn free(&mut self, id: PageId) -> Result<(), StorageError>;
    pub fn savepoint(&mut self) -> Savepoint;                       // M10.5
    pub fn rollback_to(&mut self, sp: &Savepoint) -> Result<(), StorageError>;
    pub fn commit(self) -> Result<CommitSeq, StorageError>;
    pub fn rollback(self);
}
```

## The free list

Planned in M1.6. Free pages are listed in trunk pages: each trunk holds the number of the next
trunk, a count, and an array of free page numbers. Allocation takes a number from the first
trunk, and reuses the trunk page itself when its array is empty; with no free page, the file grows
by one page. Freeing adds a number to the first trunk, or makes the freed page a new trunk when
the first is full. A free page's contents are never written or read, so freeing costs no WAL
frame. Walking the list stops after the header's free count plus one trunk; a longer list means a
cycle in a damaged file and fails with `XX001`. Shrinking the file is `VACUUM`'s job (M14.3).

## The WAL format

Planned in M2.1. The WAL is the file `<path>-wal`. It starts with a 64-byte header, then frames:

| Header offset | Size | Field |
| :- | :- | :- |
| 0 | 8 | Magic number `\x89HSW\r\n\x1a\n` |
| 8 | 4 | Format version |
| 12 | 4 | Page size |
| 16 | 8 | Database ID, which must match the main file's |
| 24 | 8 | Generation: the checkpoint count when this WAL began |
| 32 | 8 | Salt: random for each generation |
| 40 | 4 | CRC-32C of bytes 0–39 |
| 44 | 20 | Reserved, zero |

Frame `i` starts at byte `64 + i × (32 + page_size)`: a 32-byte frame header, then the page
image, whose own trailer checksum is still checked.

| Frame offset | Size | Field |
| :- | :- | :- |
| 0 | 4 | Page number |
| 4 | 4 | For the last frame of a transaction, the page count after it commits; otherwise 0 |
| 8 | 8 | Salt, copied from the header |
| 16 | 8 | Commit sequence number |
| 24 | 4 | Reserved, zero; room for M13 |
| 28 | 4 | Chained checksum: CRC-32C of the previous frame's checksum (the header's for frame 0), frame bytes 0–27, and the page image |

A frame is valid only if its salt matches the header's and its chained checksum holds, so frames
left over from an earlier generation, or after a torn write, end the valid part of the WAL.

## Snapshots and the WAL index

Planned in M2.2. The WAL index lives in process memory, which ADR-0011 allows because no other
process opens the file. For each page, it lists the frames that hold a version of it, in order,
and it records the committed end: the frame count up to the last commit mark. A reader's
snapshot is the WAL generation and the committed end when it began. To read page `p`, a reader
takes the newest frame of `p` at or before its end, or the main file's version if there is none.
Readers register their snapshots in a reader table, which checkpoints consult.

## Write transactions and durability

Planned in M2.3. `begin_write` takes the single writer lock, waiting up to `lock_timeout`
(PostgreSQL's setting name; default 0, which waits without limit) and then failing with `55P03`
(`lock_not_available`). The transaction reads like a reader whose snapshot is the latest commit,
and writes private page copies. `commit` appends every changed page as a frame, plus page 0 when
the page count or free list changed, and marks the last frame as the commit. Then:

- with `durability = Full`, the default, it syncs the WAL with `sync_data` before it publishes
  the new committed end to readers and returns;
- with `durability = Relaxed`, it publishes and returns without syncing. A crash may lose the
  commits since the last sync, but never leaves part of one.

`rollback` drops the private copies; frames spilled without a commit mark are overwritten by the
next writer.

## Checkpoints, WAL reset, and clean close

Planned in M2.4. A checkpoint runs when a commit leaves more than `wal_autocheckpoint` (4 MiB by
default) of frames: on the committing thread in the embedded library, or on the server's
checkpoint thread. It:

1. syncs the WAL, always, even in `Relaxed` mode, so the main file never receives a page whose
   frame could still vanish;
2. picks the safe end: the committed end, or the oldest registered reader's end if that is
   earlier;
3. copies each page's newest frame at or before the safe end into the main file, then syncs the
   main file.

Pages a running reader still needs from the main file have no frame at or before that reader's
end, so step 3 never overwrites them. Once every frame is copied and no reader holds an older
snapshot, the next write transaction restarts the WAL: it writes a header with the next
generation and a new salt, and frames start again at 0. `close` runs a full checkpoint, deletes
the WAL, and syncs the directory, so a cleanly closed database opens without reading a WAL, as the
open budget needs.

## Recovery and poisoned handles

Planned in M2.5. `Store::open` takes the exclusive file lock first (ADR-0011; `55P03` if another
process has it). If a WAL exists, it reads the WAL header, checks that its database ID matches,
and scans frames until the first invalid one; the valid part up to its last commit mark becomes
the WAL index, and the rest is ignored. If the main file's page 0 fails its checksum, as it can
after a crash in the middle of a checkpoint, the WAL's copy of page 0 is used; every page a
checkpoint was writing also has a frame in the WAL, because the WAL is only restarted after the
main file is synced. A WAL from another database fails with `XX001` rather than being ignored,
since ignoring it could drop committed data.

A failed sync of the WAL, the main file, or the directory, or a failed write during a commit or
a checkpoint, poisons the `Store`: every later call fails with `58030` (`io_error`) until it is
closed and reopened, which runs recovery. A sync is never retried, because after a failed `fsync`
Linux may report a later one as successful with the data gone (ADR-0014).

## Locks and their order

Readers need no page locks, because committed versions never change. The shared state is
protected by these locks, taken only in this order, never with I/O under locks 4–6:

1. the writer lock, held for a write transaction's whole life;
2. the checkpoint lock, one checkpoint at a time;
3. the WAL append lock, over the WAL's write position;
4. the WAL index lock, a reader-writer lock;
5. the reader table lock;
6. one buffer-pool shard's lock, never two at once.

## Later milestones

- **Pipelined group commit (M9.5).** A `Full` commit releases the writer lock once its frames are
  appended, and then waits for a sync that covers them; one waiting thread syncs for all. The
  next writer can build its transaction during the sync, and readers still see a commit only
  after it is synced. If the shared sync fails, every waiting commit fails and the handle is
  poisoned.
- **Savepoints (M10.5).** A savepoint records, for each page the transaction changes afterward,
  its private copy as it was; `rollback_to` restores those copies.
- **Concurrent writers (M13).** M13.1 must decide where row versions live (B+tree leaf cells
  reserve flag bits for them, `subsystems/btree.md`), how 64-bit transaction IDs are stored
  (the header's reserved bytes), how two writers change one page and what the WAL records then,
  how conflicts are detected for serializable snapshot isolation, and how old versions are
  cleaned up. The page flags, the frame's reserved field, and the header's reserved bytes leave
  room for those fields, and the format version may change until M14.1.
- **Format freeze (M14.1).** The format version becomes 1. A set of version-1 files is kept in
  `crates/storage/tests/fixtures/v1/`, and every later release must open them
  (`docs/05-release.md`).
- **`CHECK DATABASE` (M14.2).** The storage part checks the header, every in-use page's checksum,
  the free list, the WAL's valid part, and that every page is used exactly once: by a B+tree, the
  free list, or the header. It reports every problem it finds instead of stopping at the first.

## Invariants

1. Every committed transaction acknowledged with `durability = Full` before a crash is present
   after recovery.
2. After recovery, the database equals the state after some prefix of the committed
   transactions: never part of a transaction, and with `Full`, never fewer than those
   acknowledged.
3. A reader sees exactly the transactions committed before its snapshot began, however many
   commits and checkpoints happen while it reads.
4. A page whose bytes or trailer were changed on disk fails with `XX001` naming the page, and is
   never returned.
5. After a failed sync, no further commit is acknowledged until the database is reopened.
6. A second open of a database file, from any process, fails with `55P03`.
7. The buffer pool never holds more than its configured number of buffers.
8. No file, damaged or crafted, makes `Store::open` panic, loop without end, or allocate more
   than a bound set by the page size and the file's length.

## Tests

| Invariant | Test | Task |
| :- | :- | :- |
| 1, 2 | `cargo xtask crash --iterations N [--seed S]` (`subsystems/xtask.md`): random page-level transactions on `FaultVfs`, a simulated power loss at a random point, including during checkpoints and during recovery, then reopen and compare with the model of committed states; CI runs a short campaign on every change | M2.6 |
| 1 | `tests/process_kill.rs`: a child process commits and prints each acknowledged sequence number; the parent kills it with `Child::kill` and checks each one after reopening; CI runs it on Linux, macOS, and Windows | M2.7 |
| 3 | `tests/snapshots.rs`: property tests that interleave readers, commits, and checkpoints on `MemVfs` and compare every read with a model | M2.2, M2.4 |
| 4 | `tests/corruption.rs`: flip each byte of a page, or write a valid page at the wrong offset, and expect `XX001` | M1.4 |
| 5 | `tests/poison.rs`: inject a failed sync with `FaultVfs`, then expect `58030` from every call until reopen | M2.5 |
| 6 | `tests/lock.rs`: open twice in one process and from a child process | M1.5 |
| 7 | `tests/buffer_pool.rs`: count buffers while scanning more pages than fit; expect `53200` when all are pinned | M1.5 |
| 8 | The `db-open` fuzz target (random main files) and the `wal-recover` fuzz target (a valid main file with a random WAL), in `cargo xtask fuzz-smoke` | M1.4, M2.5 |

Group commit adds crash cases where the shared sync fails (M9.5), and savepoints add a model-based
test of `rollback_to` (M10.5). M2.3 adds the `commit/autocommit-insert` benchmark at the page
level, and M1.5 the buffer-pool hit benchmark (`subsystems/bench.md`).
