# The shipped Hono app on four servers

This experiment asks how much CPU time a team could save by porting the
same HTTP endpoints to Rust by hand. It measures the Hono 4.13.7 example
with its file-backed SQLite store. It does not use the in-memory staging app.

## Findings

In all five rounds, Smelt served more requests per second than Node and
Bun standalone on both successful reads and PATCH. It served fewer on
the invalid-ID and missing-route paths. The handwritten server led by
1.67–1.91× over generated Rust on the five CPU-bound routes. The two
servers use different HTTP frameworks, so this measures the opportunity
for a hand port across the stack. It cannot attribute the entire gap to
one compiler pass.

POST throughput clustered near 40 requests/s with only 2–4% server CPU.
A separate `strace` run on generated Rust recorded 200 successful `fsync`
calls taking 1.37 s in 1.51 s for 50 sequential inserts. SQLite durability
dominated on this filesystem. Small throughput differences here do not
establish a faster runtime. Node's high POST p99 also deserves a separate
queueing investigation before making latency claims.

[Raw measurements](results/four-way.jsonl) cover 6,410,000 timed requests.
All completed with the expected status. The host was a Ryzen 7 PRO 8700GE
running Linux on XFS. The one-minute load average ranged from 2.7 to 11.3
on 16 logical CPUs. Compiler checks ran on other cores during the sweep.
Rates varied substantially, especially in the first round, so compare
paired directions and ranges as well as medians. In a separate client
check on handwritten Rust, reducing the load generator from eight logical
CPUs to four changed list and missing-route throughput by less than 1%.
The server used about one full core in both checks.

The tools were Node 24.22.3, Bun 1.4.5, rustc 1.99.1, corgi 0.1.102 and
oha 1.16.0. Smelt was built from the compiler sources in `790f3f617`.
Both Rust binaries were release builds. Corgi reported that it skipped
the requested LTO on both, so these results do not measure fat LTO.

## Five-round measurements

Throughput is the median completed requests per second. Higher is better. The last column divides handwritten throughput by generated throughput. The route mix is application-dependent, so each endpoint is reported separately.

| Endpoint | Node | Bun standalone | Smelt Rust | Handwritten Rust | Hand / Smelt |
| --- | ---: | ---: | ---: | ---: | ---: |
| GET /todos | 17,237.6 | 20,240.0 | 24,111.0 | 46,010.0 | 1.91× |
| GET /todos/1 | 24,259.2 | 27,936.8 | 34,633.9 | 57,681.9 | 1.67× |
| GET /todos/abc | 60,451.6 | 67,587.2 | 51,429.4 | 95,584.1 | 1.86× |
| GET /nope | 60,932.1 | 64,363.0 | 56,164.1 | 97,368.7 | 1.73× |
| PATCH /todos/1 | 8,327.9 | 9,104.3 | 20,010.2 | 35,003.7 | 1.75× |
| POST /todos | 40.1 | 40.3 | 40.6 | 41.4 | 1.02× |

## Ranges and latency

Rates are the minimum and maximum of five runs. Other columns are medians, including the median of each run’s p99. CPU is server process time per request. Busy is the share of one logical CPU.

