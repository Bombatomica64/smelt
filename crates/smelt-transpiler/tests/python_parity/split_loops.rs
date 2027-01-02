//! Loops marked `@parallel`.

use crate::common::{TestResult, ensure, ensure_eq};
use crate::verified_program;

/// Behaviour, against `CPython`: a marked loop over `list[int]` gives the same, with numbers past
/// 64 bits, a best value that begins above them all, a `range` that begins below 0 or goes up by 3, a list that is too short, and the list
/// that it reads as the one it writes.
///
/// Rule: each loop is split, and a number past 64 bits can go to another thread.
#[test]
fn a_split_loop_over_whole_numbers_gives_what_the_ordinary_one_gives() -> TestResult {
    let program = verified_program("split_loops")?;
    let steps = program.matches("= smelt_many_turns(").count();
    let of_ranges = program.matches(".many_turns(").count();
    ensure_eq(&(steps, of_ranges), &(3, 5), "the loops that are split")?;
    ensure(
        program.contains("Big(::std::sync::Arc<::num_bigint::BigInt>)")
            && !program.contains("::std::rc::Rc<::num_bigint::BigInt>"),
        "a number past 64 bits stays on its thread",
    )
}
