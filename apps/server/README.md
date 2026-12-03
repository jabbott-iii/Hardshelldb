# hardshelldb

hardshellDB's server: a program that will serve the engine over PostgreSQL's
wire protocol, so `psql` and PostgreSQL drivers can connect to it, with many
databases in one data directory, roles and privileges, and online backup.
Its logic will live in a library, so tests can run a server in their own
process.

It is part of [hardshellDB](https://github.com/jabbott-iii/hardshellDB), a
SQL database engine in Rust with SQL modeled on PostgreSQL's, no third-party
crates, and no `unsafe` code. It will be a program to run, and its library
will exist for its own tests.

## Status

Version 0.1.0 holds no code: it reserves the crate's name while hardshellDB
is built in the open, one task of its
[roadmap](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/roadmap.md)
at a time. The crate's first code lands in task M11.3, which adds the data
directory and its configuration. Until 1.0, any release may change the API.

## Usage

Nothing yet: this version has no API, so don't depend on it.

## Documentation

- [The crate's design](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/subsystems/server.md)
- [hardshellDB on GitHub](https://github.com/jabbott-iii/hardshellDB)

## License

Licensed under the Apache License 2.0. The package holds the license's text
in `LICENSE`.
