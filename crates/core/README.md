# hardshell-core

The small pieces that every other hardshellDB crate will need: errors and
SQLSTATE codes (PostgreSQL's five-character error codes), the CRC-32C
checksum, variable-length integers, a logging hook that stays silent until
an application installs a callback, and wrappers over `nadir-core` for
random numbers, property tests, argument parsing, and timestamps.

It is part of [hardshellDB](https://github.com/jabbott-iii/hardshellDB), a
SQL database engine in Rust with SQL modeled on PostgreSQL's, no third-party
crates, and no `unsafe` code. Applications will reach it through
[hardshellite](https://crates.io/crates/hardshellite), the embedded library,
rather than depend on it directly.

## Status

Version 0.1.0 holds no code: it reserves the crate's name while hardshellDB
is built in the open, one task of its
[roadmap](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/roadmap.md)
at a time. The crate's first code lands in task M0.2, which adds the errors
and SQLSTATE codes. Until 1.0, any release may change the API.

## Usage

Nothing yet: this version has no API, so don't depend on it.

## Documentation

- [The crate's design](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/subsystems/core.md)
- [hardshellDB on GitHub](https://github.com/jabbott-iii/hardshellDB)

## License

Licensed under the Apache License 2.0. The package holds the license's text
in `LICENSE`.
