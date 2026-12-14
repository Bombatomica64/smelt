# A generic pipeline over records

[The TypeScript caller](main.ts) passes a field selector through two generic
functions. The inner function uses a JavaScript Map to keep the first row for
each group. The test exercises a shorter callback, a forwarded type parameter
with a different name, and a concrete record on both sides of the call.

The [follow-up ownership experiment](BORROW.md) measures row clones and
timing after borrowing the input and consuming last-use maps.

## Reproduce

Run `python3 benchmarks/prepare.py --only es-toolkit` to install the pinned
JavaScript tools. Keep two Smelt executables built with the same toolchain.
From the repository root, run

```sh
python3 benchmarks/pipeline/compare.py /path/to/before/smelt /path/to/after/smelt > pipeline.csv
```

The driver generates two crates in `target/bench-pipeline`, compiles the same
TypeScript with `bun build --compile`, and runs Node with type stripping.
Both Rust drivers call the generated `select_rows`. Input construction, startup
and the checksum are outside the timed loop. The input is 10,000 rows from
`records(10000, 8)`, the same as es-toolkit's `unique_by`. All 20 processes
returned checksum `3475094833`. In a separate untimed run all four outputs
matched field for field, including the order of the eight selected rows.

## Results

[Five interleaved rounds](observations.csv) on Linux with Node 22.22.2, Bun
1.4.5 and rustc 1.99.1. Each process warmed up for 500 ms and measured for
3 seconds. Corgi built both release crates without LTO. Times are microseconds
per call. CPU time is the process CPU delta divided by iterations. Wall time
is the median of the process batch medians.

| Engine | Median CPU | CPU range | Median wall |
| --- | ---: | ---: | ---: |
| Rust at `1916bb37e` | 5,681.82 | 5,253.94–6,564.55 | 5,622.46 |
| Rust with callback key bounds | 225.36 | 211.01–237.08 | 220.60 |
| Bun standalone | 23.12 | 22.37–23.77 | 22.66 |
| Node | 52.04 | 47.94–54.02 | 50.07 |

The Rust CPU speedup was 25.21×. Rust still took 9.75× Bun's CPU time and
4.33× Node's. The earlier compiler rebuilt the list as erased objects and
converted records back inside the callback. The new one passes
`SmeltList<Row>` to a generic function with a borrowed callback. Its inner
map holds `JsString` keys and `Row` values.

Separate `perf record` runs at 799 Hz showed object lookup at 16.3%, field
insertion at 8.0% and erased-value cloning at 4.8% before. After the change,
typed map lookup took 37.0%. The emitted loop still clones each row, and
the adapter clones it again to call a by-value closure.

## Library control

[The es-toolkit measurements](library.csv) use the same timing protocol.
The ordinary `unique_by` driver explicitly supplies erased objects. CPU time
went from 619.3 µs (581.2–666.5) to 614.5 µs (581.4–686.7). The ranges
overlap. The new Rust-only `unique_by_typed` row used the harness's existing
`Rec` with an owned Rust `String` and took 478.3 µs (459.4–498.3). Bun took
22.5 µs and Node 46.4 µs. The typed row is excluded from the library geomean.
The end-to-end speedup above applies to a caller whose records used to cross
an erased boundary. The original library row already starts with erased data.

The [32-case sweep](SWEEP.md) uses shorter rounds. Rust won three cases
against Bun and four against Node with either compiler. The CPU geomean
moved by about 1%, too little to claim a suite-wide speedup.
