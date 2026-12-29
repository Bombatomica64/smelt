//! The arguments of an erased call, each taken out of the vector it brings.
//!
//! ```ignore
//! move |smelt_args: Vec<SmeltUnknown>| {
//!     let mut smelt_args = smelt_args.into_iter();
//!     let smelt_given0 = smelt_args.next();
//!     (smelt_callback)(smelt_given0.unwrap_or(SmeltUnknown::Undefined), ..)
//! }
//! ```
//!
//! The adapter owns the vector, a new one for each call, and reads each position
//! once. A binding holds what was at the position, so a template that would read
//! it again does not compile, where a second read of the vector would answer
//! `undefined`.
//!
//! # Requirements
//!
//! Behavior: a missing argument is `undefined`, and a rest parameter holds the
//! arguments after the ones before it, in their order.

use crate::rust::RustExpr;

/// What was given at `position`: an `Option`, `None` past the last argument.
pub(crate) fn given(position: usize) -> RustExpr {
    RustExpr::bound(format!("smelt_given{position}"))
}

/// The argument at `position`, `undefined` where the call gives none.
pub(crate) fn given_or_undefined(position: usize) -> RustExpr {
    given(position)
        .postfix(".unwrap_or(SmeltUnknown::Undefined)")
        .owned()
}

/// The arguments that no binding of [`take`] holds, as an iterator.
pub(crate) const REMAINING: &str = "smelt_args.into_iter()";

/// The statements that bind the first `count` arguments, before the call reads
/// them.
pub(crate) fn take(count: usize) -> String {
    if count == 0 {
        return String::new();
    }
    let mut statements = "let mut smelt_args = smelt_args.into_iter(); ".to_owned();
    for position in 0..count {
        statements.push_str(&format!("let smelt_given{position} = smelt_args.next(); "));
    }
    statements
}

/// `answer`, the value of a call that reads its first `count` arguments, after
/// they are taken.
pub(crate) fn taking(count: usize, answer: RustExpr) -> RustExpr {
    if count == 0 {
        return answer;
    }
    RustExpr::atom(format!("{{ {}{} }}", take(count), answer.as_block_value()))
}
