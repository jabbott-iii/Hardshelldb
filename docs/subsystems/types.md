# Subsystem: `hardshell-types`

`hardshell-types` will define hardshellDB's SQL data types and their values: how each value is
held in memory, read from and written as text, compared, cast to other types, and encoded as
bytes for B+tree keys and stored rows. It will guarantee that every type behaves as PostgreSQL
documents it (ADR-0009, a strictly typed PostgreSQL-flavored subset), that text compares by code
point (ADR-0018, binary collation only), that `TIMESTAMPTZ` is UTC microseconds (ADR-0019, UTC
storage with fixed-offset zones), and that encoded keys sort in the same order as their values,
so the B+tree can compare them as plain bytes (ADR-0012, clustered B+tree tables). It depends
only on `hardshell-core`, so it can be tested without storage or SQL.

## Why one crate of typed values

Every later layer handles values: the binder types expressions, the executor computes with them,
the B+tree orders their keys, and the server sends them to clients. Keeping the types in one
crate at layer 1 gives one definition of each type's behavior, testable on its own with property
tests. The alternative, SQLite's loose typing where a column's type is only a preference, makes
storage simpler but lets wrong data in and differs from what PostgreSQL clients expect.

Two choices trade simplicity for speed. Keys use an order-preserving byte encoding, so a B+tree
search compares bytes with `memcmp` instead of decoding values; the cost is an encoding per type
that must be proven to preserve order. Rows use a compact binary encoding with fixed-width fields
first, so reading one column doesn't decode the others; the cost is a format that must stay
readable as tables gain columns.

## Data types and values

The 16 planned types, with the PostgreSQL type object identifier (OID) of each. Drivers identify
column types by these OIDs, so they must match PostgreSQL's exactly.

| Type | Size in memory | PostgreSQL OID | Task |
| :- | :- | :- | :- |
| `BOOLEAN` | 1 byte | 16 | M4.1 |
| `SMALLINT` | 2 bytes | 21 | M4.1 |
| `INTEGER` | 4 bytes | 23 | M4.1 |
| `BIGINT` | 8 bytes | 20 | M4.1 |
| `REAL` | 4 bytes | 700 | M4.1 |
| `DOUBLE PRECISION` | 8 bytes | 701 | M4.1 |
| `NUMERIC(p, s)` | variable | 1700 | M4.2 |
| `TEXT` | variable | 25 | M4.1 |
| `VARCHAR(n)` | variable | 1043 | M4.1 |
| `BYTEA` | variable | 17 | M4.1 |
| `DATE` | 4 bytes | 1082 | M4.3 |
| `TIME` | 8 bytes | 1083 | M4.3 |
| `TIMESTAMP` | 8 bytes | 1114 | M4.3 |
| `TIMESTAMPTZ` | 8 bytes | 1184 | M4.3 |
| `INTERVAL` | 16 bytes | 1186 | M4.3 |
| `UUID` | 16 bytes | 2950 | M4.4 |

`CHAR(n)`, arrays, `JSON`, `JSONB`, bit strings, money, network address, geometric, range, and
composite types aren't planned; a column or cast that names one fails with SQLSTATE `0A000`
(`feature_not_supported`). The aliases PostgreSQL accepts, such as `INT`, `INT4`, `INT8`,
`FLOAT8`, `BOOL`, and `CHARACTER VARYING`, resolve to these types in the parser (M5.3).

A `DataType` will pair a base type with its type modifier: the precision and scale of a
`NUMERIC(p, s)`, or the length limit of a `VARCHAR(n)`. A `Value` will hold one value of any type,
or SQL `NULL`.

Planned in M4.1; the code settles the details.

```rust
#[non_exhaustive]
pub enum DataType {
    Boolean,
    SmallInt,
    Integer,
    BigInt,
    Real,
    Double,
    Numeric(NumericModifier), // precision and scale, or unconstrained
    Text,
    VarChar(Option<CharLength>), // a limit in characters, 1..=10_485_760
    Bytea,
    Date,
    Time,
    Timestamp,
    TimestampTz,
    Interval,
    Uuid,
}

pub enum Value {
    Null,
    Boolean(bool),
    SmallInt(i16),
    Integer(i32),
    BigInt(i64),
    Real(f32),
    Double(f64),
    Numeric(Numeric),
    Text(Box<str>), // also VARCHAR values; the limit is part of the column's DataType
    Bytea(Box<[u8]>),
    Date(Date),
    Time(Time),
    Timestamp(Timestamp),
    TimestampTz(TimestampTz),
    Interval(Interval),
    Uuid(Uuid),
}

impl DataType {
    /// The PostgreSQL OID that drivers know this type by.
    pub fn oid(&self) -> u32 { /* … */ }
}
```

