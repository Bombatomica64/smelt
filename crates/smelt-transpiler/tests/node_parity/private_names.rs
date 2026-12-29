//! Private names that a class and one it extends both declare.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: `#id` of a class and of its base are two members of
/// one instance, whether fields, methods, accessors or statics, and a method
/// reads the one of the class body it stands in.
#[test]
fn shared_private_names() -> TestResult {
    verified_program("shared_private_names", &[]).map(drop)
}

/// `#x in value` asks for the class whose body declares `#x`: a subclass has it,
/// an object with a property `"#x"` does not, a static name is on the class
/// itself, and each evaluation of a class expression is another class. `in` on a
/// primitive throws.
#[test]
fn a_private_name_is_tested_against_the_class_that_declares_it() -> TestResult {
    verified_program("private_in_tests", &[]).map(drop)
}

/// `other.#total` with an untyped `other`, read, written, updated and called: the
/// object is an instance of the class around the use, or the `TypeError` Node throws.
#[test]
fn a_private_member_of_an_untyped_value_is_one_of_its_class() -> TestResult {
    verified_program("private_members_of_untyped", &[]).map(drop)
}

/// `value.#count` with an untyped `value` and a static `#count`: the value is the
/// class itself, or the `TypeError` Node throws; fields, methods and accessors.
#[test]
fn a_private_static_of_an_untyped_value_is_on_the_class_itself() -> TestResult {
    verified_program("private_statics_of_untyped", &[]).map(drop)
}

/// A class's own bodies read and write its static accessors, its own and
/// inherited ones, by the class's name and by `this`, which may be a subclass.
#[test]
fn static_accessors_in_the_bodies_of_their_class() -> TestResult {
    verified_program("static_accessors_in_their_class", &[]).map(drop)
}
