# Subsystem: `hardshell-plan`

`hardshell-plan` will turn a syntax tree into a plan the executor can run. It binds every name to
a catalog object and gives every expression a type, rewrites the query into a simpler equivalent,
and chooses how to run it: which index to read, in what order to join tables, and which join and
aggregate methods to use. It will guarantee that binding errors carry PostgreSQL's SQLSTATE codes,
that rewrites never change a query's result, and that planning time stays bounded however many
tables a query names. ADR-0009 (a PostgreSQL-flavored SQL subset), ADR-0012 (tables clustered on
their primary key), and ADR-0017 (a pull-based executor that passes batches of rows) shaped it.

## Why a binder, a rewriter, and a cost-based planner

The parser (`subsystems/sql.md`) knows grammar but not meaning. Binding is where `users` becomes
a table with an OID and `id = $1` becomes a comparison of two `BIGINT` values; doing it once, in
one place, lets every later stage trust names and types without checking them again.

The planner then has many correct plans to choose from. A rule-based planner that always prefers
an index is fast to build and good enough for single-table queries, so M6 and M7 start there. It
fails on joins, where the right order depends on how many rows each table and filter produce, so
M9 adds statistics and a cost model, as PostgreSQL and most engines do. The cost of a cost-based
planner is that its choices depend on estimates, which can be wrong; `EXPLAIN` makes the choice
visible.

## The binder

The binder (M6.2) will resolve and type a statement against the `Schema` of the transaction's
snapshot (`subsystems/catalog.md`):

- **Names.** Table names resolve through the catalog and, from M10.6, the `search_path`; column
  names resolve through the tables in scope, with outer queries searched after inner ones. An
  unknown table fails with `42P01` (`undefined_table`), an unknown column with `42703`
  (`undefined_column`), and an ambiguous column with `42702` (`ambiguous_column`).
- **Types.** Function and operator calls resolve by PostgreSQL's rules ("Type Conversion" in its
  documentation): an exact match first, then the candidate reachable with the fewest implicit
  casts, using each type's category and preferred type. A call with no match fails with `42883`
  (`undefined_function`), and an argument of the wrong type with `42804` (`datatype_mismatch`).
- **Literals and parameters.** A quoted literal starts with the type "unknown" and takes the type
  its context needs, as in PostgreSQL: in `id = '7'`, the literal becomes a `BIGINT`. A parameter
  such as `$1` gets its type the same way; one whose type can't be inferred fails with `42P18`
  (`indeterminate_datatype`), unless the caller declared it (M7.9).
- **Unsupported features.** A clause that parses but whose task hasn't landed fails here with
  `0A000` (`feature_not_supported`) and the feature's name.

Planned in M6.2; the code settles the details.

```rust
pub fn bind(stmt: &Statement, schema: &Schema, params: &ParamTypes) -> Result<Bound, PlanError>;

pub enum BoundExpr {
    Column { table: TableRef, column: ColumnIndex, ty: DataType },
    Param { index: u16, ty: DataType },
    Literal(Value),
    Call { function: FunctionId, args: Vec<BoundExpr>, ty: DataType },
    Cast { expr: Box<BoundExpr>, to: DataType },
    // CASE, subqueries, aggregates, window calls, …
}
```

## Logical and physical plans

A bound query becomes a **logical plan**: a tree of relational operations (scan, filter,
project, join, aggregate, sort, limit, set operation, and the DML operations) that says what to
compute. The planner turns it into a **physical plan**, which says how: each node names one
executor operator (`subsystems/exec.md`).

| Logical | Physical choices | Task |
| :- | :- | :- |
| Scan | full scan of the table's B+tree; primary-key lookup or range scan | M6.3 |
| Scan with an index | secondary-index range scan, then table lookup; index-only scan | M7.7 |
| Filter, Project, Limit | Filter, Project, Limit | M6.3 |
| Sort | Sort; Top-N sort when a `LIMIT` follows; no sort when the input is already in order | M6.3 |
| Join | nested-loop join, hash join, merge join | M7.1 |
| Aggregate | hash aggregate; sorted (streaming) aggregate | M7.2 |
| Set operation | hash- or sort-based union, intersect, and except | M7.4 |
| Window | window operator over sorted partitions | M10.1 |
| Recursive union | recursive union with a working table | M10.2 |

