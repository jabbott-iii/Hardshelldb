# Subsystem: `hardshell-catalog`

`hardshell-catalog` will keep the database's description of itself: which schemas, tables,
columns, indexes, constraints, views, and sequences exist, and, in the server, which roles and
databases exist. It stores that description in system tables inside the same database file, so a
schema change commits or rolls back with the transaction that made it, and every reader sees the
schema as of its own snapshot. ADR-0012 (a single-file page store with clustered B+tree tables),
ADR-0007 (one writer and many snapshot readers), and ADR-0009 (a PostgreSQL-flavored SQL subset,
with the system views that drivers read) shaped it.

## Why system tables in the database file

PostgreSQL and SQLite both describe a database with tables stored in the database itself. That
gives the catalog everything storage already guarantees: crash safety from the WAL, consistent
snapshots, and checksums on every page. A separate schema file would need its own atomic update
and could disagree with the data after a crash. The cost is a bootstrap problem: reading the
catalog needs the catalog's own B+trees, so their root pages are found through the file header
rather than through the catalog.

Reading system tables for every statement would be slow, so the catalog loads them once into an
in-memory `Schema` and shares it among all transactions that see the same schema version.

## System tables and object IDs

The catalog (M6.1) will store each system table as a B+tree (`subsystems/btree.md`), clustered on
its key like any table. The file header (`subsystems/storage.md`) records the root page of one
table, `hs_class`, and every other system table is found through it.

| System table | One row per | Task |
| :- | :- | :- |
| `hs_class` | table, index, view, or sequence, with its kind, name, schema, owner, and root page | M6.1 |
| `hs_attribute` | column: its table, position, name, type, `NOT NULL`, and default expression | M6.1 |
| `hs_index` | index: its table, its key columns with `ASC`/`DESC` and `NULLS FIRST`/`LAST`, and whether it is unique | M6.1 |
| `hs_constraint` | constraint: primary key, unique, check (its expression), or foreign key (M7.6) | M6.1 |
| `hs_depend` | dependency, such as a view on a table or an index on its table | M7.5 |
| `hs_sequence` | sequence: increment, limits, cycle option, and last value | M7.8 |
| `hs_namespace` | schema | M10.6 |
| `hs_statistic` | column's statistics from `ANALYZE` | M9.1 |
| `hs_authid`, `hs_auth_members`, `hs_database` | role, role membership, and database; only in the server's global database | M12.1 |

Every object gets a 32-bit object identifier (OID), allocated from a counter in the catalog that
starts at 16384, PostgreSQL's first OID for user objects. Data types keep PostgreSQL's fixed OIDs
(`subsystems/types.md`), so the OIDs that drivers see match PostgreSQL's for built-in types.

Default and check expressions are stored as canonical SQL text from the printer
(`subsystems/sql.md`) and parsed again when the schema loads, so the stored form doesn't depend
on the in-memory syntax tree.

## Schema loading and caching

When a database opens, and after each commit that changes the schema, the catalog (M6.1) will
build a `Schema`: an immutable, in-memory description of every object, with lookups by name and
by OID. Each schema change also raises a schema version number stored in the catalog.

- A transaction looks up the schema version visible in its snapshot and uses the `Schema` for
  that version. Schemas are shared through `Arc`, so a reader holding an old snapshot keeps the
  old `Schema` alive while new transactions use the new one.
- DDL is transactional, as in PostgreSQL: `CREATE TABLE` inside a transaction that rolls back
  leaves no trace. The writer sees its own uncommitted schema changes through a private copy of
  the `Schema`, which becomes the shared one only when it commits.
- Loading checks what it reads. A damaged or crafted catalog row, such as a column with an
  unknown type or a root page past the end of the file, fails the open with `XX001`
  (`data_corrupted`) instead of panicking, because database files are hostile input
  (`SECURITY.md`).

Planned in M6.1; the code settles the details.

```rust
pub struct Schema {
    version: u64,
    tables: BTreeMap<Oid, Table>,
    by_name: BTreeMap<QualifiedName, Oid>,
    // indexes, views, sequences, …
}

pub struct Table {
    pub oid: Oid,
    pub name: QualifiedName,
    pub columns: Vec<Column>,
    pub key: TableKey,          // the primary key's columns, or a hidden 64-bit row ID
    pub root_page: PageNumber,
    pub indexes: Vec<Oid>,
    pub constraints: Vec<Constraint>,
}

pub enum TableKey { PrimaryKey(Vec<ColumnIndex>), RowId }
```

Using `BTreeMap` keeps iteration order stable, so catalog listings and dumps come out in the same
order on every run.

## Views

A view (M7.5) will be stored as a `hs_class` row of kind view, with its query as canonical SQL
text and its columns in `hs_attribute`. The binder expands a view's query wherever the view is
used (`subsystems/plan.md`). `hs_depend` records which objects a view uses: dropping one of them
fails with `2BP01` (`dependent_objects_still_exist`) unless the drop says `CASCADE`, which drops
the view too. Views are read-only; `INSERT`, `UPDATE`, or `DELETE` on a view fails with `0A000`.

## Sequences and identity columns

