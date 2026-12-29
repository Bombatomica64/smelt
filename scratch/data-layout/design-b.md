# B: a union of string literals as a Rust enum. Design page, 29 Dec 2026

`type Mode = "fast" | "slow"` becomes `enum Mode { Fast, Slow }` (`Copy`, one byte) where only its texts can get in. Everywhere else it stays a string, exactly as today. No code is written yet.

## 1. Where the literals are kept
HIR lowers `"a" | "b"` to `Type::String`; about 510 places in the TypeScript frontend and 295 in codegen match that type. So:
- **HIR and all MIR passes keep `String`.** Each declared slot (local, parameter, result, field, global) gets a side note: its literal set, by path into the type (itself, list element, map key, map value). It extends `TypeDecodeFacts`, which already reads these sets for JSON but only one level deep.
- **The fact is computed once, on settled MIR** (`smelt-mir`, new `variants` module). `SettledProgram` then gives the sound slots a type `Variants(set)`, before `RepresentationPlan::decide`. The plan holds the choice and the emitter only spells it.
- One enum per set of texts, not per alias, so `Mode` and an inline `"fast" | "slow"` are one Rust type. A named alias gives the name.

## 2. The rule, per slot
A slot is an enum when every value that can be in it is a text of its set.

| What makes or writes it | Answer |
| --- | --- |
| literal of the set | sound |
| read of another slot | sound if that slot is, and its set is a subset |
| `JSON.parse` at a type | sound only at properties whose literals the decoder already checks; deeper ones stay text |
| plain `string`, computed text, cast (`s as Mode`) | text |
| write of a wider type, or through `any` | text |
| defaults Smelt makes up: `""` in a list gap, an unset field | text |
| read past the end, unchecked index | the read is `Option`/throws as today, the list itself is unaffected |
| ambient `declare`, result of a library or host call | text |
| parameter or result of an exported function | sound at the border: Rust callers must pass the enum (Lorenzo's decision) |
| function called through a value, interface or subclass | every possible target's slots join; unknown target: text |

It is a greatest fixed point: start from "all noted slots are enums", remove what the table spoils, repeat along the reads. A text tested against the set counts as sound too (section 10).

## 3. At which other slots the storage may be seen
A list, map or record is one object under several names. A write under any name counts for all.
- **Records:** the field belongs to the record that declares it. Seen through a wider type that only reads, the view turns the enum into text at the read. A write through that type spoils the field.
- **Lists and maps:** all names of one container must agree. If one is a plain `string[]`, all are text, also when that name only reads. The proof would allow more; this keeps one Rust type per container.

**One function, two callers.** I propose `smelt_mir::seen_at(mir) -> SeenAt`, answering "the slots and types this storage may be seen at, and whether each writes". Core's links ask it which views to link; this rule asks it which writes count.

## 4. What is reused
- `stray_properties`: `property_writes`, `views_of`, `stated_views` are the record half of `seen_at`. Today they compare types, and `String` equals a literal set there, so the comparison becomes a parameter.
- `record_storage::shared_values`: dictionaries that are names of one object.
- `wide_stores::stores_through_a_wider_name` (Python): becomes a question to `seen_at`. Core found it walks the program from five places, so this removes walks.
- `sharing/uses.rs`: what each operation holds on to.
- `opt/plain_text/definitions.rs`: already collects what defines each variable (`Slot`, `Made`). I extend it with fields and elements instead of writing a second collector.
- `structural_views` stays in codegen. It keeps deciding how a view is written, not which exist.

## 5. A text that is not an arm, from untyped code
It is kept **in the slot itself, as text**. If untyped code can reach the slot, the slot is not an enum, so reads give what Node gives and no storage beside the object is needed. The 24 Dec rule (a use that needs the arm throws a catchable `TypeError`) then has no case in this PR: no typed use needs an arm of a text slot. An untyped *read* of an enum gives its text and spoils nothing.

## 6. The enum writer
Separate module in codegen: name + arms (each with or without a value) in, Rust `enum` with derives out. It knows nothing about literals. Recursive aliases (#717) call it with arms that hold values and may be boxed. The text side (`text()`, erasure, JSON, map keys in Node's order) is a second, small module only this rule uses.

## 7. Gain, size, cost
Hand-written versions, both with shared literals and reads by reference, so only the enum differs:

| Program | Instructions | CPU time |
| --- | --- | --- |
| depot | 725.5M → 531.8M (-27%) | 205 → 192 ms (-6%) |
| orders | 534.7M → 398.3M (-26%) | 51.2 → 38.8 ms (-24%) |

Memory does not change (literals are already shared). `orders` also drops one text test by matching the event's arm, so a little of its gain is not this rule. Treat the figures as the ceiling: the compiler's output still copies more than the hand version.

**Lines, a guess before writing:** about 1,900 of compiler code (notes in HIR and frontend 250, `seen_at` and the fact 700, codegen 750, writer 200), plus proof and tests. `wide_stores` (97 lines) should go.

**A program that gains nothing:** with no literal union noted, the fact returns before any walk and the output is byte-identical. With unions that all stay text, it costs one walk at compile time and the output is again identical.

## 8. Proof and tests
`Variants.antt` is checked with no holes: a slot answered "enum" only ever holds texts of its set, for any run-time data; `===`, `switch` and keys agree with the text. It moves to `proofs/` with shared cases run by both the proof and the Rust rule. It allows read-only plain names of a container; the rule here is stricter, so it stays covered. Tests against Node: one program per row of sections 2 and 10, plus planted defects. One of each is for a generic body that returns an unchecked value as `T`: the program gives a text that is no arm, and the planted defect treats every `T` as passed through.

## 9. Questions
Answered 29 Dec: `seen_at` is mine to write, Core switches its callers later. "Name + arms" is enough for the writer once it also takes the enum's type parameters and, per arm, whether its value is boxed.

## 10. Added after the review, 29 Dec

**Base.** Built on `feat/714-typed-dict`. The notes, the writer and the proof start now; `seen_at` goes on Core's final head, as a commit of its own.

**`seen_at`, with Core's four needs.** Each answer is (slot, type, what is written). What is written: the key (`PropertyKey`: field, literal, computed = every property) and the type of the value, or unknown. A write known to fit is reported as such and counts for neither caller.
1. Slots without a static type are listed as a type the storage is seen at.
2. Calls whose target is not known read their arguments at the parameters' types: a method called by name, a class operator, a function type with an untyped parameter.
3. The type can be a class for a dictionary (`TypedDict`).
4. Not known = seen and written.

**When it is asked.** It is a plain function of the MIR it is given; no answer outlives that MIR.
- During lowering, `shown_values` and `list_checks` each ask at their own place, as today.
- After the optimizer, `SettledProgram` asks once and keeps it. `classify`, `vec_list_locals`, `runtime_demand` and the enum rule read that one.

So five walks become three, and generated code does not change.

**Which is an enum**

| Type | Answer |
| --- | --- |
| `T` given `Mode`, `T` a Rust generic, and every value the body gives at `T` came in at `T` | the instance's enum: what comes out went in. Containers of `T` follow their names (section 3) |
| the same, but the body hands on an unchecked value as `T`: `value as T`, `JSON.parse(..) as T`, an `any` or `unknown` returned or stored as `T` | text, for every slot that value reaches, at every call. The rule reads the generic body once with `T` as a slot type: a definition at `T` that is not itself a read at `T` is a cast. This includes calls to other generics, so it follows the same fixed point |
| the same, `T` erased | text: it passes through an untyped slot |
| `T extends Mode` | text: the body may compare and return literals at `T` |
| `keyof X` | enum if the keys are known names; `Object.keys(x) as (keyof X)[]` is a cast, so text |
| `Record<Mode, X>` | the keys stay text (an object's keys are strings to `Object.keys`, `in` and untyped code); an enum used as key gives its text. `Map<Mode, X>` keys can be enums |
| template literal type | text, also when the checker could list its texts |
| `"a" \| "b" \| null` / `undefined` | `Option<enum>` |
| `"a" \| number`, `boolean \| "auto"` | the union as today, its text arm stays text |
| one text, `kind: "circle"` | the same rule, no exception: an enum of one arm takes no bytes, so the field disappears from the struct |
| `shape.kind` on the union | the enum of all arms' texts, made by a `match` on the arm held. This is the conversion any smaller set needs to go into a larger one |

Containers are not converted: their sets must be equal, not only included.

**Python `Literal["a", "b"]`.** In this PR, as the last commit. The notes and the rule are shared; missing today are the note in `literal_annotation` and the text side for `PyStr`.

**How often each reason is the only one.** Counted with a script over the TypeScript checker (`scratch/data-layout/census/`). It is an approximation of the rule: writes through `any` or a wider type and plain names of a container are **not** counted, so the real number of text slots will be higher. Sets of two or more texts:

| Program | Slots | Text | only a test | only a cast | Exported | Exported, text |
| --- | --- | --- | --- | --- | --- | --- |
| hono | 113 | 13 | 1 | 4 | 70 | 8 |
| date-fns | 270 | 13 | 0 | 10 | 190 | 1 |
| es-toolkit, radash, remeda | 9 | 0 | 0 | 0 | 5 | 0 |
| RSSHub | 321 | 59 | 10 | 20 | 55 | 12 |
| changesets, labeler | 37 | 5 | 0 | 0 | 22 | 3 |
| depot, orders | 5 | 0 | 0 | 0 | 4 | 0 |

- **Test (`if (s === "fast" || s === "slow") return s`): in this PR.** Rare in libraries, but 10 of the 59 in RSSHub, the largest application, and four of those are exported. The tested text becomes the arm there if every path to the read passed a test with a text of the set and nothing wrote `s` since. The proof gets this as a fourth way to make a value.
- **Cast (`s as Mode`): stays text.** It checks nothing, so making it an arm would throw where Node goes on.

**Exported slots that end as text.** 9 of 265 in the libraries by the script. The compiler gives the real list, with the reason and the place that caused it, and it comes with the PR.

**In the PR:** compiler lines, Hono's compile time before and after, and depot and orders from the compiler's own output.
