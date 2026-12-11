# Request regions (arena allocation) for generated servers

Status: research, December 2026. Evidence and a measured allocator-level prototype. Nothing here is
implemented in the transpiler or runtime. It expands option P2 of `memory.md` §6 ("request-scoped arenas:
servers only, unsound for anything a request stores globally"), which was set aside in favour of the cycle
collector (P1).

The question: would giving each HTTP request a region (an MLKit-style inferred region, or a bump arena
such as `bumpalo`) make the server Smelt generates for `examples/typescript/hono_crud` faster, and what
would Smelt need to do it soundly? A Rust team porting this app by hand would not reach for a region
first. They would allocate fewer, flatter values. The numbers below say whether a region beats that.

## 1. Method

* Subject: `examples/typescript/hono_crud` as shipped (Hono 4.13.7, `node:sqlite` → rusqlite,
  `@hono/node-server` modeled natively), transpiled by `smelt build` at `origin/main` 6ea120ce9. Built with
  `corgi build --release`, which does not apply the crate's fat-LTO profile, so the release build is thinner
  than the one `benchmarks/hono_crud` measures. mimalloc is the global allocator, as `Smelt.toml` sets.
* Driver: `benchmarks/hono_crud/alloc-probe/drive.sh`. One keep-alive connection sends requests strictly
  one after another, so one request's allocations never interleave with another's. Every scenario seeds
  20 rows, runs a warm-up pass, then 1000 measured requests. The scenarios match `benchmarks/hono_crud`:
  `list` (GET /todos, 20 rows), `get`, `badid` (400), `nope` (404), `update` (PATCH), `delete` (a miss,
  404), `create` (POST). This is not the HTTP throughput benchmark, and it measures no requests/s.
* Lifetime probe: `alloc-probe/alloc_probe.rs`, a `GlobalAlloc` wrapping mimalloc that stamps each block
  with the number of the request it was allocated in. `patch_crate.py <crate> probe` installs it and
  marks the request boundary in `smelt_http_dispatch`: from entry until the hyper response is built.
  It also flags frees made inside `smelt_cc_collect` and inside the three side-table sweeps
  (`smelt_sweep_address_table`, `smelt_sweep_object_prototypes`, `smelt_sweep_array_props`).
* CPU: `perf record` (frame pointers, and separately DWARF) on the uninstrumented build under the same
  driver. A/B: `alloc-probe/ab.sh` interleaves base and prototype, with a fresh server per round, and
  reads `perf stat -e instructions:u,cycles:u` over exactly the measured requests. The minimum over
  rounds is reported. The host ran at load 15–33 throughout.

Raw output is in `benchmarks/hono_crud/results/region/`.

## 2. What a request allocates, and when it dies

Per request, steady state (1000 requests after a warm-up pass of 1000). "In dispatch" means allocated
between entry to `smelt_http_dispatch` and the built response. hyper's own parsing before dispatch
adds 3–4 allocations (8.3 KB) per request, outside this window.

| scenario | allocs / req | bytes / req | freed before dispatch returns | freed by hyper after the response | freed later | reallocs / req |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| list | 804 | 75.4 KB | 95.5 % | 2.4 % | 2.1 % | 145 |
| get | 318 | 20.9 KB | 82.4 % | 6.0 % | 11.6 % | 32 |
| badid | 288 | 18.7 KB | 80.9 % | 6.6 % | 12.5 % | 27 |
| nope | 295 | 19.5 KB | 87.5 % | 6.4 % | 6.1 % | 23 |
| update | 765 | 53.3 KB | 86.1 % | 3.0 % | 10.9 % | 89 |
| delete | 309 | 19.5 KB | 81.9 % | 6.2 % | 12.0 % | 33 |
| create | 719 | 51.3 KB | 87.4 % | 3.2 % | 9.4 % | 81 |

Sizes: 76 % of the blocks are ≤ 64 bytes (`get`: 101 ≤ 16 B, 52 ≤ 32 B, 88 ≤ 64 B per request). These are
`Rc` boxes, `JsString` code-unit vectors and small `Vec`s.

The "freed later" blocks are not live data. In steady state they are freed at the same rate they are
allocated, and RSS stays flat (14–21 MB). They are request garbage whose free is deferred by the runtime's
own bookkeeping. Per request in `get`, for example:

| where the deferred block is freed | get | update | list |
| --- | ---: | ---: | ---: |
| inside a side-table sweep (`SmeltAddressTable` / prototype / array-props tables) | 27.2 | 67.5 | 9.4 |
| inside `smelt_cc_collect` (`Rc` boxes held by the candidate queue's `Weak`) | 6.2 | 13.7 | 6.8 |
| in the next request (connection-level state) | 3.2 | 6.5 | 3.1 |

A side-table entry owns a `Weak` of its key's allocation, which reserves the address (`memory.md` §3).
So the `RcBox` of a request value registered in a table outlives the value until the amortized sweep:
11–1000 requests later (`probe-lifetimes.txt`, `later-lag`). The cycle collector ran 1–4 times per 1000
requests and freed **zero** cycle nodes. The request path builds no reference cycles. The 6–14 blocks
per request it frees are dead `Rc` boxes the candidate queue held through `Weak`.

So almost all memory a request allocates is dead when the response is written. The remainder is dead too,
just reclaimed later. By lifetime alone, a request region fits this server almost perfectly.

## 3. What allocation costs

Share of the server's user-space CPU samples (`perf record`, sequential driver, uninstrumented build):

| | list | get |
| --- | ---: | ---: |
| allocator (mimalloc malloc/free/realloc and the Rust shims) | 11.2 % | 10.9 % |
| `Vec` growth (`reserve`, `finish_grow`) | 3.0 % | 2.1 % |
| drop glue (`drop_in_place`, `Drop::drop`, `Rc::drop_slow`) | 6.6 % | 10.1 % |
| cycle collector | 1.1 % | 1.2 % |
| SQLite | 6.3 % | 4.8 % |

Kernel time (socket I/O) was 30–41 % of all samples under this one-connection driver. A pipelined load
generator amortizes it, which is why the table gives shares of user time only.

A region removes per-block **free** cost, and makes **malloc** a pointer bump. mimalloc's fast paths are
already short, so the allocator row is an upper bound on what a region saves, not an estimate. The drop
glue row is saved only if the region also skips destructors, which §5 shows the runtime cannot do today.

## 4. Prototype: an allocator-level request region (no codegen change)

`alloc-probe/region_alloc.rs`, installed by `patch_crate.py <crate> region`:

* While a dispatch is in flight (`RegionGuard`, which also ends on a cancelled dispatch future), blocks
  ≤ 1 KiB are bump-allocated from 64 KiB chunks. The chunks are carved from one reserved address range,
  so a free tells region blocks from mimalloc blocks with one range check. Everything else goes to
  mimalloc.
* Each chunk counts its live blocks. A free decrements the count. A chunk is recycled only when it is no
  longer a bump target **and** its count is zero. Freeing the newest block rewinds the bump cursor, and a
  realloc of the newest block grows it in place.
* **Soundness does not depend on predicting lifetimes.** A block that outlives its request (a cache
  entry, a sweep-deferred `RcBox`, a hyper body) pins its chunk and nothing else. Mis-attributing a block
  to the wrong request under concurrency costs memory, never correctness. Address identity is
  preserved: a block's address is never reused while it is allocated, `Weak`-held `RcBox`es included.
* The route conformance probe (`benchmarks/hono_crud/probe.sh`, 30 requests) gives byte-identical
  output for base and prototype.

Results, minimum over interleaved rounds, base → region (`ab-instr-taskclock.tsv`, 5 rounds × 1000
requests; `ab-instr-cycles.tsv`, 3 rounds × 1000):

| scenario | instructions:u / req | Δ |
| --- | --- | ---: |
| list | 452,734 → 442,708 | −2.21 % |
| get | 118,457 → 117,808 | −0.55 % |
| badid | 98,844 → 98,651 | −0.20 % |
| nope | 96,633 → 96,006 | −0.65 % |
| update | 266,243 → 264,455 | −0.67 % |
| delete | 110,677 → 110,884 | +0.19 % |
| create | 250,155 → 248,906 | −0.50 % |

* Instructions are stable to 0.1 % across rounds. The region removes at most 2.2 % of them.
* `cycles:u` and task-clock varied by up to 2× between rounds of the **same** binary at this load.
  The minimums show the region 7–14 % lower on `get`/`badid`/`update`/`delete`/`create` and unchanged on
  `list`/`nope`. That is inside the noise, so it is **inconclusive**, not a win. It could be a locality
  effect worth checking on the pinned HTTP benchmark, but nothing here establishes it.
* **Peak RSS rises 3.4×**: 19.7–21.9 MB base, 67–72 MB region. Chunks pinned by sweep-deferred blocks
  account for it: at the end of a counting run, 316 of 865 carved chunks (20 MB) were still in use,
  with 1.87 M region allocations and 3358 chunk recycles over about 4300 requests.

Verdict for the allocator-level variant: **not worth landing.** It is sound and needs no type changes. But
mimalloc's thread-local fast path is already close to a bump allocator, so there is almost nothing to
remove. And the runtime's deferred frees turn per-chunk pinning into a 3.4× memory cost.

A per-request mimalloc heap (`mi_heap_new`, switched in on every poll of the request's tasks) is the
other allocator-level shape. `mi_heap_delete` at the end of the request migrates the still-live blocks
to the default heap, which is sound but saves no per-block free. `mi_heap_destroy` frees the whole heap
without per-block frees, but it would free the 2–12 % of blocks that outlive dispatch: a use-after-free.
The `mimalloc` crate does not expose heaps either (only `libmimalloc-sys`'s `extended` feature does). It is strictly weaker than the prototype above.

## 5. What compiler-inferred regions would need

The only part of the allocation cost an allocator cannot remove is drop glue: 6.6–10.1 % of user CPU.
Removing it means *not running destructors* for request values, which requires the compiler to know
which values die with the request. Everything Smelt would need for that:

1. **A region per handler activation that follows the async task tree.** Hono's handler runs across
   awaits on a current-thread tokio `LocalSet`, interleaved with other requests. The response is written
   by a separately spawned task (`smelt_fetch_server_respond`). A region must be installed on every poll
   of each task belonging to the request, and inherited by the tasks it spawns. Rust's borrow-based arena
   API (`bumpalo::Bump::alloc` → `&'r mut T`) cannot cross into a `'static` spawned task. That needs
   scoped tasks or an owned, reference-counted region handle.
2. **An interprocedural escape analysis over every reference type**, not just lists. It must prove a
   value unreachable after the response is written. `crates/smelt-mir/src/list_escape.rs` classifies
   list locals within a function. Region inference needs region-polymorphic function summaries
   (Tofte–Talpin), including closures, promises and class fields. Escape routes this app actually takes:
   * module globals initialized lazily on the first request (Hono builds its router matcher on the first
     match);
   * values that cross into `SmeltUnknown`. Erasure has no static owner, so any erased value must be
     treated as escaping. The Hono request path is still heavily erased (`hono-crud-status.md`, and the
     2026-12-04 findings: `Context` handlers, `c.req.param` results, validator results), so a sound
     analysis would mark most request values escaping today;
   * callbacks registered on emitters and promises (W2/W3 in `memory.md`);
   * side tables (`memory.md` §3): an address-keyed entry holds a `Weak` that must keep the `RcBox`
     address reserved. A region reset that ignored weak counts would break identity by address.
     Identity by id (`smelt_next_object_id`, a counter) is unaffected.
3. **Drop must be effect-free to be skipped.** Today it is not. `Drop` impls release cycle-collector
   candidates (`smelt_cc_release`), own side-table entries (`SmeltArray`, prototype owners), close host
   resources (SQLite statements, tokio `Notify`/`oneshot`), and settle promise waiters. A region could
   skip destructors only for types whose whole drop glue is plain data (numbers, strings, `Vec`s of
   those). That is a computable type property, but the request objects that dominate here (`Rc<RefCell<..>>`
   records, erased objects, closures) all carry hooks.
4. **`Rc` in a region.** `Rc::new_in` (allocator API) is nightly-only. On stable, region values need a
   different representation (`&'r RefCell<T>` with a lifetime threaded through every struct, closure
   and signature, or index handles into a typed arena). Both change the emitted Rust pervasively, and
   the former fights every generic and async boundary.
5. **The cycle collector becomes mostly unnecessary inside a region**, since cycles die with it. That is
   a real benefit for request-local cycles, but this server has none: zero nodes freed, §2.

Upper bound of the payoff: allocator + drop glue ≈ 17–21 % of user CPU on this server. That is about
10–15 % of total server CPU at the kernel share measured here. And it is reachable only after items 2–4,
which are a representation change across the whole emitter, blocked first by erasure on the request
path.

## 6. Recommendation

* **Do not build region inference now.** The lifetimes fit (≥ 87 % of blocks die before the response
  leaves, and the rest is deferred garbage), but the measurable payoff is small. The allocator half is
  ≤ 2.2 % of instructions, measured. The drop-glue half is gated on effect-free destructors and on
  erasure leaving the request path, both larger projects than the gain. This is a recommendation, and
  the decision stays open.
* **Cut allocations per request instead.** It helps both today's code and any future region, and it is
  what a hand port does:
  * `JsString` is two blocks (`Rc<Vec<u16>>`). `From<&str>` collects `encode_utf16()`, whose size hint
    reserves about a third of the length, so longer strings regrow. `Vec<u16>::extend_desugared::<EncodeUtf16>`
    is the top user symbol on `list` (4.1 % of samples). One block (`Rc<[u16]>`) built at the exact
    length removes one allocation per string and the regrowth.
  * 23–145 reallocs per request (`list`: 145) are `Vec`s grown from empty where the final size is known
    or bounded.
  * 9–68 request values per request are registered in address/prototype/array-props side tables and
    freed only at the sweep. Each registration is a value crossing an erased boundary. Removing the
    erasure on the request path removes both the registration and the deferred free.
* Not checked here: behaviour under concurrent connections (the prototype's chunk pinning will be worse
  with interleaved requests), requests/s on the pinned HTTP benchmark, the fat-LTO build, and the Hono 5
  staging variant.

## Reproducing

```sh
smelt build                                    # in a copy of examples/typescript/hono_crud
cp -r dist-smelt probe && benchmarks/hono_crud/alloc-probe/patch_crate.py probe probe
cp -r dist-smelt region && benchmarks/hono_crud/alloc-probe/patch_crate.py region region
corgi build --release                          # in each of dist-smelt, probe, region
alloc-probe/drive.sh probe/target/release/hono_crud 3977 1000               # lifetimes
alloc-probe/ab.sh 5 1000 base=dist-smelt/…/hono_crud region=region/…/hono_crud  # A/B
```

`region_alloc.rs` has `COUNT = true` (chunk statistics, and atomic counters on the hot path). Set it to
`false` for the A/B build, as the numbers above did.
