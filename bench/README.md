# hardshell-bench

hardshellDB's benchmarks: a harness to run them, a stored baseline of
earlier results for each machine, and checks that will fail a run when a
benchmark misses its budget or is slower than the baseline.

It is part of [hardshellDB](https://github.com/jabbott-iii/hardshellDB), a
SQL database engine in Rust with SQL modeled on PostgreSQL's, no third-party
crates, and no `unsafe` code. It will serve hardshellDB's own development,
through `cargo xtask bench`, and isn't meant for other projects.

## Status

Version 0.1.0 holds no code: it reserves the crate's name while hardshellDB
is built in the open, one task of its
[roadmap](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/roadmap.md)
at a time. The crate's first code lands in task M0.7, which adds the harness
and the first benchmarks. Until 1.0, any release may change the API.

## Usage

Nothing yet: this version has no API, so don't depend on it.

## Documentation

- [The crate's design](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/subsystems/bench.md)
- [hardshellDB on GitHub](https://github.com/jabbott-iii/hardshellDB)

## License

Licensed under the Apache License 2.0. The package holds the license's text
in `LICENSE`.