A sequence (M7.8) will hand out increasing numbers. As in PostgreSQL, a number handed out by
`nextval` is never handed out again, even if the transaction that took it rolls back, so
sequences can leave gaps. Because one writer holds the write lock (ADR-0007), the writer records
the sequence's new value in its own small commit before `nextval` returns, separate from the
surrounding transaction. M7.8 measures that cost and may hand out numbers in blocks, recording
only the end of each block; a crash can then skip the rest of a block, which PostgreSQL also
allows. Calling `nextval` in a read-only transaction fails with `25006`
(`read_only_sql_transaction`).

An identity column (`GENERATED ALWAYS AS IDENTITY` or `GENERATED BY DEFAULT AS IDENTITY`) is a
column whose default comes from a sequence the column owns; dropping the column drops the
sequence.

## `ALTER TABLE`

`ALTER TABLE` (M10.3) will change a table in place where it can:

- Adding a column with no default, or with a constant default, changes only the catalog. Older
  rows have fewer columns, and reading one fills the missing columns from the default stored in
  `hs_attribute` (`subsystems/types.md`, "Row encoding").
- Renaming a table or column, and adding or dropping a constraint, change only the catalog;
  adding a constraint first checks every existing row.
- Dropping a column, changing a column's type, or adding a column whose default isn't constant
  rewrites the table into a new B+tree within the same transaction.

`docs/sql-reference.md` lists the supported forms.

## Schemas and `search_path`

Until M10.6, every object lives in one schema, `public`. From M10.6, `CREATE SCHEMA` and
`DROP SCHEMA` manage more, and an unqualified name is looked up through the session's
`search_path`. Its default is PostgreSQL's, `"$user", public`. As in PostgreSQL, the system
schema `pg_catalog` is searched before the path unless the path names it, and
`information_schema` is reached only by name. An unqualified `CREATE` goes in the first schema in
the path that exists.

## `information_schema` and `pg_catalog`

Clients learn about a database by querying system views. The catalog will provide two sets, each
computed from the system tables when queried, never stored:

- **`information_schema`** (M10.7): the SQL standard's views, such as `tables`, `columns`,
  `table_constraints`, `key_column_usage`, and `views`, with PostgreSQL's column names and types.
- **`pg_catalog`** (M11.10): the subset that `psql`'s backslash commands and common drivers read,
  such as `pg_class`, `pg_namespace`, `pg_attribute`, `pg_type`, `pg_index`, `pg_constraint`,
  `pg_database`, `pg_roles`, and `pg_settings`, and the helper functions their queries call, such
  as `format_type` and `pg_get_indexdef`. M11.10 chooses the exact subset by recording the
  queries that `psql` and each tested driver send, and fills in only the columns those queries
  read; other columns return `NULL`.

## Roles and the global database

Roles exist only in the server (ADR-0002, one engine with three ways in). The server's global
database (`subsystems/server.md`, ADR-0021) will hold `hs_authid`, `hs_auth_members`, and
`hs_database` (M12.1):

- A role has a name, the attributes `LOGIN`, `SUPERUSER`, `CREATEDB`, and `CREATEROLE`, and an
  optional password verifier in the form M11.1 chooses. A verifier is never stored as the
  password itself.
- Role membership lets one role inherit another's privileges, as in PostgreSQL.
- Every object in a database has an owner and an access control list (ACL): the privileges each
  role holds on it. M12.2 checks them (`subsystems/plan.md`).

The embedded library has no roles: every connection acts as the owner of every object.

## Invariants

1. After a transaction that changed the schema rolls back, the catalog is as it was before the
   transaction began.
2. A transaction always sees the schema of its own snapshot: a reader that started before a
   committed `CREATE TABLE` doesn't see the table, and one that started after it does.
3. Every OID in a database is unique, and user objects' OIDs are at least 16384.
4. Opening a file whose catalog rows are damaged or inconsistent fails with `XX001` and never
   panics.
5. No object can be dropped while another object depends on it, unless the drop says `CASCADE`.
6. `nextval` never returns the same value twice for one sequence, across rollbacks and crashes.
7. Iterating over the schema gives the same order on every run.

## Tests

| What | Test | Task |
| :- | :- | :- |
| Invariant 1 | Integration test `rolled_back_ddl_leaves_no_trace`, for each kind of DDL | M6.1, M10.3 |
| Invariant 2 | Integration test `reader_sees_schema_of_its_snapshot`, with a reader open across a `CREATE TABLE` | M6.1 |
| Invariant 3 | Unit test `oids_are_unique_and_start_at_16384` | M6.1 |
| Invariant 4 | Fuzzing of `open` over damaged catalog pages (`subsystems/btree.md`, M3.5), and unit tests with crafted catalog rows | M6.1 |
| Invariant 5 | sqllogictest files `tests/slt/catalog/dependencies.slt`, expecting `2BP01` | M7.5 |
| Invariant 6 | Unit test `nextval_survives_rollback`, and crash-campaign checks that sequence values only grow | M7.8 |
| Invariant 7 | Unit test `schema_iteration_order_is_stable` | M6.1 |
| Behavior through SQL | sqllogictest files in `tests/slt/catalog/` for each task | M6.7 onward |
| `psql` and drivers | `psql`'s `\d` commands and each driver's metadata calls run against the server | M11.10 |
