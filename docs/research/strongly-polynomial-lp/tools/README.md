# tools/ (python3 stdlib only; run with `python3 -I`)

| File | Role |
|---|---|
| `refsolve.py` | independent exact reference solvers: LP by Fourier–Motzkin (feasibility, Farkas, rays) + exhaustive primal/dual basis enumeration with a strong-duality assertion + strictly complementary pair via the proof of Theorem 1; games by enumerating all positional strategy pairs with exact Markov-chain evaluation (max-min = min-max asserted) and certificate construction; tropical feasibility via the AGG game (Corollary 12). Exponential time, tiny inputs only. |
| `check_certificates.py` | standalone checkers (no code shared with `refsolve.py`), each < 100 lines. `python3 -I check_certificates.py VECTOR.json [OUTCOME.json]` |
| `gen_vectors.py` | defines all instances, regenerates `../vectors/*.json`, checks each one; `--verify` re-solves and diffs against the stored files without writing |
| `test_checker.py` | planted-defect test: every stored certificate passes with `expect` stripped; every invalidating mutation is rejected |

Reproduce: `python3 -I gen_vectors.py --verify && python3 -I test_checker.py` (about 3 s).
