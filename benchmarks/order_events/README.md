# Order event replay

The [application](../../examples/typescript/order_events/README.md) consumes
a trusted event log and calls a subscriber when a shipment succeeds. The
benchmark imports its actual projection. It uses no HTTP server, database
or message broker.

## Workload and checks

One batch contains 960 deliveries. There are 320 new orders, 256 valid
payments, 64 cancellations, 192 shipments, 32 duplicate deliveries and
96 rejected attempts. Rejections include unknown orders, underpayments
and repeated cancellation with a new event ID. The subscriber collects
notices in order. All engines receive the same JSON text.

The runner independently constructs the expected report and all 192
notices. It checks both the CLI's output stream and the complete delivery
returned by each benchmark process before accepting timings. A replay
checksum covers paid cents, rejection count and notification count.
For the JSON measurement the checksum is the serialized output length.
The workload uses ASCII for the latter check so UTF-16 code units and
UTF-8 bytes agree.

- **Replay** starts with a decoded batch. Each iteration builds fresh
  state, processes the log and collects shipment notices.
- **JSON** parses the batch, performs the same replay and serializes the
  report and notices on every iteration.

The [handwritten Rust reference](reference/src/main.rs) reads the events
as an enum and borrows the customer and tracking strings for the lifetime
of a replay. It uses integer cents and IDs, a four-state enum, a mutable
hash map and a generic subscriber. The TypeScript app uses JS numbers and
a tagged union. Both assume nonnegative integer amounts and positive IDs
that fit the safe integer range. The handwritten version uses Serde for
JSON. This compares complete implementations, including their decoders.

## Event handling, JSON and collection indexing