| Endpoint | Server | Requests/s range | CPU µs | Busy | p50 ms | p99 ms |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| GET /todos | Node | 14,551.3–17,933.9 | 58.25 | 100.0% | 1.681 | 4.547 |
| GET /todos | Bun standalone | 14,975.5–23,593.9 | 49.25 | 99.9% | 1.332 | 4.248 |
| GET /todos | Smelt Rust | 17,453.9–26,004.6 | 41.50 | 99.9% | 1.312 | 2.006 |
| GET /todos | Handwritten Rust | 40,503.7–48,908.8 | 21.75 | 101.0% | 0.683 | 0.902 |
| GET /todos/1 | Node | 17,202.6–25,768.7 | 41.33 | 99.6% | 1.217 | 2.503 |
| GET /todos/1 | Bun standalone | 18,836.6–29,228.6 | 35.83 | 100.1% | 1.073 | 2.190 |
| GET /todos/1 | Smelt Rust | 28,133.0–40,252.3 | 28.83 | 100.0% | 0.880 | 1.260 |
| GET /todos/1 | Handwritten Rust | 54,670.8–60,680.6 | 17.33 | 99.3% | 0.552 | 0.699 |
| GET /todos/abc | Node | 51,094.6–64,696.8 | 16.50 | 99.7% | 0.499 | 1.010 |
| GET /todos/abc | Bun standalone | 47,210.5–71,612.0 | 14.80 | 100.1% | 0.435 | 0.953 |
| GET /todos/abc | Smelt Rust | 36,839.3–60,533.7 | 19.40 | 99.8% | 0.589 | 0.856 |
| GET /todos/abc | Handwritten Rust | 77,480.5–101,633.5 | 10.50 | 99.6% | 0.330 | 0.435 |
| GET /nope | Node | 58,413.4–64,622.4 | 16.40 | 99.9% | 0.488 | 0.997 |
| GET /nope | Bun standalone | 47,238.0–70,106.5 | 15.50 | 99.7% | 0.458 | 0.970 |
| GET /nope | Smelt Rust | 41,708.8–59,307.5 | 17.80 | 100.1% | 0.560 | 0.785 |
| GET /nope | Handwritten Rust | 86,107.4–105,864.3 | 10.20 | 99.3% | 0.325 | 0.405 |
| PATCH /todos/1 | Node | 7,070.1–8,837.5 | 120.50 | 100.0% | 3.321 | 13.679 |
| PATCH /todos/1 | Bun standalone | 8,007.0–10,746.7 | 110.00 | 100.3% | 3.093 | 8.948 |
| PATCH /todos/1 | Smelt Rust | 14,417.4–21,215.8 | 49.50 | 100.1% | 1.828 | 2.448 |
| PATCH /todos/1 | Handwritten Rust | 30,900.8–37,709.7 | 28.50 | 99.9% | 0.922 | 1.165 |
| POST /todos | Node | 39.5–40.7 | 840.00 | 3.4% | 605.387 | 8819.922 |
| POST /todos | Bun standalone | 38.6–40.5 | 820.00 | 3.3% | 791.845 | 837.988 |
| POST /todos | Smelt Rust | 39.5–40.8 | 560.00 | 2.3% | 800.958 | 1135.554 |
| POST /todos | Handwritten Rust | 40.6–41.6 | 580.00 | 2.4% | 792.884 | 1074.583 |

## Where the list time goes

The [repository](../../examples/typescript/hono_crud/src/todos/repository.ts)
asserts the result of `all()` as `TodoRow[]` and maps it to `Todo[]`.
Generated Rust first builds an object per row with owned column names
and tagged values. It converts these to `TodoRow` in a second list, then
clones each row into the mapping callback. The handwritten server reads
SQL columns directly into the response struct.

In separate Linux `perf record` runs at 799 Hz on the server process,
`mi_malloc_aligned`, reallocation and `mi_free` together accounted for
about 18% of user CPU samples on the generated list route. Converting
`JsString` to text took about 6% and two UTF-16 encoding routines together
took about 9%. On the missing route the three allocator symbols alone
accounted for about 21%. These are sample shares, not predicted speedups.

### Isolating one conversion

In an uncommitted copy of the generated server, the only change was to
replace the list query's dynamic result and conversion to `SmeltList<TodoRow>`
with direct decoding. The SQL, statement cache, later mapping callback,
Hono dispatch and response serializer stayed in place. The replacement
inside `TodoRepository::list` was

```rust
let rows: SmeltList<TodoRow> = statement.with_bound(&[], |statement, _| {
    let mut query = statement.raw_query();
    let mut out = Vec::new();
    while let Some(row) = query.next()? {
        out.push(TodoRow {
            id: row.get("id")?,
            title: JsString::from(row.get::<_, String>("title")?),
            done: row.get("done")?,
            created_at: JsString::from(row.get::<_, String>("created_at")?),
        });
    }
    Ok(SmeltList::new(out))
})?;
```

