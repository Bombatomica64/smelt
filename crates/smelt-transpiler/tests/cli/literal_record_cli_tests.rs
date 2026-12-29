//! Which unannotated object literals become record structs, end to end
//! against Node.
//!
//! An unannotated object literal lowers to a record struct when every use of
//! its binding keeps the value typed or hands it to a slot that shares it
//! (`smelt-frontend-ts/src/lowering/literal_record_uses.rs`). Each fixture
//! under `tests/fixtures/literal-records/` is one family of uses:
//!
//! - `identity-stays-a-map` (the name is historical): a literal compared
//!   with `===`, or handed to `Set.add`/`has`, `push`/`indexOf` or an
//!   `unknown` parameter, is a struct and keeps its identity there; one
//!   aliased at an annotated binding keeps the map;
//! - `keys-stay-a-map`: computed keys (a WRITE through one is what a struct
//!   gets wrong), `in`, `for..in`, a spread, integer-like keys keep the map;
//! - `passed-or-stored-stays-a-map`: a literal passed to callees typed
//!   `Record<string, unknown>`, `any` or a type parameter is a struct (the
//!   callee writes the caller's object, and a rebuilt value keeps the callee's
//!   key order); one stored in a container, returned, or with a record-valued
//!   property replaced keeps the map;
//! - `identity-through-record-slots`: the literal is one object at every
//!   declared record type it lands in: passed to a mutating callee, stored in
//!   an annotated array, returned, aliased through two interfaces, seen
//!   through a subset interface, given and stripped of an optional property,
//!   holding a nested literal, kept a dictionary and handed to a record; an
//!   annotated record passed to another interface likewise; a spread copy
//!   stays independent;
//! - `passed-to-another-record-type`: a literal passed to a parameter of
//!   another record type takes that type when it declares exactly the
//!   literal's properties (optional ones after them allowed), is a struct
//!   when the two record types share (the parameter holds a view of it,
//!   `smelt-codegen-rust/src/structural_views.rs`), and keeps the map when
//!   neither holds (a property at a wider type);
//! - `methods-take-the-struct`: a literal holding functions spelled in place
//!   (methods, `function` values, arrows) is a struct whose fields hold those
//!   closures: called, read off and compared, iterated in an array, handed to
//!   an interface declaring exactly its members, and a method reading its own
//!   `this` is bound to the record (`expr::bound_methods`);
//! - `bound-methods-keep-their-object`: the documented divergence of a bound
//!   method (decision A1): detached, or copied by a spread, it keeps the
//!   object it was built in. Its `expected.stdout` is the generated program's
//!   output and `node.stdout` Node's, both pinned;
//! - `stored-at-another-record-type-stays-a-map`: a literal stored in or
//!   returned at a slot of a record type it does not share with, or whose
//!   record-valued property is replaced by a class instance, keeps the map.
//!
//! Two requirements are checked on each, separately:
//!
//! - **behavior**: the generated program prints `expected.stdout`, and
//!   `expected.stdout` is what Node prints for the same source;
//! - **lowering**: every literal binding the fixture names is declared as the
//!   map (`SmeltRecord<JsString, SmeltUnknown>`) or as a record struct, as
//!   listed, so the fixture fails if the rule moves in either direction.
//!
//! # Expectations corrected when call arguments stopped disqualifying
//!
//! - **Old requirement**: a literal passed to ANY call other than
//!   `console.*`, `JSON.stringify` and the deep-equality matchers keeps the
//!   map, and so does one compared with `===` (`origin`, `tracked`, `first`,
//!   `second` of the identity fixture; `counter`, `unordered` of the
//!   passed-or-stored one were asserted to be maps).
//! - **Evidence**: that requirement existed because a struct handed to a slot
//!   of another type was copied. It no longer is where the slot holds a view
//!   (`smelt-codegen-rust/src/emitter/live_view.rs`): the same programs,
//!   lowered as structs, print what Node prints, which each fixture's
//!   `expected.stdout` (unchanged) checks.
//! - **New requirement**: those six literals are structs; the behavior
//!   requirement is the same one, on the same output.
//!
//! # Expectations corrected when records viewed as another record type shared
//!
//! - **Old requirement**: a literal passed to a parameter of ANY other record
//!   type keeps the map (`moved`, passed at `Point`, and `first`, passed at
//!   the interface `Labelled`, were asserted to be maps), and the `keys`
//!   family was a precaution no fixture line needed.
//! - **Evidence**: that requirement existed because a struct converted to
//!   another struct was copied. It no longer is when the two record types
//!   share (`smelt-codegen-rust/src/structural_views.rs`): lowered as
//!   structs, `moved` and `first` print what Node prints. A record type that
//!   does not share still copies: lowered as structs, `widened` and
//!   `annotated` (new bindings) print `1` and `second` where Node prints
//!   `wide` and `noted`. The stored-at fixture's slots were retyped to record
//!   types that do not share for the same reason: with its former types the
//!   program prints Node's output as structs too, so it no longer showed why
//!   an escape keeps the map. For `keys`, a write through a computed key on a
//!   struct is lost (`scores`, a new binding: `1` where Node prints `11`).
//! - **New requirement**: a literal passed to a record type it shares with
//!   is a struct; one passed to, or stored at, a record type it does not
//!   share with keeps the map. Each fixture's `expected.stdout` is still
//!   Node's output for its source.
//!
//! # Expectations corrected when a literal took its slot's record type
//!
//! - **Old requirement**: `moved` (passed at `Point`, which declares exactly
//!   its properties) is a literal record struct, and `annotated` (passed at
//!   `Roomy`, which declares them and an optional `note` after them) keeps
//!   the map.
//! - **Evidence**: a hand port declares such a binding at the parameter's
//!   type, and so does the rule now (`checker_literal_binding_type`,
//!   `common_literal_target`): the literal IS a `Point` / a `Roomy`, nothing
//!   is converted at the call, and the optional property the callee adds is
//!   that record's own field, enumerated after the literal's keys as on the
//!   object. Both programs print Node's output, which `expected.stdout`
//!   (unchanged) checks; `annotated` printed it before too, through the map
//!   the callee's record adopted.
//! - **New requirement**: `moved` is declared at `Point` and `annotated` at
//!   `Roomy`; `widened` (a property at a wider type) keeps the map.
//!
//! The fixtures live here and not under `examples/`: a literal that stays a
//! map is avoidable erasure by definition, and the examples corpus holds none
//! (`blocker-logs/smelt-unknown-baseline.json`). The literal that takes the
//! struct is `examples/typescript/end-to-end/197_object_literal_takes_its_checker_record`.

