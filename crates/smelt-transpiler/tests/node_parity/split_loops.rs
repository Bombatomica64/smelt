//! Loops marked `@parallel`.

use std::fs;
use std::process::Command;

use crate::common::{
    TestResult, ensure, ensure_eq, ensure_node_agrees, output_within, program_run_limit,
    with_generated_binary, workspace_root,
};
use crate::{build_fixture, generated_sources};

/// Behaviour, against Node: a marked loop gives the same on 1, 2 and 4 threads, where its sum
/// rounds or has a term that is no number, where the list it fills is too short or is the one
/// it reads, where it calls functions that get numbers or the list, and inside a `try`.
///
/// Rule: each of them is split, and a function that a turn gives a list to has a second body.
#[test]
fn a_split_loop_gives_what_the_ordinary_one_gives() -> TestResult {
    let name = "split_loops";
    let fixtures = workspace_root()?.join("crates/smelt-transpiler/tests/fixtures/node-parity");
    let expected = fs::read_to_string(fixtures.join(format!("{name}.stdout")))?;
    let (files, project) = build_fixture(name, &[])?;
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_str()))
        .collect();
    ensure_node_agrees(&borrowed, "main.ts", &expected, name)?;
    let program = generated_sources(&project)?;
    let lines = borrowed.iter().flat_map(|(_, text)| text.lines());
    let marks = lines.filter(|line| line.trim() == "// @parallel").count();
    ensure_eq(
        &program.matches("= smelt_many_turns(").count(),
        &marks,
        "a loop for each mark",
    )?;
    for function in ["window", "at"] {
        ensure(
            program.contains(&format!("fn smelt_slice_{function}(")),
            format!("no second body of `{function}`"),
        )?;
    }
    with_generated_binary(project.path(), |binary| {
        for threads in ["1", "2", "4"] {
            let output = output_within(
                Command::new(binary).env("RAYON_NUM_THREADS", threads),
                program_run_limit(),
                "the generated program",
            )?;
            ensure(output.status.success(), format!("{threads} threads"))?;
            ensure_eq(
                &String::from_utf8(output.stdout)?,
                &expected,
                format!("the output with {threads} threads"),
            )?;
        }
        Ok(())
    })
}