The same probe and seeded checks passed. In [six alternating pairs](results/direct-rows.jsonl)
with 20,000 warmup and 50,000 measured list requests per run, the scratch
server won all six. Its median throughput was 27,723 requests/s
(20,012–29,633), up from 22,682 (17,077–23,919). Median CPU time fell
from 43.9 to 36.3 µs per request. This is a separate experiment, excluded
from the four-server table.

A general compiler rule would need to preserve the dynamic SQLite API.
A TypeScript assertion alone cannot guarantee column presence or storage
class. The next experiment should guard the typed path and test missing,
nullable, duplicate, reordered and differently typed columns, including
fallback without executing the SQL twice. The scratch code assumes the
example schema and is not part of the compiler.

## Reproduce

On Linux, use Node 24, npm, oha 1.16, Python 3.10+, taskset, Rust and corgi.
The commands below assume a fresh checkout. Run them from the repository root.
Use the same compiler revision for generation and the same Rust toolchain for
both release builds.

```sh
npm ci --prefix benchmarks/tools
corgi build --release -p smelt-transpiler --bin smelt
mkdir -p target
cp -R examples/typescript/hono_crud target/app-check
(
  cd target/app-check
  npm ci
  npm test
  npm run build
  ../../benchmarks/tools/node_modules/.bin/bun build --compile src/main.ts --outfile ../hono-bun
  ../release/smelt build
  cd dist-smelt
  corgi build --release
  corgi test --release
)
(cd benchmarks/hono_crud/reference && corgi build --release)
python3 benchmarks/hono_crud/four_way.py --smoke target/http-smoke.jsonl
python3 benchmarks/hono_crud/four_way.py target/http.jsonl
```

Set `OHA` to the load generator's path if needed. Set `SERVER_CPU` and
`LOADGEN_CPUS` for the machine's topology. The defaults pin the server to
CPU 2 and the client to CPUs 4–7 and 12–15, leaving CPU 10, the server's SMT
sibling on the measurement machine, out of the client set. Use a fresh output
path for each run. Each server runs in a temporary directory on the filesystem
under `target`. Changing that filesystem can dominate write throughput.

## What is held constant

- Node runs the compiled TypeScript. Bun runs a standalone binary built from
  the same entry point, including the original Node HTTP and SQLite APIs.
  Smelt generates Rust from that project. No Bun-specific driver is used.
- The [handwritten API](reference/src/main.rs) uses Axum on a current-thread
  Tokio runtime, the same mimalloc allocator and bundled rusqlite as the
  generated app. Both Rust servers cache prepared statements. The reference
  reads SQL columns directly into owned fields, collects a `Vec<Todo>` for
  the list and lets Serde serialize it. The mutex around one connection
  satisfies Axum's shared-state interface. No guard crosses an await.
- All four start with a new database, identical DDL and 20 seeded records.
  Every server handles 32 concurrent HTTP/1.1 connections on one logical CPU.
  Five rounds rotate server order. Each route has a discarded warmup of
  half its measured request count. Fixed counts make database growth identical.
- The [runner](four_way.py) checks status and timestamp-normalized body bytes
  on the 30 requests in [probe.sh](probe.sh) and the six seeded scenarios.
  It checks JSON media type for nonempty responses. Malformed JSON returns
  HTTP 500 and a nonempty error string on all four, but V8, JavaScriptCore
  and serde_json report different parser diagnostics. Transport headers are
  outside the comparison. The reference covers these workloads, not every
  JavaScript coercion, HTTP method or body-size limit.
- Timed requests must all complete with the expected status. The runner
  checks aggregate body sizes on the fixed-size responses and counts committed
  inserts in SQLite. CPU cost uses the change in process user and system ticks
  from Linux procfs, divided by completed requests. The client records duration
  and latency. It runs separately from server initialization and measurement
  excludes startup, seeding and compilation.

## Interpreting writes

The existing PATCH workload repeatedly sets the first row's `done` flag to
true. It parses and validates the request, reads the row and executes an
UPDATE. After warmup it usually changes no bytes. POST appends a different row
and commits a transaction per request. Treat these as separate workloads.
