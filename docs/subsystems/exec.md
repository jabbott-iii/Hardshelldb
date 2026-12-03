# Subsystem: `hardshell-exec`

`hardshell-exec` will run physical plans: it builds a tree of operators from a plan, pulls rows
through it in batches, evaluates expressions and functions, applies inserts, updates, and deletes
with their constraints, and enforces each statement's memory and time limits. It will guarantee
PostgreSQL's results and SQLSTATE codes for supported SQL (ADR-0009, a PostgreSQL-flavored SQL
subset), that a statement stops with an error instead of using unbounded memory or time
(ADR-0006, safety over speed where they conflict), and that every transaction is serializable
(ADR-0008, serializable is the only isolation level). ADR-0017 (a pull-based executor that passes
batches of up to 1,024 rows) set its shape.

## Why pulled batches

Each operator asks its child for the next rows when it needs them, so a `LIMIT 10` stops reading
after ten rows and a large result never has to fit in memory. Asking for one row at a time costs a
function call through a trait object for every row at every operator; asking for up to 1,024 rows
at a time spreads that cost, and turns expression evaluation into loops over the batch that the
compiler optimizes well. Columnar batches (one array per column) would be faster still for
analytics, but every operator and the storage format would have to be built around them; ADR-0017
weighs that choice.

## Batches and operators

A batch (M6.3) will hold up to 1,024 rows in row-major order: one flat array of values, `width`
values per row. A filter doesn't copy the rows it keeps; it sets a selection vector, the list of
row positions still in play, and the next operator reads only those.

Every operator implements one trait, and a plan becomes a tree of boxed operators. A trait object
(`dyn Operator`) suits a tree whose nodes have different types, and its cost is paid once per
batch, not once per row.

Planned in M6.3; the code settles the details.

```rust
pub struct Batch {
    width: usize,
    values: Vec<Value>,              // len = width × rows
    selection: Option<Vec<u16>>,     // rows still in play; None means all
}

pub trait Operator {
    fn open(&mut self, ctx: &mut ExecContext) -> Result<(), ExecError>;
    /// Fills `out` with the next rows; returns `false` when there are no more.
    fn next_batch(&mut self, ctx: &mut ExecContext, out: &mut Batch) -> Result<bool, ExecError>;
    fn close(&mut self, ctx: &mut ExecContext);
}

pub struct ExecContext<'t> {
    txn: &'t mut Transaction,   // the snapshot, and for writes the writer (subsystems/storage.md)
    memory: MemoryAccount,      // work_mem accounting for each operation
    deadline: Option<Instant>,  // from statement_timeout, read through the Clock
    cancel: CancelFlag,         // set by a cancel request or a timeout
    vfs: &'t dyn Vfs,           // for spill files (subsystems/os.md)
}
```

## Expression evaluation

Bound expressions (`subsystems/plan.md`) will be compiled into a tree that evaluates over a whole
batch at once: each node fills an output array with one value per selected row (M6.3).

- `NULL` follows SQL's three-valued logic: `NULL AND false` is false, `NULL AND true` is `NULL`,
  and a `WHERE` clause keeps only rows where the condition is true.
- `CASE` evaluates each branch only for the rows that take it, and `COALESCE` evaluates each
  argument only for the rows still `NULL`, so an error such as `22012` (`division_by_zero`) in a
  branch never fires for a row that doesn't reach it. `AND` and `OR` give no ordering guarantee,
  as in PostgreSQL.
- Arithmetic uses the checked operations in `hardshell-types`, so overflow fails with `22003`
  (`numeric_value_out_of_range`).
- Functions are looked up by the ID the binder resolved. `docs/sql-reference.md` lists them by
  task: the first set with M6.3, set 2 with M7.10, and set 3 with M10.8.

## Scans, filters, sorts, and limits

The first operators (M6.3) will be:

- **Table scan** and **key range scan**: a B+tree cursor over the table's clustered tree
  (`subsystems/btree.md`), reading pages as of the transaction's snapshot, filling batches with
  decoded rows. Only the columns the plan needs are decoded.
- **Values**: rows from a `VALUES` list.
- **Filter** and **Project**: a condition that narrows the selection vector, and expressions that
  compute output columns.
- **Sort**: collects its input, charging every row to `work_mem`, then sorts by the sort keys,
  with `NULL`s placed by `NULLS FIRST`/`LAST`. Until M9.4, a sort that needs more than `work_mem`
  fails with `53200` (`out_of_memory`).
- **Top-N sort**: for `ORDER BY … LIMIT n`, keeps only the best `n` rows in a heap.
- **Limit**: `LIMIT` and `OFFSET`, which stops pulling from its child once it has enough rows.

## DML and constraints

