//! `match` with patterns of sequences and of builtin types.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: sequence patterns on lists, tuples, a `deque`, an
/// `object`, a union of several and `None`; stars at each end, `|` that binds in both
/// sides, and patterns inside patterns. A `str` is no sequence.
///
/// Type preservation: a `tuple[int, int]` is matched as the tuple.
#[test]
fn sequence_patterns() -> TestResult {
    let program = verified_program("sequence_patterns")?;
    ensure(
        program.contains("fn point(p: &(SmeltPyInt, SmeltPyInt))"),
        "a matched tuple lost its type",
    )
}

/// Behaviour, against `CPython`: `case int(n)`, `case str()` and the others on an
/// `object`, a union and a known type; a `bool` is an `int`.
#[test]
fn builtin_class_patterns() -> TestResult {
    verified_program("builtin_class_patterns").map(drop)
}

/// Behaviour, against `CPython`: a guard runs after the captures and before the body,
/// which sees what it names, proves and changes; `[...] as whole` is the object.
#[test]
fn pattern_guards_and_captures() -> TestResult {
    verified_program("pattern_guards_and_captures").map(drop)
}

/// Behaviour, against `CPython`: a number compared with a union that has a tuple among
/// its members, by `==` and by `case`: `True == 1` there too.
#[test]
fn scalars_beside_containers() -> TestResult {
    verified_program("scalars_beside_containers").map(drop)
}
