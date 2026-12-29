//! Whether a Python program can put a value in a container through a name of a
//! wider type than the container's own.
//!
//! ```py
//! numbers = [1, 2]
//! anything: Any = numbers
//! anything.append("three")
//! ```
//!
//! Python keeps the `"three"`: whoever takes any value sees it, and only a use
//! of it as an `int` raises. A program that can do this carries the storage for
//! such a value (codegen's `Need::PyWide`), and a typed read inside a `try` can
//! raise there (`lower::passes::list_checks`).

use std::collections::HashSet;

use smelt_hir::{PyArithmeticOp, PyValueOp, Type, TypeId, TypeInterner};

use crate::{Callee, Mir, Rvalue, Statement, Terminator};

/// The methods of Python's containers that store an argument, by the name a
/// call on a dynamic value has ([`Rvalue::PyValueMethod`]), and the call of a
/// function, which may do any of it.
const STORING_METHODS: [&str; 9] = [
    "__call__",
    "__setitem__",
    "add",
    "append",
    "extend",
    "insert",
    "setdefault",
    "symmetric_difference_update",
    "update",
];

/// Whether an operation on a dynamic value stores one, or a dynamic value is
/// read as a container of another type than one the program has: both names
/// then work on one container.
#[must_use]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the operations on a dynamic value that store or read a container; every other one does neither"
)]
pub fn stores_through_a_wider_name(mir: &Mir) -> bool {
    let stores = |value: &Rvalue| match value {
        Rvalue::PyValueMethod { method, .. } => STORING_METHODS.contains(&method.as_str()),
        Rvalue::PyValueCall { op, .. } => matches!(
            op,
            PyValueOp::InPlace(PyArithmeticOp::Add | PyArithmeticOp::Or | PyArithmeticOp::Xor)
        ),
        Rvalue::PyValueRead { target, .. } => is_read_at_another_type(&mir.types, *target),
        _ => false,
    };
    mir.bodies().flat_map(|body| body.blocks).any(|block| {
        let called = match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            }) => Some(&**value),
            _ => None,
        };
        block
            .statements
            .iter()
            .filter_map(Statement::value)
            .chain(called)
            .any(stores)
    })
}

/// Whether `target` is or holds a list, a dictionary or a set, and the program
/// has one of the same kind with other entries.
fn is_read_at_another_type(types: &TypeInterner, target: TypeId) -> bool {
    let mut seen = HashSet::new();
    let mut open = vec![target];
    while let Some(ty) = open.pop() {
        let Some(read) = types.get(ty).filter(|_| seen.insert(ty)) else {
            continue;
        };
        if types.all().iter().any(|other| is_same_kind(read, other)) {
            return true;
        }
        open.extend(read.children());
    }
    false
}

/// Whether both are containers of one kind, with entries of different types.
fn is_same_kind(read: &Type, other: &Type) -> bool {
    match (read, other) {
        (Type::List(item), Type::List(other_item)) | (Type::Set(item), Type::Set(other_item)) => {
            item != other_item
        }
        (Type::Dict(key, value), Type::Dict(other_key, other_value)) => {
            (key, value) != (other_key, other_value)
        }
        _ => false,
    }
}
