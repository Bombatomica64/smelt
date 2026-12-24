//! Which operand `||`, `??`, `&&` and `?:` answer, and that it comes out as it is.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: an operand read off an `any`, of a type parameter,
/// a class or a union keeps its value and its `typeof` beside an operand of
/// another type. Eleven values (numbers, booleans, `null`, `undefined`,
/// strings, an object, an array) go through every form, in argument position
/// and through a `const`.
#[test]
fn selected_operands() -> TestResult {
    verified_program("selected_operands", &[]).map(drop)
}
