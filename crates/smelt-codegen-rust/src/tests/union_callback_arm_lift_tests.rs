//! A callback that is one arm of a union parameter, and the type-parameter
//! arm of a generic union enum.
//!
//! Requirements, independent of the implementation:
//!
//! * Type preservation: a callback stored as one arm of a union parameter
//!   (`test: ((item: T) => boolean) | [number]`) does not stop `T` lifting,
//!   when another parameter (`items: T[]`) lets a call site infer it. The
//!   union is the generic enum `SmeltUnionN<T>`, whose function arm holds
//!   `Rc<dyn Fn(&T, ..)>`. Without such a source each call names `T`. With `T`
//!   nested inside the callback's own parameters, the function still demotes.
//! * Behaviour (Node parity, `union_callback_arm_lift`): a `T` arm may hold a
//!   value of any kind at run time, so `typeof`, `Array.isArray` and a guard
//!   narrowing past the arm read its value. A union converted into a smaller
//!   one with the same `T` arm maps arm by arm and is never wrapped whole into
//!   that `T` arm.

use super::*;
use crate::startup::Startup;

const FIXTURE: &str = r"
export function firstMatch<T>(items: readonly T[], test: ((item: T, index: number) => boolean) | [number]): T | undefined {
  for (let index = 0; index < items.length; index += 1) {
    const item = items[index];
    if (Array.isArray(test)) {
      if (index === test[0]) {
        return item;
      }
    } else if (test(item, index)) {
      return item;
    }
  }
  return undefined;
}

export function onlyCallback<T>(test: ((item: T) => boolean) | string): number {
  return typeof test === 'string' ? 1 : 2;
}

export function nestedCallback<T>(items: readonly T[], test: ((inner: (value: T) => void) => void) | string): number {
  return typeof test === 'string' ? items.length : 0;
}

export function describeChoice<T>(items: readonly T[], choice: T | [number] | string): string {
  if (typeof choice === 'string') {
    return 'name ' + choice;
  }
  const rest = choice;
  const kind = typeof rest;
  if (Array.isArray(rest)) {
    return 'index ' + String(items[rest[0]]);
  }
  return 'item ' + kind;
}
";

#[test]
fn a_callback_arm_of_a_union_parameter_lifts_its_type_parameter() {
    let source = source_for(FIXTURE);
    let signature = rust_items(&source, &["sig first_match"]);
    assert!(
        signature.starts_with("fn first_match<T: ")
            && signature.contains("(items: SmeltList<T>, test: SmeltUnion")
            && signature.contains("<T>) -> Option<T>"),
        "`T` is inferred from `items` and the union is generic over it: {signature}"
    );
    assert!(
        source.contains("(::std::rc::Rc<dyn Fn(&T, f64) -> bool>)"),
        "the enum's callback arm holds `Rc<dyn Fn(&T, f64) -> bool>`:\n{source}"
    );
}

#[test]
fn a_callback_arm_is_enough_and_a_callback_in_a_callback_is_not() {
    let source = source_for(FIXTURE);
    let signature = rust_items(&source, &["sig only_callback"]);
    assert!(
        signature.starts_with("fn only_callback<T: ")
            && signature.contains("(test: SmeltUnion")
            && signature.contains("<T>) -> f64"),
        "a call names the `T` only the callback arm spells: {signature}"
    );
    let nested = rust_items(&source, &["sig nested_callback"]);
    assert!(
        !nested.starts_with("fn nested_callback<"),
        "`T` nested in the callback's own parameter is not liftable: {nested}"
    );
}

#[test]
fn a_type_parameter_arm_answers_typeof_and_array_tests_from_its_value() {
    let source = source_for(FIXTURE);
    let body = rust_fn(&source, "describe_choice");
    assert!(
        body.contains(
            "(smelt_arm) => smelt_typeof(&(smelt_arm.clone()).smelt_into_shared_unknown())"
        ),
        "`typeof` asks the `T` arm's value:\n{body}"
    );
    assert!(
        body.contains("(smelt_arm) => matches!(smelt_arm.clone().into_smelt_unknown(), SmeltUnknown::Array(_))"),
        "`Array.isArray` asks the `T` arm's value:\n{body}"
    );
}

#[test]
fn narrowing_to_a_smaller_union_maps_the_type_parameter_arm() {
    let source = source_for(FIXTURE);
    let body = rust_fn(&source, "describe_choice");
    let assignment = body
        .lines()
        .find(|line| line.trim_start().starts_with("rest = "))
        .unwrap_or_else(|| panic!("no assignment to `rest`:\n{body}"));
    assert!(
        assignment.trim_start().starts_with("rest = match choice {")
            && !assignment.contains(".into_smelt_unknown())"),
        "the narrowed union maps arm by arm, not wrapped whole into its `T` arm: {assignment}"
    );
}

/// A concrete union passed to a callee whose own union keeps its type
/// parameter erased (`D` has no inference source outside the union) is erased
/// whole at the call, as before the free-`T`-arm rules. That conversion never
/// spells the callee's union in the caller, so the caller records no erasure
/// of it: the one `erased-union` record is the callee's own parameter.
/// Rendering the target before deciding on the whole-union conversion used to
/// add a phantom avoidable record per call site (date-fns' `toDate(date)`
/// callers, 61 of them).
#[test]
fn erasing_the_whole_union_at_a_call_records_no_erasure_at_the_caller() {
    const ERASED_CALLEE: &str = r"
export function stamp<D extends Date>(argument: D | number | string): number {
  return typeof argument === 'number' ? argument : 0;
}
export function useStamp(value: Date | number | string): number {
  return stamp(value);
}
";
    let mut ctx = HirCtx::new();
    assert!(to_hir(ERASED_CALLEE, FileId(0), &mut ctx).is_ok(), "HIR");
    let Ok(mut mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering failed");
    };
    smelt_mir::opt::optimize(&mut mir);
    let Ok(settled) = SettledProgram::of(&mir) else {
        panic!("settling failed");
    };
    let Ok(program) = settled.prepare() else {
        panic!("planning failed");
    };
    let Ok(root) = crate_builder::emit_root(
        &program,
        GeneratedAllocator::System,
        Startup::default(),
        |_function, _context| crate_builder::FreeFunctionHome::Root,
    ) else {
        panic!("emission failed");
    };
    let source = root.source();
    assert!(
        rust_items(&source, &["sig stamp"]).contains("argument: SmeltUnknown"),
        "the callee's union stays erased:\n{source}"
    );
    let caller_start = ERASED_CALLEE
        .find("export function useStamp")
        .and_then(|offset| u32::try_from(offset).ok())
        .unwrap_or(u32::MAX);
    let at_caller: Vec<_> = root
        .erasures
        .iter()
        .filter(|record| {
            record.reason == smelt_hir::ErasureReason::ErasedUnion
                && record.span.start >= caller_start
        })
        .collect();
    assert!(
        at_caller.is_empty(),
        "the caller records an erasure for a conversion it never spells: {at_caller:?}"
    );
}
