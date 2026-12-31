//! Values that are one of several containers, and containers of two classes beside each
//! other.
use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against `CPython`: the operations every iterable has, on a value that is
/// one of eight containers, and loops over one that is changed meanwhile.
#[test]
fn one_of_several_item_containers() -> TestResult {
    verified_program("union_of_item_containers").map(drop)
}

/// Behaviour, against `CPython`: the methods, items and stores of one of four
/// dictionaries, each with what it does for a missing key.
#[test]
fn one_of_several_mappings() -> TestResult {
    verified_program("union_of_mappings").map(drop)
}

/// Behaviour, against `CPython`: positions read, written and deleted in one of several
/// sequences, and a union handed to a wider one.
#[test]
fn one_of_several_sequences() -> TestResult {
    verified_program("union_of_sequences").map(drop)
}

/// Behaviour, against `CPython`: `==` and `is` between containers of two classes,
/// optional ones and those in a union.
#[test]
fn equality_and_identity_of_containers() -> TestResult {
    verified_program("container_identity_in_unions").map(drop)
}