use crate::common;

use std::{fs, path::Path};

use common::{
    SharedDepsCrate, TempProject, TestResult, cargo_run_shared, ensure, ensure_eq,
    ensure_node_agrees, smelt_shared, utf8_path,
};

/// The Rust type a literal that keeps the map lowering is declared at.
const MAP_TYPE: &str = "SmeltRecord<JsString, SmeltUnknown>";

/// What one fixture's generated Rust must declare.
struct Lowering {
    /// Bindings declared from an object literal that must stay maps.
    maps: &'static [&'static str],
    /// Bindings declared from an object literal that must be record structs.
    structs: &'static [&'static str],
    /// `(binding, type)`: bindings declared from an object literal that must
    /// take the named record type of the slots they land in.
    typed: &'static [(&'static str, &'static str)],
    /// Every method is bound to its record (`expr::bound_methods`): no
    /// method reads the erased `this` its call installs (`smelt_take_this`).
    receivers_typed: bool,
}

/// Every `.rs` file under `dir`, concatenated.
fn generated_rust(dir: &Path) -> TestResult<String> {
    let mut text = String::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "rs") {
            text.push_str(&fs::read_to_string(path)?);
        }
    }
    Ok(text)
}

/// Whether `rust` declares a local `name` whose type starts with `ty`.
fn declares(rust: &str, name: &str, ty: &str) -> bool {
    [format!("let {name}: {ty}"), format!("let mut {name}: {ty}")]
        .iter()
        .any(|declaration| rust.contains(declaration.as_str()))
}

