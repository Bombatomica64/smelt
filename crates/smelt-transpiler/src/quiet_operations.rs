//! That each operation which states `changes(nothing)` or `hidden(..)` alone in the op
//! table runs no code of the program.
//!
//! The parity cases `quiet_operations` give these operations objects whose every member
//! changes `o`, and print `o` before and after each: a wrong entry is a wrong line there.
//! This test asks that the two programs leave out no such operation without saying why.

use std::collections::BTreeSet;

use smelt_hir::{Body, ExprId, ExprKind, Type, TypeId, TypeInterner};

/// Defines [`OPERATIONS`] from the op table.
macro_rules! quiet_operations {
    ($(
        $name:ident $({ $($field:ident : $kind:tt $(@ $role:tt)?),* $(,)? })?
        $($fact:ident $fact_value:tt)*
        => $display:tt;
    )*) => {
        /// Each operation, and whether it is said to run nothing and takes an operand.
        const OPERATIONS: &[(&str, bool)] = &[$(
            (
                stringify!($name),
                quiet_operations!(@quiet $($fact $fact_value)*)
                    && (false $($(|| quiet_operations!(@operand $kind))*)?),
            ),
        )*];
    };
    (@quiet) => { false };
    (@quiet runs $($rest:tt)*) => { false };
    (@quiet changes (nothing) $($rest:tt)*) => { true };
    (@quiet hidden $($rest:tt)*) => { true };
    (@quiet $other:ident $value:tt $($rest:tt)*) => { quiet_operations!(@quiet $($rest)*) };
    (@operand one) => { true };
    (@operand opt) => { true };
    (@operand many) => { true };
    (@operand splice) => { true };
    (@operand symbol_pairs) => { true };
    (@operand {$key:ty}) => { true };
    (@operand $data:tt) => { false };
}

smelt_hir::for_each_op!(quiet_operations);

/// Operations that the programs cannot give such an object, and why.
const UNREACHED: &[(&str, &[&str])] = &[
    (
        "MIR lowering writes it, beside a statement that has its own entry",
        &[
            "BindingCheck",
            "ListCheck",
            "MethodCheck",
            "PropertyKept",
            "PropertyReadCheck",
            "PyListStoreAt",
        ],
    ),
    (
        "a pass of MIR lowering writes it, and it takes a length, which is a number",
        &["ListWithCapacity"],
    ),
    (
        "a loop over a collection, which finds the next entry by its position",
        &[
            "CheckedCollectionNext",
            "CollectionAt",
            "CollectionNext",
            "WalkGoesOn",
        ],
    ),
    (
        "a `for...in` loop, whose keys are texts and which asks an object only which it has",
        &["EnumeratedKeyKept", "RemovalCount"],
    ),
    (
        "it takes numbers",
        &["ListFromLength", "ListRange", "ListSum"],
    ),
    (
        "it takes a text",
        &["PyStrByteLen", "PyStrCharAt", "PyStrSlice", "UrlField"],
    ),
    (
        "it takes a text; a list is read by `PythonListRead`",
        &["PythonSequenceRead"],
    ),
    (
        "it takes a symbol",
        &["SymbolDescription", "SymbolKeyFor", "SymbolUnique"],
    ),
    (
        "it keeps a function, which only a request or a call of the mock runs",
        &["HttpCreateFetchServer", "HttpCreateServer", "VitestMockFn"],
    ),
    ("it reads a counter of the mock", &["VitestMockCalledTimes"]),
    (
        "it takes a request that the runtime made",
        &["IncomingMessageOp"],
    ),
    (
        "a value with no JSON form is an error, and one that has a form is no object",
        &["PyJsonDumps"],
    ),
];

/// Whether `ty` is or holds a value that may be an object of the program.
fn holds_object(types: &TypeInterner, ty: TypeId, depth: usize) -> bool {
    matches!(
        types.get(ty),
        Some(Type::Unknown | Type::PyValue | Type::Class { .. } | Type::TypeParam { .. })
    ) || depth < 8
        && types.get(ty).is_some_and(|held| {
            (held.children().into_iter()).any(|part| holds_object(types, part, depth + 1))
        })
}

/// The name of each operation of `program` that is given an object of the program.
fn reached(program: &str) -> Result<BTreeSet<String>, String> {
    // Cargo runs a unit test in the folder of its crate.
    let path = format!("tests/fixtures/{program}");
    let krate = crate::typedness_report::lower_source(&path)
        .map_err(|error| format!("{program}: {error}"))?
        .krate;
    let given = |body: &Body, id: &ExprId| {
        let read = usize::try_from(id.0).ok().and_then(|at| body.exprs.get(at));
        read.is_some_and(|expr| holds_object(&krate.types, expr.ty, 0))
    };
    let takes_object =
        |body: &Body, kind: &ExprKind| kind.child_exprs().iter().any(|id| given(body, id));
    Ok((krate.bodies.iter())
        .flat_map(|body| {
            (body.exprs.iter())
                .filter(|expr| takes_object(body, &expr.kind))
                .map(|expr| {
                    let text = format!("{:?}", expr.kind);
                    let name = text.split(|found: char| !found.is_alphanumeric()).next();
                    name.unwrap_or_default().to_owned()
                })
        })
        .collect())
}

#[test]
fn every_quiet_operation_is_tried_on_an_object_of_the_program() -> Result<(), String> {
    let quiet: BTreeSet<&str> = OPERATIONS
        .iter()
        .filter_map(|(name, is_quiet)| is_quiet.then_some(*name))
        .collect();
    let mut tried = reached("node-parity/quiet_operations.ts")?;
    tried.extend(reached("python-parity/quiet_operations.py")?);
    let explained: BTreeSet<&str> = (UNREACHED.iter())
        .flat_map(|(_, names)| names.iter().copied())
        .collect();
    let left_out: Vec<&str> = (quiet.iter().copied())
        .filter(|name| !tried.contains(*name) && !explained.contains(name))
        .collect();
    let needless: Vec<&str> = (explained.iter().copied())
        .filter(|name| tried.contains(*name) || !quiet.contains(name))
        .collect();
    if left_out.is_empty() && needless.is_empty() {
        return Ok(());
    }
    Err(format!(
        "neither tried nor explained: {left_out:?}; explained for nothing: {needless:?}"
    ))
}
