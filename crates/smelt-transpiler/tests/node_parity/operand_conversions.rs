//! What an operator, a cast or a test makes of a value of each type.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

/// `Number(x)` of `undefined`, a function or a promise is `NaN`, that of a list
/// what its text is, also where the list may be absent or is one arm of a union.
/// All of them were `0`, or `NaN` for the arm.
///
/// Planted, each alone: an absent value that is `0` for both absences, an
/// optional object that is its absence, an object arm that is `NaN`.
#[test]
fn numbers_of_every_type() -> TestResult {
    verify_node_parity("numbers_of_every_type")
}

/// The truth of a value of each type, in a condition, a predicate and `!`. A
/// union is tested at its arm: one with a generator did not compile (E0599), and
/// a predicate that answered one threw. A property key was always falsy. A
/// named predicate that may answer `undefined` kept a `0`, and `Boolean` of a
/// function was refused.
///
/// Planted, each alone: an object arm that is falsy, a falsy symbol, a
/// predicate's union read as a `boolean`.
#[test]
fn truth_of_every_type() -> TestResult {
    let program = verified_program("truth_of_every_type", &[])?;
    ensure(
        !program.contains("u.clone().into_smelt_unknown() {"),
        format!("a union is erased to be tested:\n{program}"),
    )?;
    verify_node_parity("truth_of_every_type")
}

/// `*`, `-`, `<` and unary minus read an `any` as `Number` does: `null` is `0`,
/// `[5]` is `5`. Both were `NaN`. Two objects are ordered by their texts, which
/// had `[10] < [9]` and `{} <= {}` false.
///
/// Planted, each alone: an operand read at the type `number`, two objects
/// ordered as numbers.
#[test]
fn arithmetic_of_erased_values() -> TestResult {
    verify_node_parity("arithmetic_of_erased_values")
}

/// `Number.isInteger` and its kind convert nothing, the `Math` functions convert
/// every argument. `Math.max` of an `any` list was `NaN`, and `Math.abs` of an
/// `any` was refused.
///
/// Planted, each alone: an absent number that passes, a spread item read at the
/// type `number`.
#[test]
fn number_tests_and_arguments() -> TestResult {
    verify_node_parity("number_tests_and_arguments")
}

/// The text and the truth of a `T | D` are those of the arm it holds, and the
/// function stays generic: it was erased for them.
///
/// Planted: an arm `T` whose text is empty.
#[test]
fn text_of_parameter_unions() -> TestResult {
    let program = verified_program("text_of_parameter_unions", &[])?;
    for name in ["text_of", "shown", "chosen", "mixed"] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("{name} is not generic:\n{program}"),
        )?;
    }
    verify_node_parity("text_of_parameter_unions")
}

/// The text and the truth of a value that is a `T` or holds one, in a list, a
/// tuple, a record or a property, are those of the value. One that holds a `T`
/// counted as the `T` itself and kept its function erased.
#[test]
fn values_or_holders() -> TestResult {
    let program = verified_program("values_or_holders", &[])?;
    for name in ["read", "text", "plus", "pair", "deep", "rec_of"] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("{name} is not generic:\n{program}"),
        )?;
    }
    verify_node_parity("values_or_holders")
}

/// The number of an object is read from its text, which nothing else in the
/// program holds: the string runtime was left out.
#[test]
fn numbers_of_objects() -> TestResult {
    verify_node_parity("numbers_of_objects")
}

/// Behaviour, against Node: an untyped `bigint` keeps its value or throws where
/// arithmetic needs a number, orders exactly beside a number, and is converted by
/// `Number(x)` and as the key of an element. `big * big` was silently a number.
#[test]
fn untyped_bigint_operands() -> TestResult {
    verified_program("untyped_bigint_operands", &[]).map(drop)
}