/// The generated Rust `rust` of fixture `name` declares each binding as
/// `lowering` lists it.
fn check_lowering(name: &str, rust: &str, lowering: &Lowering) -> TestResult {
    for binding in lowering.maps {
        ensure(
            declares(rust, binding, MAP_TYPE),
            format!("{name}: `{binding}` must keep the map lowering (`{MAP_TYPE}`)"),
        )?;
    }
    for binding in lowering.structs {
        ensure(
            declares(rust, binding, "SmeltRecord") && !declares(rust, binding, "SmeltRecord<"),
            format!("{name}: `{binding}` must lower to a record struct"),
        )?;
    }

    for (binding, ty) in lowering.typed {
        ensure(
            declares(rust, binding, &format!("{ty} "))
                || declares(rust, binding, &format!("{ty};")),
            format!("{name}: `{binding}` must be declared at `{ty}`"),
        )?;
    }

    if lowering.receivers_typed {
        ensure(
            !rust.contains("smelt_take_this"),
            format!("{name}: a bound method must read its record, not the erased `this`"),
        )?;
    }
    Ok(())
}

/// Builds and runs the fixture `name`, checks its output against
/// `expected.stdout` and Node, and its generated Rust against `lowering`.
fn verify_fixture(name: &str, lowering: &Lowering) -> TestResult {
    verify_fixture_against(name, lowering, NodeOutput::Agrees)
}

/// What Node prints for a fixture.
#[derive(Clone, Copy)]
enum NodeOutput {
    /// What the generated program prints (`expected.stdout`).
    Agrees,
    /// Something else, committed as `node.stdout`: a documented divergence,
    /// pinned on both sides so a change to either is deliberate.
    Diverges,
}

/// [`verify_fixture`], with Node's output as `node` says.
fn verify_fixture_against(name: &str, lowering: &Lowering, node: NodeOutput) -> TestResult {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/literal-records")
        .join(name);
    let source = fs::read_to_string(root.join("input.ts"))?;
    let expected = fs::read_to_string(root.join("expected.stdout"))?;
    let project = TempProject::new()?;
    let project_path = project.path();
    fs::create_dir_all(project_path.join("src"))?;
    let shared = SharedDepsCrate::claim(format!("literal_record_{}", name.replace('-', "_")))?;
    let crate_name = shared.name();
    fs::write(
        project_path.join("Smelt.toml"),
        format!(
            "[project]\nname = \"{crate_name}\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n\
             [output]\ntarget = \"./dist\"\ncrate-name = \"{crate_name}\"\nbuild = false\n"
        ),
    )?;
    fs::write(project_path.join("src/main.ts"), &source)?;
    let manifest_arg = utf8_path(&project_path.join("Smelt.toml"))?;
    smelt_shared(&["--manifest-path", &manifest_arg, "build"], &shared)?;

    let rust = generated_rust(&project_path.join("dist/src"))?;
    check_lowering(name, &rust, lowering)?;

    let actual = cargo_run_shared(&project_path.join("dist/Cargo.toml"), &shared)?;
    ensure_eq(&actual, &expected, format!("unexpected stdout for {name}"))?;
    let node_expected = match node {
        NodeOutput::Agrees => expected,
        NodeOutput::Diverges => {
            let node_expected = fs::read_to_string(root.join("node.stdout"))?;
            ensure(
                node_expected != expected,
                format!("{name}: `node.stdout` pins a divergence, so it must differ"),
            )?;
            node_expected
        }
    };
    ensure_node_agrees(
        &[("main.ts", source.as_str())],
        "main.ts",
        &node_expected,
        name,
    )
}

/// A literal whose identity is observed is a struct: `origin` and `tracked`
/// are handed to collection methods that find them again, `first` and
/// `second` are compared with `===`, `present` with `undefined`/`null`.
/// `third` is aliased at an annotated `unknown` binding, a use the rule does
/// not model, and keeps the map.
#[test]
fn literal_with_observed_identity_keeps_its_identity() -> TestResult {
    verify_fixture(
        "identity-stays-a-map",
        &Lowering {
            maps: &["third"],
            structs: &["origin", "tracked", "first", "second", "present"],
            typed: &[],
            receivers_typed: false,
        },
    )
}

/// A literal whose key set or key order is observed keeps the map. `scores`
/// is written through a computed key, the use a struct gets wrong. `named` is
/// written through a constant that names one property, which is that property.
#[test]
fn literal_with_observed_keys_stays_a_map() -> TestResult {
    verify_fixture(
        "keys-stay-a-map",
        &Lowering {
            maps: &["counters", "scores", "settings", "listed", "mixed"],
            structs: &["named"],
            typed: &[],
            receivers_typed: false,
        },
    )
}

