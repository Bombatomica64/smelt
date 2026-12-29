//! Where every erased use lost its type first (`PreparedProgram::trace_erasure`).
//!
//! Each stage of the compiler that can lose a type is shown losing one in a
//! program of each language, and the origin has to name that stage and place.
//! Without the records a stage leaves, or without the call that reaches an
//! implementation, the same assertion has to fail; the tests that take them
//! away say so.

#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a test fails fast on a program that does not lower or an origin that is not there"
)]

use std::collections::HashMap;

use super::*;
use crate::{
    ErasedUse, ErasureView, LossStage, Lowered, Origin, SettledProgram, UseKind, measure_typedness,
};
use smelt_hir::ErasureRecord;

/// A program, lowered, with the text it was lowered from.
struct Program {
    /// Its HIR.
    krate: smelt_hir::Crate,
    /// Its text.
    text: String,
}

/// Lower TypeScript.
fn typescript(text: &str) -> Program {
    let mut ctx = HirCtx::new();
    assert!(to_hir(text, FileId(0), &mut ctx).is_ok(), "HIR");
    Program {
        krate: ctx.krate,
        text: text.to_owned(),
    }
}

/// Lower Python.
fn python(text: &str) -> Program {
    let mut ctx = py_frontend::HirCtx::new();
    let lowered = py_frontend::to_hir(text, FileId(0), &mut ctx);
    assert!(lowered.is_ok(), "HIR: {lowered:?}");
    Program {
        krate: ctx.krate,
        text: text.to_owned(),
    }
}

impl Program {
    /// Trace it with the decisions its frontend recorded.
    fn traced(&self) -> ErasureView {
        self.traced_with(&self.krate.erasures)
    }

    /// Trace it as if only `erasures` had been recorded.
    fn traced_with(&self, erasures: &[ErasureRecord]) -> ErasureView {
        let mut mir = smelt_mir::lower_hir(&self.krate).expect("MIR");
        smelt_mir::opt::optimize(&mut mir);
        let settled = SettledProgram::of(&mir).expect("settled");
        let prepared = settled.prepare().expect("prepared");
        let texts = HashMap::from([(FileId(0), self.text.clone())]);
        let view = prepared
            .trace_erasure(&Lowered {
                krate: &self.krate,
                erasures,
                texts: &texts,
            })
            .expect("trace");
        let measured = prepared.measure_typedness().expect("measured");
        for (file, counts) in &measured.files {
            assert_eq!(view.counted(file), *counts, "the counts of `{file}`");
        }
        view
    }
}

/// The erased uses of `kind` named `name` in `owner`.
fn uses<'view>(
    view: &'view ErasureView,
    kind: UseKind,
    (owner, name): (&str, &str),
) -> Vec<&'view ErasedUse> {
    view.uses
        .iter()
        .filter(|found| found.kind == kind && found.owner == owner && found.name == name)
        .collect()
}

/// The origin of the only erased use of `kind` named `name` in `owner`.
#[track_caller]
fn origin<'view>(view: &'view ErasureView, kind: UseKind, place: (&str, &str)) -> &'view Origin {
    let found = uses(view, kind, place);
    let [only] = found.as_slice() else {
        panic!("{} uses at {place:?}: {:#?}", found.len(), view.uses);
    };
    &view.origins[only.origin]
}

/// What is asserted of an origin: its stage, reason and the source at its place.
fn lost<'text>(
    program: &'text Program,
    origin: &'text Origin,
) -> (LossStage, &'text str, &'text str) {
    let at = origin.span.map_or("", |span| {
        let offset = |at: u32| usize::try_from(at).expect("an offset of the text");
        &program.text[offset(span.start)..offset(span.end)]
    });
    (origin.stage, origin.reason.as_str(), at)
}

/// A conditional type is lost before HIR: the use is a local of another
/// function, the origin the type's declaration.
#[test]
fn a_type_lost_before_hir_is_traced_to_its_declaration() {
    let program = typescript(
        "type Swap<T> = T extends string ? number : string;\n\
         function swap<T>(value: T, made: Swap<T>): Swap<T> {\n  return made;\n}\n\
         export function use(text: string): string {\n  const swapped = swap(text, 1);\n  return String(swapped);\n}\n",
    );
    let view = program.traced();
    let found = origin(&view, UseKind::Value, ("use", "swapped"));
    assert_eq!(
        lost(&program, found),
        (
            LossStage::Frontend,
            "type-level",
            "T extends string ? number : string"
        )
    );
}

