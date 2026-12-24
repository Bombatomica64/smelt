//! What each call lands in, what it enters and why (`attribute_calls`).
//!
//! The typedness metric classes a call by its destination. These tests pin
//! what it cannot say: how typed the implementation behind the call is.

use super::*;
use crate::{
    CallAttribution, CallKind, CallTarget, CauseStage, Implementation, Typedness, attribute_calls,
    measure_typedness,
};

/// Lower TypeScript to optimized MIR, with the erasures its frontend recorded,
/// and attribute its calls.
fn attributed(ts: &str) -> (Mir, Vec<CallAttribution>) {
    let mut ctx = HirCtx::new();
    assert!(to_hir(ts, FileId(0), &mut ctx).is_ok(), "HIR");
    let Ok(mut mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering failed");
    };
    smelt_mir::opt::optimize(&mut mir);
    let Ok(attributions) = attribute_calls(&mir, &ctx.krate.erasures) else {
        panic!("attribution failed");
    };
    (mir, attributions.calls)
}

/// The implementation the only call of `name` enters, with that call.
fn entered<'calls>(
    calls: &'calls [CallAttribution],
    name: &str,
) -> (&'calls CallAttribution, &'calls Implementation) {
    let found: Vec<_> = calls
        .iter()
        .filter_map(|call| {
            let CallTarget::Known(implementation) = &call.target else {
                return None;
            };
            (implementation.name == name).then_some((call, &**implementation))
        })
        .collect();
    let [only] = found.as_slice() else {
        panic!("{} calls enter `{name}`: {calls:#?}", found.len());
    };
    *only
}

/// The only call `owner` makes.
fn made_by<'calls>(calls: &'calls [CallAttribution], owner: &str) -> &'calls CallAttribution {
    let found: Vec<_> = calls.iter().filter(|call| call.owner == owner).collect();
    let [only] = found.as_slice() else {
        panic!("{} calls in `{owner}`: {calls:#?}", found.len());
    };
    only
}

/// Only the callee's parameter type changes between the two programs. The call
/// still lands in an `f64`, so the metric counts the same calls in the same
/// classes; the implementation it enters goes from typed to erased.
#[test]
fn a_target_abi_change_shows_while_the_destination_stays_concrete() {
    let program = |parameter: &str| {
        attributed(&format!(
            "function size(value: {parameter}): number {{\n  return String(value).length;\n}}\n\
             export function use(): number {{\n  return size(\"abc\");\n}}\n"
        ))
    };
    let (typed_mir, typed_calls) = program("string");
    let (erased_mir, erased_calls) = program("unknown");

    let calls = |mir: &Mir| measure_typedness(mir).map(|counts| counts.total().calls);
    assert_eq!(calls(&typed_mir).ok(), calls(&erased_mir).ok());

    let (typed_call, typed) = entered(&typed_calls, "size");
    let (erased_call, erased) = entered(&erased_calls, "size");
    for call in [typed_call, erased_call] {
        assert_eq!(call.counted, Some(Typedness::Concrete));
        assert_eq!(
            call.result.as_ref().map(|result| result.rust.as_str()),
            Some("f64")
        );
    }
    assert_eq!(
        (typed.definition, typed.cause.as_ref()),
        (Typedness::Concrete, None)
    );
    assert_eq!(erased.definition, Typedness::Erased);
    let cause = erased.cause.as_ref();
    assert_eq!(cause.map(|first| first.stage), Some(CauseStage::Frontend));
    assert!(
        cause.is_some_and(|first| first.detail.starts_with("value: source-unknown")),
        "{cause:?}"
    );
}

