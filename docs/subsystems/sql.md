# Subsystem: `hardshell-sql`

`hardshell-sql` will turn SQL text into a syntax tree, and a syntax tree back into SQL text. It
guarantees that no input, however long, deep, or malformed, makes it panic, overflow the stack,
or use memory out of proportion to the input; that each error names its position in the
statement; and that syntax outside the supported subset fails with SQLSTATE `0A000`
(`feature_not_supported`) instead of being read as something else. ADR-0016 (a hand-written
lexer and recursive-descent parser, with limits) and ADR-0009 (a strictly typed
PostgreSQL-flavored subset) shaped it. It depends only on `hardshell-core`: it knows the grammar,
but not which tables exist or what types expressions have, which the binder decides
(`subsystems/plan.md`).

## Why a hand-written parser

SQL text is hostile input (`SECURITY.md`): an application may pass its users' text straight to
the engine. A parser generator would be a third-party dependency (ADR-0004, first-party
dependencies only), and PostgreSQL's own grammar is a Bison file for C. A hand-written
recursive-descent parser has one function per grammar rule, which gives exact error positions,
an explicit depth counter that stops runaway nesting before the stack overflows, and code that a
fuzzer can drive directly. Expressions use Pratt parsing, which handles every operator's
precedence and associativity in one loop driven by a table.

The cost is that the grammar lives in code rather than in a grammar file, so ambiguities aren't
caught by a tool. The round-trip property test (M5.5) and the fuzz target make up for part of
that.

## Limits

Two limits apply before and during parsing. Both are session settings with named defaults
(`docs/01-architecture.md`, "Configuration"), and going over either fails with `54001`
(`statement_too_complex`):

| Setting | Default | What it bounds |
| :- | :- | :- |
| `max_statement_length` | 1 MiB | The statement's length in bytes, checked before lexing |
| `max_nesting_depth` | 200 | Nested parentheses, subqueries, `CASE` expressions, and operator chains that recurse, counted by the parser |

The depth counter rises on every recursive call and falls on return, so the parser's stack use is
bounded by the limit times the largest frame. M5.2 measures that frame and checks that 200 levels
fit well inside the smallest thread stack the engine uses.

## The lexer

The lexer (M5.1) will turn text into tokens, each with its byte span in the statement. It follows
PostgreSQL's lexical rules:

- **Keywords and identifiers.** Unquoted words are folded to lowercase; double-quoted identifiers
  (`"Order"`) keep their case, with `""` for a quote inside. An identifier longer than 63 bytes is
  cut to 63 bytes at a character boundary, as PostgreSQL does, and the statement gets a notice.
- **String constants.** `'…'` with `''` for a quote and backslashes taken literally (PostgreSQL's
  `standard_conforming_strings`); `E'…'` with backslash escapes; and dollar-quoted strings
  (`$$…$$` and `$tag$…$tag$`). Unicode-escape strings (`U&'…'`) and bit strings (`B'…'`, `X'…'`)
  fail with `0A000`.
- **Numbers.** Integers, decimals, and exponents, plus the forms PostgreSQL 16 added: `_` between
  digits (`1_000_000`) and hexadecimal, octal, and binary integers (`0x1F`, `0o17`, `0b101`). An
  integer that fits `INTEGER` is typed `INTEGER`, then `BIGINT`, then `NUMERIC`, as in
  PostgreSQL.
- **Parameters.** `$1` to `$65535`; a larger number fails with `42601` (`syntax_error`).
- **Operators and punctuation.** Any run of operator characters that PostgreSQL's lexer accepts
  becomes one operator token, plus `::` and the punctuation of the grammar. Whether an operator
  exists for its argument types is the binder's question: an unknown one fails there with
  `42883` (`undefined_function`), as in PostgreSQL.
- **Comments.** `-- …` to the end of the line, and `/* … */`, which nests as in PostgreSQL. The
  nesting is counted in a loop, not by recursion.

An unterminated string, quoted identifier, or comment fails with `42601` at the position where
it began. Text that isn't valid UTF-8 never reaches the lexer: the API takes `&str`.

Planned in M5.1; the code settles the details.

```rust
pub struct Token<'a> {
    pub kind: TokenKind,
    pub text: &'a str,  // borrowed from the statement; no copy per token
    pub span: Span,
}

/// A byte range in the statement. Errors convert it to PostgreSQL's 1-based character position.
pub struct Span { pub start: u32, pub end: u32 }
```

## Expressions

Expressions (M5.2) will be parsed by a Pratt parser using PostgreSQL's precedence, from highest
to lowest:

| Operators | Associativity |
| :- | :- |
| `.` (qualified names) | left |
| `::` (cast) | left |
| unary `+` and `-` | right |
| `COLLATE` | left |
| `AT TIME ZONE` | left |
| `^` | left |
| `*`, `/`, `%` | left |
| binary `+` and `-` | left |
| any other operator, such as `\|\|` | left |
| `BETWEEN`, `IN`, `LIKE`, `ILIKE`, `SIMILAR TO` | none |
| `<`, `>`, `=`, `<=`, `>=`, `<>`, `!=` | none |
| `IS`, `ISNULL`, `NOTNULL` | none |
| `NOT` | right |
| `AND` | left |
| `OR` | left |

"None" means the operators don't chain: `a < b < c` fails with `42601`, as in PostgreSQL. Beside
the operators, an expression can be a literal, a column reference, a parameter, a function call
(with `DISTINCT`, `ORDER BY`, and `FILTER` inside aggregate calls), `CASE`, `CAST(x AS type)`,
`COALESCE`, `NULLIF`, `EXISTS`, a scalar subquery, `IN (subquery)`, and `ANY`/`ALL` with a
subquery. Whether each operator and function exists for its argument types is the binder's
question, not the parser's.