Rules that hold for every type:

- **Integers** (M4.1) use checked arithmetic. A result outside the type's range fails with
  `22003` (`numeric_value_out_of_range`), and integer division or modulo by zero fails with
  `22012` (`division_by_zero`). Release builds also keep Rust's overflow checks on (ADR-0006,
  safety over speed), so a missed check fails loudly instead of wrapping.
- **Floats** (M4.1) follow IEEE 754, with PostgreSQL's exceptions: `NaN` equals `NaN` and sorts
  above every other value, `-0` equals `0`, and an arithmetic result that overflows fails with
  `22003`. Text output gives the shortest form that reads back to the same value, which is
  PostgreSQL's output since version 12 with its default `extra_float_digits` of 1.
- **Text** (M4.1) is valid UTF-8 with no NUL character; anything else fails with `22021`
  (`character_not_in_repertoire`). Text compares by code point (ADR-0018). A `COLLATE` clause
  that names anything other than `"C"` or `"default"` fails with `0A000`.
- **`VARCHAR(n)`** (M4.1) limits length in characters, not bytes. Storing a longer string fails
  with `22001` (`string_data_right_truncation`), unless the extra characters are all spaces,
  which are cut off; an explicit cast to `VARCHAR(n)` truncates without an error. Both match
  PostgreSQL.
- **`BYTEA`** (M4.1) reads PostgreSQL's hex form (`\x0102ff`) and its escape form, and writes the
  hex form, PostgreSQL's default `bytea_output`.
- **Size.** No single value may exceed 1 GiB, PostgreSQL's limit for one field; a longer result
  fails with `54000` (`program_limit_exceeded`).

## `NUMERIC`

`NUMERIC` (M4.2) will hold exact decimal numbers, written in this crate with no third-party
arbitrary-precision library (ADR-0004, first-party dependencies only). A value is a sign, a
sequence of base-10,000 digits, a weight (the position of the first digit), and a display scale
(how many digits after the decimal point it prints), the same representation PostgreSQL uses.

- Limits follow PostgreSQL: a declared precision from 1 to 1,000; up to 131,072 digits before the
  decimal point and 16,383 after for an unconstrained `NUMERIC`. A value that doesn't fit its
  declared precision fails with `22003`.
- Storing into `NUMERIC(p, s)` rounds to scale `s`, with ties rounded away from zero, as
  PostgreSQL does for `NUMERIC` (floats round ties to even).
- `NaN`, `Infinity`, and `-Infinity` are values, as in PostgreSQL 14 and later. `NaN` sorts above
  every other value, including `Infinity`.
- The result scale of each operator and function, such as division, follows PostgreSQL's rules.
  The differential tests (M9.6) compare results digit for digit.
- Arithmetic cost grows with the number of digits, so the 1 GiB value limit and the statement
  time limit bound it (ADR-0006).

## Dates, times, timestamps, and intervals

These types (M4.3) will use PostgreSQL's representations and ranges, so stored values and the
results of arithmetic match:

| Type | Representation | Range |
| :- | :- | :- |
| `DATE` | days since 2000-01-01, `i32` | 4713 BC to 5874897 AD |
| `TIME` | microseconds since midnight, `i64` | 00:00:00 to 24:00:00 |
| `TIMESTAMP` | microseconds since 2000-01-01 00:00:00, `i64` | 4713 BC to 294276 AD |
| `TIMESTAMPTZ` | the same, in UTC | the same |
| `INTERVAL` | months `i32`, days `i32`, microseconds `i64` | about ±178,000,000 years |

- `DATE`, `TIMESTAMP`, and `TIMESTAMPTZ` also hold `infinity` and `-infinity`.
- **Text output** follows PostgreSQL's defaults (`DateStyle` of `ISO, MDY` and `IntervalStyle` of
  `postgres`): `2026-12-02`, `17:02:40.5`, `2026-12-02 17:02:40`, `2026-12-02 17:02:40+00`, and
  `1 year 2 mons 3 days 04:05:06`. Other styles aren't planned; setting one fails with `0A000`.
