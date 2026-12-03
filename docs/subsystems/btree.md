# Subsystem: `hardshell-btree`

`hardshell-btree` will store ordered maps from byte-string keys to byte-string values in pages
of `hardshell-storage`. Every table and every index is one of these trees. A B+tree is a balanced
search tree whose leaves hold all the entries in key order and whose internal nodes hold only
separator keys that guide a search, so finding a key reads one page per level, and a tree of a
billion small entries is about five levels deep with 4 KiB pages. The crate guarantees that every
tree stays ordered and balanced through any sequence of inserts and deletes and any crash, that
keys compare as plain bytes, and that a damaged tree is reported as `XX001` (`data_corrupted`)
instead of causing a panic or an endless loop. ADR-0012 (a single-file page store with tables
clustered on the primary key and keys that compare as bytes) shaped it, and ADR-0013 (a WAL of
whole page images) makes every page it touches cost one WAL frame, which the design keeps low.

## Why this B+tree design

Keys are opaque byte strings compared with `memcmp`, the byte-by-byte comparison of `<[u8] as
Ord>`. `hardshell-types` encodes SQL values so that this order equals the SQL order (M4.5), so
this crate never decodes a value, and a comparison is one call that the compiler turns into fast
code.

The tree keeps no links between sibling leaves. Instead, a cursor remembers its path from the
root, and moves to the next leaf by going up that path and down again; the cost averages out to a
constant per entry. Without sibling links, a split or merge changes fewer pages, so it writes
fewer WAL frames, and there are no cross-links to repair after a crash. Scans run backward the
same way as forward, which `ORDER BY … DESC` needs. The price is a few extra page reads at leaf
boundaries during long scans, served from the buffer pool.

A tree's root page never moves. When the root splits, its contents move to two new pages and the
root becomes their parent, so the catalog, which records each tree by its root page
(`subsystems/catalog.md`), never needs updating when a tree grows or shrinks.

## Node format

Planned in M3.1. A node is one page of kind B+tree leaf or B+tree internal, after the 12-byte page
header of `subsystems/storage.md`. Nodes are slotted pages: a node header, then an array of 2-byte
slots that grows forward, each holding the offset of a cell, and cells packed from the end of the
page backward. Slots are kept in key order, so a binary search over the slots finds a key, and
inserting a cell moves 2-byte slots, not cells.

| Node header field | Size | Meaning |
| :- | :- | :- |
| Level | 1 | 0 for a leaf; one more than its children for an internal node |
| Flags | 1 | Zero for now |
| Cell count | 2 | Number of slots |
| Free start | 4 | End of the slot array |
| Free end | 4 | Start of the cell area |
| Fragmented bytes | 4 | Space in holes between cells, reclaimed by compacting the node |
| Rightmost child | 4 | Internal nodes: the child for keys above every separator; leaves: 0 |

The free fields are 4 bytes because a 64 KiB page's end offset, 65,536, doesn't fit in 2. Cell
offsets always do, so slots stay at 2 bytes.

