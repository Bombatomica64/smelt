//! A module-level constant object is ONE object, and so is every object inside
//! it.

use crate::common::{
    BUILD, TempProject, TestResult, builds_shared, ensure, generated_fn, smelt_in,
};
use crate::verified_program;
use std::fs;

/// Check that none of the functions `names` of `program` handles an erased
/// value.
fn ensure_typed(program: &str, names: &[&str]) -> TestResult {
    for name in names {
        let text = generated_fn(program, name)?;
        ensure(
            !text.contains("SmeltUnknown"),
            format!("`{name}` reads the constant through an erased value:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: an object inside an exported constant is the same
/// object under every name another module reaches it by, a write through one
/// name is read through the others, and the initializers run once, in source
/// order, across an import cycle. `de.options === de.options` used to be
/// `false`.
///
/// Type preservation, on the same source: the constants keep their declared
/// record type.
#[test]
fn const_object_identity() -> TestResult {
    let program = verified_program(
        "const_object_identity",
        &["locales.ts", "registry.ts", "index.ts"],
    )?;
    ensure_typed(&program, &["options_of", "french_options", "late_options"])
}

/// Behaviour, against Node: destructuring, spread, iteration, a list search, a
/// run-time key, a closure and a class member each hand out the object the
/// constant holds, which a write, `===`, `indexOf` and a `Set` or `Map` key
/// then agree on.
///
/// Type preservation, on the same source: each reader returns the record type.
#[test]
fn const_object_reads() -> TestResult {
    let program = verified_program("const_object_reads", &[])?;
    ensure_typed(
        &program,
        &[
            "via_destructure",
            "via_spread",
            "via_loop",
            "via_list_spread",
            "via_find",
            "via_key",
        ],
    )
}

/// Behaviour, against Node: `===`, `Object.is`, `switch`, `indexOf`,
/// `lastIndexOf`, `includes` and a `Set` tell two equal objects apart whether
/// the operand is a local, a field, an element, an optional, a union arm or a
/// value of a type parameter. A field compared with itself used to be
/// `false`, and a search used to find the first equal object.
///
/// Type preservation, on the same source: the compared operands stay records,
/// and only the record types that are compared, directly or through a type
/// parameter, become shared handles.
#[test]
fn identity_operands() -> TestResult {
    let program = verified_program("identity_operands", &[])?;
    ensure_typed(&program, &["pick"])?;
    for compared in ["P", "G", "H", "K"] {
        ensure(
            program.contains(&format!("struct {compared}(::std::rc::Rc<")),
            format!("`{compared}` is compared by identity but is no handle"),
        )?;
    }
    for plain in ["W", "Plain"] {
        ensure(
            program.contains(&format!("struct {plain} {{")),
            format!("`{plain}` is never compared but is a handle"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a literal of a constant is read as it is now after
/// an update, `Object.assign`, a write through an alias, through a call that
/// receives the object or through a list that holds it, and after `delete`.
///
/// Optimization, on the same source: a constant nothing can change is still
/// folded into its reader, although an object beside the literal is shared.
#[test]
fn const_object_folding() -> TestResult {
    let program = verified_program("const_object_folding", &[])?;
    ensure_typed(&program, &["unchanged", "widths", "leaves"])?;
    let folded = generated_fn(&program, "unchanged")?;
    ensure(
        !folded.contains("SMELT_GLOBAL"),
        format!("an unchanging literal is read from the slot:\n{folded}"),
    )
}

/// Behaviour, against Node: a function writes two and more levels into a
/// module constant through a record, a dictionary by string or number, a list,
/// an object in a tuple and an optional, and every other reader sees it. Such a
/// write used to be refused.
///
/// Type preservation, on the same source: the writes go through typed places.
#[test]
fn const_object_nested_writes() -> TestResult {
    let program = verified_program("const_object_nested_writes", &[])?;
    ensure_typed(&program, &["write"])
}

/// Behaviour, against Node: an object inside a constant that has no annotation
/// is one object too, read through a method, a closure or a function that names
/// a type for it, and a call that receives the constant writes into it.
///
/// Type preservation, on the same source: the constant takes the type
/// TypeScript infers, so no reader takes the object out of an erased value.
#[test]
fn const_object_unannotated() -> TestResult {
    let program = verified_program("const_object_unannotated", &[])?;
    ensure_typed(&program, &["inner", "widths", "write", "leaf"])
}

/// Behaviour, against Node: a getter of a constant's literal runs on every
/// read with the object as `this`, at the top of the constant, in a
/// nested literal, in a list, and for an object the constant holds by its name.
/// The slot took TypeScript's type for the literal, where a getter is a plain
/// `number`, and the generated crate did not compile.
#[test]
fn const_object_accessors() -> TestResult {
    verified_program("const_object_accessors", &[]).map(drop)
}

/// Behaviour, against Node: a tuple that no literal of a module constant holds
/// is written in place and read back: a class instance's, a computed
/// constant's, a static object's, and an imported constant's, by assignment,
/// `++`, `+=` and destructuring. The refusal below leaves these alone.
///
/// Type preservation, on the same source: the writes go through typed places.
#[test]
fn const_object_tuple_writes() -> TestResult {
    let program = verified_program("const_object_tuple_writes", &["shapes.ts"])?;
    ensure_typed(
        &program,
        &[
            "write_instance",
            "destructure_instance",
            "write_computed",
            "write_static",
            "write_imported",
            "write_namespace",
        ],
    )
}

/// Behaviour, against Node: a tuple inside a constant's literal, written through
/// the constant by assignment, `++`, `+=`, destructuring, `reverse`, `sort` and
/// `fill`, is the tuple its other name holds. So is a list held in a field, for
/// `fill` and `copyWithin`, which took only a local variable.
///
/// Type preservation, on the same source: the writes go through typed places.
#[test]
fn const_object_tuple_aliases() -> TestResult {
    let program = verified_program("const_object_tuple_aliases", &[])?;
    ensure_typed(
        &program,
        &[
            "assign",
            "increment",
            "add",
            "destructure",
            "reverse",
            "sort",
            "fill",
        ],
    )
}

/// A tuple type that a Python module reads stays a value in the generated Rust,
/// so a write into such a tuple held inside a constant would miss the tuple's
/// other names: `held[0]` would still be 1 here, where Node prints 2. The build
/// says so instead.
#[test]
fn a_write_into_a_tuple_python_reads_inside_a_constant_is_a_build_error() -> TestResult {
    for write in [
        "conf.pair[0] = 2;",
        "conf.pair[0]++;",
        "conf.pair[0] += 1;",
        "[conf.pair[0]] = [2];",
        "conf.pair.reverse();",
        "conf.pair.sort();",
        "conf.pair.fill(2);",
    ] {
        let project = TempProject::new()?;
        let root = project.path();
        fs::create_dir_all(root.join("src"))?;
        fs::write(
            root.join("src/main.py"),
            "from conf import current\n\nprint(current()[0])\n",
        )?;
        fs::write(
            root.join("src/conf.ts"),
            format!(
                "const conf: {{ pair: [number, number] }} = {{ pair: [1, 0] }};\n\
                 const held = conf.pair;\n\
                 function write(): void {{ {write} }}\n\
                 write();\n\
                 console.log(conf.pair[0], held[0]);\n\
                 export function current(): [number, number] {{ return held; }}\n"
            ),
        )?;
        fs::write(
            root.join("Smelt.toml"),
            "[project]\nname = \"tuples\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.py\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
        )?;
        let Err(error) = smelt_in(root, BUILD) else {
            return Err(format!("`{write}` was accepted").into());
        };
        ensure(
            error
                .to_string()
                .contains("a tuple inside a module binding is written in place"),
            format!("`{write}` failed for another reason: {error}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: the object `Object.freeze`, `Object.seal` answers for
/// a literal refuses its writes where an annotation, an assertion, a parameter or
/// a return type names its type.
///
/// Type preservation, on the same source: the literal is built as that record,
/// with no dictionary between them.
#[test]
fn frozen_literals_keep_their_level_at_a_named_type() -> TestResult {
    let program = verified_program("frozen_literals", &[])?;
    ensure(
        !program.contains("__smelt_integrity_target: SmeltRecord<"),
        format!("a frozen literal is built as a dictionary:\n{program}"),
    )
}

/// Behaviour, against Node: `===`, `==`, `Object.is` and their negations,
/// `includes`, `indexOf` and `lastIndexOf` between an interface, a class
/// instance and a function, of which either side may be `undefined`, `null` or
/// both. Representation: no operand is rebuilt as the other side's type.
#[test]
fn identity_across_types() -> TestResult {
    let program = verified_program("identity_across_types", &[])?;
    let compared = program
        .split("fn all(")
        .nth(1)
        .and_then(|rest| rest.split("\n}").next())
        .unwrap_or_default();
    ensure(
        !compared.is_empty()
            && !builds_shared(compared, "Knot")
            && !builds_shared(compared, "Loop"),
        format!("a side is rebuilt to be compared:\n{compared}"),
    )
}

/// An exported constant reads a `let` the module body changed, itself or through
/// another constant, with the value it had there. The program was refused.
#[test]
fn exported_constants_of_changed_bindings() -> TestResult {
    verified_program("exported_constants_of_changed_bindings", &[]).map(drop)
}
