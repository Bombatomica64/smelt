//! CLI tests for the mark `@parallel` on a loop.

use crate::common;

use std::{fs, process::Command};

use common::{TempProject, TestResult, ensure};

/// Marks that have no effect, each in the function named after the reason.
const REFUSED: &str = "\
export function floats(xs: number[]): number {
  let total = 0;
  // @parallel
  for (const x of xs) total += x;
  return total;
}
let seen = 0;
function squareSum(x: number): number { return x * seen++; }
/** @parallel */
export function called(xs: number[]): number[] { return xs.map((x) => squareSum(x)); }
// @parallel
export const nothing = '// @parallel';
console.log(floats([1, 2]), called([3]).length, nothing);
";

/// What is said of [`REFUSED`], a line for each mark.
const SAID: [&str; 3] = [
    "3:6: the loop at 4:3 stays on one core: `total` adds numbers that may not be whole, and such a sum depends on the order; a count or a largest value can be split (",
    "9:5: the loop at 10:60 stays on one core: it calls `squareSum`, and there a turn writes `seen`, a variable of the module (",
    "11:4: there is no loop below this mark",
];

/// A project after a run, with stdout and stderr.
type Ran = (TempProject, String, String);

/// Runs `smelt` with `args` on a project of the one module `main`, and answers it with
/// stdout and stderr.
fn run(name: &str, main: &str, args: &[&str]) -> TestResult<Ran> {
    let project = TempProject::new()?;
    let root = project.path();
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src").join(name), main)?;
    fs::write(
        root.join("Smelt.toml"),
        format!(
            "[project]\nname = \"marks\"\nversion = \"0.1.0\"\n\n[sources]\n\
             entries = [\"src/{name}\"]\n\n[output]\ntarget = \"out\"\nbuild = false\n"
        ),
    )?;
    let output = Command::new(common::smelt_bin::smelt_bin()?)
        .current_dir(root)
        .args(args)
        .output()?;
    let (printed, said) = (
        String::from_utf8(output.stdout)?,
        String::from_utf8(output.stderr)?,
    );
    ensure(output.status.success(), said.clone())?;
    Ok((project, printed, said))
}

/// The warnings about marks in `said`.
fn warnings(said: &str) -> Vec<&str> {
    said.lines()
        .filter(|line| line.contains("warning[parallel]"))
        .collect()
}