## Single-table plans

For one table (M6.3, built with `subsystems/exec.md`), the planner will:

1. Fold constants: evaluate, once, each expression whose inputs are all constants and whose
   functions are immutable.
2. Push each filter as close to the scan as it can.
3. Turn conditions on the primary key's columns, such as `id = $1` or `id BETWEEN 10 AND 20`,
   into a key range, so the scan reads only that range of the clustered B+tree (ADR-0012).
4. Keep only the columns that later operations use.
5. Skip a sort when the scan already returns rows in the requested order, such as
   `ORDER BY id` on a table clustered on `id`.

## Subqueries

Subqueries (M7.3) will run first as nested loops: the planner places the subquery's plan under an
operator that runs it once per outer row, with the outer row's values as parameters. That is
correct for every case, including correlated subqueries (those that refer to the outer query), so
M9.3 can then replace it with joins where that is safe and faster.

- A scalar subquery that returns more than one row fails with `21000` (`cardinality_violation`).
- `EXISTS`, `IN`, `ANY`, and `ALL` follow SQL's three-valued logic: `x NOT IN (subquery)` is
  `NULL`, not true, when the subquery returns a `NULL` and no match.
- A subquery that doesn't refer to the outer query runs once and is cached.

## Set operations and `WITH`

`UNION`, `INTERSECT`, and `EXCEPT`, with and without `ALL` (M7.4), will plan as hash- or
sort-based operators, treating `NULL`s as equal to each other, as SQL's set operations do.

A non-recursive `WITH` query (M7.4) follows PostgreSQL 12 and later: a query referred to once,
with no side effects, is inlined into the query that uses it; one referred to more than once, or
marked `MATERIALIZED`, runs once and its result is stored, charged to `work_mem`. `NOT
MATERIALIZED` forces inlining.

`WITH RECURSIVE` (M10.2) will plan as a recursive union: run the first branch, then repeatedly
run the recursive branch on the rows the last step produced, until a step produces none. With
`UNION` instead of `UNION ALL`, rows already produced are discarded, which is what ends many
recursive queries. A query that never ends is stopped by `statement_timeout` or `work_mem`
(`subsystems/exec.md`), since PostgreSQL has no recursion limit of its own to copy.

## Secondary indexes

From M7.7, the planner will consider each secondary index whose leading columns have conditions,
and each whose order matches an `ORDER BY`. Until the cost model arrives in M9.2, it ranks them by
rules: a primary-key lookup, then an equality lookup on a unique index, then a range on an index,
then a full scan. An index scan finds table keys in the index and then looks each row up in the
table (ADR-0012), unless every column the query needs is in the index key, when it reads only the
index (an index-only scan). Float and `NUMERIC` key columns are read from the table, because
their keys don't keep a float's `-0` or a `NUMERIC`'s display scale (`subsystems/types.md`).

## `EXPLAIN`

`EXPLAIN` (M7.9, built with `subsystems/api.md`) will print the physical plan as an indented
tree, one node per line, in the style of PostgreSQL's text format:

```text
Limit
  ->  Index Scan on users_email_idx (email = $1)
        ->  Table Lookup on users
```

From M9.2, each node also shows its estimated rows and cost. `EXPLAIN ANALYZE` runs the statement
and adds each node's actual rows, number of loops, and time. Node names are hardshellDB's own,
not PostgreSQL's, and the format may change between versions, as PostgreSQL's does.

## Statistics and `ANALYZE`

`ANALYZE` (M9.1) will read a random sample of each table's rows, 300 times the statistics target
as in PostgreSQL (30,000 rows at the default target of 100), and store per column in
`hs_statistic`: the fraction of `NULL`s, an estimate of the number of distinct values, the most
common values with their frequencies, and a histogram of the rest with equal numbers of rows per
bucket. The sample is drawn with `Pcg32` from a seed that tests can fix, so `ANALYZE` is
repeatable under test. M9.1 decides whether `ANALYZE` also runs automatically after enough rows
change.

