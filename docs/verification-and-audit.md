# Verification contracts and audit evidence

Read this before correcting an expectation, adding or correcting a general lowering rule,
running or answering an audit, or doing optimization work.

## Verification contracts and generated output

Treat expected source behavior and type preservation as requirements independent of the
implementation. Never make a fix pass by weakening assertions, deleting coverage,
broadening erasure classifications, or relaxing a baseline. If an expectation is wrong,
document the old and new requirement, the source-language evidence, and why the correction
preserves the intended guarantee. Baseline updates follow
`blocker-logs/README.md`.

Fix lowering, emission, or runtime helpers at their source. Edits to generated Rust may be
used to investigate a failure, but are not a durable fix. When a change affects committed
generated artifacts, regenerate the affected artifacts and verify that they match the
committed output. Preserve unchanged file mtimes; use temporary output for comparisons
where appropriate. Validate the final tree being committed, and rerun affected checks if it
changes afterward.

For a new or corrected general lowering rule, state both its behavioral and
type-preservation requirements. Use valid source examples and compare source-runtime
behavior with generated Rust where practical; also check the emitted concrete or generic
types. Successful compilation alone does not establish either requirement.

For high-risk lowering rules or suspected coverage gaps, temporarily introduce a plausible
defect and verify that the relevant check fails. Examples include dropping a namespace
qualifier, erasing a generic parameter, or breaking a union-narrowing branch. Restore the
implementation before committing. Record which defect the check detects; a passing suite
alone does not demonstrate that it would catch that defect.

Random TypeScript programs are held to Node by
`crates/smelt-codegen-rust/tests/random_programs`: each seed draws a well-typed program, and a
difference is shrunk and traced to the MIR pass whose change caused it
(`smelt_mir::opt::try_optimize_limited` stops the passes after a number of changes). Seeds
0..128 run on every pull request, 1000..3048 in full mode. To judge a new optimization or a
fixed one, break it on purpose and check that some seed fails and names it. A fault that is
not fixed at once goes in `known.rs` with its smallest program and a rule in `render.rs` that
keeps its shape out; whoever fixes the fault removes both, which `known_faults_still_fail`
asks for.

A shape is worth its time when a defect needs it. Before adding one, plant the defect it is for and compare the
generated Rust of a few hundred seeds with and without it: no difference says that the shape is not drawn, a
difference without a failing seed that nothing depends on it. An element that is held shows the second: only a
write through **another name** of the list reaches it, because a list that a closure captures lends no element.

Corpus generation byte-identity is checked by CI on every pull request, labelled or not: the
`corpus-gen` jobs of `.github/workflows/ci.yml` regenerate each library corpus (remeda,
radash, ts-pattern, date-fns, hono, es-toolkit) with the change's `smelt`, transpile only,
and compare it file by file with the output main's CI uploaded for the change's base
(`scripts/ci_corpus.py`). `corpus-identity` lists the corpora and files that differ in the
job summary and a pull request comment, and fails when one differs and the pull request
lacks the `run-regressions` label or a green full run on the same commit, so a change to generated output cannot merge without the
corpus compile-and-run jobs. There is nothing to repeat locally; when main has no output to
compare with yet (its run on the base is still going), the check reports `skipped`.

## Audit evidence

Review behavioral equivalence, type preservation, and weakened checks or stale generated
output as separate questions. Include shared lowering and runtime helpers, not only the
changed call sites. When running repeated independent audits, give each auditor a fresh
context with the requirements and relevant artifacts, and require concrete evidence for
findings.

Prioritize findings reproducible through accepted TypeScript or Python source or a
supported public API. For an internal-state finding, establish how a caller can reach that
state; record unreachable states separately rather than treating them as demonstrated
source-level failures. This does not replace frontend validation or rejection tests.

When changing allocation, copying, recursion, size arithmetic, or runtime adapters, check
resource behavior with representative and boundary inputs as well as returned values. For
optimization work, define the benchmark and acceptance criteria before changing the
implementation; accept improvements only while behavioral and type-preservation checks
still pass.

To find where a program's types are lost, and what a change did to the causes, trace it with
`typedness-report --erasure-origins` ([erasure-origins.md](erasure-origins.md)); it explains the counts and gates
nothing.

Report exactly what the evidence establishes and what remains unchecked. Tests cover their
exercised cases; proofs cover their stated properties under their assumptions. Neither a
clean audit round nor successful compilation establishes complete correctness. Formal
verification must review the specification and proof statements themselves,
including assumptions about compilation and runtime behavior. `docs/antt-proofs.md` says what is
proved today, what stays trusted, and which changes come with a proof.
