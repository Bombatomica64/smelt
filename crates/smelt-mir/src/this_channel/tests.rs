//! Which frames clear the receiver channel, on TypeScript lowered through the real
//! frontend and MIR pipeline.

use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use super::ClearingFrames;
use crate::{Mir, lower_hir, opt};

fn mir_of(source: &str) -> Result<Mir, String> {
    let mut ctx = HirCtx::new();
    to_hir(source, FileId(0), &mut ctx)
        .map_err(|error| format!("HIR lowering failed: {error:?}"))?;
    let mut mir =
        lower_hir(&ctx.krate).map_err(|errors| format!("MIR lowering failed: {errors:?}"))?;
    opt::optimize(&mut mir);
    Ok(mir)
}

/// The functions that clear the channel, by name, and how many closures do.
type Clearing = (Vec<String>, usize);

/// The names of the functions that clear the channel in `source`, after a
/// function that reads `this`, and how many closures do.
fn clearing(source: &str) -> Result<Clearing, String> {
    let mir = mir_of(&format!(
        "function whoAmI(this: any): string {{ return this === undefined ? 'u' : 'r'; }}\n{source}"
    ))?;
    let frames = ClearingFrames::of(&mir);
    let (closures, functions): (Vec<_>, Vec<_>) = mir
        .bodies()
        .map(|body| body.owner)
        .filter(|owner| frames.contains(*owner))
        .partition(|owner| matches!(owner, crate::BodyOwner::Closure(_)));
    let names = functions.into_iter().filter_map(|owner| match owner {
        crate::BodyOwner::Function(id) => mir.symbols.get(mir.function(id)?.name),
        crate::BodyOwner::Closure(_) => None,
    });
    Ok((names.map(str::to_owned).collect(), closures.len()))
}

/// That these functions and so many closures of `source` clear the channel.
#[track_caller]
fn assert_clearing(source: &str, functions: &[&str], closures: usize) {
    let expected = functions.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(clearing(source), Ok((expected, closures)), "{source}");
}

#[test]
fn a_function_called_by_name_clears_nothing() {
    assert_clearing(
        "export function relay(): string { return whoAmI(); }\n\
         export function viaCallback(run: () => string): string { return run() + relay(); }\n",
        &[],
        0,
    );
}

#[test]
fn a_function_put_into_an_object_clears_what_it_could_hand_on() {
    assert_clearing(
        "function relay(): string { return whoAmI(); }\n\
         function double(x: number): number { return x * 2; }\n\
         export function host(): any { return { relay, double }; }\n",
        &["relay"],
        0,
    );
}

#[test]
fn a_frame_clears_for_the_ones_it_calls() {
    assert_clearing(
        "function each(items: number[], run: (x: number) => string): string[] { return items.map(run); }\n\
         function outer(items: number[], run: (x: number) => string): string { return each(items, run).join(''); }\n\
         export function host(): any { return { outer }; }\n",
        &["outer"],
        0,
    );
}

#[test]
fn a_callback_that_only_an_operation_calls_clears_nothing() {
    assert_clearing(
        "export function some(items: number[], test: (x: number) => boolean): number[] {\n\
         return items.filter(item => items.every(other => test(item + other)));\n}\n",
        &[],
        0,
    );
}

#[test]
fn a_callback_that_is_also_kept_clears() {
    assert_clearing(
        "const kept: { run?: (x: number) => string } = {};\n\
         export function twice(items: number[], show: (x: number) => string): string[] {\n\
         const run = (x: number): string => show(x) + show(x);\n\
         kept.run = run;\n\
         return items.map(run);\n}\n",
        &[],
        1,
    );
}

#[test]
fn a_callback_kept_by_the_function_it_is_given_to_clears() {
    assert_clearing(
        "const kept: Array<() => string> = [];\n\
         function keep(run: () => string): void { kept.push(run); }\n\
         export function start(show: () => string): void { keep(() => show() + '!'); }\n",
        &[],
        1,
    );
}

#[test]
fn a_callback_a_nested_closure_keeps_clears() {
    assert_clearing(
        "const kept: Array<() => string> = [];\n\
         export function start(show: () => string, times: number[]): void {\n\
         const run = (): string => show() + '!';\n\
         times.forEach(() => { kept.push(run); });\n}\n",
        &[],
        1,
    );
}

#[test]
fn a_method_clears_before_it_calls_a_value() {
    assert_clearing(
        "export class Box { constructor(public run: () => string) {}\n\
         show(): string { const run = this.run; return run(); }\n\
         size(): number { return 1; } }\n",
        &["show"],
        0,
    );
}