`INSERT`, `UPDATE`, and `DELETE` (M6.4) will write through the transaction's writer
(`subsystems/storage.md`), which holds the database's single writer lock (ADR-0007, one writer and
many snapshot readers).

- **Two phases.** An `UPDATE` or `DELETE` first collects the keys and new rows of the rows it will
  change, then applies them. A statement therefore never sees its own changes, so an update that
  moves rows forward in the table can't visit the same row twice. The collected rows count
  against `work_mem`, and spill from M9.4.
- **Indexes.** Each change updates the table's clustered B+tree and every secondary index in the
  same transaction.
- **`NOT NULL`** and **`CHECK`** are checked for each row as it is written: `23502`
  (`not_null_violation`) and `23514` (`check_violation`). A `CHECK` passes when its condition is
  true or `NULL`, as in PostgreSQL.
- **`PRIMARY KEY`** and **`UNIQUE`** fail with `23505` (`unique_violation`). They are checked once
  the statement has applied all its changes, as the SQL standard specifies. PostgreSQL checks a
  non-deferrable unique constraint after each row instead, so a statement such as
  `UPDATE t SET id = id + 1` can fail there and succeed here; `docs/sql-reference.md` lists the
  difference. `NULL`s don't conflict with each other in a unique index, PostgreSQL's default.
- **Errors in a transaction.** As in PostgreSQL, an error in an explicit transaction leaves it
  failed: every later statement fails with `25P02` (`in_failed_sql_transaction`) until `ROLLBACK`.
  From M10.5, `ROLLBACK TO SAVEPOINT` recovers from the error instead (`subsystems/storage.md`).
  In autocommit mode, the statement's own transaction rolls back.

## Statement limits and cancellation

Every statement (M6.5) will run under the limits ADR-0006 requires, with PostgreSQL's setting
names and defaults (`docs/01-architecture.md`, "Configuration"):

- **`work_mem`** (default 4 MiB) bounds the memory of each operation that holds rows: each sort,
  hash table, materialized result, and two-phase DML buffer has its own account. The account
  counts the bytes of the values it holds, not only the number of rows. Over the limit, the
  operation spills to disk (M9.4) or, before M9.4, fails with `53200`.
- **`statement_timeout`** (default 0, meaning no limit) bounds a statement's running time. Over
  it, the statement fails with `57014` (`query_canceled`) and the message
  `canceling statement due to statement timeout`.
- **Cancellation.** A cancel request from the server (`subsystems/server.md`) or the API sets the
  statement's cancel flag; the statement then fails with `57014` and
  `canceling statement due to user request`.
- **Value size.** No value may exceed 1 GiB (`subsystems/types.md`); building a longer one, for
  example with `repeat` or `||`, fails with `54000` (`program_limit_exceeded`).

Operators check the cancel flag and the deadline between batches, and long loops inside an
operator, such as sorting or building a hash table, check them every 1,024 rows, so a statement
stops within the time one batch takes. The deadline comes from the `Clock` (`subsystems/os.md`),
so tests drive time by hand.

## Joins

Three join operators (M7.1) will cover every join type (inner, left, right, full, and cross, plus
the semi- and anti-joins that decorrelation uses, `subsystems/plan.md`):

- **Nested-loop join**: for each outer batch, runs or rescans the inner side. It handles any join
  condition, and with an index on the inner side it becomes an index lookup per outer row.
- **Hash join**: builds a hash table from the smaller input on the equality columns, then probes
  it with each row of the other. The table hashes with std's `RandomState`, whose keys are random
  for each process, so crafted values can't all land in one bucket (ADR-0006). A `NULL` key never
  matches.
- **Merge join**: joins two inputs already sorted on the join columns, such as two tables
  clustered on the same key, without a hash table.

## Aggregates, `GROUP BY`, `HAVING`, and `DISTINCT`

Aggregates (M7.2) will run as a hash aggregate, which keeps one group per distinct key in a table
hashed with `RandomState`, or as a streaming aggregate over input already sorted by the group
key. `NULL` group keys form one group. `DISTINCT` and `count(DISTINCT x)` remove duplicates the
same way. Result types follow PostgreSQL: `sum` of `SMALLINT` or `INTEGER` gives `BIGINT`, `sum` of
`BIGINT` gives `NUMERIC`, and `avg` of an integer type gives `NUMERIC`. The full list is in
`docs/sql-reference.md`.

## Foreign keys

Foreign keys (M7.6) will be checked with index lookups:

- Inserting or updating a referencing row checks that the referenced key exists, unless any of
  its columns is `NULL` (`MATCH SIMPLE`, PostgreSQL's default); a missing key fails with `23503`
  (`foreign_key_violation`).
- Deleting or updating a referenced row applies the constraint's action: `NO ACTION` (the
  default) and `RESTRICT` fail with `23503` if referencing rows remain; `CASCADE`, `SET NULL`, and
  `SET DEFAULT` change the referencing rows. `NO ACTION` is checked at the end of the statement
  and `RESTRICT` immediately, as in PostgreSQL.