/// The frontend's record is what says so. Without it, the same use is traced
/// to nothing that is explained: provenance that disappears is noticed.
#[test]
fn a_lost_record_leaves_the_use_unexplained() {
    let program = typescript(
        "export function use(text: string): string {\n  const found = JSON.parse(text);\n  return String(found);\n}\n",
    );
    let place = ("use", "found");
    let recorded = program.traced();
    assert_eq!(
        lost(&program, origin(&recorded, UseKind::Value, place)),
        (LossStage::Source, "external-type", "JSON.parse(text)")
    );
    let bare = program.traced_with(&[]);
    assert_ne!(
        origin(&bare, UseKind::Value, place).reason,
        "external-type",
        "nothing recorded it"
    );
}

/// No argument says what the parameter is, and the function is generic all the
/// same: the type is lost at the call that leaves it open.
#[test]
fn a_type_parameter_a_call_leaves_open_is_lost_at_the_call() {
    let typescript = typescript(
        "function none<T>(): T[] {\n  return [];\n}\n\
         export function use(): number {\n  const empty = none();\n  return empty.length;\n}\n",
    );
    let python = python(
        "from typing import TypeVar\n\nT = TypeVar(\"T\")\n\n\ndef none() -> list[T]:\n    return []\n\n\n\
         def use() -> int:\n    empty = none()\n    return len(empty)\n",
    );
    for (program, lost_as) in [
        (typescript, (LossStage::Frontend, "unfilled-generic")),
        (python, (LossStage::CallSite, "erased-generic")),
    ] {
        let view = program.traced();
        let found = origin(&view, UseKind::Value, ("use", "empty"));
        assert_eq!((found.stage, found.reason.as_str()), lost_as, "{found:#?}");
        let span = found.span.expect("a place in the source");
        assert_eq!(
            program.text.get(
                usize::try_from(span.start).expect("a place in the text")
                    ..usize::try_from(span.end).expect("a place in the text")
            ),
            Some("none()"),
            "{found:#?}"
        );
    }
}

/// A use of the optimized body needs the value's own type.
#[test]
fn a_use_of_the_optimized_body_is_named() {
    let program = typescript(
        "function size<T extends string | number>(value: T): number {\n  \
         return typeof value === 'string' ? value.length : 0;\n}\n\
         export function use(): number {\n  return size('a');\n}\n",
    );
    let view = program.traced();
    let found = origin(&view, UseKind::Value, ("size", "value"));
    assert_eq!(
        (found.stage, found.reason.as_str(), found.owner.as_str()),
        (LossStage::BodyUse, "erased-generic", "size"),
        "{found:#?}"
    );
}

/// A temporary only optimized MIR has is traced through the function it is the
/// result of.
#[test]
fn a_temporary_of_mir_is_traced_through_the_call_that_made_it() {
    let program = python(
        "def kept(value: object) -> object:\n    return value\n\n\n\
         def use() -> int:\n    return len(str(kept(\"a\")))\n",
    );
    let view = program.traced();
    let call = uses(&view, UseKind::Call, ("use", "_"));
    let [only] = call.as_slice() else {
        panic!("{call:#?}");
    };
    assert_eq!(only.hir, None, "HIR has no such local");
    assert_eq!(
        only.through.first().map(String::as_str),
        Some("<result> of kept")
    );
    assert_eq!(
        lost(&program, &view.origins[only.origin]),
        (LossStage::Source, "source-unknown", "object")
    );
}

/// A typed value handed to an erased parameter is adapted, and the result is
/// adapted back to the declared type: both conversions name the parameter that
/// asked for them.
#[test]
fn a_conversion_and_its_way_back_have_the_cause_of_the_slot_between() {
    let typescript = typescript(
        "interface Point { x: number }\n\
         function pick(value: unknown): Point {\n  return value as Point;\n}\n\
         export function use(point: Point): number {\n  return pick(point).x;\n}\n",
    );
    let python = python(
        "from typing import Any\n\n\ndef pick(value: Any) -> list[int]:\n    kept: list[int] = value\n    return kept\n\n\n\
         def use(point: list[int]) -> int:\n    return len(pick(point))\n",
    );
    for (program, spelled) in [(typescript, "unknown"), (python, "Any")] {
        let view = program.traced();
        for kind in [UseKind::Erases, UseKind::Restores] {
            let found: Vec<&ErasedUse> = view
                .uses
                .iter()
                .filter(|found| found.kind == kind)
                .collect();
            let [only] = found.as_slice() else {
                panic!("{kind:?}: {:#?}", view.uses);
            };
            let (stage, _, at) = lost(&program, &view.origins[only.origin]);
            assert_eq!((stage, at), (LossStage::Source, spelled), "{kind:?}");
        }
    }
}

