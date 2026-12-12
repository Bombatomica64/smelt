# Smelt versus standalone Bun and Node

All times are microseconds per operation. Lower is faster. Each number is the median of five fresh processes. The ratio columns divide Rust time by each JavaScript time, so values below 1 are Rust wins. The gain column divides the old Rust time by the new Rust time. The range shows the smallest and largest paired gain across the five rounds.

The reference compiler is main at `23632288a`. Both release builds use corgi, rustc 1.99.1, mimalloc and one codegen unit. Corgi reports that it omits ThinLTO. Node 22.22.2 and standalone Bun 1.4.5 run the same pinned TypeScript. The two libraries ran concurrently on disjoint CPU sets (es-toolkit 2,3,10,11 and Remeda 4,5,12,13). Each case rotates the order of the four processes across rounds. The run uses 500 ms of warmup and a 3000 ms measurement window, at least 10 batches, with the harness’s 20 s ceiling. Linux one-minute load ranged from 3.2 to 8.0. Other builds ran on the host. A separate untimed run compared complete JSON outputs for all shared cases across the three implementations. Small differences inside the spread are inconclusive.

Every timed process matched the reference checksum. Five additional Rust-only controls are in [the raw observations](observations.csv) and excluded from the geometric means. `current` is the reference and `last` is the compiler change.

Across the five rounds, the suite-wide wall-time speedup ranged from 1.17× to 1.21×. The median-based geometric mean was 1.19×. Rust beat Bun on es-toolkit `unique`, `difference` and `camel_case`. Remeda `flatten` and `chunk` and es-toolkit `zip` were slower in every wall-time round.

## What changed

The generated set constructor uses a bitmap only when every member is a lossless integer key and the span fits the input length. It retains the ordered elements and promotes the shared store to its hash index before mutation. Last-use set projections can take the ordered buffer when no other handle owns it.

Short ASCII field reads can compare an exact key in the entry. An object whose only internal key is its call slot can answer own-property hits directly. Other markers, live views and misses retain their existing handling.

## Wall time

Each process reports the median batch duration per operation.