## The cost model and access paths

The cost model (M9.2) will estimate, for each candidate plan, how many rows each node produces
(from the statistics) and what the plan costs in page reads and CPU work. Its constants, such as
the cost of a random page read relative to a sequential one, are measured on the reference machine
by benchmarks (`subsystems/bench.md`), not copied from PostgreSQL, whose engine differs. The
planner picks the access path for each table (full scan, primary-key range, index range with
lookups, or index-only scan) with the lowest estimated cost.

## Join ordering and decorrelation

Join ordering (M9.3) will search join orders with dynamic programming: it finds the cheapest plan
for every connected set of tables, smallest sets first, and builds larger sets from them. That
search grows exponentially with the number of tables, so it stops at `join_dp_limit` tables
(default 10): beyond that, a greedy search adds one table at a time, cheapest first. Planning time
is then bounded by the limit, whatever the query. Outer joins keep the order constraints that
their semantics require.

Decorrelation (M9.3) will rewrite subqueries into joins where the result can't change:
`EXISTS` and `IN` become semi-joins, `NOT EXISTS` becomes an anti-join, and `NOT IN` becomes an
anti-join only when neither side can be `NULL`, or a `NULL`-aware anti-join when one can. A
correlated scalar subquery with an aggregate becomes a join with a grouped subquery, when that
keeps the result for outer rows with no match.

## Plan reuse

A prepared statement (M7.9) keeps its bound and planned form. The plan records the schema version
it was made against, and is planned again when the schema version changes, or, from M9.1, when
the table's statistics change.

## Privilege checks

In the server, the binder (M12.2) will record each object a statement uses and the privilege it
needs: `SELECT`, `INSERT`, `UPDATE`, or `DELETE` on a table, `USAGE` on a schema or sequence, and
so on. Before the statement runs, those are checked against the object's access control list for
the session's role and the roles it belongs to (`subsystems/catalog.md`); a missing privilege
fails with `42501` (`insufficient_privilege`). The check runs on every execution of a prepared
statement, because privileges can change between executions. The embedded library has no roles,
so it skips the check.

## Invariants

1. Binding fails with `42P01`, `42703`, `42702`, `42883`, `42804`, or `42P18` exactly in the
   cases PostgreSQL does, for the supported subset.
2. Every rewrite (constant folding, filter pushdown, key-range extraction, subquery inlining, and
   decorrelation) returns the same rows as the query before it, including when values are `NULL`.
3. Planning time for a join of `n` tables grows exponentially only up to `join_dp_limit` tables,
   and polynomially in `n` beyond it.
4. A prepared statement never runs a plan made for a different schema version.
5. In the server, a statement that uses an object without the needed privilege fails with
   `42501` before it reads or writes anything.
6. The same query, statistics, and settings always produce the same plan.

## Tests

| What | Test | Task |
| :- | :- | :- |
| Invariant 1 | sqllogictest files in `tests/slt/plan/binding.slt`, matched by SQLSTATE | M6.7 |
| Invariant 2 | Property test `rewrites_keep_results`: random queries over random tables, run with each rewrite on and off | M7.3, M9.3 |
| Invariant 3 | Unit test `planning_time_is_bounded`, planning joins of 10, 20, and 50 tables under a time limit | M9.3 |
| Invariant 4 | Integration test `prepared_statement_replans_after_ddl` | M7.9 |
| Invariant 5 | sqllogictest files in `tests/slt/server/privileges.slt`, run through the server, expecting `42501` | M12.2 |
| Invariant 6 | Unit test `planning_is_deterministic`, planning each query twice | M9.2 |
| Plan choices | `EXPLAIN` outputs checked in sqllogictest files, so a changed plan is a visible diff | M7.9 |
| Results against PostgreSQL | Differential tests over joins, subqueries, and set operations | M9.6 |