- A **leaf cell** holds a flags byte (whether the value continues in overflow pages; the other
  bits are reserved for M13's row versions), the key length and value length as varints
  (`subsystems/core.md`), the key, the inline part of the value, and, for a long value, the
  first overflow page's number.
- An **internal cell** holds a child page number, the separator's length as a varint, and the
  separator. The child holds the keys below its separator; keys at or above the last separator
  go to the rightmost child. Separators may be shortened to the shortest byte string between the
  two keys they separate (suffix truncation), which fits more children in a node.

## Search

Planned in M3.1. A search starts at the root, binary-searches each node's slots, and follows the
child until it reaches a leaf. Descent stops at a fixed depth limit of 32 levels, far above any
real tree, and a node whose level isn't one less than its parent's fails with `XX001`, so a cycle
in a damaged file ends in an error, not a loop. Every cell's offset and lengths are checked
against the page before use.

Planned in M3.1–M3.4; the code settles the details.

```rust
pub struct Tree { root: PageId }

impl Tree {
    pub fn create(txn: &mut WriteTxn) -> Result<Tree, BtreeError>;
    pub fn open(root: PageId) -> Tree;
    pub fn get(&self, txn: &impl ReadPages, key: &[u8]) -> Result<Option<Value>, BtreeError>;
    pub fn insert(&self, txn: &mut WriteTxn, key: &[u8], value: &[u8]) -> Result<(), BtreeError>;
    pub fn put(
        &self,
        txn: &mut WriteTxn,
        key: &[u8],
        value: &[u8],
    ) -> Result<Option<Value>, BtreeError>;
    pub fn delete(&self, txn: &mut WriteTxn, key: &[u8]) -> Result<Option<Value>, BtreeError>;
    pub fn cursor<'t>(&self, txn: &'t impl ReadPages) -> Cursor<'t>;
    pub fn drop_tree(self, txn: &mut WriteTxn) -> Result<(), BtreeError>;
}

impl Cursor<'_> {
    pub fn seek(&mut self, key: &[u8], bias: Bias) -> Result<bool, BtreeError>;
    pub fn next(&mut self) -> Result<bool, BtreeError>;
    pub fn prev(&mut self) -> Result<bool, BtreeError>;
    pub fn key(&self) -> &[u8];
    pub fn value(&self) -> Result<Value, BtreeError>;
}
```

`ReadPages` is implemented by both `ReadTxn` and `WriteTxn`, so the same search code serves both.
A tree is a map: `insert` of a key that is already present fails with `DuplicateKey`, which a
unique index turns into `23505` (`unique_violation`), and `put` replaces the value.

## Insert, splits, and cursors

Planned in M3.2. An insert finds its leaf and adds the cell if it fits, compacting the node first if
fragmented space would make room. Otherwise the leaf splits: a new page takes the upper half of
the cells, measured in bytes rather than count because cells vary in size, and the separator goes
into the parent, which may split in turn. A root split keeps the root's page, as above.

A cursor belongs to one transaction and stays on its current entry by remembering its key. When
the same write transaction changes the tree, the tree's change counter moves, and the cursor's
next step searches again from its remembered key before moving on. Statements that read and
write the same table, such as `UPDATE t SET k = k + 1`, rely on `hardshell-exec` to avoid seeing
their own changes (`subsystems/exec.md`).

## Delete, merge, and redistribution

Planned in M3.3. A delete removes the cell. When a node holds less than a quarter of its usable
bytes, it first takes cells from a sibling under the same parent (redistribution), or, if the two
together fit in one page, merges with it and frees the emptied page, which removes a separator
from the parent and may make the parent underfull in turn. A root left with one child takes that
child's contents and frees the child, so the root page stays fixed and the tree loses a level.
`drop_tree` frees every page of the tree, walking it with the same depth limit.

## Overflow values and key limits

Planned in M3.4. Every node must hold at least four cells, or splits couldn't make progress, so
keys and inline values have limits computed from the page size.

- **Keys** longer than about a quarter of a node's usable space (about 1,000 bytes with 4 KiB
  pages; M3.4 fixes the exact formula) fail with `54000` (`program_limit_exceeded`), the code
  PostgreSQL uses when an index row is too large. Keys never overflow, so a search never follows
  an overflow chain.
- **Values** longer than the inline limit keep their first part in the leaf, and the rest in a
  chain of overflow pages, each holding the next page's number, a length, and data. A value may
  be up to 1 GiB, PostgreSQL's limit for one field; a longer one fails with `54000`. Reading a
  chain stops after the number of pages that the value's length implies, so a cycle in a damaged
  chain fails with `XX001`.

Deleting or replacing a value frees its overflow pages.

## How tables and indexes use trees

`hardshell-catalog` and `hardshell-exec` decide what the bytes mean; this crate only sees keys and
values (ADR-0012):

- A **table** is a tree keyed by its encoded primary key, or by a hidden 64-bit row ID when it has
  none, with each encoded row (M4.6) as the value.
- A **secondary index** is a tree from the encoded index columns to the table's key.
  `subsystems/catalog.md` gives the exact layouts, including how unique indexes treat `NULL`.

## The tree checker

Planned in M3.5. `check(tree, txn)` walks a whole tree and returns every problem it finds, never
panicking: keys out of order within a node or outside the range their parent's separators allow,
leaves at different depths, cells that overlap or leave the page, free-space counts that don't
add up, nodes below the fill limit other than the root, overflow chains whose length doesn't
match their value, and pages reached twice. `CHECK DATABASE` (M14.2) and `hardshell check`
(M8.6) run it on every tree, and the crash campaign runs it after every simulated crash.

## Invariants

1. For every sequence of `insert`, `put`, and `delete` calls, the tree holds exactly the entries a
   `BTreeMap<Vec<u8>, Vec<u8>>` given the same calls holds, and a cursor returns them in the same
   order, forward and backward.
2. After any sequence of operations, `check` reports no problem.
3. Every leaf is at the same depth, and no search reads more than one page per level.
4. A key or value over its limit fails with `54000` before any page changes.
5. After a crash at any point and recovery, every tree passes `check` and matches the model's
   state for the transactions that recovery kept.
6. No page contents, however damaged, make a search, a scan, `check`, or `drop_tree` panic, loop
   without end, or read past a page.

## Tests

| Invariant | Test | Task |
| :- | :- | :- |
| 1 | `tests/model.rs`: property tests that run random operations, with keys from a small alphabet so duplicates and shared prefixes are common, against `BTreeMap` | M3.2, M3.3 |
| 2, 3 | The same property tests run `check` after every operation; `tests/depth.rs` counts page reads per search | M3.5 |
| 4 | `tests/limits.rs`: one test each for the largest allowed key and value and one byte more, for each page size | M3.4 |
| 5 | B+tree workloads added to `cargo xtask crash`, with `check` and a `BTreeMap` model after each crash | M3.5 |
| 6 | The `btree-open` fuzz target: random bytes as a tree's pages, then search, scan both ways, `check`, and `drop_tree` | M3.5 |

M3.2 adds the `btree/insert` and `btree/lookup` benchmarks (`subsystems/bench.md`), which show
whether node layout changes help or hurt.
