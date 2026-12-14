# Shared library sweep

This check compares the Rust compiler at `1916bb37e` with the callback key change. It uses the library drivers, which start with erased objects for the record operations. The [end-to-end pipeline](README.md) measures a separate TypeScript caller. Only the es-toolkit `unique_by` case calls a changed function here. Treat small shifts on the other cases as run variation.

Each row shows median process CPU time per operation in microseconds across five rounds. Each round rotated the two Rust executables, Bun standalone and Node on the same inputs, with 250 ms warmup and 650 ms measurement per process. All [640 measurements](sweep.csv) matched their reference checksums. Full output equality was checked separately. Lower ratios are faster.

| Library | Case | Before | After | Bun | Node | Before / Bun | After / Bun | Before / Node | After / Node |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| remeda | chunk | 129.38 | 134.08 | 20.64 | 23.61 | 6.27× | 6.50× | 5.48× | 5.68× |
| remeda | unique | 12,000.00 | 11,403.51 | 199.43 | 444.15 | 60.17× | 57.18× | 27.02× | 25.68× |
| remeda | flatten | 88.08 | 90.28 | 21.71 | 103.47 | 4.06× | 4.16× | 0.85× | 0.87× |
| remeda | zip | 294.78 | 288.29 | 134.75 | 86.28 | 2.19× | 2.14× | 3.42× | 3.34× |
| remeda | difference | 6,372.55 | 6,250.00 | 168.37 | 433.33 | 37.85× | 37.12× | 14.71× | 14.42× |
| remeda | intersection | 7,500.00 | 7,386.36 | 244.60 | 486.53 | 30.66× | 30.20× | 15.42× | 15.18× |
| remeda | group_by | 1,447.66 | 1,400.86 | 95.16 | 100.30 | 15.21× | 14.72× | 14.43× | 13.97× |
| remeda | count_by | 1,737.97 | 1,679.59 | 129.07 | 210.03 | 13.47× | 13.01× | 8.27× | 8.00× |
| remeda | unique_by | 14,255.32 | 13,541.67 | 161.81 | 302.62 | 88.10× | 83.69× | 47.11× | 44.75× |
| remeda | sum_by | 1,107.33 | 1,085.14 | 53.50 | 91.54 | 20.70× | 20.28× | 12.10× | 11.85× |
| remeda | partition | 2,159.47 | 2,037.62 | 105.19 | 96.49 | 20.53× | 19.37× | 22.38× | 21.12× |
| remeda | sort_by | 29,545.45 | 28,260.87 | 1,503.42 | 1,808.22 | 19.65× | 18.80× | 16.34× | 15.63× |
| remeda | deep_equal | 2,631.58 | 2,742.62 | 308.56 | 243.99 | 8.53× | 8.89× | 10.79× | 11.24× |
| remeda | clone_deep | 6,310.68 | 6,250.00 | 1,348.09 | 2,811.24 | 4.68× | 4.64× | 2.24× | 2.22× |
| remeda | camel_case | 16,500.00 | 16,500.00 | 7,113.40 | 5,153.85 | 2.32× | 2.32× | 3.20× | 3.20× |
| remeda | kebab_case | 15,000.00 | 14,888.89 | 5,230.77 | 4,892.09 | 2.87× | 2.85× | 3.07× | 3.04× |
| es-toolkit | chunk | 98.19 | 100.15 | 22.51 | 23.89 | 4.36× | 4.45× | 4.11× | 4.19× |
| es-toolkit | unique | 33.18 | 33.03 | 79.94 | 212.03 | 0.42× | 0.41× | 0.16× | 0.16× |
| es-toolkit | flatten | 194.32 | 193.45 | 37.70 | 52.41 | 5.15× | 5.13× | 3.71× | 3.69× |
| es-toolkit | zip | 886.77 | 860.93 | 112.73 | 411.76 | 7.87× | 7.64× | 2.15× | 2.09× |
| es-toolkit | difference | 38.42 | 37.43 | 48.64 | 151.90 | 0.79× | 0.77× | 0.25× | 0.25× |
| es-toolkit | intersection | 93.26 | 92.45 | 59.35 | 246.27 | 1.57× | 1.56× | 0.38× | 0.38× |
| es-toolkit | group_by | 788.83 | 764.71 | 107.73 | 210.53 | 7.32× | 7.10× | 3.75× | 3.63× |
| es-toolkit | count_by | 605.21 | 571.18 | 65.89 | 155.43 | 9.18× | 8.67× | 3.89× | 3.67× |
| es-toolkit | unique_by | 567.19 | 575.22 | 21.71 | 50.72 | 26.13× | 26.50× | 11.18× | 11.34× |
| es-toolkit | sum_by | 209.34 | 211.38 | 8.21 | 8.81 | 25.51× | 25.76× | 23.76× | 23.99× |
| es-toolkit | partition | 401.98 | 418.28 | 36.28 | 45.08 | 11.08× | 11.53× | 8.92× | 9.28× |
| es-toolkit | sort_by | 30,454.55 | 29,545.45 | 1,969.70 | 2,313.17 | 15.46× | 15.00× | 13.17× | 12.77× |
| es-toolkit | deep_equal | 7,764.71 | 7,857.14 | 377.88 | 679.71 | 20.55× | 20.79× | 11.42× | 11.56× |
| es-toolkit | clone_deep | 7,951.81 | 8,227.85 | 363.64 | 566.52 | 21.87× | 22.63× | 14.04× | 14.52× |
| es-toolkit | camel_case | 3,051.64 | 3,037.38 | 3,756.35 | 1,276.98 | 0.81× | 0.81× | 2.39× | 2.38× |
| es-toolkit | kebab_case | 2,569.17 | 2,559.06 | 1,977.08 | 956.52 | 1.30× | 1.29× | 2.69× | 2.68× |
| **Geomean** |  | 1,346.26 | 1,332.19 | 170.55 | 254.98 | 7.89× | 7.81× | 5.28× | 5.22× |