| Library | Case | Bun | Node | Rust before | Rust after | vs Bun before → after | vs Node before → after | Gain | Range |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| remeda | chunk | 17.08 | 23.24 | 135.49 | 137.81 | 7.93 → 8.07 | 5.83 → 5.93 | 0.98× | 0.98–1.00 |
| remeda | unique | 205.50 | 463.94 | 15718.81 | 12127.52 | 76.49 → 59.01 | 33.88 → 26.14 | 1.30× | 1.24–1.31 |
| remeda | flatten | 20.27 | 106.74 | 86.28 | 93.16 | 4.26 → 4.59 | 0.81 → 0.87 | 0.93× | 0.90–0.95 |
| remeda | zip | 71.26 | 56.62 | 287.04 | 296.00 | 4.03 → 4.15 | 5.07 → 5.23 | 0.97× | 0.72–1.00 |
| remeda | difference | 159.72 | 444.20 | 8299.44 | 6687.26 | 51.96 → 41.87 | 18.68 → 15.05 | 1.24× | 1.16–1.36 |
| remeda | intersection | 225.07 | 500.16 | 9794.62 | 7730.89 | 43.52 → 34.35 | 19.58 → 15.46 | 1.27× | 1.24–1.32 |
| remeda | group_by | 89.00 | 98.91 | 1511.20 | 1571.60 | 16.98 → 17.66 | 15.28 → 15.89 | 0.96× | 0.75–1.14 |
| remeda | count_by | 109.38 | 204.35 | 1984.27 | 1839.84 | 18.14 → 16.82 | 9.71 → 9.00 | 1.08× | 0.98–1.16 |
| remeda | unique_by | 162.18 | 321.64 | 18247.74 | 15253.59 | 112.51 → 94.05 | 56.73 → 47.42 | 1.20× | 1.16–1.27 |
| remeda | sum_by | 51.03 | 91.65 | 1270.73 | 1170.01 | 24.90 → 22.93 | 13.87 → 12.77 | 1.09× | 1.05–1.68 |
| remeda | partition | 107.94 | 101.13 | 2488.64 | 2159.74 | 23.06 → 20.01 | 24.61 → 21.36 | 1.15× | 1.10–1.31 |
| remeda | sort_by | 1541.85 | 1853.88 | 34607.01 | 31437.13 | 22.45 → 20.39 | 18.67 → 16.96 | 1.10× | 0.95–1.27 |
| remeda | deep_equal | 305.49 | 259.24 | 2815.70 | 2742.17 | 9.22 → 8.98 | 10.86 → 10.58 | 1.03× | 0.99–1.06 |
| remeda | clone_deep | 1263.63 | 2689.04 | 5325.64 | 5945.03 | 4.21 → 4.70 | 1.98 → 2.21 | 0.90× | 0.77–1.09 |
| remeda | camel_case | 7915.42 | 5154.41 | 17468.94 | 17568.61 | 2.21 → 2.22 | 3.39 → 3.41 | 0.99× | 0.96–1.02 |
| remeda | kebab_case | 5749.43 | 4770.20 | 16083.17 | 15706.10 | 2.80 → 2.73 | 3.37 → 3.29 | 1.02× | 1.01–1.05 |
| es-toolkit | chunk | 17.22 | 21.47 | 95.84 | 97.66 | 5.56 → 5.67 | 4.46 → 4.55 | 0.98× | 0.97–1.02 |
| es-toolkit | unique | 77.25 | 208.72 | 166.58 | 32.85 | 2.16 → 0.43 | 0.80 → 0.16 | 5.07× | 4.99–5.41 |
| es-toolkit | flatten | 37.47 | 54.83 | 202.64 | 203.46 | 5.41 → 5.43 | 3.70 → 3.71 | 1.00× | 0.95–1.01 |
| es-toolkit | zip | 90.26 | 359.51 | 904.09 | 931.93 | 10.02 → 10.33 | 2.51 → 2.59 | 0.97× | 0.89–0.99 |
| es-toolkit | difference | 48.09 | 102.34 | 148.09 | 40.00 | 3.08 → 0.83 | 1.45 → 0.39 | 3.70× | 3.65–3.78 |
| es-toolkit | intersection | 62.41 | 158.24 | 208.25 | 105.31 | 3.34 → 1.69 | 1.32 → 0.67 | 1.98× | 1.90–2.00 |
| es-toolkit | group_by | 114.79 | 213.91 | 914.76 | 851.98 | 7.97 → 7.42 | 4.28 → 3.98 | 1.07× | 0.99–1.14 |
| es-toolkit | count_by | 68.56 | 160.61 | 692.76 | 632.49 | 10.10 → 9.23 | 4.31 → 3.94 | 1.10× | 0.58–1.20 |
| es-toolkit | unique_by | 22.58 | 46.04 | 664.62 | 612.06 | 29.43 → 27.11 | 14.44 → 13.29 | 1.09× | 1.00–1.09 |
| es-toolkit | sum_by | 7.78 | 9.16 | 273.05 | 212.25 | 35.09 → 27.28 | 29.82 → 23.18 | 1.29× | 1.26–1.57 |
| es-toolkit | partition | 32.92 | 41.93 | 503.05 | 411.38 | 15.28 → 12.49 | 12.00 → 9.81 | 1.22× | 1.20–1.35 |
| es-toolkit | sort_by | 1753.96 | 1943.27 | 33752.99 | 28785.63 | 19.24 → 16.41 | 17.37 → 14.81 | 1.17× | 1.14–1.26 |
| es-toolkit | deep_equal | 356.08 | 679.60 | 8455.54 | 8080.76 | 23.75 → 22.69 | 12.44 → 11.89 | 1.05× | 0.91–1.13 |
| es-toolkit | clone_deep | 308.56 | 549.36 | 8576.03 | 8825.67 | 27.79 → 28.60 | 15.61 → 16.07 | 0.97× | 0.93–1.04 |
| es-toolkit | camel_case | 3963.66 | 1056.70 | 3339.20 | 3130.47 | 0.84 → 0.79 | 3.16 → 2.96 | 1.07× | 1.03–1.08 |
| es-toolkit | kebab_case | 2142.14 | 959.11 | 2740.51 | 2720.68 | 1.28 → 1.27 | 2.86 → 2.84 | 1.01× | 0.98–1.10 |
| **Geomean** |  | 161.20 | 241.41 | 1666.99 | 1400.94 | 10.34 → 8.69 | 6.91 → 5.80 | 1.19× |  |

