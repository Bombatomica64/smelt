//! Generic functions called with a value of a union type.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// A generic called with a union of concrete arms is instantiated at the
/// union's own enum.
///
/// Rule: a type argument that is a union is erased exactly when the union is
/// (`union_storage::union_is_concrete`), an arm that is the caller's own type
/// parameter included. The enum therefore also satisfies what a parameter may
/// ask of it: `K extends PropertyKey` needs `SmeltToPropKey`, which a union of
/// keys implements through the arm it holds.
///
/// Behaviour, against Node: identity, callbacks, `Map` and `Set` keys, arrays
/// and functions held by an arm, and property keys. On main the `Map`/`Set`
/// half did not compile, and `key(k)` of a `string | number | symbol` holding
/// a symbol answered a number. Type preservation: these callers convert
/// nothing to or from the erased carrier. Planted defects (2026-12-22,
/// restored after): a predicate answering "erased" for every union, and no
/// `SmeltToPropKey` for the enum, each fail this test.
#[test]
fn union_type_arguments() -> TestResult {
    let program = verified_program("union_type_arguments", &[])?;
    for (caller, call) in [
        ("scalars", "wrap(x.clone())"),
        ("scalars", "distinct(x.clone(), y)"),
        ("arms", "same(p.clone())"),
        ("callable", "same(f.clone())"),
        ("keys", "key(k.clone())"),
    ] {
        let body = generated_fn(&program, caller)?;
        ensure(
            body.contains(call),
            format!("`{caller}` calls `{call}` at its union:\n{body}"),
        )?;
    }
    Ok(())
}
