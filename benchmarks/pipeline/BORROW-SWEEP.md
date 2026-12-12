# Shared library sweep

This compares Rust at `fa13894db` with borrowed row traversal and last-use map values. The shared drivers use erased objects for record operations. The [generated TypeScript caller](BORROW.md) measures concrete records separately. Most functions emit the same Rust in both builds. Small timing changes in those cases reflect run variation.

Each row shows median process CPU time per operation in microseconds across [five rounds](borrow-sweep.csv). Each round rotated the two Rust executables, Bun standalone and Node on the same inputs, with 250 ms warmup and 650 ms measurement per process. All 640 checksums matched. Full output equality was checked separately. Lower ratios are faster.

The biggest change among the directly affected es-toolkit cases is
`unique_by`, which used 21% less CPU time per call (603 to 479 µs).
The typed control sped up 1.75×. The shared-suite geomean moved by 1.7%,
within the variation seen on unchanged functions. Rust won three cases
against Bun and four against Node with either compiler.

| Library | Case | Before | After | Bun | Node | Before / Bun | After / Bun | Before / Node | After / Node |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| remeda | chunk | 132.76 | 135.42 | 21.94 | 24.06 | 6.05× | 6.17× | 5.52× | 5.63× |
| remeda | unique | 12,692.31 | 11,785.71 | 218.08 | 450.82 | 58.20× | 54.04× | 28.15× | 26.14× |
| remeda | flatten | 86.02 | 85.84 | 21.44 | 109.45 | 4.01× | 4.00× | 0.79× | 0.78× |
| remeda | zip | 286.22 | 281.39 | 121.65 | 84.45 | 2.35× | 2.31× | 3.39× | 3.33× |
| remeda | difference | 6,190.48 | 6,285.71 | 170.43 | 424.40 | 36.32× | 36.88× | 14.59× | 14.81× |
| remeda | intersection | 7,415.73 | 7,252.75 | 216.85 | 477.94 | 34.20× | 33.45× | 15.52× | 15.17× |
| remeda | group_by | 1,351.35 | 1,362.68 | 91.13 | 109.43 | 14.83× | 14.95× | 12.35× | 12.45× |
| remeda | count_by | 1,679.59 | 1,658.16 | 102.41 | 224.83 | 16.40× | 16.19× | 7.47× | 7.38× |
| remeda | unique_by | 14,347.83 | 14,042.55 | 169.08 | 307.77 | 84.86× | 83.05× | 46.62× | 45.63× |
| remeda | sum_by | 1,065.57 | 1,017.21 | 59.12 | 92.19 | 18.02× | 17.21× | 11.56× | 11.03× |
| remeda | partition | 2,056.96 | 2,096.77 | 109.20 | 102.28 | 18.84× | 19.20× | 20.11× | 20.50× |
| remeda | sort_by | 28,260.87 | 27,500.00 | 1,496.60 | 1,756.76 | 18.88× | 18.38× | 16.09× | 15.65× |
| remeda | deep_equal | 2,559.06 | 2,600.00 | 326.99 | 241.94 | 7.83× | 7.95× | 10.58× | 10.75× |
| remeda | clone_deep | 5,284.55 | 5,689.66 | 1,338.58 | 2,887.93 | 3.95× | 4.25× | 1.83× | 1.97× |
| remeda | camel_case | 16,666.67 | 16,500.00 | 6,969.70 | 5,317.46 | 2.39× | 2.37× | 3.13× | 3.10× |
| remeda | kebab_case | 15,000.00 | 15,227.27 | 5,190.84 | 4,927.54 | 2.89× | 2.93× | 3.04× | 3.09× |
| es-toolkit | chunk | 92.89 | 95.10 | 21.52 | 24.21 | 4.32× | 4.42× | 3.84× | 3.93× |
| es-toolkit | unique | 31.96 | 31.77 | 76.16 | 203.12 | 0.42× | 0.42× | 0.16× | 0.16× |
| es-toolkit | flatten | 190.20 | 190.34 | 38.08 | 52.71 | 5.00× | 5.00× | 3.61× | 3.61× |
| es-toolkit | zip | 885.56 | 867.82 | 116.28 | 431.35 | 7.62× | 7.46× | 2.05× | 2.01× |
| es-toolkit | difference | 37.37 | 37.06 | 48.39 | 140.88 | 0.77× | 0.77× | 0.27× | 0.26× |
| es-toolkit | intersection | 93.75 | 93.50 | 61.88 | 207.80 | 1.51× | 1.51× | 0.45× | 0.45× |
| es-toolkit | group_by | 795.59 | 745.41 | 100.53 | 208.07 | 7.91× | 7.41× | 3.82× | 3.58× |
| es-toolkit | count_by | 564.24 | 535.42 | 64.90 | 152.35 | 8.69× | 8.25× | 3.70× | 3.51× |
| es-toolkit | unique_by | 602.97 | 478.65 | 22.10 | 45.45 | 27.28× | 21.66× | 13.27× | 10.53× |
| es-toolkit | sum_by | 199.39 | 194.90 | 7.71 | 8.72 | 25.87× | 25.29× | 22.87× | 22.35× |
| es-toolkit | partition | 386.22 | 383.48 | 35.84 | 41.21 | 10.77× | 10.70× | 9.37× | 9.31× |
| es-toolkit | sort_by | 26,400.00 | 26,800.00 | 1,666.67 | 1,841.36 | 15.84× | 16.08× | 14.34× | 14.55× |
| es-toolkit | deep_equal | 7,831.33 | 7,558.14 | 347.57 | 644.53 | 22.53× | 21.75× | 12.15× | 11.73× |
| es-toolkit | clone_deep | 7,831.33 | 7,500.00 | 359.53 | 536.86 | 21.78× | 20.86× | 14.59× | 13.97× |
| es-toolkit | camel_case | 3,009.26 | 3,023.26 | 3,504.67 | 1,252.24 | 0.86× | 0.86× | 2.40× | 2.41× |
| es-toolkit | kebab_case | 2,642.28 | 2,529.18 | 1,971.83 | 1,021.34 | 1.34× | 1.28× | 2.59× | 2.48× |
| **Geomean** |  | 1,313.12 | 1,290.33 | 167.18 | 251.36 | 7.85× | 7.72× | 5.22× | 5.13× |

## Rust-only controls

These controls are excluded from the geomean. Each time is the median CPU cost in microseconds per operation over five rounds. All 60 checksums matched.

| Case | Before | After | Speedup |
| --- | ---: | ---: | ---: |
| chunk_typed | 30.35 | 30.69 | 0.99× |
| count_by_typed | 848.56 | 812.50 | 1.04× |
| partition_typed | 32.34 | 28.75 | 1.13× |
| sum_by_typed | 24.33 | 24.36 | 1.00× |
| unique_by_typed | 460.34 | 262.94 | 1.75× |
| unique_typed | 25.72 | 25.41 | 1.01× |
