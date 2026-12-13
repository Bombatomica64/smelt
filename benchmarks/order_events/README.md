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

## Results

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

## What the generated code does

The original `orders.set(id, { ... })` built a dictionary of string keys
and erased values, then converted it to an order. As a control, assigning
the same literal to a typed local first removed that conversion. The
frontend now applies the map's declared record type directly to a fresh
object literal. This builds an `OrderInner` at insertion and removes the
last erased temporary from the projection.

That change made replay 2.23× faster. Replay still takes 5.53× Bun's time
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

Two costs remain visible in the generated code and in separate Linux
`perf record` samples of the optimized binary (user CPU clock, 1,499 Hz).

- The handwritten loop matches on a borrowed event. The generated loop
  copies events when reading and narrowing them. The event clone function
  accounted for about 7% of replay samples. Rehashing the slot index and
  locating map entries accounted for about 9% and 7% respectively.
- JSON decoding builds a dynamic tree before constructing typed events.
  Field insertion, reading strings and checking undeclared fields each
  accounted for about 5% of JSON samples. Direct decoding would need to
  preserve extra fields and the existing union selection semantics.

The subscriber receives a concrete `Notice` via `&dyn Fn(Notice)`. The
handwritten version takes `impl FnMut(Notice<'a>)`. This difference alone
doesn't establish the cost of dispatch. The first place to try borrowing
is inside each event branch. For example, the generated placement branch
matches `event.clone()` to read the price, matches another clone to get
the customer and finally moves the event to read the price again. A
single match by reference can serve those reads. Any borrow of the list
itself must end before a subscriber that can mutate it via another alias.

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
