# Application regressions

See [#702's first measurements](https://github.com/Bombatomica64/smelt/issues/702#issuecomment-8149037941).
Full CI checks the current Smelt scripts and three public checkouts at the
commits in [targets.json](targets.json). The private dashboard uses the same
runner locally. It needs a checkout containing the pinned commit. Keep its
source, installation and logs private.

Run from the Smelt root with a built CLI, Cargo, Git and npm. Use Node 24 for
Labeler and Changesets and Node 26 for RSSHub (see the tool pins in
[libraries.json](../libraries.json)). The runner works in a fresh temporary
directory for each application. Set TMPDIR to a disk-backed scratch directory
on machines with a memory-backed temporary filesystem.

```sh
python3 scripts/application_regressions.py smelt
python3 scripts/application_regressions.py labeler
python3 scripts/application_regressions.py changesets
python3 scripts/application_regressions.py rsshub
python3 scripts/application_regressions.py dashboard --dashboard /path/to/private/checkout
```

Pass `--smelt PATH` to use another binary. Setup installs locked dependencies
and runs upstream build tools. Labeler must pass its own TypeScript check.
The Changesets workspace and RSSHub route registry must build.

Each entry point runs independently with normal type checking. For example,
the release planner is probed even if the CLI cannot resolve a dynamic import.
[baseline.json](baseline.json) records checker codes and the separate counts
by blocker shape from the recoverable lowering scan. One unresolved import can
hide many more failures. Counts describe visible diagnostics, not the fraction
of an application supported.

The dashboard probe checks its imported modules separately as well. A module
can finish initialization while some function bodies still need argument
types from callers. If a different module fails first, those deferred errors
can disappear from the main entry point's report. Compare each entry on its
own because the reports overlap.

A changed result fails CI. Compare the printed actual and expected records,
explain the change and pin verified improvements in the same PR. Check that
a drop reflects newly supported code and that the same modules are reached.
A newly emitted crate must build with Cargo before it can be recorded as
`{"compiled": true}`. Add a behavior check for the reached operation before
claiming application support. The runner never executes newly emitted servers
or actions automatically.

The [Changesets driver](skip.ts) calls the upstream package-selection helper.
Both Node and the generated executable must give the five expected answers.
Typedness must report concrete values, reads and calls with zero erasures.

Both Python CI tools must compile. Their executables run against the same inputs
as CPython. Package selection uses this checkout's Cargo metadata and covers
affected packages, a workspace-wide change and an ignored change. The ranking
command compares two saved traces. The help and four lines the parser
refuses run too. The gate requires the same exit status, stdout, stderr and
output files, including appended GitHub outputs.