/// A function value from outside has no known implementation; an erased
/// function has a known one, that is erased. The two are never one class, and
/// neither is a runtime operation.
#[test]
fn no_known_target_is_not_an_erased_target() {
    let (_, calls) = attributed(
        r"
function describe(value: unknown): unknown {
  return value;
}
export function through(run: (text: string) => string): string {
  return run('a');
}
export function direct(): unknown {
  return describe('a');
}
",
    );
    let through = made_by(&calls, "through");
    assert_eq!(through.counted, Some(Typedness::Concrete));
    assert!(
        matches!(&through.target, CallTarget::Unknown { reason } if reason == "a parameter"),
        "{through:#?}"
    );
    let (_, erased) = entered(&calls, "describe");
    assert_eq!(erased.definition, Typedness::Erased);
}

/// A generic definition is typed; what a call enters is its instance. The
/// recursion through `unknown` erases the instance and not the definition.
#[test]
fn a_generic_definition_can_be_entered_erased() {
    let (_, calls) = attributed(
        r"
function pair<T>(value: T): T[] {
  return [value, value];
}
export function typed(): number[] {
  return pair(1);
}
export function erased(value: unknown): unknown[] {
  return pair(value);
}
export function forwarded<T>(value: T): T[] {
  return pair(value);
}
",
    );
    let instance = |owner: &str| {
        let call = made_by(&calls, owner);
        let CallTarget::Known(target) = &call.target else {
            panic!("{call:#?}");
        };
        let [argument] = target.type_arguments.as_slice() else {
            panic!("{target:#?}");
        };
        assert_eq!(target.definition, Typedness::Generic, "{owner}");
        assert!(argument.lifted, "{owner}");
        (target.instance, argument.ty.rust.clone())
    };
    assert_eq!(instance("typed"), (Typedness::Concrete, "f64".to_owned()));
    assert_eq!(
        instance("erased"),
        (Typedness::Erased, "SmeltUnknown".to_owned())
    );
    assert_eq!(instance("forwarded"), (Typedness::Generic, "T".to_owned()));
    let erased = made_by(&calls, "erased");
    let CallTarget::Known(target) = &erased.target else {
        panic!("{erased:#?}");
    };
    assert_eq!(
        target.cause.as_ref().map(|cause| cause.stage),
        Some(CauseStage::CallSite)
    );
}

/// `outer` forwards to `inner`, which is not generic yet in the first trial
/// round: that round erased both. The last round kept both generic, and the
/// discarded one leaves no reason behind.
#[test]
fn a_discarded_trial_leaves_no_reason() {
    let (_, calls) = attributed(
        r"
export function inner<T>(xs: T[], cb: (v: T) => boolean): T[] {
  return xs.filter(cb);
}
export function outer<T>(xs: T[], cb: (v: T) => boolean): T[] {
  return inner(xs, cb);
}
",
    );
    let (call, inner) = entered(&calls, "inner");
    assert_eq!(call.owner, "outer");
    assert_eq!(
        (inner.definition, inner.instance),
        (Typedness::Generic, Typedness::Generic)
    );
    assert_eq!(inner.cause, None);
}

/// Every spelling of a call through a value is a call: a statement, a spread
/// argument list, a call under a handler, a method of a type parameter's
/// bound. A closure written in the program is found behind its variable.
#[test]
fn every_kind_of_call_is_attributed() {
    let (mir, calls) = attributed(
        r"
interface Named { label(): string }
export function closure(): number {
  const twice = (value: number): number => value * 2;
  const alias = twice;
  return alias(2);
}
export function spread(join: (...parts: string[]) => string, parts: string[]): string {
  return join(...parts);
}
export function handled(run: () => string): string {
  try {
    return run();
  } catch {
    return '';
  }
}
export function bound<T extends Named>(item: T): string {
  return item.label();
}
",
    );
    let closure = made_by(&calls, "closure");
    assert_eq!(closure.kind, CallKind::Closure);
    assert!(
        matches!(&closure.target, CallTarget::Known(target)
            if target.name.starts_with("twice") && target.definition == Typedness::Concrete),
        "{closure:#?}"
    );
    let spread = made_by(&calls, "spread");
    assert!(
        matches!(
            spread.kind,
            CallKind::Closure | CallKind::ClosureSpread | CallKind::ClosureRest
        ),
        "{spread:#?}"
    );
    let handled = made_by(&calls, "handled");
    assert_eq!((handled.kind, handled.handled), (CallKind::Indirect, true));
    assert_eq!(made_by(&calls, "bound").kind, CallKind::BoundMethod);

    let counted = calls.iter().filter(|call| call.counted.is_some()).count();
    assert_eq!(
        measure_typedness(&mir)
            .ok()
            .map(|counts| counts.total().calls.total()),
        Some(counted),
        "the attribution covers the calls the metric counts"
    );
}