The baseline is [the typed map insertion change](https://github.com/Bombatomica64/smelt/pull/670)
at `9c154bbb7`. Both versions compile the same TypeScript. The
[five interleaved rounds](hot-paths.jsonl) below give median wall time
in microseconds per batch with min–max in parentheses. Lower is faster.

| Implementation | Replay | Parse, replay and serialize |
| --- | ---: | ---: |
| Smelt before | 117.4 (115.8–118.6) | 1,100.9 (1,096.9–1,106.0) |
| Smelt after | 70.3 (69.3–72.9) | 252.5 (250.8–276.7) |
| Bun standalone | 19.3 (19.1–19.7) | 95.1 (89.8–100.2) |
| Node | 39.0 (38.8–39.3) | 242.2 (240.4–252.7) |
| Handwritten Rust | 20.8 (20.5–21.0) | 200.5 (198.9–206.4) |

Replay improved 1.67× and the complete JSON path improved 4.36×. Generated
Rust took 3.64× Bun's time for replay and 2.66× with JSON. The corresponding
ratios against handwritten Rust were 3.38× and 1.26×. These two measurements
overlap in the work they do, so they should be read separately.

Each round rotated fresh processes on CPU 2 of a Linux Ryzen 7 PRO 8700GE
host. Each process warmed up for 300 ms and measured for 1,200 ms. Versions
were Node 22.22.2, Bun 1.4.5 (`bun build --compile`) and rustc 1.99.1
(release builds, no LTO). Startup and printing are outside the timed loop.

### What changed

- A narrowing whose only use reads one primitive field of a value record
  can now match the enum by reference and save the field. The borrow ends
  at the assignment. A subscriber can still write through a list alias.
- The JSON reader can construct flat records in typed arrays directly. For
  a union, every variant must start with the same property and a distinct
  string literal. Missing, repeated, reordered or extra keys and invalid
  input restart the strict decoder on the same UTF-8 text. This preserves
  unknown properties, first-success union selection and error precedence.
  The string reader also moves its UTF-16 buffer into the result. ASCII
  conversion writes bytes directly into the buffer validated as UTF-8.
- Sets built by insertion can grow a bitmap with a bounded number of gaps.
  Maps with consecutive integer keys can use an offset into their ordered
  entries. Sparse keys and deletion restore ordinary indexing. All aliases
  see the transition. No allocation scales with an isolated key's magnitude.

Counters around one untimed `deliver` in separate generated builds measured
2,784 → 960 event clones, 7,584 → 5,056 string handle clones and 1,632 → 1,632
order handle clones. Handle counts include reference count increments.
There is still one owned event per delivery. The handwritten loop borrows
events directly. The generated list can be mutated through aliases during
notification, so a borrow of the list across that call needs further proof.

Separate Linux `perf record` samples (user CPU clock, 1,499 Hz) put string
comparison at about 4% of replay samples. Converting strings to UTF-8 and
reading JSON strings accounted for about 5% and 8% of JSON samples.
The largest remaining replay symbol was the loop itself, with inlined work.

### When the input shape changes

`--sparse` multiplies event IDs by 7,919 and order IDs by 97. Every third
record has reversed keys and extra metadata. This forces the general
collection indexes and the strict JSON fallback. The same 192 notices
and six report fields were checked with remapped IDs. The [paired Rust
runs](sparse.jsonl) alternated the two executables five times per mode.

| Implementation | Replay | Parse, replay and serialize |
| --- | ---: | ---: |
| Smelt before | 149.6 (147.2–153.3) | 1,330.4 (1,328.5–1,437.1) |
| Smelt after | 108.2 (106.7–111.1) | 1,233.3 (1,214.6–1,258.9) |

Replay improved 1.38× here. The JSON path improved only 1.08×. The
4.36× result depends on the producer sending the declared shape in order.

## Earlier comparison of typed map insertion

Median wall time in microseconds per 960-event batch. Parentheses give the range across [five rounds](observations.jsonl). Lower is faster.

| Implementation | Replay | JSON parse, replay and serialize |
| --- | ---: | ---: |
| Smelt before | 291.5 (287.2–296.5) | 1,421.8 (1,382.5–1,452.8) |
| Smelt after | 131.0 (130.0–132.3) | 1,330.0 (1,190.5–1,355.5) |
| Bun standalone | 23.7 (22.0–24.1) | 103.6 (99.8–135.2) |
| Node | 43.5 (42.7–46.2) | 279.1 (272.1–282.3) |
| Handwritten Rust | 22.9 (22.1–24.1) | 218.1 (213.4–228.3) |

The baseline uses Smelt at `dde00cc40`. Both compilers generated Rust for
the same TypeScript. Each round rotated fresh processes on CPU 2 of a
Linux Ryzen 7 PRO 8700GE host with other tests running on separate CPUs.
Each process warmed up for 300 ms and measured for 1,200 ms. Versions
were Node 22.22.2, Bun 1.4.5 (`bun build --compile`) and rustc 1.99.1
(release builds). Process startup and printing are outside the timed loop.

### What changed at `9c154bbb7`

The original `orders.set(id, { ... })` built a dictionary of string keys
and erased values, then converted it to an order. As a control, assigning
the same literal to a typed local first removed that conversion. The
frontend now applies the map's declared record type directly to a fresh
object literal. This builds an `OrderInner` at insertion and removes the
last erased temporary from the projection.

That change made replay 2.23× faster. Replay took 5.53× Bun's time
and 5.72× the handwritten Rust time. Including JSON, the speedup was
1.07× and the ranges overlapped. Smelt took 12.84× Bun's time there.

For one **untimed** replay, counters around `deliver` in separate generated
builds recorded these calls to `Clone::clone`. Order and string clones
can just increment a reference count. These counts do not measure bytes
copied or heap allocations.

| Value | Before | After |
| --- | ---: | ---: |
| String handles | 13,024 | 7,584 |
| Order handles | 1,952 | 1,632 |
| Event enum | 2,784 | 2,784 |

## Reproduce

From the repository root with npm, Python 3, Rust and corgi installed,
build the compiler and benchmark drivers. Use a fresh results path.

```sh
npm ci --prefix benchmarks/tools
corgi build --release -p smelt-transpiler --bin smelt
target/release/smelt --manifest-path examples/typescript/order_events/Smelt.toml build
(cd examples/typescript/order_events/dist-smelt && corgi build --release)
target/release/smelt --manifest-path benchmarks/order_events/Smelt.toml build
(cd target/bench-orders/dist-smelt && corgi build --release)
(cd benchmarks/order_events/reference && corgi build --release)
benchmarks/tools/node_modules/.bin/bun build --compile benchmarks/order_events/driver.ts --outfile target/bench-orders/standalone
taskset -c 2 python3 benchmarks/order_events/compare.py target/order-events.jsonl
```

Choose an available CPU for `taskset`. For a paired compiler comparison,
first generate the benchmark with the earlier compiler and save a copy of
`target/bench-orders/dist-smelt/target/release/bench_orders`. Rebuild with
the newer compiler and pass `--before /path/to/saved/binary` to the runner.

Add `--sparse` for the alternate input. Use a separate output file for each run.