/// A literal stored in a container, returned, or with a record-valued
/// property replaced keeps the map. `counter` and `unordered` are only passed
/// to callees whose parameters hold a view (`Record<string, unknown>`, `any`,
/// a type parameter) and are structs: the callee's writes reach them and the
/// rebuilt value keeps the callee's key order. `replacement` is annotated.
#[test]
fn literal_passed_or_stored_stays_a_map() -> TestResult {
    verify_fixture(
        "passed-or-stored-stays-a-map",
        &Lowering {
            maps: &["first", "made", "outer"],
            structs: &["counter", "unordered", "replacement"],
            typed: &[],
            receivers_typed: false,
        },
    )
}

/// A literal stored in or returned at a slot of a record type it does not
/// share with (a wider property, an optional property it lacks), or whose
/// record-valued property is replaced by a class instance, keeps the map.
#[test]
fn literal_stored_at_another_record_type_stays_a_map() -> TestResult {
    verify_fixture(
        "stored-at-another-record-type-stays-a-map",
        &Lowering {
            maps: &["kept", "made", "outer"],
            structs: &[],
            typed: &[],
            receivers_typed: false,
        },
    )
}

/// A literal passed to a parameter of another record type takes that type
/// when it declares exactly the literal's properties (`moved`: `Point`;
/// `annotated`: `Roomy`, with an optional property after them), is a struct
/// the parameter views when the two record types share (`first`: an
/// interface naming a subset), and keeps the map, which the callee's record
/// adopts, when neither holds (`widened`: a property at a wider type).
/// `viewed`, passed only to a `Record<..>` parameter, is a struct.
#[test]
fn literal_passed_to_another_record_type_shares_or_stays_a_map() -> TestResult {
    verify_fixture(
        "passed-to-another-record-type",
        &Lowering {
            maps: &["widened"],
            structs: &["first", "viewed"],
            typed: &[("moved", "Point"), ("annotated", "Roomy")],
            receivers_typed: false,
        },
    )
}

/// An object literal is one object at every declared record type it lands in
/// (see the fixture's header). Each binding is declared at the type the rule
/// gives it: the slot's record when it declares exactly the literal's
/// properties (trailing optional ones allowed, nested literals matched the
/// same way), else the literal's own struct, which the other slots view; a
/// literal whose keys are enumerated stays a dictionary the record adopts;
/// the spread's source and copy are maps.
#[test]
fn literal_is_one_object_through_record_slots() -> TestResult {
    verify_fixture(
        "identity-through-record-slots",
        &Lowering {
            maps: &["source", "copy"],
            structs: &["labelled"],
            typed: &[
                ("flags", "Flags"),
                ("stored", "Flags"),
                // A frame-owned list: a plain `Vec` (`emitter::vec_list_locals`).
                ("all", "Vec<Flags>"),
                ("made", "Flags"),
                ("r", "Flags"),
                ("again", "Flags"),
                ("shared", "Flags"),
                ("f", "Flags"),
                ("t", "Touchable"),
                ("point", "Point"),
                ("opt", "Opt"),
                ("outer", "Outer"),
                // It is only looked at while `outer` keeps the record.
                ("view", "&Outer"),
                ("counts", "SmeltRecord<JsString, f64>"),
            ],
            receivers_typed: false,
        },
    )
}

/// A literal holding functions spelled in place is a struct (`calc`, `ops`'
/// elements, `square`, and `counter`, whose method reads its own `this` and is
/// bound to it), with no erased value in it. `scaled`, the result of a typed
/// method passed through a generic-rest overload, is a number.
#[test]
fn literal_with_methods_takes_the_struct() -> TestResult {
    verify_fixture(
        "methods-take-the-struct",
        &Lowering {
            maps: &[],
            structs: &["calc", "counter"],
            typed: &[("square", "Shape"), ("scaled", "f64")],
            receivers_typed: true,
        },
    )
}

/// A bound method keeps the object it was built in when detached or copied
/// by a spread (the divergence decision A1 documents); Node's output is
/// pinned beside it.
#[test]
fn bound_methods_keep_their_object() -> TestResult {
    verify_fixture_against(
        "bound-methods-keep-their-object",
        &Lowering {
            maps: &[],
            structs: &["counter"],
            typed: &[],
            receivers_typed: true,
        },
        NodeOutput::Diverges,
    )
}
