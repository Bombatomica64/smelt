# Dependency graph of the paper's algorithms

Numbering as in MATHEMATICAL_FOUNDATIONS.md. Solid arrows: "uses". Dashed: "uses only in the analysis".
Shaded classes: `core` = implementable core (ALGORITHM_SPECIFICATIONS.md §G), `galactic` = faithful only with
the paper's constants (impractical), `ref` = substitute with a clearly labelled reference backend.

```mermaid
flowchart TD
  classDef core fill:#d8f0d8,stroke:#2b6b2b;
  classDef galactic fill:#f6d6d0,stroke:#8a2b1a;
  classDef ref fill:#fff1c6,stroke:#8a6d1a;

  LA["A.0 exact linear algebra<br/>Bareiss det, rank, Cramer (§3.4)"]:::core
  CERT["certificates + checkers<br/>(Thm 1 outputs, games, tropical)"]:::core
  SUB["A.1 homogenized slack space C, C^⊥ (§3.3)"]:::core
  SIDE{{"A.2 side oracle<br/>Lean NormalSubspace.Spec"}}:::core
  REFSIDE["reference side backend<br/>exact simplex / FM"]:::ref
  PS["A.3 PricingSide + LabelTest (§3.2, (3.1)-(3.2), Lemma 3.1)"]:::galactic
  T2["B. Thm 2 extremal price search (§6)<br/>markets, recursion, cells"]:::galactic
  ELL["GLS ellipsoid for well-described polyhedra<br/>(market minimizer)"]:::galactic
  T3["A.4 Thm 3 calibration (§4)<br/>cofactor rows, Lemma 4.1 projection"]:::galactic
  T4["A.5 Thm 4 online compression (§5)<br/>dissociated sets, Lemma 5.1"]:::galactic
  PEEL["Lemma 5.3 Peel (LLL simultaneous approx.)"]:::galactic
  FT["Lemma 5.4 Frank–Tardos rounding"]:::galactic
  BLP["bit-polynomial LP on short data<br/>(label tests)"]:::ref
  REC["A.6 circuit recovery (§3.2)"]:::core
  MIX["A.7 feasibility + mixed strict/weak (§3.3)"]:::core
  LP["A.8 Thm 1 SolveLP<br/>strictly complementary pair"]:::core
  LCP["Thm 5 monotone LCP (§7)"]:::galactic
  KTK["KTK bit-polynomial convex QP<br/>(rotated-cone label test (7.3))"]:::ref
  QP["Cor 6 convex QP / AVI (§7)"]:::core
  LOR["Cor 7 Lorentz constraints (§7)"]:::core
  T8["C. Thm 8 contraction approx. (§8)"]:::galactic
  C9["Cor 9 exact PA fixed point (§8.1)"]:::galactic
  P10["Prop 10 real offsets, t → 0+ (§8.2)"]:::galactic
  MDP["D.1 MDP by LP (§9.2)<br/>(+ Q(t) coefficient LPs)"]:::core
  CLIP["D.2 ClippedFixedPoint (9.3)"]:::ref
  G2["D.2 two-player halving loop (§9.3)"]:::core
  BW["Blackwell / Gimbert–Zielonka transfer (§9.1)"]:::core
  T11["Thm 11 games: discounted, mean payoff,<br/>priority/parity, SSG"]:::core
  GREF["game reference backends<br/>strategy iteration / enumeration"]:::ref
  T12["Cor 12 tropical feasibility (§10)"]:::core

  LA --> SUB --> SIDE
  SIDE -.paper.-> PS
  SIDE -.substitute.-> REFSIDE
  REFSIDE --> LA
  PS --> T2
  PS --> T3
  PS --> BLP
  T2 --> ELL
  T3 --> T4
  T3 --> LA
  T4 --> PEEL
  T4 --> LA
  FT --> PEEL
  SIDE --> REC --> MIX --> LP
  LP --> CERT
  LP --> LCP
  LCP --> T2
  LCP --> T3
  LCP --> KTK
  LCP --> QP
  QP --> LOR
  T8 --> T2
  C9 --> T8
  C9 --> LP
  P10 --> C9
  P10 --> FT
  MDP --> LP
  CLIP -.paper.-> P10
  CLIP -.substitute.-> GREF
  G2 --> MDP
  G2 --> CLIP
  BW --> P10
  BW --> MDP
  T11 --> G2
  T11 --> BW
  T11 -.substitute.-> GREF
  T12 --> T11
  GREF --> CERT
  T12 --> CERT
```

## Mapping to implementation modules

Suggested module names (Agents B and C may rename; keep the seams).

| Paper unit | Rust (`smelt-optimization`) | Go (private Go port `lp`, `game`) | Lean module (for cross-reference) |
|---|---|---|---|
| A.0 exact linear algebra | `exact::{rational, matrix, bareiss}` | `lp/exact` | `Elimination/`, `Geometry/Pivot*`, HexBareiss |
| certificates + checkers | `certificate::{lp, game, tropical}` | `lp/cert`, `game/cert` | `Specification.lean` (LP outputs) |
| A.1 subspaces | `lp::subspace` | `lp/subspace` | `NormalSubspace/` |
| A.2 side oracle trait/interface | `lp::side::SideOracle` | `lp.SideOracle` interface | `NormalSubspace/Spec.lean:18` |
| reference side backend | `lp::side::reference_simplex` | `lp/side/reference` | — |
| A.3 PricingSide, label tests | `lp::side::pricing` (research, feature-gated) | `lp/side/pricing` (build tag) | `Geometry/`, `NormalSubspace/Main.lean` |
| B. Thm 2 price search | `pricing::extremal` (research) | `lp/pricing` (research) | `PriceGame/`, `OracleSpec/PriceGame.lean:43` |
| A.4 Thm 3 calibration | `pricing::calibration` (research) | `lp/pricing/calibration` | `Geometry/`, `Recovery/` |
| A.5 Thm 4 compression, Lemmas 5.3–5.4 | `pricing::compression`, `lattice::lll` (research) | `lp/pricing/compression` | `Compression/`, `Lattice/`, `OracleSpec/Compression.lean:122` |
| A.6–A.8 recovery, mixed systems, SolveLP | `lp::{recover, mixed, solve}` | `lp/solve` | `Recovery/`, `PrimalDual/` |
| Thm 5 / Cor 6 / Cor 7 | `qp::{lcp, qp, lorentz}` (LCP labels via reference) | `lp/qp` | — (not formalized) |
| Thm 8 / Cor 9 / Prop 10 | `fixedpoint::{contraction, pa_circuit, offsets}` (research) | `game/fixedpoint` (research) | `Contract/`, `Contraction/` (infrastructure only) |
| D.1 MDP by LP | `game::mdp` | `game/mdp` | — |
| D.2 halving loop, ClippedFixedPoint | `game::two_player` (+ `game::reference`) | `game/twoplayer` (+ `game/reference`) | — |
| Blackwell / parity / reachability encodings | `game::{blackwell, encode}` | `game/encode` | — |
| Cor 12 tropical | `tropical` | `game/tropical` | — |

## Critical path for a working end-to-end pipeline

`A.0 → A.1 → A.2(reference backend) → A.6 → A.7 → A.8 → certificates` gives Theorem 1's exact outputs on the
55 LP vectors. `A.8 → D.1` gives MDP values; `D(reference) → certificates` gives the 22 game vectors;
`D → E` gives the 10 tropical vectors. Nothing on this path depends on the galactic boxes.
