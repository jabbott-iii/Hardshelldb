# hardshell-bench

hardshellDB's benchmarks: a harness to run them, a stored baseline of
earlier results for each machine, and checks that fail a run when a
benchmark is slower than its baseline or misses its budget.

It is part of [hardshellDB](https://github.com/jabbott-iii/hardshellDB), a
SQL database engine in Rust with SQL modeled on PostgreSQL's, no third-party
crates, and no `unsafe` code. It serves hardshellDB's own development,
through `cargo xtask bench`, and isn't meant for other projects.

## Status

Version 0.1.0 on crates.io holds no code: it reserves the crate's name
while hardshellDB is built in the open, one task of its
[roadmap](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/roadmap.md)
at a time. Until 1.0, any release may change the API.

- **Built** in the repository (task M0.7): the harness, which measures
  latency (median and 99th percentile) or throughput over repeated runs
  with a noise estimate; the baseline files and the rule that decides
  when a result is a regression; the description of the machine a run is
  on, read from `/proc` and `/sys` on Linux; the checks of the nine
  performance budgets, run only on the reference machine; and the first
  benchmarks, of the CRC-32C checksum, variable-length integers, the cost
  of overflow checks, and the drive's `fdatasync` time.
- **Planned:** a benchmark for each budget, added by the task that builds
  what it measures (M6.6, M6.8, and M11.5).

## Usage

Run the benchmarks from the repository with `xtask`, which builds them in
Cargo's `bench` profile, with every loop aligned to 64 bytes, in
`target/bench`:

```bash
cargo xtask bench
```

It compares each result with the baseline in `bench/baseline/` for this
machine, checks the budgets on the reference machine, and exits with
status 1 when a result is more than 10% slower than its baseline by more
than its noise, or a budget is missed. A name filter, such as
`cargo xtask bench varint`, runs only the benchmarks whose names contain
it. `--save-baseline` saves this machine's results as its baseline,
`--smoke` runs each benchmark once without timing it, and `--machine`
describes the machine. A plain `cargo bench` builds without the loop
alignment, so its results don't compare with the baseline. Run the
benchmarks on an idle machine, not right after a long build, because a
hot CPU runs slower.

## Documentation

- [The crate's design](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/subsystems/bench.md)
- [hardshellDB on GitHub](https://github.com/jabbott-iii/hardshellDB)

## License

Licensed under the Apache License 2.0. The package holds the license's text
in `LICENSE`.
