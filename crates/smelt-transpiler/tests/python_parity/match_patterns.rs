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

/// Behaviour, against `CPython`: a subject keeps its class. `case tuple()` and
/// `case frozenset()` find a tuple of any length and a frozen set, a capture binds
/// the container itself, and a sequence pattern reads its items.
///
/// Type preservation: what an optional holds is matched as that, not through the
/// erased form of it.
#[test]
fn match_keeps_the_class() -> TestResult {
    let program = verified_program("match_keeps_the_class")?;
    let own = program
        .split("fn maybe_own(")
        .nth(1)
        .and_then(|rest| rest.split("\npub").next())
        .unwrap_or_default();
    ensure(
        own.contains("o ") && !own.contains("into_smelt_unknown"),
        "the instance an optional holds was erased to match it",
    )
}