/// A parameter is blamed on the decision recorded in its own declaration, not
/// on its neighbour's.
#[test]
fn a_reason_belongs_to_its_own_parameter() {
    let (_, calls) = attributed(
        r"
function pick(first: unknown, second: number, third: unknown): number {
  return second;
}
export function use(): number {
  return pick('a', 1, 'b');
}
",
    );
    let (_, pick) = entered(&calls, "pick");
    let causes: Vec<_> = pick
        .parameters
        .iter()
        .map(|slot| (slot.name.as_str(), slot.cause.is_some()))
        .collect();
    assert_eq!(
        causes,
        [("first", true), ("second", false), ("third", true)]
    );
}

/// A generic the crate-wide decision erased names the stage that decided it:
/// the lift gate, or the trial render of its body.
#[test]
fn a_demoted_generic_names_the_stage_that_demoted_it() {
    let (_, calls) = attributed(
        r#"
function tag<T>(value: T): string {
  return typeof value === "string" ? "text" : `${value ?? "none"}`;
}
function total<T extends { [key: string]: number }>(value: T): number {
  let sum = 0;
  for (const key of Object.keys(value)) sum += value[key]!;
  return sum;
}
export function use(): string {
  return tag(1);
}
export function measure(): number {
  return total({ size: 3 });
}
"#,
    );
    for (name, stage) in [
        ("tag", CauseStage::BodyTrial),
        ("total", CauseStage::LiftGate),
    ] {
        let (call, target) = entered(&calls, name);
        assert_eq!(call.counted, Some(Typedness::Concrete), "{name}");
        assert_eq!(target.definition, Typedness::Erased, "{name}");
        assert_eq!(
            target.cause.as_ref().map(|cause| cause.stage),
            Some(stage),
            "{name}: {:?}",
            target.cause
        );
    }
}

/// A read or a call counts the same whether it lands in a local's declaration
/// or in a later assignment to it. Which of the two MIR holds depends on where
/// a pass places the declaration, which says nothing about types.
#[test]
fn a_declaration_and_an_assignment_count_alike() {
    let (declared, _) = attributed(
        r"
interface Named { label(): string; size: number }
export function calls(run: () => unknown, join: (...parts: string[]) => string, parts: string[]): string {
  const first = run();
  const second = join(...parts);
  return typeof first + second;
}
export function reads(at: number, xs: string[], held: { name: string } | undefined, anything: unknown[]): string {
  const x = xs[at];
  const name = held?.name;
  const other = anything[at];
  return `${x} ${name} ${typeof other}`;
}
export function bound<T extends Named>(item: T): string {
  const size = item.size;
  const label = item.label();
  return label + size;
}
",
    );
    let mut assigned = declared.clone();
    let blocks = assigned
        .functions
        .iter_mut()
        .flat_map(|function| &mut function.blocks);
    for statement in blocks.flat_map(|block| &mut block.statements) {
        if let smelt_mir::Statement::Assign { dest, value } = statement {
            *statement = smelt_mir::Statement::AssignPlace {
                place: smelt_mir::Place::Local(*dest),
                value: value.clone(),
            };
        }
    }
    let total = |mir: &Mir| measure_typedness(mir).map(|counts| counts.total());
    let (Ok(before), Ok(after)) = (total(&declared), total(&assigned)) else {
        panic!("measuring failed");
    };
    assert!(
        before.calls.total() >= 3 && before.reads.total() >= 4 && before.calls.erased > 0,
        "{before:#?}"
    );
    assert_eq!(before, after);
}
