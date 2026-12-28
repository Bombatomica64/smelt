# The four benchmark programs

`bash scratch/bench/gen.sh <smelt> <clones> <app|es-toolkit|hono|remeda> <out>` generates one. Put the crate in
`scratch/clones/<program>-<variant>/{Cargo.toml,src}`, name the variants in `{..}` of
`.github/workflows/scratch-clones.yml` and push: the job log prints `RESULT <program>-<variant>.exe <instructions>`.

| Variant | What it is |
| --- | --- |
| `r1` | #991 as it is (`1fa831a41f`) |
| `l5`, `l7` | two states of `scratch/look-only`; `l7` is the later one |
| `b5`, `b7` | the same two states of `scratch/borrow-move-copy` |
| `l5path` | `l5` with every copy of a path of a name (`a.b.c.clone()`) made twice, one dropped |
| `l5cell` | the same for every copy read behind a handle or out of an element (`x.0.borrow().f.clone()`, `xs.borrow()[i].clone()`) |

`l5cell - l5` is what those copies cost: a ceiling for the gain. The sites come from a script and not from reading:
`python3 -I scratch/bench/dbl.py scratch/clones/<p>-l5 scratch/clones/<p>-l5cell cell`. It classifies the text in front of
`.clone()`, leaves the runtime out (`fn main()` of `main.rs` onwards is the program), and writes the list to
`<out>.json`. `path` is the other class.

`prof.py` and `cls.py` count how often each copy runs. `hand/hand_<program>.py` are the edits that took the hottest copies
out by hand, against an older generated text: a model, they do not apply as they are. They have paths of my scratch folder.
