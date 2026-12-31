//! Attributes, names and results that are annotated as an abstract collection
//! (`Iterable[int]`, `Mapping[str, int]`) and keep the container they are given.
use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: an attribute is the very container it is given, a view
/// or a generator included, when one or several types reach it.
#[test]
fn attributes_keep_what_they_are_given() -> TestResult {
    verified_program("abstract_attributes").map(drop)
}

/// Behaviour, against `CPython`: a result, a name bound twice and a name without an
/// annotation that reads one of them.
#[test]
fn results_and_names_keep_what_they_are_given() -> TestResult {
    verified_program("abstract_results_and_names").map(drop)
}

/// Behaviour, against `CPython`: what a subclass gives its base, an override, a
/// protocol, a dataclass and a class with type parameters.
#[test]
fn classes_share_the_types_of_a_slot() -> TestResult {
    verified_program("abstract_slots_of_classes").map(drop)
}

/// Behaviour, against `CPython`: the items of a container, which displays, stores and
/// methods put there, by each name that has it.
#[test]
fn items_keep_what_they_are_given() -> TestResult {
    verified_program("abstract_items").map(drop)
}

/// A mapping takes what `update`, `dict` and the containers of `collections` pass by name.
#[test]
fn entries_given_by_name() -> TestResult {
    verified_program("entries_given_by_name").map(drop)
}

/// A slice takes the items of any iterable, each at the type of the list's items.
#[test]
fn slices_given_other_containers() -> TestResult {
    verified_program("slices_given_other_containers").map(drop)
}

/// Each place of an unpacking takes its part at the type it has.
#[test]
fn unpacked_into_other_types() -> TestResult {
    verified_program("unpacked_into_other_types").map(drop)
}