- **Text input** will accept ISO 8601 forms, PostgreSQL's own output forms, the `BC` suffix, and
  the special inputs `infinity`, `-infinity`, and `epoch`. The inputs that read the clock (`now`,
  `today`, `tomorrow`, and `yesterday`) take the transaction's start time from the caller,
  because this crate has no clock (`docs/01-architecture.md`, principle 7). PostgreSQL accepts
  more forms, such as `January 8, 1999`; hardshellDB rejects them with `22007`
  (`invalid_datetime_format`), a difference that `docs/sql-reference.md` lists. A well-formed
  value out of range fails with `22008` (`datetime_field_overflow`).
- **Intervals** compare and hash after normalizing, with 1 month counted as 30 days and 1 day as
  24 hours, as PostgreSQL does: `'1 mon'::interval = '30 days'::interval` is true.
- **Time zones.** `TIMESTAMPTZ` stores UTC microseconds. Input with an explicit offset converts
  to UTC; input without one uses the session's `TimeZone`, and output converts to it (ADR-0019).
  This crate owns the `TimeZone` setting: `UTC` (the default) or a fixed offset. Any other value,
  such as an IANA name like `America/Denver`, fails with `22023` (`invalid_parameter_value`).
  PostgreSQL reads offsets in some string forms with POSIX's sign convention, where positive
  means west of Greenwich, and in others, such as `SET TIME ZONE 2`, as east. M4.3 lists each
  accepted form with its sign, from PostgreSQL's documentation, and tests each.

## `UUID`, text I/O, and casts

`UUID` (M4.4) will hold 16 bytes. Input accepts the forms PostgreSQL documents: upper or lower
case, with or without braces, and with or without hyphens. Output is the lowercase 8-4-4-4-12
form. UUIDs compare byte by byte.

**Text I/O** (M4.4) gives every type two functions: one that parses text into a value and one
that writes a value as text. Parsing is the boundary where untrusted text becomes a typed value,
so it never panics, checks every length before it allocates, and returns the SQLSTATE that
PostgreSQL returns: `22P02` (`invalid_text_representation`) for malformed input to most types,
and the codes above for dates, times, and out-of-range values. The fuzz target `value-text` feeds
it generated text for every type (M4.4).

**Casts** (M4.4) will follow PostgreSQL's cast table, including which casts may happen
implicitly (in an expression), on assignment (in `INSERT` or `UPDATE`), or only when written
explicitly. Two examples show why the details matter: a `DOUBLE PRECISION` cast to `INTEGER`
rounds ties to even (`2.5` becomes `2`), while a `NUMERIC` cast to `INTEGER` rounds ties away
from zero (`2.5` becomes `3`). A cast that doesn't exist fails with `42846` (`cannot_coerce`).
The binder (`subsystems/plan.md`) chooses casts; this crate performs them.

Planned in M4.4; the code settles the details.

```rust
pub fn parse_text(ty: &DataType, text: &str, ctx: &TextContext) -> Result<Value, TypesError>;
pub fn write_text(value: &Value, ctx: &TextContext, out: &mut String);
pub fn cast(value: Value, to: &DataType, kind: CastKind) -> Result<Value, TypesError>;

/// What text conversion needs from the session: the time zone and the transaction's start time.
pub struct TextContext { /* TimeZone, transaction start */ }

pub enum CastKind { Implicit, Assignment, Explicit }
```

## Order-preserving key encoding

The key encoding (M4.5) will turn a list of values, the columns of a primary key or an index,
into bytes whose byte order (`memcmp`) equals the SQL order of the values. The B+tree
(`subsystems/btree.md`) then compares keys without knowing their types.

Each column is written as a one-byte tag followed by its body:

