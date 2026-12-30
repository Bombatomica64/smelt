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

use smelt_hir::{PyArithmeticOp, PyCallStep, PyValueOp, Symbol, Type, TypeId};

use crate::{BodyOwner, Callee, HirOrigin, Mir, MirClass, Rvalue, Statement, Terminator};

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

/// Whether a container can have two names of different types, which then work on
/// one container.
///
/// That is where an operation on a dynamic value stores one, or a dynamic value
/// is read as a container of another type than one the program has, or a
/// dictionary as a `TypedDict`.
#[must_use]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the operations on a dynamic value that store or read a container; every other one does neither"
)]
pub fn stores_through_a_wider_name(mir: &Mir) -> bool {
    // Each of these operations works on a value of no static type.
    if mir.types.lookup(&Type::PyValue).is_none() {
        return false;
    }
    let called = methods_called_by_name(mir);
    let has_rows = called.is_some();
    if has_rows && has_dynamic_function(mir) {
        return true;
    }
    // The program's own code called through a dynamic value reads its arguments
    // at the types of its parameters.
    let takes = |method: &str| {
        called
            .as_ref()
            .is_some_and(|methods| methods.contains(method))
    };
    let stores = |value: &Rvalue| match value {
        Rvalue::PyValueMethod { method, .. } if takes(method) => true,
        Rvalue::PyValueCall { .. }
        | Rvalue::PyCallBinding {
            step: PyCallStep::Held,
            ..
        } if has_rows => true,
        Rvalue::PyValueMethod { method, .. } => STORING_METHODS.contains(&method.as_str()),
        Rvalue::PyValueCall { op, .. } => matches!(
            op,
            PyValueOp::InPlace(PyArithmeticOp::Add | PyArithmeticOp::Or | PyArithmeticOp::Xor)
        ),
        Rvalue::PyValueRead { target, .. } => is_read_at_another_type(mir, *target),
        _ => false,
    };
    // What a `TypedDict` does to take entries reads values, not a dictionary that
    // has another name.
    let takers: HashSet<BodyOwner> = mir
        .classes
        .iter()
        .flat_map(MirClass::dictionary_takers)
        .map(BodyOwner::Function)
        .collect();
    let bodies = mir.bodies().filter(|body| !takers.contains(&body.owner));
    bodies.flat_map(|body| body.blocks).any(|block| {
        let ending = match &block.terminator {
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
            .chain(ending)
            .any(stores)
    })
}

/// Whether `target` is or holds a list, a dictionary or a set, and the program
/// has one of the same kind with other entries, or is or holds a `TypedDict`.
fn is_read_at_another_type(mir: &Mir, target: TypeId) -> bool {
    let types = &mir.types;
    let mut seen = HashSet::new();
    let mut open = vec![target];
    while let Some(ty) = open.pop() {
        let Some(read) = types.get(ty).filter(|_| seen.insert(ty)) else {
            continue;
        };
        let is_row = matches!(read, Type::Class { name, .. } if typed_dict(mir, *name));
        if is_row || types.all().iter().any(|other| is_same_kind(read, other)) {
            return true;
        }
        open.extend(read.children());
    }
    false
}

/// Whether the class `name` is a `TypedDict` that a dictionary can be read as.
fn typed_dict(mir: &Mir, name: Symbol) -> bool {
    mir.classes
        .iter()
        .any(|class| class.name == name && class.dictionary_takers().next().is_some())
}

/// The methods whose call on a dynamic value may run code of the program, in a
/// program with a `TypedDict` that a dictionary can be read as.
fn methods_called_by_name(mir: &Mir) -> Option<HashSet<&str>> {
    let mut takers = mir.classes.iter().flat_map(MirClass::dictionary_takers);
    takers.next()?;
    let own = mir.functions.iter().filter_map(|function| {
        let HirOrigin::ClassMethod { method, .. } = function.origin else {
            return None;
        };
        mir.symbols.get(method)
    });
    Some(own.chain(["__call__"]).collect())
}

/// Whether a value of the program can be a function that takes or answers a dynamic
/// value: a function of other types that is given as one reads its arguments.
///
/// Every value is held by a local, a global or a property. A function that is only
/// called by its name is none, whatever it takes.
fn has_dynamic_function(mir: &Mir) -> bool {
    let types = &mir.types;
    let locals = mir
        .bodies()
        .flat_map(|body| body.locals)
        .map(|local| local.ty);
    let globals = mir.globals.iter().map(|global| global.ty);
    let classes = &mir.classes;
    let shapes = &mir.interfaces;
    let fields = classes.iter().flat_map(|class| &class.fields);
    let properties = fields
        .chain(shapes.iter().flat_map(|shape| &shape.fields))
        .map(|field| field.ty);
    let statics = classes.iter().flat_map(|class| &class.static_fields);
    let mut seen = HashSet::new();
    let mut open: Vec<TypeId> = locals
        .chain(globals)
        .chain(properties)
        .chain(statics.map(|field| field.ty))
        .collect();
    while let Some(ty) = open.pop() {
        let Some(held) = types.get(ty).filter(|_| seen.insert(ty)) else {
            continue;
        };
        let takes_dynamic = matches!(held, Type::Function(_))
            && held
                .children()
                .any(|child| matches!(types.get(child), Some(Type::PyValue)));
        if takes_dynamic {
            return true;
        }
        open.extend(held.children());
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
