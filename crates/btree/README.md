# hardshell-btree

B+trees over the pages of `hardshell-storage`: ordered maps from byte-string
keys to byte-string values, in balanced search trees whose leaves hold every
entry in key order. Every table and every index in hardshellDB will be one.

It is part of [hardshellDB](https://github.com/jabbott-iii/hardshellDB), a
SQL database engine in Rust with SQL modeled on PostgreSQL's, no third-party
crates, and no `unsafe` code. Applications will reach it through
[hardshellite](https://crates.io/crates/hardshellite), the embedded library,
rather than depend on it directly.

## Status

Version 0.1.0 holds no code: it reserves the crate's name while hardshellDB
is built in the open, one task of its
[roadmap](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/roadmap.md)
at a time. The crate's first code lands in task M3.1, which adds the node
format and search. Until 1.0, any release may change the API.

## Usage

Nothing yet: this version has no API, so don't depend on it.

## Documentation

- [The crate's design](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/subsystems/btree.md)
- [hardshellDB on GitHub](https://github.com/jabbott-iii/hardshellDB)

## License

Licensed under the Apache License 2.0. The package holds the license's text
in `LICENSE`.
