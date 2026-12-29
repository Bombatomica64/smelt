//! The instances of generic functions, as their callers ask for them.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// What every type parameter of the fixture is bounded by.
const BOUNDS: &str =
    ": Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + SmeltPyTyped + 'static";

/// Rule: a generic function has the types its callers ask for: at two data
/// classes, through an alias of one, from another generic at its own parameter,
/// from itself, and from a caller that knows no type.
///
/// Behaviour, against `CPython`: identity, writes, exceptions and the order of
/// a mutual recursion's steps. Type preservation: the `Any` caller has its own
/// instance, a nested `def` may name its type parameter as the function around
/// it does (before, that did not compile), and only `nest`, which asks for an
/// ever larger type, takes the erased value.
#[test]
fn an_instance_has_the_types_its_callers_ask_for() -> TestResult {
    let program = verified_program("generic_requests")?.replace(BOUNDS, "");
    for signature in [
        "fn empty<V>() -> SmeltList<V> {",
        "fn limited<V>(n: SmeltPyInt) -> ::std::rc::Rc<dyn Fn(&V) -> SmeltList<V>> {",
        "fn limited_any(n: SmeltPyInt) -> ::std::rc::Rc<dyn Fn(SmeltPyValue) -> SmeltList<SmeltPyValue>> {",
        "fn through<W>(items: SmeltList<W>) -> SmeltList<W> {",
        "fn swap<A, B>(a: A, b: B, n: &SmeltPyInt) -> String {",
        "fn nest(value: SmeltUnknown, depth: &SmeltPyInt) -> SmeltPyInt {",
        "fn inner__smelt_of_outer<T>(held: T) -> SmeltList<T> {",
        "fn checked<T>(item: T, holds: Option<::std::rc::Rc<dyn Fn(&T) -> bool>>) -> Result<T, ",
        "fn largest<T, F0: Fn(&T) -> SmeltPyInt + ?Sized>(items: &SmeltList<T>, measure: &F0) -> Option<T> {",
    ] {
        ensure(
            program.contains(signature),
            format!("no `{signature}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Rule: a nested `def` that names its type parameter as the function around it
/// does has its own, also where it reads a local of the outer one's type.
///
/// Behaviour, against `CPython`: what each prints. Type preservation: both
/// parameters are generics of the function the nested one becomes. Before, Rust
/// refused the name declared twice.
#[test]
fn a_nested_function_may_reuse_the_name_of_a_type_parameter() -> TestResult {
    let program = verified_program("shadowed_type_parameters")?
        .replace(": Clone + Default + SmeltPyTyped + 'static", "");
    for signature in [
        "fn inner__smelt_of_outer<T>(n: SmeltPyInt, held: T) -> ",
        "fn shown__smelt_of_twin<T, T2>(item: T, held: T2) -> String {",
        "fn shown__smelt_of_layered<T, T2>(others: &SmeltList<T>, held: T2, more: SmeltList<T2>) -> ",
    ] {
        ensure(
            program.contains(signature),
            format!("no `{signature}`:\n{program}"),
        )?;
    }
    Ok(())
}
