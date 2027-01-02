//! A type alias that is part of itself: `type Json = None | ... | list[Json]`.
//!
//! Python writes no object type in place, so each recursive alias runs through a container,
//! and each was refused. It is one enum now, named as the alias.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Checks that `program` declares an enum `name` and none of its arms is untyped.
fn ensure_enum(program: &str, name: &str) -> TestResult {
    let arms: Vec<&str> = program
        .lines()
        .skip_while(|line| *line != format!("pub enum {name} {{"))
        .skip(1)
        .take_while(|line| *line != "}")
        .collect();
    ensure(
        arms.iter().any(|arm| arm.contains(&format!("{name}>")))
            && !arms.iter().any(|arm| arm.contains("SmeltUnknown")),
        format!("`{name}` does not hold itself, or something untyped: {arms:?}\n{program}"),
    )
}

/// Behaviour, against `CPython`: a `Json` is built, loaded and dumped, copied, compared,
/// narrowed by `isinstance` and by `match`, written to at two depths, searched and printed.
#[test]
fn a_json_value_is_walked_by_its_arms() -> TestResult {
    ensure_enum(&verified_program("recursive_json_walks")?, "Json")
}

/// Behaviour, against `CPython`: a `Json` in a dataclass, a default, a generator, a variadic
/// parameter, a tuple and the methods of a dictionary.
#[test]
fn a_json_value_goes_through_every_call() -> TestResult {
    let program = verified_program("recursive_json_flows")?;
    ensure_enum(&program, "Json")?;
    ensure_enum(&program, "Nested")
}

/// Behaviour, against `CPython`: values of three aliases are equal when what they hold is,
/// one goes where a wider one is expected, and each is a type argument.
#[test]
fn two_recursive_aliases_compare_by_value() -> TestResult {
    let program = verified_program("recursive_alias_two_aliases")?;
    ["A", "B", "J"]
        .iter()
        .try_for_each(|name| ensure_enum(&program, name))
}

/// Behaviour, against `CPython`: `type Nested = int | tuple[Nested, ...]`, written, walked,
/// hashed and used as a key.
#[test]
fn an_alias_holds_itself_in_tuples_of_any_length() -> TestResult {
    ensure_enum(
        &verified_program("recursive_alias_any_length_tuples")?,
        "Nested",
    )
}

/// Behaviour, against `CPython`: a value 200,000 levels deep, of lists and dictionaries by
/// turns, is built, walked and freed without running out of stack.
#[test]
fn a_deep_value_needs_no_stack() -> TestResult {
    ensure_enum(&verified_program("recursive_alias_deep")?, "Json")
}

/// Behaviour, against `CPython`: `case int():` after `case bool():`, a guard before a class
/// that comes again, and a last `case _:`, over a union.
#[test]
fn a_match_by_class_leaves_the_other_arms() -> TestResult {
    verified_program("match_of_a_union_by_class").map(drop)
}

/// Behaviour, against `CPython`: `is` between lists and dictionaries of a union, a list of
/// the plain type and `None`.
#[test]
fn a_union_keeps_the_identity_of_its_container() -> TestResult {
    verified_program("identity_of_a_union").map(drop)
}

/// Behaviour, against `CPython`: arithmetic on a union of which a test left the numbers,
/// where it may also be `None`, a text, a list or the alias itself. It did not compile.
///
/// Type preservation: nothing goes through an untyped value.
#[test]
fn an_operator_sees_the_members_a_test_left() -> TestResult {
    let program = verified_program("operators_on_proved_members")?;
    ensure(
        !program.contains("smelt_operand.into_smelt_unknown"),
        format!("an operand goes through an untyped value:\n{program}"),
    )
}

/// Behaviour, against `CPython`: what earlier tests and cases left of a union is what the
/// next one starts from, `None` among it or not, and a case that looks inside an instance
/// (`case int(0):`) leaves the other instances. A later test asks the place, not a copy.
#[test]
fn a_test_starts_from_what_the_ones_before_left() -> TestResult {
    let program = verified_program("what_tests_leave_of_a_union")?;
    let asked = program
        .lines()
        .skip_while(|line| !line.contains("fn three("))
        .take_while(|line| *line != "}")
        .filter(|line| line.contains("value.as_ref().is_some_and("))
        .count();
    ensure(
        asked == 2,
        format!("{asked} tests of `three` ask the place itself:\n{program}"),
    )
}

/// Behaviour, against `CPython`: aliases that hold themselves in a tuple of a fixed length, in a
/// list and in a dictionary, with no union around it.
#[test]
fn an_alias_holds_itself_in_a_tuple_of_a_fixed_length() -> TestResult {
    let program = verified_program("recursive_alias_tuples")?;
    ["Link", "Tree", "Nest", "Book"]
        .iter()
        .try_for_each(|name| ensure_enum(&program, name))
}

/// Behaviour, against `CPython`: aliases that name each other, through a tuple, a list, a
/// dictionary, an optional and a field of a dataclass.
#[test]
fn aliases_hold_each_other() -> TestResult {
    let program = verified_program("recursive_alias_each_other")?;
    ensure(
        !program.contains("(SmeltUnknown") && program.contains("pub enum Left {"),
        format!("an alias is untyped:\n{program}"),
    )
}

/// Behaviour, against `CPython`: a chain of 200,000 tuples is built, walked and freed, also by the end of the program.
#[test]
fn a_chain_of_tuples_is_walked_and_freed() -> TestResult {
    ensure_enum(&verified_program("recursive_alias_long_tuples")?, "Link")
}
