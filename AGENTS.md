if i need to tell you something multiple time put it here

## Project scope (north star)
The guiding question for every design decision: **what if a team of engineers was rewriting this
TypeScript/Python codebase in Rust by hand?** That is the bar the output is judged against, not "does it run".
They give each value the most precise type the source supports: concrete struct/enum first, then generic
`T: Trait` when genuinely polymorphic, then `dyn Trait` for dynamic dispatch, a tagged runtime value only at
a real dynamic boundary. They would also refuse to merge a rule that only fires for one library's spelling.

## Build and check
`scripts/check.sh` is the tight loop (`--ts` on TypeScript-only work); `scripts/check.sh --full` before a
commit. Build and run with `corgi`, not `cargo`. At most two concurrent Cargo builds across the session and
its subagents. For runtime-compatibility failures, start from `skills/smelt-debug-workflow/SKILL.md`.

## Code rules
- A codegen feature grown too large uses a well-known Rust library over custom machinery.
- Finish the active feature phase before broad division refactors (unless a small split is low-risk and
  directly curbs current-file growth), then do a deliberate architecture pass once the phase stabilizes.
- Frontend validation boundaries: where `tsc`/Python checks reject invalid source first, HIR/MIR may share
  representations (Map and Record sharing Dict); do not block useful mappings because source spelling is
  erased internally. Keep frontend checks/tests for shapes Smelt can cheaply validate itself.
- Fix [`deslop-please`](https://github.com/deterministic-machines/deslop-please) findings from first
  principles (which layer owns this? why does the field exist at all?), never by moves that hide them, and
  show the user the before and after structure. A finding left on purpose goes in `.deslop-please.allow`
  with its reason.

## Type lowering
- WE DO NOT DO SPECIAL CASES FOR CODE, everything must lower through general rules, except test functions.
- Qualified type references preserve or resolve the full alias path, never `Namespace.Member` → `Class(Member)`.
- `null` and `undefined`: `docs/null-and-undefined.md`.

## SmeltUnknown boundaries
- `SmeltUnknown` is never the default internal ABI for a value with useful static shape. Order: concrete types,
  scoped generics/type parameters, downstream specialization; tagged `SmeltUnknown` only at real dynamic
  boundaries (source `unknown`, erased interop, JSON/plugin values, runtime-narrowed values).
- A TS `unknown` that is only type-level plumbing: preserve or recover the concrete/generic shape.
- New conversions are explicit boundary adapters (`IntoSmeltUnknown`, checked casts, guards). Never use
  `SmeltUnknown` merely to make generated Rust compile, reconcile union arms, bypass missing flow narrowing,
  or avoid typed adapters.

## SmeltUnknown enforcement
Goal: `docs/zero-avoidable-erasure.md`.
Before introducing or expanding `SmeltUnknown`: document the genuine dynamic boundary in a comment, add a
regression test proving concrete types, unions, or scoped generics cannot represent it, and report any net
increase. An avoidable fall re-snapshots in the same commit (`blocker-logs/smelt-unknown-report.md`).

## Typedness ratchet
A program that became more typed is re-snapshotted in the same commit (`blocker-logs/typedness-report.md`).

## Verification contracts
Read `docs/verification-and-audit.md` before correcting an expectation, adding a general lowering rule,
auditing, changing allocation/copying/recursion/size arithmetic/runtime adapters, or optimizing.
- Never make a fix pass by weakening assertions, deleting coverage, or broadening erasure classifications.
- A general lowering rule states its behavioral and type-preservation requirements, checked on valid source
  (runtime behavior and emitted types); compilation proves neither. High-risk rule: plant a defect, see the
  check fail, restore, record it.
- Report exactly what the evidence establishes and what remains unchecked.

## git
After each feature, push a commit with the changes and a clear description of what was implemented.
git status should be as clean as possible.

## NEVERS
NEVER reject a feature without asking me first, it doesn't matter how hard it is
