//! Members of the class above, read, written and called through `super`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: `super.x` runs the accessor of the class above on
/// `this`, at one, two and more levels, from a getter, a setter, a constructor,
/// another method, an arrow and by a literal key; a write runs its setter, or
/// stores on `this` where there is none; compound, logical and `++` writes read
/// and write once; `super.m` as a value, and a `super.f(n)` whose `f` is a
/// getter; a generic base; and a getter that throws.
///
/// Type preservation: the base's body is a method of the subclass, called on
/// `self`, never a lookup on an erased object.
#[test]
fn super_runs_the_accessor_of_the_class_above() -> TestResult {
    let program = verified_program("super_members", &[])?;
    ensure(
        program.contains("self.smelt_super_GetterA___smelt_get_label()"),
        format!("expected the base getter called on `self`:\n{program}"),
    )?;
    ensure(
        !program.contains("smelt_get_unknown_field(&self"),
        format!("no member is looked up on an erased object:\n{program}"),
    )
}

/// Behaviour, against Node: `super.x` and `super.m()` in a static member, at
/// several levels, keep the class the call was made on as `this`; a static
/// field is written on that class.
#[test]
fn static_super_keeps_the_receiving_class() -> TestResult {
    verified_program("super_statics", &[])?;
    Ok(())
}
