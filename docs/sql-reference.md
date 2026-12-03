# SQL reference

This is the SQL that hardshellDB plans to support, part by part, with the roadmap task that
builds each part, and the places where it will differ from PostgreSQL. The dialect is a subset of
PostgreSQL's, with PostgreSQL's strict types, semantics, and SQLSTATE error codes (ADR-0009, a
PostgreSQL-flavored, strictly typed subset). PostgreSQL's documentation is the specification for
every part listed here; where hardshellDB will differ, this page says so.

Two rules cover everything else:

- SQL outside this list fails with SQLSTATE `0A000` (`feature_not_supported`) and names the
  feature, rather than running with a different meaning.
- Errors carry PostgreSQL's SQLSTATE codes. Message text may differ from PostgreSQL's, so tests
  and applications should match codes, not messages.

The **Task** column names the task that makes each part run. The parser accepts most statements
earlier, in M5; the specs in `docs/subsystems/` say how each part works.

## Data types

| Type | Also written | Task |
| :- | :- | :- |
| `BOOLEAN` | `BOOL` | M4.1 |
| `SMALLINT`, `INTEGER`, `BIGINT` | `INT2`, `INT` or `INT4`, `INT8` | M4.1 |
| `REAL`, `DOUBLE PRECISION` | `FLOAT4`, `FLOAT8` or `FLOAT` | M4.1 |
| `NUMERIC(p, s)` | `DECIMAL(p, s)` | M4.2 |
| `TEXT`, `VARCHAR(n)` | `CHARACTER VARYING(n)` | M4.1 |
| `BYTEA` | — | M4.1 |
| `DATE`, `TIME`, `TIMESTAMP`, `TIMESTAMPTZ`, `INTERVAL` | `TIME WITHOUT TIME ZONE`, `TIMESTAMP WITHOUT TIME ZONE`, `TIMESTAMP WITH TIME ZONE` | M4.3 |
| `UUID` | — | M4.4 |

Casts between these types, with `CAST(x AS t)` and `x::t`, follow PostgreSQL's rules for which
casts exist and which are implicit (M4.4).

Not planned, so they fail with `0A000`: `CHAR(n)`, `TIME WITH TIME ZONE`, `MONEY`, arrays,
`JSON` and `JSONB` (a backlog item), enumerated, composite, range, geometric, network, bit
string, and `XML` types.

## Tables, indexes, and other objects

| Statement | Task |
| :- | :- |
| `CREATE TABLE` and `DROP TABLE`, with column types and `DEFAULT` | M6.1 |
| Constraints: `NOT NULL`, `PRIMARY KEY`, `UNIQUE`, `CHECK` | M6.4 |
| `FOREIGN KEY` and `REFERENCES`, with `ON DELETE` and `ON UPDATE` actions | M7.6 |
| `CREATE INDEX` and `DROP INDEX`, including `UNIQUE` indexes | M7.7 |
| `CREATE VIEW` and `DROP VIEW` | M7.5 |
| `CREATE SEQUENCE`, `DROP SEQUENCE`, `nextval`, `currval`, `setval`, `GENERATED … AS IDENTITY`, `SERIAL`, and `BIGSERIAL` | M7.8 |
| `ALTER TABLE`: add, drop, and rename columns; rename the table; add and drop constraints | M10.3 |
| `CREATE SCHEMA`, `DROP SCHEMA`, and the `search_path` setting | M10.6 |
| `CREATE DATABASE` and `DROP DATABASE` (server only) | M11.3 |
| `CREATE ROLE`, `ALTER ROLE`, `DROP ROLE`, and role membership (server only) | M12.1 |
| `GRANT` and `REVOKE` on databases, schemas, tables, views, and sequences (server only) | M12.2 |

## Reading and changing data

| Feature | Task |
| :- | :- |
| `SELECT` from one table, with `WHERE`, `ORDER BY` (`ASC`, `DESC`, `NULLS FIRST`, `NULLS LAST`), `LIMIT`, and `OFFSET` | M6.3 |
| `INSERT` with `VALUES`, `DEFAULT`, or a query; `UPDATE`; `DELETE` | M6.4 |
| Joins: `INNER`, `LEFT`, `RIGHT`, `FULL`, and `CROSS`, with `ON` or `USING` | M7.1 |
| Aggregates, `GROUP BY`, `HAVING`, `DISTINCT`, and an aggregate's `FILTER` clause | M7.2 |
| Subqueries: scalar, `IN`, `EXISTS`, `ANY`, `ALL`, and subqueries in `FROM` | M7.3 |
| `UNION`, `INTERSECT`, `EXCEPT` (each with `ALL`), `VALUES` lists, and non-recursive `WITH` | M7.4 |
| `RETURNING` on `INSERT`, `UPDATE`, and `DELETE` | M7.9 |
| Window functions, with `PARTITION BY`, `ORDER BY`, and `ROWS` or `RANGE` frames | M10.1 |
| `WITH RECURSIVE` | M10.2 |
| `INSERT … ON CONFLICT DO NOTHING` and `DO UPDATE` | M10.4 |
| `COPY … FROM STDIN` and `COPY … TO STDOUT`, in text and CSV formats (server) | M11.7 |

The shell's `\copy` reads and writes CSV files on the client side (M8.4).

