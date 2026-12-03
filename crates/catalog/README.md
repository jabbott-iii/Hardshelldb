# hardshell-catalog

The database's description of itself: which schemas, tables, columns,
indexes, constraints, views, and sequences exist, and, in the server, which
roles and databases exist, to be kept in system tables inside the database
file, so a schema change will commit or roll back with the transaction that
made it.

It is part of [hardshellDB](https://github.com/jabbott-iii/hardshellDB), a
SQL database engine in Rust with SQL modeled on PostgreSQL's, no third-party
crates, and no `unsafe` code. Applications will reach it through
[hardshellite](https://crates.io/crates/hardshellite), the embedded library,
rather than depend on it directly.

## Status

Version 0.1.0 holds no code: it reserves the crate's name while hardshellDB
is built in the open, one task of its
[roadmap](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/roadmap.md)
at a time. The crate's first code lands in task M6.1, which adds the system
tables. Until 1.0, any release may change the API.

## Usage

Nothing yet: this version has no API, so don't depend on it.

## Documentation

- [The crate's design](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/subsystems/catalog.md)
- [hardshellDB on GitHub](https://github.com/jabbott-iii/hardshellDB)

## License

Licensed under the Apache License 2.0. The package holds the license's text
in `LICENSE`.
