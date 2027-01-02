//! How much work the search for added properties does (`crate::added_properties`).

use super::*;
use crate::untyped_records::TYPES_WALKED;

/// How many types are looked at to find what is written in a program of `n` records, each
/// holding the next, that `n` functions hand to code without a type.
fn types_walked(n: usize) -> usize {
    let mut source = String::from(
        "function label(value: any): void { value.next.label = 3; }\ninterface R0 { a: number }\n",
    );
    for at in 1..=n {
        let held = at - 1;
        source.push_str(&format!(
            "interface R{at} {{ a: number; next: R{held} }}\n\
             export function f{at}(given: R{at}): void {{ label(given); }}\n"
        ));
    }
    let mut ctx = HirCtx::new();
    to_hir(&source, FileId(0), &mut ctx).expect("the program lowers");
    let mir = smelt_mir::lower_hir(&ctx.krate).expect("the program has a MIR");
    TYPES_WALKED.set(0);
    let found = crate::added_properties::added(&mir);
    let written = found.untyped.records(&mir);
    assert_eq!(written.len(), n + 1, "every record is written");
    TYPES_WALKED.get()
}

/// Planted: the types of each local walked on their own, which is four times the work.
#[test]
fn twice_the_program_is_twice_the_types() {
    let (small, large) = (types_walked(20), types_walked(40));
    assert!(small > 0, "the types are counted");
    assert!(large * 2 < small * 5, "{small} types, then {large}");
}