/// What a source makes dynamic stays a boundary, in either language, and is
/// never counted as avoidable.
#[test]
fn a_genuine_boundary_is_one() {
    let typescript = typescript(
        "export function use(value: unknown): boolean {\n  return typeof value === 'string';\n}\n",
    );
    let python = python("def use(value: object) -> bool:\n    return isinstance(value, str)\n");
    for program in [typescript, python] {
        let view = program.traced();
        let found = origin(&view, UseKind::Value, ("use", "value"));
        assert_eq!(
            (found.stage, found.class),
            (LossStage::Source, Some(smelt_hir::ErasureClass::Legitimate)),
            "{found:#?}"
        );
    }
}

/// Two functions hand an erased value on. Their parameters are erased for the
/// first one's reason, and the program has one origin, not three.
#[test]
fn a_chain_of_callers_is_one_origin() {
    let program = typescript(
        "function last(value: unknown): unknown {\n  return value;\n}\n\
         function middle(text: string) {\n  const found = last(text);\n  return found;\n}\n\
         export function first() {\n  const got = middle('a');\n  return got;\n}\n",
    );
    let view = program.traced();
    let origins: std::collections::BTreeSet<usize> =
        view.uses.iter().map(|found| found.origin).collect();
    let results: Vec<_> = [("middle", "found"), ("first", "got")]
        .into_iter()
        .map(|place| lost(&program, origin(&view, UseKind::Value, place)))
        .collect();
    // `last` spells `unknown` twice: for what it takes and for what it gives.
    assert!(origins.len() <= 2, "{:#?}", view.origins);
    assert_eq!(
        results,
        [(LossStage::Source, "source-unknown", "unknown"); 2]
    );
}

/// HIR has a type for the result kept between calls, and optimized MIR has not:
/// the variable says that MIR lost it, and so does what the closure captures.
#[test]
fn a_type_hir_has_and_optimized_mir_does_not_is_lost_there() {
    let program = typescript(
        "function once<F extends (() => any) | ((...args: any[]) => void)>(func: F): F {\n  \
         let called = false;\n  let cache: ReturnType<F>;\n  \
         return function (...args: Parameters<F>): ReturnType<F> {\n    \
         if (!called) {\n      called = true;\n      cache = func(...args);\n    }\n    \
         return cache;\n  } as F;\n}\n\
         export function wrap(func: unknown): unknown {\n  return once(func as any);\n}\n",
    );
    let view = program.traced();
    for (kind, owner) in [
        (UseKind::Value, "once"),
        (UseKind::Capture, "closure#0 in once"),
    ] {
        assert_eq!(
            lost(&program, origin(&view, kind, (owner, "cache"))),
            (LossStage::Mir, "erased-generic", "cache"),
            "{owner}"
        );
    }
}

/// An erased argument is lost where it is given: the generic functions it goes
/// through keep their type parameters, so nothing in them is erased for it.
///
/// Corrected expectation. Old requirement: one erased argument erased `inner`
/// and `middle` for every caller, and each use there named the argument.
#[test]
fn an_erased_argument_is_lost_in_its_caller_alone() {
    let program = typescript(
        "function inner<T extends object>(value: T): T {\n  return value;\n}\n\
         function middle<T extends object>(value: T): T {\n  return inner(value);\n}\n\
         export function outer(text: string): boolean {\n  return middle(JSON.parse(text)) === null;\n}\n",
    );
    let view = program.traced();
    for owner in ["inner", "middle"] {
        assert_eq!(
            uses(&view, UseKind::Value, (owner, "value")).len(),
            0,
            "{owner}"
        );
    }
    let behind: std::collections::BTreeSet<usize> =
        view.uses.iter().map(|found| found.origin).collect();
    assert_eq!(behind.len(), 1, "{:#?}", view.origins);

    // Python's frontend makes a function for the call instead.
    let specialized = python(
        "from typing import Any, Hashable, TypeVar\n\nT = TypeVar(\"T\", bound=Hashable)\n\n\n\
         def inner(value: T) -> T:\n    return value\n\n\n\
         def outer(value: Any) -> bool:\n    return inner(value) is None\n",
    );
    let python_view = specialized.traced();
    for owner in ["outer", "inner$any"] {
        assert_eq!(
            lost(
                &specialized,
                origin(&python_view, UseKind::Value, (owner, "value"))
            ),
            (LossStage::Source, "explicit-any", "Any"),
            "{owner}"
        );
    }
}