/// Whether `found` are the warnings about [`REFUSED`], each after `before`.
fn ensure_said<'text>(before: &str, found: &[&'text str]) -> TestResult {
    let is_said = |(line, text): (&&'text str, &&str)| line.starts_with(&format!("{before}{text}"));
    ensure(
        found.len() == SAID.len() && found.iter().zip(&SAID).all(is_said),
        format!("the warnings are {found:#?}"),
    )
}

#[test]
fn a_loop_that_stays_on_one_core_is_a_warning() -> TestResult {
    for command in ["build", "check"] {
        let (_project, _, said) = run("main.ts", REFUSED, &[command])?;
        ensure_said("warning[parallel]: src/main.ts:", &warnings(&said))?;
    }
    Ok(())
}

#[test]
fn the_json_of_a_check_has_the_same_warnings() -> TestResult {
    let (_project, printed, _) = run("main.ts", REFUSED, &["check", "--message-format", "json"])?;
    let found: Vec<serde_json::Value> = serde_json::from_str(&printed)?;
    let of_marks = found.iter().filter(|one| one["category"] == "parallel");
    let lines: Vec<String> = of_marks
        .map(|one| {
            let text = |key: &str| one[key].as_str().unwrap_or_default();
            let kind = format!("{} {} {}", text("severity"), text("code"), text("file"));
            format!(
                "{kind} {}:{}: {}",
                one["line"],
                one["column"],
                text("message")
            )
        })
        .collect();
    let borrowed: Vec<&str> = lines.iter().map(String::as_str).collect();
    ensure_said("warning parallel src/main.ts ", &borrowed)
}

/// Marks that have no effect change nothing but the warnings: the program is the one that
/// the same source without them gives, and that one builds without a word about them.
#[test]
fn a_mark_without_effect_changes_no_code() -> TestResult {
    let (with, _, _) = run("main.ts", REFUSED, &["build"])?;
    // As long as the mark, so that every place in the source stays the same.
    let unmarked = REFUSED.replace("@parallel", "_parallel");
    let (without, _, silent) = run("main.ts", &unmarked, &["build"])?;
    ensure(warnings(&silent).is_empty(), silent)?;
    for file in ["src/main.rs", "src/source_main.rs", "Cargo.toml"] {
        let read =
            |project: &TempProject| fs::read_to_string(project.path().join("out").join(file));
        let (marked, plain) = (read(&with)?, read(&without)?);
        ensure(
            // The text that is printed has the word in it.
            marked.replace("@parallel", "_parallel") == plain && !marked.contains("rayon"),
            format!("a mark without effect changes {file}"),
        )?;
    }
    Ok(())
}

/// Python's `int` is ready for other threads only in a program with a split loop. Any other has the
/// code it had, also where a mark has no effect.
#[test]
fn a_python_int_crosses_threads_only_where_a_loop_is_split() -> TestResult {
    const MAIN: &str = "\
def f(xs: list[int]) -> int:
    n = 2**70
    # @parallel
    for x in xs:
        n += x
    return n


print(f([1, 2]))
";
    let source = |main: &str| -> TestResult<String> {
        let (project, _, _) = run("main.py", main, &["build"])?;
        Ok(fs::read_to_string(project.path().join("out/src/main.rs"))?)
    };
    let is_shared = |code: &str| code.contains("sync::Arc<::num_bigint::BigInt>");
    let (split, unmarked, refused) = (
        source(MAIN)?,
        source(&MAIN.replace("@parallel", "_parallel"))?,
        source(&MAIN.replace("n += x", "n = n * 3 + x"))?,
    );
    ensure(is_shared(&split), "no `Arc` in a program with a split loop")?;
    ensure(
        !is_shared(&unmarked) && unmarked.contains("Big(::std::rc::Rc<::num_bigint::BigInt>)"),
        "an `Arc` in a program without a mark",
    )?;
    ensure(
        !is_shared(&refused) && !refused.contains("many_turns"),
        "an `Arc` where the mark has no effect",
    )
}

/// A comprehension and a `for` in Python, one with a reason and one without.
#[test]
fn python_loops_are_read_too() -> TestResult {
    let main = "\
def f(xs: list[float], names: list[str]) -> int:
    n = 0
    # @parallel
    for x in xs:
        if x > 1.0:
            n += 1
    # @parallel
    long = [name for name in names if len(name) > 2]
    # @parallel
    out = [x * 2.0 for x in xs]
    # @parallel
    top = sorted(xs)
    return n + len(long) + len(out) + len(top)


print(f([1.0, 2.0], [\"abc\"]))
";
    let (_project, _, said) = run("main.py", main, &["build"])?;
    let found = warnings(&said);
    let reasons = [
        "main.py:7:7: the loop at 8:12 stays on one core: ",
        "main.py:9:7: the loop at 10:11 stays on one core: such a loop cannot be split yet",
        "main.py:11:7: the loop at 12:11 stays on one core: a sort gains nothing on several cores",
    ];
    ensure(
        found.len() == reasons.len()
            && found
                .iter()
                .zip(reasons)
                .all(|(line, reason)| line.contains(reason)),
        format!("the warnings are {found:#?}"),
    )
}

/// A loop that is split says nothing, and the program has the step and the crate for it.
#[test]
fn a_loop_that_is_split_gets_a_step_before_it() -> TestResult {
    const MAIN: &str = "\
export function twice(xs: number[], out: number[]): void {
  // @parallel
  for (let i = 0; i < xs.length; i++) out[i] = xs[i] * 2;
}
const out = [0, 0];
twice([1, 2], out);
console.log(out.length);
";
    let (project, _, said) = run("main.ts", MAIN, &["build"])?;
    ensure(warnings(&said).is_empty(), said)?;
    let read = |file: &str| fs::read_to_string(project.path().join("out").join(file));
    ensure(
        read("src/source_main.rs")?.contains("smelt_split(")
            && read("Cargo.toml")?.contains("rayon"),
        "the loop is not split",
    )
}
