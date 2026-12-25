//! Lists a base class keeps, read by the methods of its subclasses.

use crate::common::TestResult;
use crate::verified_program;

/// `reduce` without an initial value over an inherited list borrowed a copied
/// handle past the end of its statement, and did not compile. Its siblings do.
#[test]
fn inherited_list_methods() -> TestResult {
    verified_program("inherited_list_methods", &[]).map(drop)
}