- **`NULL`** gets its own tag. In ascending order, the tag sorts after every non-null tag (`NULLS
  LAST`, PostgreSQL's default for `ASC`); `NULLS FIRST` uses a tag that sorts before them.
- **Integers, dates, times, and timestamps** are written big-endian with the sign bit flipped, so
  negative numbers sort before positive ones.
- **Floats** are written as their IEEE 754 bits, flipped so that byte order equals numeric
  order; `-0` is written as `0` and every `NaN` as one value above `Infinity`.
- **`NUMERIC`** is written as a sign, then an exponent, then its digits, so that values compare
  correctly whatever their scale: `1.5` and `1.50` encode the same.
- **Text and `BYTEA`** are written with each `0x00` byte escaped as `0x00 0xFF`, then ended with
  `0x00 0x01`, so a value sorts before any longer value that starts with it.
- **Intervals** are written as their normalized length in microseconds, a 128-bit integer, so
  equal intervals encode equally.
- **`UUID`** is written as its 16 bytes.
- **Descending columns** (`DESC` in an index) have every byte of their encoding inverted, which
  reverses their order without changing the other columns.

Decoding a key gives back the values, with three exceptions: a float key decodes `-0` as `0`,
any `NaN` decodes as the one canonical `NaN`, and a `NUMERIC` decodes without its display scale
(`1.50` comes back as `1.5`). Rows keep the exact values (next section), so queries return the
original value.

## Row encoding

The row encoding (M4.6) will store a table row as bytes in a B+tree leaf. A row holds every
column of the table, including its key columns, so that reading a row never depends on decoding
a key.

```text
[format: 1 byte][column count: varint][null bitmap: ceil(count / 8) bytes]
[fixed-width fields, in column order, skipping NULLs]
[variable-length fields: a varint length before each, in column order]
```

- The format byte names the encoding version, so a later format, such as the row versions that
  M13.2 may add, can sit beside this one.
- The column count lets a table gain columns without rewriting old rows: a row with fewer
  columns than the table reads the missing trailing ones as the column's default, which the
  catalog supplies (`subsystems/catalog.md`, M10.3).
- Decoding is a boundary for data read from disk, which may be damaged or crafted
  (`SECURITY.md`). The decoder checks every length and count against the bytes that remain before
  it reads or allocates, and returns an error instead of panicking. The fuzz target `row-decode`
  feeds it generated bytes (M4.6).
- Values longer than a page fits are stored as overflow values by the B+tree
  (`subsystems/btree.md`, M3.4), not by this encoding.

## Invariants

1. For every type, parsing a value's text output gives back an equal value.
2. For any two values `a` and `b` of the same type, `a < b` exactly when
   `encode_key(a) < encode_key(b)` as bytes, in ascending order, and the reverse for a
   descending column; equal values encode to equal bytes.
3. `NULL` keys sort after all other values in ascending order unless `NULLS FIRST` is given.
4. Decoding an encoded row gives back exactly the values that were encoded, for every type.
5. Decoding a key gives back values equal to the encoded ones; it also gives back the same bits,
   except for float `-0` (decoded as `0`), float `NaN` (decoded as the canonical `NaN`), and the
   display scale of a `NUMERIC`.
6. No input to `parse_text`, `cast`, or the row and key decoders panics or allocates more than
   the input's length times a small constant; malformed input returns a typed error.
7. Integer and `NUMERIC` arithmetic never wraps: a result out of range fails with `22003`.
8. Every `DataType::oid()` equals PostgreSQL's OID for that type.

## Tests

| What | Test | Task |
| :- | :- | :- |
| Invariant 1 | Property test `text_output_round_trips`, over generated values of every type | M4.1–M4.4 |
| Invariant 2 | Property tests `key_order_matches_value_order` and `descending_key_order_is_reversed` | M4.5 |
| Invariant 3 | Unit tests `null_sorts_last_by_default` and `nulls_first_sorts_first` | M4.5 |
| Invariant 4 | Property test `row_encoding_round_trips`, over generated rows with nulls | M4.6 |
| Invariant 5 | Property test `key_decoding_round_trips`, with the three exceptions | M4.5 |
| Invariant 6 | Fuzz targets `value-text` (M4.4) and `row-decode` (M4.6); unit tests for truncated and oversized input | M4.4, M4.6 |
| Invariant 7 | Unit tests at each type's minimum and maximum, one past each, and division by zero | M4.1, M4.2 |
| Invariant 8 | Unit test `oids_match_postgresql`, against the table above | M4.1 |
| PostgreSQL's formats | Unit tests with the input and output examples from PostgreSQL's documentation for each type | M4.1–M4.4 |
| Behavior through SQL | sqllogictest files in `tests/slt/types/` | M6.7 |
| Results against PostgreSQL | Differential tests of casts, arithmetic, and text output | M9.6 |

The property tests use the harness in `hardshell-core` with fixed seeds, so a failure prints the
seed that reproduces it (`subsystems/core.md`).
