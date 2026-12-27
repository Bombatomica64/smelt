//! A cast value returned as `unknown`.

use crate::common::TestResult;
use crate::verified_program;

/// Rule: a `return` answers the erased value a cast took only where the cast is
/// the last thing before it, and only then is the cast left out.
///
/// Behaviour, against Node: a value read between the cast and the `return`, and
/// one that is not, in a function, in the arms of a `switch` and in a closure.
/// Before, the first kind did not compile (`E0382`): the `return` read a value
/// the cast had taken.
#[test]
fn a_returned_cast_is_read_before_it_or_not() -> TestResult {
    verified_program("returned_casts", &[])?;
    Ok(())
}
