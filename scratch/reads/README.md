Reads through a shared list, map or object: what each copy costs. 28 December 2026.
Base: smelt binary of look-only commit c716bb2b7b. Counts are cachegrind instructions; every variant prints what Node prints.
<program>-b0 is the generated crate, the other variants are edited by hand by tools/hand.py (libraries) and tools/typed.py (orders, depot).
tools/search.py is the exhaustive search of the rule over small programs. Runs: 52384521961 (libraries), 52385971299 (depot), 52386273997 (orders).
tools/search2.py: the same with branches, loops, try/catch, throwing callbacks, await and a captured name rebound (python3 search2.py 5 4, 85 s).