## Transactions and sessions

| Feature | Task |
| :- | :- |
| `BEGIN`, `START TRANSACTION`, `COMMIT`, `ROLLBACK`, and `READ ONLY` transactions | M6.6 |
| Isolation clauses, accepted for every level and run as serializable (ADR-0008) | M6.6 |
| `SET`, `SHOW`, and `RESET` for the settings in `docs/01-architecture.md` | M6.6 |
| `PREPARE`, `EXECUTE`, and `DEALLOCATE` | M7.9 |
| `EXPLAIN` | M7.9 |
| `ANALYZE` | M9.1 |
| `SAVEPOINT`, `RELEASE SAVEPOINT`, and `ROLLBACK TO SAVEPOINT` | M10.5 |
| `VACUUM` | M14.3 |

## Expressions and functions

| Group | Includes | Task |
| :- | :- | :- |
| Operators | Arithmetic, comparison, `AND`, `OR`, `NOT`, `IS [NOT] NULL`, `IS [NOT] DISTINCT FROM`, `BETWEEN`, `IN` lists, `LIKE` and `ILIKE` with `ESCAPE`, `||`, `CASE`, `CAST`, `::`, and parameters `$1`, `$2`, … | M6.3 |
| Conditional functions | `COALESCE`, `NULLIF`, `GREATEST`, and `LEAST` | M6.3 |
| Aggregates | `count`, `sum`, `avg`, `min`, `max`, `bool_and`, `bool_or`, `every`, and `string_agg` | M7.2 |
| Functions, set 2 | String functions such as `length`, `lower`, `upper`, `substring`, `position`, `trim`, `replace`, `concat`, `left`, `right`, `lpad`, `rpad`, `split_part`, `starts_with`, `repeat`, and `reverse`; math functions such as `abs`, `ceil`, `floor`, `round`, `trunc`, `sqrt`, `power`, `exp`, `ln`, `log`, `mod`, and `sign`; date and time functions such as `now`, `current_date`, `current_timestamp`, `date_trunc`, `extract`, `date_part`, `age`, and `make_date` | M7.10 |
| Window functions | `row_number`, `rank`, `dense_rank`, `percent_rank`, `cume_dist`, `ntile`, `lag`, `lead`, `first_value`, `last_value`, `nth_value`, and aggregates with `OVER` | M10.1 |
| Functions, set 3 | Formatting (`to_char`, `to_number`, `to_date`, `to_timestamp`, `format`), `encode` and `decode` for `BYTEA`, `stddev` and `variance`, `random`, `gen_random_uuid`, and set-returning functions such as `generate_series` | M10.8 |

M7.10 and M10.8 list each function exactly when they start, from PostgreSQL's documentation.

## Catalogs and server management

| Feature | Task |
| :- | :- |
| hardshellDB's own system tables | M6.1 |
| `information_schema`: the views for tables, columns, views, and constraints | M10.7 |
| The parts of `pg_catalog` that `psql`'s `\d` commands and common drivers read | M11.10 |
| Activity views, `pg_cancel_backend`, and `pg_terminate_backend` (server only) | M12.4 |

The embedded library has no roles or privileges: the application that opens the file has full
access to it (ADR-0002, one engine with three ways in).

## hardshellDB's own additions

| Statement | Task |
| :- | :- |
| `CHECK DATABASE`, which reads every page and verifies checksums, B+tree order, and catalog consistency | M14.2 |

## Differences from PostgreSQL

These differences are deliberate; anything else that differs is a bug.

| Area | hardshellDB | Decided in |
| :- | :- | :- |
| Isolation | Every transaction is serializable, whatever level it asks for; from M13, conflicts fail with `40001` and must be retried | ADR-0008 |
| Collation | Text compares by Unicode code point, like PostgreSQL's `C` collation; `COLLATE` with another collation fails with `0A000` | ADR-0018 |
| Time zones | `TimeZone` is `UTC` or a fixed offset such as `+02:00`; zone names fail with `22023` | ADR-0019 |
| Date and time input | ISO 8601, PostgreSQL's own output forms, `BC`, `infinity`, `-infinity`, and `epoch`; other forms such as `January 8, 1999` fail with `22007` | `subsystems/types.md` |
| Date and interval styles | `DateStyle` is `ISO, MDY` and `IntervalStyle` is `postgres`; other styles fail with `0A000` | `subsystems/types.md` |
| Unique checks | `PRIMARY KEY` and `UNIQUE` are checked when the statement has applied all its changes, as the SQL standard says; PostgreSQL checks after each row, so `UPDATE t SET id = id + 1` can fail there and succeed here | `subsystems/exec.md` |
| Concurrent access | Until M13, one write transaction runs at a time; others wait for it | ADR-0007 |
| Databases | The embedded library opens one database file; `CREATE DATABASE` exists only in the server | ADR-0002 |
| Unsupported features | Extensions, procedural languages, triggers, rules, stored procedures, table inheritance, partitioning, and replication fail with `0A000` | ADR-0009 |

## Backlog

These parts are planned only once a trigger in `docs/roadmap.md` fires: `JSONB`, triggers,
full-text search, POSIX regular expressions (the `~` operators and the `regexp_` functions), and
time zone names.
