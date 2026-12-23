//! A module-level constant object is ONE object, and so is every object inside
//! it.

use crate::common::{TempProject, TestResult, ensure, generated_fn, smelt_in};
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

/// A tuple is a value in the generated Rust, so a write into a tuple held
/// inside a constant would miss the tuple's other names: `held[0]` would still
/// be 1 here, where Node prints 2. The build says so instead.
#[test]
fn a_write_into_a_tuple_inside_a_constant_is_a_build_error() -> TestResult {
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
            root.join("src/main.ts"),
            format!(
                "const conf: {{ pair: [number, number] }} = {{ pair: [1, 0] }};\n\
                 const held = conf.pair;\n\
                 function write(): void {{ {write} }}\n\
                 write();\n\
                 console.log(conf.pair[0], held[0]);\n"
            ),
        )?;
        fs::write(
            root.join("Smelt.toml"),
            "[project]\nname = \"tuples\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.ts\"]\n\n[output]\ntarget = \"./dist\"\nbuild = false\n",
        )?;
        let Err(error) = smelt_in(root, &["build"]) else {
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
