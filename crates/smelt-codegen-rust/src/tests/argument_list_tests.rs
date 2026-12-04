//! Argument-list type parameters (Rule A of
//! `docs/design/variadic-callable-generics.md`) and the pass that settles the
//! ones the crate does not lift (`argument_lists.rs`).
//!
//! Requirements:
//!
//! * Type preservation: a list its declaration lifts is a Rust tuple
//!   parameter (`Rc<dyn Fn(A) -> R>`), instantiated per call site.
//! * A list that does not lift reads exactly as the source erased before the
//!   rule: the erased rest list `SmeltList<SmeltUnknown>`, never the scalar
//!   carrier (which would take ONE argument).
//! * A list handed to a demoted function's list is erased with it, the pass
//!   records each list it erases, and it is idempotent. (The crate's lifting
//!   decision demotes such a caller in the same round; no corpus program needs
//!   a second round, which the pass's loop is there to reach should a
//!   rewrite ever change a decision.)

use super::*;

/// `once` lifts its list; `ignoring` is demoted by a call site that binds no
/// tuple (an erased callback), and `relay` hands its own list to `ignoring`,
/// so it is demoted with it.
const CASCADE: &str = r"
export function once<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => R {
  let done = false;
  let result: R | undefined;
  return (...args: A): R => {
    if (!done) {
      done = true;
      result = f(...args);
    }
    return result as R;
  };
}
export function ignoring<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => R {
  return (...args: A): R => f(...args);
}
export function relay<B extends unknown[], R>(g: (...args: B) => R): (...args: B) => R {
  return ignoring(g);
}
const erased: any = (x: number) => x;
const add = (a: number, b: number): number => a + b;
export const viaErased = ignoring(erased);
export const viaRelay = relay(add);
export const typed = once(add);
";

/// The MIR of `ts`, optimized as the transpiler hands it to the backend.
fn mir_for(ts: &str) -> Mir {
    let mut ctx = HirCtx::new();
    assert!(to_hir(ts, FileId(0), &mut ctx).is_ok(), "HIR");
    let mut mir = match smelt_mir::lower_hir(&ctx.krate) {
        Ok(mir) => mir,
        Err(_) => panic!("MIR lowering failed"),
    };
    smelt_mir::opt::optimize(&mut mir);
    mir
}

#[test]
fn lifted_list_is_a_tuple_type_parameter() {
    let source = source_for(CASCADE);
    let once = rust_fn(&source, "once");
    assert!(
        once.contains("f: ::std::rc::Rc<dyn Fn(A) -> R>"),
        "a lifted list is one tuple parameter, got:\n{once}"
    );
}

#[test]
fn unlifted_lists_settle_to_the_erased_rest_list() {
    let mut mir = mir_for(CASCADE);
    let records = match settle_argument_lists(&mut mir) {
        Ok(records) => records,
        Err(err) => panic!("settle pass: {err}"),
    };
    let named = |prefix: &str| {
        records
            .iter()
            .any(|record| record.detail.starts_with(prefix))
    };
    assert!(
        named("A of ignoring"),
        "ignoring's list is erased: {records:?}"
    );
    assert!(
        named("B of relay"),
        "relay's list is erased once ignoring's is: {records:?}"
    );
    assert!(!named("A of once"), "once's list lifts: {records:?}");
    // A second run is a no-op: the program is marked settled.
    match settle_argument_lists(&mut mir) {
        Ok(again) => assert!(again.is_empty(), "settling twice erased more: {again:?}"),
        Err(err) => panic!("settle pass: {err}"),
    }
    let source = source_for(CASCADE);
    // An erased rest-list function, as the source read before the rule: the
    // callable is the erased function, and the closure it wraps takes every
    // argument as ONE rest list (`relay` only forwards to `ignoring`).
    for name in ["ignoring", "relay"] {
        let function = rust_fn(&source, name);
        assert!(
            function.contains(&format!("fn {name}("))
                && function.contains(": SmeltErasedFunction) -> SmeltErasedFunction"),
            "an unlifted list function is the erased function, got:\n{function}"
        );
    }
    let ignoring = rust_fn(&source, "ignoring");
    assert!(
        ignoring.contains("move |closure_arg_0: SmeltList<SmeltUnknown>|"),
        "an unlifted list is the erased rest list, got:\n{ignoring}"
    );
}

/// Rule B: `keep` reads its callable-bounded `F` as `(...args: FArgs) =>
/// boolean` and every call binds a tuple, so the view lifts. `dropper` is
/// called with an erased callback, which binds no tuple, so its view is
/// dropped; `relay` hands its own argument list to `dropper`, so after the
/// drop restarts the list settling, `relay`'s list is erased with it.
const VIEWS: &str = r"
export function keep<F extends (...args: any[]) => boolean>(func: F): F {
  return ((...args: any[]) => !func(...args)) as F;
}
export function dropper<F extends (...args: any[]) => any>(func: F): (...args: Parameters<F>) => ReturnType<F> {
  return (...args: Parameters<F>) => func(...args);
}
export function relay<B extends unknown[], R>(g: (...args: B) => R): (...args: B) => unknown {
  return dropper(g);
}
const erased: any = (x: number) => x;
const isEven = (n: number): boolean => n % 2 === 0;
const add = (a: number, b: number): number => a + b;
export const odd = keep(isEven);
export const viaErased = dropper(erased);
export const viaRelay = relay(add);
";

#[test]
fn lifted_callable_view_is_a_function_of_its_argument_list() {
    let source = source_for(VIEWS);
    let keep = rust_fn(&source, "keep");
    assert!(
        keep.contains(
            "func: ::std::rc::Rc<dyn Fn(FArgs) -> bool>) -> ::std::rc::Rc<dyn Fn(FArgs) -> bool>"
        ),
        "a lifted view is the function of its argument list, got:\n{keep}"
    );
}

#[test]
fn dropped_callable_view_is_the_bound_and_restarts_the_lists() {
    let mut mir = mir_for(VIEWS);
    let records = match settle_argument_lists(&mut mir) {
        Ok(records) => records,
        Err(err) => panic!("settle pass: {err}"),
    };
    // A settled program declares no view and no part of a dropped one.
    for function in &mir.functions {
        for param in &function.type_params {
            assert!(param.callable_view.is_none(), "a settled view remains");
            let name = mir.symbols.get(param.name).unwrap_or("?");
            let owner = mir.symbols.get(function.name).unwrap_or("?");
            assert!(
                !(owner == "dropper" && (name == "FArgs" || name == "FRet")),
                "dropper's view is dropped, its part {name} remains"
            );
        }
    }
    // A dropped view leaves no record of its own; the list a caller handed
    // to it is erased, and recorded, in the settling that follows the drop.
    assert!(
        records
            .iter()
            .any(|record| record.detail.starts_with("B of relay")),
        "relay's list is erased once dropper's view is dropped: {records:?}"
    );
    assert!(
        !records.iter().any(|record| record.detail.contains("FArgs")),
        "a dropped view's parts are not recorded: {records:?}"
    );
    match settle_argument_lists(&mut mir) {
        Ok(again) => assert!(again.is_empty(), "settling twice erased more: {again:?}"),
        Err(err) => panic!("settle pass: {err}"),
    }
    let source = source_for(VIEWS);
    let dropper = rust_fn(&source, "dropper");
    assert!(
        dropper.contains("fn dropper(func: SmeltUnknown) -> SmeltErasedFunction")
            && dropper.contains("move |closure_arg_0: SmeltList<SmeltUnknown>|"),
        "a dropped view is the bound: the erased callee and the erased rest list, got:\n{dropper}"
    );
}