Rust wins against Bun went from 1/32 to 3/32.

Rust wins against Node went from 2/32 to 4/32.

## CPU time

Each process reports the change in user and system CPU time across the measurement loop divided by the iteration count. This includes engine worker threads. Linux reports in 10 ms ticks.

| Library | Case | Bun | Node | Rust before | Rust after | vs Bun before → after | vs Node before → after | Gain | Range |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| remeda | chunk | 21.07 | 26.17 | 135.73 | 138.50 | 6.44 → 6.57 | 5.19 → 5.29 | 0.98× | 0.97–0.99 |
| remeda | unique | 232.01 | 487.92 | 15820.11 | 12406.64 | 68.19 → 53.47 | 32.42 → 25.43 | 1.28× | 1.23–1.31 |
| remeda | flatten | 22.04 | 111.45 | 86.58 | 92.42 | 3.93 → 4.19 | 0.78 → 0.83 | 0.94× | 0.89–0.96 |
| remeda | zip | 118.92 | 82.70 | 290.74 | 296.39 | 2.44 → 2.49 | 3.52 → 3.58 | 0.98× | 0.73–0.99 |
| remeda | difference | 174.80 | 459.53 | 8356.55 | 6748.88 | 47.81 → 38.61 | 18.19 → 14.69 | 1.24× | 1.15–1.36 |
| remeda | intersection | 251.27 | 522.21 | 9901.32 | 7853.40 | 39.40 → 31.25 | 18.96 → 15.04 | 1.26× | 1.21–1.34 |
| remeda | group_by | 99.97 | 102.56 | 1586.72 | 1582.85 | 15.87 → 15.83 | 15.47 → 15.43 | 1.00× | 0.73–1.16 |
| remeda | count_by | 116.25 | 208.53 | 2010.69 | 1877.35 | 17.30 → 16.15 | 9.64 → 9.00 | 1.07× | 0.99–1.22 |
| remeda | unique_by | 179.06 | 337.34 | 18518.52 | 15515.46 | 103.42 → 86.65 | 54.90 → 45.99 | 1.19× | 1.14–1.27 |
| remeda | sum_by | 59.08 | 93.32 | 1283.15 | 1186.04 | 21.72 → 20.08 | 13.75 → 12.71 | 1.08× | 1.07–1.55 |
| remeda | partition | 126.04 | 102.09 | 2516.78 | 2186.59 | 19.97 → 17.35 | 24.65 → 21.42 | 1.15× | 1.11–1.32 |
| remeda | sort_by | 1571.28 | 1893.08 | 35529.41 | 31562.50 | 22.61 → 20.09 | 18.77 → 16.67 | 1.13× | 0.94–1.45 |
| remeda | deep_equal | 331.94 | 265.07 | 2838.22 | 2754.82 | 8.55 → 8.30 | 10.71 → 10.39 | 1.03× | 0.99–1.09 |
| remeda | clone_deep | 1355.93 | 2983.11 | 5671.08 | 6211.18 | 4.18 → 4.58 | 1.90 → 2.08 | 0.91× | 0.88–1.07 |
| remeda | camel_case | 8490.57 | 5533.81 | 17751.48 | 17602.34 | 2.09 → 2.07 | 3.21 → 3.18 | 1.01× | 0.98–1.02 |
| remeda | kebab_case | 6168.96 | 5089.43 | 16270.27 | 15842.11 | 2.64 → 2.57 | 3.20 → 3.11 | 1.03× | 1.01–1.05 |
| es-toolkit | chunk | 21.60 | 25.37 | 96.62 | 98.62 | 4.47 → 4.57 | 3.81 → 3.89 | 0.98× | 0.97–1.02 |
| es-toolkit | unique | 85.82 | 213.40 | 170.63 | 33.17 | 1.99 → 0.39 | 0.80 → 0.16 | 5.14× | 5.01–5.53 |
| es-toolkit | flatten | 44.24 | 56.75 | 204.07 | 205.22 | 4.61 → 4.64 | 3.60 → 3.62 | 0.99× | 0.96–1.01 |
| es-toolkit | zip | 133.89 | 446.31 | 917.74 | 945.01 | 6.85 → 7.06 | 2.06 → 2.12 | 0.97× | 0.88–0.99 |
| es-toolkit | difference | 55.78 | 114.60 | 149.88 | 40.40 | 2.69 → 0.72 | 1.31 → 0.35 | 3.71× | 3.61–3.81 |
| es-toolkit | intersection | 76.20 | 175.87 | 214.52 | 106.60 | 2.82 → 1.40 | 1.22 → 0.61 | 2.01× | 1.84–2.02 |
| es-toolkit | group_by | 126.36 | 222.47 | 944.29 | 882.61 | 7.47 → 6.98 | 4.24 → 3.97 | 1.07× | 0.96–1.24 |
| es-toolkit | count_by | 70.62 | 163.25 | 733.32 | 686.57 | 10.38 → 9.72 | 4.49 → 4.21 | 1.07× | 0.60–1.24 |
| es-toolkit | unique_by | 22.88 | 48.15 | 669.94 | 615.76 | 29.28 → 26.91 | 13.91 → 12.79 | 1.09× | 1.01–1.09 |
| es-toolkit | sum_by | 8.44 | 9.28 | 275.23 | 212.31 | 32.59 → 25.14 | 29.66 → 22.88 | 1.30× | 1.27–1.78 |
| es-toolkit | partition | 37.87 | 42.66 | 513.52 | 414.14 | 13.56 → 10.94 | 12.04 → 9.71 | 1.24× | 1.22–1.37 |
| es-toolkit | sort_by | 1798.09 | 1996.01 | 33932.58 | 29223.30 | 18.87 → 16.25 | 17.00 → 14.64 | 1.16× | 1.05–1.27 |
| es-toolkit | deep_equal | 416.45 | 701.80 | 8595.99 | 8196.72 | 20.64 → 19.68 | 12.25 → 11.68 | 1.05× | 0.83–1.14 |
| es-toolkit | clone_deep | 400.83 | 604.27 | 8670.52 | 9009.01 | 21.63 → 22.48 | 14.35 → 14.91 | 0.96× | 0.94–1.04 |
| es-toolkit | camel_case | 4555.11 | 1415.62 | 3389.83 | 3151.26 | 0.74 → 0.69 | 2.39 → 2.23 | 1.08× | 1.02–1.08 |
| es-toolkit | kebab_case | 2424.94 | 1045.08 | 2803.74 | 2759.89 | 1.16 → 1.14 | 2.68 → 2.64 | 1.02× | 0.96–1.14 |
| **Geomean** |  | 184.52 | 260.25 | 1696.22 | 1420.53 | 9.19 → 7.70 | 6.52 → 5.46 | 1.19× |  |