/// The call that reaches an implementation is what makes its loss a cause of
/// the caller. When it is gone, so are the uses behind it.
#[test]
fn an_implementation_no_longer_reached_leaves_no_use() {
    let program = |body: &str| {
        typescript(&format!(
            "function wide(value: unknown): unknown {{\n  return value;\n}}\n\
             export function use(): string {{\n  const got = {body};\n  return String(got);\n}}\n"
        ))
    };
    let reached = program("wide('a')").traced();
    assert_eq!(uses(&reached, UseKind::Value, ("use", "got")).len(), 1);
    let gone = program("'a'").traced();
    assert_eq!(uses(&gone, UseKind::Value, ("use", "got")).len(), 0);
}

/// A value that two losses reach stays erased when only one of them is given a
/// type, so the use names the other one too. One loss reached twice is one.
#[test]
fn a_second_loss_behind_a_use_is_named() {
    let program = typescript(
        "export function use(a: unknown, text: string, flag: boolean) {\n  \
         const both = flag ? a : JSON.parse(text);\n  const one = flag ? a : a;\n  return [both, one];\n}\n",
    );
    let view = program.traced();
    let both = uses(&view, UseKind::Value, ("use", "both"));
    let spelled = |at: usize| lost(&program, &view.origins[at]).2;
    let [found] = both.as_slice() else {
        panic!("{:#?}", view.uses);
    };
    let mut causes = vec![spelled(found.origin)];
    causes.extend(found.also.map(spelled));
    causes.sort_unstable();
    assert_eq!(causes, ["JSON.parse(text)", "unknown"], "{found:#?}");
    let one = uses(&view, UseKind::Value, ("use", "one"));
    assert!(one.iter().all(|once| once.also.is_none()), "{one:#?}");
}

/// Every kind of place that keeps a value is one of the uses.
#[test]
fn every_kind_of_place_is_a_use() {
    let program = typescript(
        "class Box {\n  held: unknown = 1;\n}\nlet global: unknown = 2;\n\
         export function use(value: unknown, box: Box, one: string | unknown[]): unknown {\n  \
         box.held = value;\n  global = value;\n  const all = [value];\n  \
         const later = () => value;\n  return all.length > 1 ? later() : box.held;\n}\n",
    );
    let view = program.traced();
    let kinds: std::collections::BTreeSet<UseKind> =
        view.uses.iter().map(|found| found.kind).collect();
    for kind in [
        UseKind::Value,
        UseKind::Read,
        UseKind::Call,
        UseKind::Write,
        UseKind::Return,
        UseKind::Capture,
        UseKind::Element,
        UseKind::UnionArm,
        UseKind::Slot,
    ] {
        assert!(kinds.contains(&kind), "{kind:?} is missing: {kinds:?}");
    }
    assert!(
        view.origins
            .iter()
            .zip(0..)
            .filter(|(_, at)| view.uses.iter().any(|found| found.origin == *at))
            .all(|(found, _)| found.stage != LossStage::Unexplained),
        "{:#?}",
        view.origins
    );
}

/// Asking changes nothing: the program is measured and emitted alike before
/// and after.
#[test]
fn tracing_changes_neither_the_counts_nor_the_program() {
    let program = typescript(
        "function pair<T>(value: T): T[] {\n  return [value, value];\n}\n\
         export function use(value: unknown): number {\n  return pair(value).length;\n}\n",
    );
    let mut mir = smelt_mir::lower_hir(&program.krate).expect("MIR");
    smelt_mir::opt::optimize(&mut mir);
    let read = |of: &Mir| {
        (
            measure_typedness(of).expect("measured").files,
            emit_source(of).expect("emitted"),
        )
    };
    let before = read(&mir);
    drop(program.traced());
    let settled = SettledProgram::of(&mir).expect("settled");
    let prepared = settled.prepare().expect("prepared");
    let texts = HashMap::from([(FileId(0), program.text.clone())]);
    let view = prepared.trace_erasure(&Lowered {
        krate: &program.krate,
        erasures: &program.krate.erasures,
        texts: &texts,
    });
    assert!(view.is_ok());
    assert_eq!(read(&mir), before);
}

/// The value untyped code calls in place of a generic function is no body of
/// the program: neither the metric nor the trace counts it.
#[test]
fn the_declared_value_of_a_generic_function_is_not_counted() {
    let program = typescript(include_str!(
        "../../../smelt-transpiler/tests/fixtures/node-parity/erased_generic_values.ts"
    ));
    let mut mir = smelt_mir::lower_hir(&program.krate).expect("MIR");
    smelt_mir::opt::optimize(&mut mir);
    crate::settle_declared_values(&mut mir);
    assert!(
        mir.closures
            .iter()
            .any(|closure| mir.is_declared_value(closure))
    );
    let view = program.traced();
    let measured = measure_typedness(&mir).expect("measured").files;
    for file in view.totals.keys() {
        assert_eq!(
            Some(view.counted(file)),
            measured.get(file).copied(),
            "{file}"
        );
    }
}
