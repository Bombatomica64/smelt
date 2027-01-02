//! The fallback is evaluated before resuming, including on a hit.

#[test]
fn next_with_a_different_default_type() -> crate::common::TestResult {
    crate::verify_python_parity("next_default")
}

/// Only reached tests evaluate their right hand side. A false result still binds.
#[test]
fn named_conditions_store_once_before_branching() -> crate::common::TestResult {
    crate::verified_source(
        "named_conditions",
        r#"def read(value: int) -> int:
    print("read", value)
    return value

def choose(value: int) -> None:
    if result := read(value):
        print("first", result)
    elif result := read(2):
        print("second", result)
    print("after", result)

choose(3)
choose(0)
"#,
        "read 3\nfirst 3\nafter 3\nread 0\nread 2\nsecond 2\nafter 2\n",
    )?;
    Ok(())
}

/// Behaviour, against `CPython`: `next()` of a value that is one of two iterators.
#[test]
fn next_of_a_union() -> crate::common::TestResult {
    crate::verify_python_parity("next_of_a_union")
}