- The referenced columns must have a primary key or unique constraint, or `CREATE TABLE` fails
  with `42830` (`invalid_foreign_key`). As in PostgreSQL, no index is created on the referencing
  columns; without one, deleting a referenced row scans the referencing table.

## Spilling to disk

From M9.4, operations that outgrow `work_mem` will write to temporary files through the `Vfs`
(`subsystems/os.md`) instead of failing:

- **Sort**: writes sorted runs of `work_mem` size, then merges them.
- **Hash join** and **hash aggregate**: split their input into partitions by hash, write the
  partitions that don't fit, and process them one at a time.
- Each block of a spill file carries a CRC-32C (`subsystems/core.md`), checked when read back,
  so a disk error shows up as `XX001` (`data_corrupted`) instead of a wrong result.
- Spill files are deleted when the statement ends, and any left by a crash are deleted when the
  database next opens. `temp_file_limit` (default -1, meaning no limit, as in PostgreSQL) bounds
  their total size per session; over it, the statement fails with `53400`
  (`configuration_limit_exceeded`).

## Window functions, `ON CONFLICT`, and set-returning functions

- **Window functions** (M10.1) will run over input sorted by the `PARTITION BY` and `ORDER BY`
  keys, with `ROWS`, `RANGE`, and `GROUPS` frames, holding one partition at a time against
  `work_mem`.
- **`INSERT … ON CONFLICT`** (M10.4) will find the unique index the conflict target names, then
  for each row either skip it (`DO NOTHING`) or update the existing row (`DO UPDATE`). One
  command updating the same row twice fails with `21000` (`cardinality_violation`), as in
  PostgreSQL. Because the unique check for `ON CONFLICT` must see conflicts row by row, it checks
  each row as it is inserted, unlike plain `INSERT`.
- **Set-returning functions** (M10.8), such as `generate_series`, will run in `FROM` as
  operators that produce batches; `docs/sql-reference.md` lists them and says where else they may
  appear.

## Invariants

1. For supported SQL, results and SQLSTATE codes match PostgreSQL's, except for the differences
   that `docs/sql-reference.md` lists.
2. No operation holds more than `work_mem` of row data at once: it spills (from M9.4) or fails
   with `53200`.
3. A statement past `statement_timeout`, or one whose cancel flag is set, stops with `57014`
   within one batch's time.
4. An `UPDATE` or `DELETE` changes each matching row exactly once, whatever order the scan
   returns rows in.
5. After a failed statement, the database holds none of that statement's changes once its
   transaction rolls back.
6. `CASE` and `COALESCE` never evaluate an argument for a row that doesn't need it.
7. A statement's result doesn't depend on hash-table iteration order: unordered results are the
   same multiset of rows on every run.
8. A spilled operation returns the same rows as the same operation with unlimited memory.

## Tests

| What | Test | Task |
| :- | :- | :- |
| Invariant 1 | sqllogictest files in `tests/slt/exec/` and `tests/slt/<feature>/`, matched by SQLSTATE; differential tests against PostgreSQL | M6.7, M9.6 |
| Invariant 2 | Unit tests per operator with `work_mem` set below what it needs, expecting `53200` before M9.4 and a spill after | M6.5, M9.4 |
| Invariant 3 | Unit test `timeout_stops_within_one_batch`, with a fake clock; integration test of cancellation from another thread | M6.5 |
| Invariant 4 | sqllogictest files with `UPDATE t SET id = id + 1` and updates that move rows within an index | M6.4 |
| Invariant 5 | Integration test `failed_statement_leaves_no_changes`, for each constraint kind | M6.4 |
| Invariant 6 | sqllogictest files with `CASE WHEN x = 0 THEN 0 ELSE 1 / x END` over rows with `x = 0` | M6.3 |
| Invariant 7 | Property test `results_do_not_depend_on_hash_seed`: the same query under different `RandomState` keys | M7.1, M7.2 |
| Invariant 8 | Property test `spilled_results_match_in_memory`, comparing tiny and unlimited `work_mem` | M9.4 |
| Constraints | sqllogictest files `tests/slt/exec/constraints.slt` and `foreign_keys.slt`, expecting `23502`, `23505`, `23514`, and `23503` | M6.4, M7.6 |
| Spill-file damage | Unit test that flips a bit in a spill file and expects `XX001` | M9.4 |
| Speed | The full-scan, point-lookup, and bulk-load benchmarks (`subsystems/bench.md`) | M0.7, M9.7 |
