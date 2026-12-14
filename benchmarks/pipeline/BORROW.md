# Borrowing rows through a generic pipeline

[This TypeScript caller](main.ts) selects the first record for each key. The
caller owns the input and can use it again. The result needs an owned record
for each surviving key. A temporary view suffices for every other row.

## Ownership

The previous compiler copied each input row on indexing and again to adapt
the callback. It also copied each output row when collecting the map values.
The new compiler borrows a stable input for the traversal and passes the
record by reference through the selector. It clones the row at insertion.
A standalone map update drops its result. A last-use map can move its
values out in insertion order if there are no other handles. A shared map
still produces a snapshot.

After running [the comparison](README.md#reproduce) with `fa13894db` and this
compiler, run `python3 benchmarks/pipeline/copies.py`. The untimed check adds
a counter to the generated `Row::clone` in temporary crates. It checks the
selected IDs and their order. These counts exclude string-key and shared
list-handle clones.

| Rows | Distinct groups | Before | After |
| ---: | ---: | ---: | ---: |
| 0 | 0 | 0 | 0 |
| 1 | 1 | 3 | 1 |
| 10,000 | 1 | 20,001 | 1 |
| 10,000 | 8 | 20,008 | 8 |
| 10,000 | 10,000 | 30,000 | 10,000 |

## Timing

[Five interleaved rounds](borrow.csv) with 10,000 records and eight groups,
using the same 500 ms warmup and three-second measurement as the earlier
experiment. Times are microseconds per call. All checksums were 3475094833.
In an untimed check all eight records matched Node and standalone Bun in
every field and in order.

| Engine | Median CPU | CPU range | Median wall |
| --- | ---: | ---: | ---: |
| Rust before | 220.14 | 203.67–225.99 | 208.62 |
| Rust after | 198.28 | 189.81–219.30 | 193.50 |
| Bun standalone | 22.23 | 22.13–22.43 | 22.03 |
| Node | 49.53 | 48.47–52.75 | 48.96 |

The median CPU ratio was 1.11× before/after. Rust still took 8.92×
Bun's CPU time and 4.00× Node's. A Linux `perf` sample of the iterator
build attributed about 39% of user CPU samples to map slot lookup. The
selector still clones a string handle for each key, and each lookup hashes
and compares the string. The [library sweep](BORROW-SWEEP.md) uses separate
drivers and excludes this pipeline from its geomean.

The CPU ranges overlap. An earlier run during compiler builds, before
removing unused declarations, measured 209.21 µs before and 213.84 µs
after, with an outlier of 316.02 µs. The clone reduction was consistent
across runs. The size of the timing improvement is less certain.

## Correctness limits

The iterator requires a zero start, a unit step, a stable list and an index
that does not escape the loop. The parity fixtures cover suffix reads,
replacing a slot in a callback, growing an alias, empty inputs, repeated
NaN keys, key order and shared map updates. In a scratch build, forcing a
slot view across the writing callback in `map_row_ownership` caused a
`RefCell already borrowed` panic. The normal build copies the original row
before calling that callback and agrees with Node.