Rust wins against Bun went from 1/32 to 3/32.

Rust wins against Node went from 2/32 to 4/32.

## Profile and correctness evidence

I sampled the Rust processes separately using Linux perf at 799 Hz on the user-space CPU clock. These are sample shares for individual cases. A share can rise when total runtime falls.

- Before the change, es-toolkit `unique` spent 26.6% in key equality, 26.6% locating candidate slots and 9.3% hashing members. Afterward the bulk constructor accounts for 90.1% of the shorter run.
- In Remeda `difference`, the two marker-miss checks accounted for 11.8% before. The function uses a counting map and a callback object. The callback change avoids host and prototype probes for own fields when its call slot is the only internal marker. The set constructor does not apply to this case.
- In the optimized Remeda `sort_by`, cloning erased values accounted for 18.7% and dropping them for 12.2%. The generated callback adapters still pass vectors of erased arguments and use dynamic dispatch. In optimized es-toolkit `deep_equal`, 12.2% was in a marker check and 6.4% in aligned allocation. These are CPU samples, not allocation counts.

I also ran a shorter sensitivity check on separate cores with the reference, three intermediate builds and the final compiler in rotation. Five processes per build used 250 ms warmup and 700 ms measurement. Remeda `group_by` had overlapping ranges (1.63–2.09 ms before, 1.58–1.94 ms after). Remeda `flatten` slowed from a median 94 µs to 102 µs. Its emitted function was identical. The cause remains unresolved.

The untimed output check serialized one call per shared case and compared the full nested results, including array and object key order. It used the same inputs as the timing run. The two libraries' erasure and typedness reports were unchanged. The set tests caught a deliberately removed lower-bound check at −70. The property tests caught an empty key colliding with a NUL when the length byte was removed, and a synthetic set size returning 7 instead of 0 when an extra marker was allowed.