## Statements

The parser will produce one `Statement` per statement; a string with several statements
separated by `;` produces a list. M5 parses the grammar that M6 and M7 execute. A statement that
parses but whose feature isn't executed yet fails in the binder with `0A000` until its task lands,
so each later task adds semantics, not grammar.

- **DDL** (M5.3): `CREATE TABLE` with column types, `DEFAULT`, `NOT NULL`, `PRIMARY KEY`,
  `UNIQUE`, `CHECK`, `REFERENCES`, and `GENERATED … AS IDENTITY`; `DROP TABLE`; `CREATE INDEX`
  and `DROP INDEX`; `CREATE VIEW` and `DROP VIEW`; `CREATE SEQUENCE` and `DROP SEQUENCE`; with
  `IF [NOT] EXISTS`, `CASCADE`, and `RESTRICT` where PostgreSQL accepts them.
- **Queries and DML** (M5.4): `SELECT` with `DISTINCT`, joins of every kind, `WHERE`,
  `GROUP BY`, `HAVING`, `ORDER BY` with `ASC`, `DESC`, and `NULLS FIRST`/`LAST`, `LIMIT`,
  `OFFSET`, and `FETCH FIRST`; `VALUES`; `UNION`, `INTERSECT`, and `EXCEPT`; non-recursive
  `WITH`; `INSERT` (with `VALUES`, a query, or `DEFAULT VALUES`), `UPDATE`, and `DELETE`, each
  with `RETURNING`; and `EXPLAIN`.
- **Transactions and sessions** (M5.4): `BEGIN`, `START TRANSACTION`, `COMMIT`, `ROLLBACK`, with
  isolation and access-mode clauses (every level runs as serializable, ADR-0008); `SET`, `RESET`,
  and `SHOW`; `PREPARE`, `EXECUTE`, and `DEALLOCATE`.

Later tasks add their own grammar with their semantics: window clauses (M10.1), `WITH RECURSIVE`
(M10.2), `ALTER TABLE` (M10.3), `ON CONFLICT` (M10.4), savepoints (M10.5), schemas (M10.6),
`CREATE DATABASE` and `COPY` (M11.3, M11.7), and roles, `GRANT`, and `REVOKE` (M12.1, M12.2).
`docs/sql-reference.md` lists every statement and clause with the task that brings it; anything
not listed there fails with `0A000` and the feature's name, such as `CREATE TRIGGER`.

Planned in M5.3 and M5.4; the code settles the details.

```rust
pub fn parse(text: &str, limits: &ParseLimits) -> Result<Vec<Statement>, SqlError>;

#[non_exhaustive]
pub enum Statement {
    Select(Box<Query>),
    Insert(Box<Insert>),
    Update(Box<Update>),
    Delete(Box<Delete>),
    CreateTable(Box<CreateTable>),
    // … one variant per statement
}

pub struct SqlError {
    pub sqlstate: SqlState, // 42601, 54001, or 0A000
    pub message: String,
    pub span: Option<Span>,
}
```

Every node of the tree carries its span, so the binder can report its errors at the right place
too.

## Errors and positions

A syntax error fails with `42601` and a message in PostgreSQL's style, such as
`syntax error at or near "FORM"`. The error carries the byte span of the offending token; the API
and the server convert it to PostgreSQL's 1-based position in characters, which `psql` uses to
point at the error. The parser stops at the first error; it doesn't try to recover and report
more.

## The printer

The printer (M5.5) will write a syntax tree back as SQL text in one canonical form: keywords in
upper case, identifiers quoted only when they need it, and the minimal parentheses that keep the
tree's meaning. Three users depend on it: views store their definition as printed text
(`subsystems/catalog.md`, M7.5), the shell's dump writes the schema with it (M8.5), and error
messages and `EXPLAIN` quote expressions with it.

## Invariants

1. For every statement `s` that parses, `parse(print(s))` gives a tree equal to `s`, ignoring
   spans.
2. No input makes `parse` panic or overflow the stack, and its memory use stays within a constant
   factor of the input's length.
3. A statement longer than `max_statement_length` bytes, or nested deeper than
   `max_nesting_depth`, fails with `54001`.
4. Syntax that `docs/sql-reference.md` doesn't list fails with `0A000` or `42601`, never with a
   tree that means something else.
5. Every error from the lexer or the parser carries the span of the token where it was found.
6. Operator precedence and associativity match the table in "Expressions".

## Tests

| What | Test | Task |
| :- | :- | :- |
| Invariant 1 | Property test `print_then_parse_round_trips`, over generated trees, and a corpus of statements from PostgreSQL's documentation | M5.5 |
| Invariant 2 | Fuzz target `sql`, with seeds in `fuzz/corpus/sql/` | M5.5 |
| Invariant 3 | Unit tests at each limit and one past it, including 200 and 201 nested parentheses | M5.2 |
| Invariant 4 | Unit tests for each unsupported form named in this spec, such as `U&'…'` and `CREATE TRIGGER` | M5.1, M5.4 |
| Invariant 5 | Unit tests that check the span of each kind of error | M5.1–M5.4 |
| Invariant 6 | Table-driven unit tests, one per row of the precedence table, against PostgreSQL's documented grouping | M5.2 |
| Lexical rules | Unit tests for each token form above, from PostgreSQL's documentation | M5.1 |
| Behavior through SQL | sqllogictest files in `tests/slt/sql/`, matched by SQLSTATE | M6.7 |
