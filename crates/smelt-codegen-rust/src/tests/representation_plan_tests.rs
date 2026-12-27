//! The final representation plan: one per program and runtime, the same for
//! every consumer.

use super::*;
use crate::crate_builder::{FreeFunctionHome, emit_root};
use crate::emitter::plan::RepresentationPlan;
use crate::runtime_demand::{GenericsCarrier, RuntimeDemand};
use crate::startup::Startup;
use crate::{SettledProgram, emit_source, measure_typedness};

/// See [`an_emission_retried_with_the_carrier_keeps_the_plan`].
const RETRIED: &str = r"
class Bag<T> {
  items: T[] = [];
  add(label: string, item: T): void {
    this.items.push(item);
  }
}
const loose = new Bag();
loose.add('a', 'first');
loose.add('b', 2);
export function moved<T>(value: T): T {
  return value;
}
";

/// Lower TypeScript to optimized MIR; `None` when it does not lower alone.
fn lowered(ts: &str) -> Option<Mir> {
    let mut ctx = HirCtx::new();
    to_hir(ts, FileId(0), &mut ctx).ok()?;
    let mut mir = smelt_mir::lower_hir(&ctx.krate).ok()?;
    smelt_mir::opt::optimize(&mut mir);
    Some(mir)
}

/// The plan `mir` is emitted with.
fn plan_of(mir: &Mir) -> RepresentationPlan {
    let Ok(settled) = SettledProgram::of(mir) else {
        panic!("settling failed");
    };
    let Ok(plan) = RepresentationPlan::decide(settled.mir()) else {
        panic!("planning failed");
    };
    plan
}

/// A program planned without the erased runtime and then emitted with it: the
/// calls of `moved` convert nothing, but the `Bag<unknown>` its module builds
/// does. The retry
/// decides again with the runtime it carries, and `moved` stays generic.
#[test]
fn an_emission_retried_with_the_carrier_keeps_the_plan() {
    let Some(mir) = lowered(RETRIED) else {
        panic!("the program lowers");
    };
    let Ok(settled) = SettledProgram::of(&mir) else {
        panic!("settling failed");
    };
    let Ok(program) = settled.prepare() else {
        panic!("planning failed");
    };
    assert_eq!(program.plan().carrier(), GenericsCarrier::Speculative);
    let demands_carrier = EmitContext::new_with(
        settled.mir(),
        GenericsCarrier::Speculative,
        RuntimeDemand::default(),
    )
    .is_ok_and(|context| context.demand().has(Need::Unknown));
    assert!(!demands_carrier, "only the retry carries the runtime");
    let Ok(root) = emit_root(
        &program,
        GeneratedAllocator::System,
        Startup::default(),
        |_function, _context| FreeFunctionHome::Root,
    ) else {
        panic!("emission failed");
    };
    assert!(root.carries_carrier, "the first emission was retried");
    assert!(root.source().contains("fn moved<T: "), "{}", root.source());
}

/// A program no call needs the carrier for is planned without it, also one
/// that asks an erased copy of its `T` a question: only its text holds the
/// carrier, which the emission finds out. One with an erased parameter is not.
#[test]
fn the_plan_records_the_runtime_it_was_decided_against() {
    let moves = lowered("export function id<T>(value: T): T {\n  return value;\n}\n");
    let erases = lowered(
        "export function text<T>(items: T[]): string {\n  return items.join();\n}\n\
         export function used(): string {\n  return text([1, 2]);\n}\n",
    );
    let asks = lowered(
        "export function show<T>(value: T): string {\n  return typeof value;\n}\n\
         export function used(): string {\n  return show(1);\n}\n",
    );
    let (Some(clean), Some(demoted), Some(asked)) = (moves, erases, asks) else {
        panic!("the programs lower");
    };
    let plan = plan_of(&clean);
    assert_eq!(plan.carrier(), GenericsCarrier::Speculative);
    assert_eq!(plan.generics().lifted().len(), 1);
    assert_eq!(plan_of(&asked).carrier(), GenericsCarrier::Speculative);
    assert_eq!(plan_of(&asked).generics().lifted().len(), 1);
    assert_eq!(plan_of(&demoted).carrier(), GenericsCarrier::Always);
}

/// The names of the functions of `source` whose type parameters are told which
/// absent value they hold, as the plan decided before anything is emitted.
fn told_their_absent_value(source: &str) -> Vec<String> {
    let Some(mir) = lowered(source) else {
        panic!("the program lowers");
    };
    let plan = plan_of(&mir);
    mir.functions
        .iter()
        .filter(|function| !plan.absences().carried_by(function.id).is_empty())
        .filter_map(|function| mir.symbols.get(function.name))
        .map(str::to_owned)
        .collect()
}

/// A type parameter is told which absent value it holds when a body asks and a
/// call gives it a `null`, however many generic functions stand between.
#[test]
fn the_plan_says_which_type_parameters_are_told_their_absent_value() {
    let source = |given: &str| {
        format!(
            "export function log<T>(value: T): void {{\n  console.log(value);\n}}\n\
             export function pass<T>(value: T): void {{\n  log(value);\n}}\n\
             export function keep<T>(value: T): T {{\n  return value;\n}}\n\
             export function used(value: {given}): void {{\n  pass(keep(value));\n}}\n"
        )
    };
    assert_eq!(
        told_their_absent_value(&source("number | null")),
        ["log", "pass"]
    );
    assert_eq!(
        told_their_absent_value(&source("number | undefined")),
        Vec::<String>::new()
    );
    assert_eq!(
        told_their_absent_value(&source("number")),
        Vec::<String>::new()
    );
}

/// Codegen settles what the transpiler did not, so MIR straight from lowering
/// and settled MIR get the same plan, crate and measurement. The program has
/// an argument-list parameter, two same-named parameters in unrelated
/// functions, a capture and a recursive forward.
#[test]
fn unsettled_and_settled_mir_get_the_same_plan() {
    let Some(unsettled) = lowered(
        "export function keep<A extends unknown[], R>(run: (...args: A) => R): (...args: A) => R {\n\
         \x20 return (...args: A): R => run(...args);\n}\n\
         export function last<T>(values: T[], index: number): T {\n\
         \x20 return index + 1 === values.length ? values[index]! : last(values, index + 1);\n}\n\
         export function later<T>(value: T): () => T {\n  return (): T => value;\n}\n\
         export function used(): number {\n\
         \x20 return keep((n: number): number => n + 1)(last([1, 2], 0)) + later(3)();\n}\n",
    ) else {
        panic!("the program lowers");
    };
    let Ok(settled) = SettledProgram::of(&unsettled) else {
        panic!("settling failed");
    };
    let settled_mir = settled.mir().clone();
    let plan = plan_of(&unsettled);
    assert_eq!(
        plan.generics().lifted(),
        plan_of(&settled_mir).generics().lifted()
    );
    assert!(plan.generics().lifted().len() >= 2, "generics survive");
    assert!(
        emit_source(&unsettled)
            .is_ok_and(|source| { emit_source(&settled_mir).is_ok_and(|again| source == again) })
    );
    assert!(measure_typedness(&unsettled).is_ok_and(|counts| {
        measure_typedness(&settled_mir).is_ok_and(|again| counts == again)
    }));
}
