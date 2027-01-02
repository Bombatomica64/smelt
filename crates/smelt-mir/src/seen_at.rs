//! Where a program works on a storage through another name than the storage's own, and
//! what it writes there.
//!
//! ```py
//! numbers = [1, 2]
//! anything: Any = numbers
//! anything.append("three")
//! ```
//!
//! The list is seen at `Any`, and given a value of no known type there. A pass that
//! relies on what a storage holds asks here what else may be put in it: a property of a
//! record that a key of no known name may reach ([`crate::stray_properties::OpenKeys`]),
//! and a typed list, dictionary or set of Python ([`stores_through_a_wider_name`]).
//!
//! What is not known is answered as the worst it can be: a type that nothing says is
//! any type ([`SeenAt::ty`]), a key that nothing says names every property
//! ([`PropertyKey::Computed`]), and a value whose type nothing says is any value
//! ([`Written::value`]). A write of a value that fits the storage is listed with its
//! type; the caller, who knows the storage, leaves it out.
//!
//! The answer is that of the program it is given: a pass that changes the program asks
//! again.

use std::collections::HashSet;

use smelt_hir::{PyArithmeticOp, PyCallStep, PyValueOp, Symbol, Type, TypeId};

use crate::stray_properties::{PropertyKey, untyped_writes};
use crate::{BodyOwner, HirOrigin, LocalId, Mir, MirBody, MirClass, Operand, Rvalue};

/// One place where a storage is seen at a type that need not be its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SeenAt<'mir> {
    /// The variable that holds the storage there. `None` where no one variable does.
    pub slot: Option<(BodyOwner, LocalId)>,
    /// The type it is seen at, which for a dictionary can be a class (`TypedDict`).
    /// `None` is any type.
    pub ty: Option<TypeId>,
    /// What is done with it there.
    pub act: Act<'mir>,
}

/// What a program does with a storage it sees at another type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Act<'mir> {
    /// It takes the storage at that type; what is done to it there is done at that type.
    Read,
    /// It stores a value in it.
    Write(Written<'mir>),
    /// It hands the storage to code of the program that is only known at run time, whose
    /// parameter has that type.
    Pass,
}

/// A value stored in a storage that is seen at another type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Written<'mir> {
    /// The entry it is stored under.
    pub key: PropertyKey<'mir>,
    /// The type of the value, or `None` where nothing says it.
    pub value: Option<TypeId>,
}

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

/// Every place where `mir` works on a storage through a slot of no static type, takes
/// one out of such a slot, or hands one to code that is only known at run time.
#[must_use]
pub fn seen_at(mir: &Mir) -> Vec<SeenAt<'_>> {
    let mut found = Vec::new();
    // What a `TypedDict` does to take entries reads values, not a dictionary that
    // has another name.
    let takers: HashSet<BodyOwner> = mir
        .classes
        .iter()
        .flat_map(MirClass::dictionary_takers)
        .map(BodyOwner::Function)
        .collect();
    let has_dynamic_values = mir.types.lookup(&Type::PyValue).is_some();
    if has_dynamic_values && has_dynamic_function(mir) {
        // A function of other types that is given as one reads its arguments.
        found.push(SeenAt {
            slot: None,
            ty: None,
            act: Act::Pass,
        });
    }
    for body in mir.bodies() {
        found.extend(untyped_writes(mir, body));
        if !has_dynamic_values || takers.contains(&body.owner) {
            continue;
        }
        for block in body.blocks {
            for value in block.values() {
                see_dynamic(mir, body, value, &mut found);
            }
        }
    }
    found
}

/// Adds to `found` what the operation `value` on a dynamic value of Python does.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the operations on a dynamic value that store or read a container; every other one does neither"
)]
fn see_dynamic<'mir>(
    mir: &'mir Mir,
    body: MirBody<'mir>,
    value: &'mir Rvalue,
    found: &mut Vec<SeenAt<'mir>>,
) {
    let slot = |operand: &Operand| Some((body.owner, operand.local()?));
    let dynamic = mir.types.lookup(&Type::PyValue);
    let write = |receiver: &Operand, key| SeenAt {
        slot: slot(receiver),
        ty: dynamic,
        act: Act::Write(Written { key, value: None }),
    };
    let pass = |ty| SeenAt {
        slot: None,
        ty,
        act: Act::Pass,
    };
    match value {
        Rvalue::PyValueMethod {
            receiver,
            method,
            args,
            ..
        } => {
            if STORING_METHODS.contains(&method.as_str()) {
                let key = match args.first() {
                    Some(key) if method == "__setitem__" => PropertyKey::of_index(key),
                    _ => PropertyKey::Computed,
                };
                found.push(write(receiver, key));
            }
            if method == "__call__" {
                found.push(pass(None));
            }
            found.extend(taken_by_method(mir, method).map(|ty| pass(Some(ty))));
        }
        Rvalue::PyValueCall { op, left, .. } => {
            if matches!(
                op,
                PyValueOp::InPlace(PyArithmeticOp::Add | PyArithmeticOp::Or | PyArithmeticOp::Xor)
            ) {
                found.push(write(left, PropertyKey::Computed));
            }
            // An operator of a class.
            found.push(pass(None));
        }
        Rvalue::PyCallBinding {
            step: PyCallStep::Held,
            ..
        } => found.push(pass(None)),
        Rvalue::PyCallBinding {
            step: PyCallStep::Method { method },
            args,
        } => {
            if STORING_METHODS.contains(&method.as_str())
                && let Some(receiver) = args.first()
            {
                found.push(write(receiver, PropertyKey::Computed));
            }
            found.push(pass(None));
            found.extend(taken_by_method(mir, method).map(|ty| pass(Some(ty))));
        }
        Rvalue::PyValueRead {
            value: read,
            target,
            ..
        } => found.push(SeenAt {
            slot: slot(read),
            ty: Some(*target),
            act: Act::Read,
        }),
        // `__contains__` takes the value.
        Rvalue::PyValueContains { .. } => found.push(pass(None)),
        // These hand a method nothing but its receiver, or ask for the class.
        Rvalue::PyValueMeasured { .. }
        | Rvalue::PyValueUnpack { .. }
        | Rvalue::PyValueIterate { .. }
        | Rvalue::PyValueTypeName { .. }
        | Rvalue::PyValueInstance { .. } => {}
        // `changes::tests` checks that no operation on a dynamic value gets here.
        _ => {}
    }
}

/// The types at which the program's methods named `method` take their parameters, the
/// receiver included.
fn taken_by_method<'mir>(mir: &'mir Mir, method: &'mir str) -> impl Iterator<Item = TypeId> {
    let own = mir.functions.iter().filter(move |function| {
        matches!(function.origin, HirOrigin::ClassMethod { method: name, .. }
            if mir.symbols.get(name) == Some(method))
    });
    own.flat_map(|function| {
        let params = function.params.iter();
        params.filter_map(|param| function.locals.get(param.index()).map(|decl| decl.ty))
    })
}

/// Whether a Python program can put a value in a container through a name of a
/// wider type than the container's own, or see one at two types at once.
///
/// Python keeps the `"three"` above: whoever takes any value sees it, and only a use
/// of it as an `int` raises. A program that can do this carries the storage for
/// such a value (codegen's `Need::PyWide`), and a typed read inside a `try` can
/// raise there (`lower::passes::list_checks`).
///
/// Code that is only known at run time reads its arguments at the types of its
/// parameters; it changes what they are only where that can be a `TypedDict`.
#[must_use]
pub fn stores_through_a_wider_name(mir: &Mir) -> bool {
    // Each of these operations works on a value of no static type.
    let Some(dynamic) = mir.types.lookup(&Type::PyValue) else {
        return false;
    };
    let mut takers = mir.classes.iter().flat_map(MirClass::dictionary_takers);
    let has_rows = takers.next().is_some();
    seen_at(mir).iter().any(|seen| match seen.act {
        Act::Write(_) => seen.ty == Some(dynamic),
        Act::Read => seen.ty.is_none_or(|ty| is_read_at_another_type(mir, ty)),
        Act::Pass => has_rows,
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

#[cfg(test)]
mod tests {
    use smelt_hir::Type;

    use super::{Act, seen_at};
    use crate::stray_properties::PropertyKey;
    use crate::testing::optimized;

    /// The key a write names, and the type of its value.
    type KeyAndValue = (String, Option<Type>);

    /// Each write through `any` that the body of `f` makes.
    fn writes(body: &str) -> Vec<KeyAndValue> {
        let source =
            format!("export function f(o: any, k: string, n: number): void {{ {body} }}\n");
        let mir = optimized(&source);
        let mut found = Vec::new();
        for seen in seen_at(&mir) {
            let Act::Write(written) = seen.act else {
                continue;
            };
            assert_eq!(
                seen.ty.and_then(|ty| mir.types.get(ty)),
                Some(&Type::Unknown)
            );
            let key = match written.key {
                PropertyKey::Field(name) => mir.symbols.get(name).unwrap_or_default().to_owned(),
                PropertyKey::Named(text) => text.clone(),
                PropertyKey::Computed => "*".to_owned(),
            };
            let value = written.value.and_then(|ty| mir.types.get(ty)).cloned();
            found.push((key, value));
        }
        found
    }

    #[test]
    fn a_write_through_any_is_listed_with_its_key_and_value() {
        let of = |key: &str, value| vec![(key.to_owned(), value)];
        assert_eq!(writes("console.log(o.v, k, n);"), []);
        assert_eq!(writes("o.v = n;"), of("v", Some(Type::Float)));
        assert_eq!(writes("o[k] = n;"), of("*", Some(Type::Float)));
        assert_eq!(writes("o.v = JSON.parse(k);"), of("v", Some(Type::Unknown)));
        assert_eq!(
            writes("Object.assign(o, { v: k });"),
            of("v", Some(Type::String))
        );
        assert_eq!(writes("Object.assign(o, JSON.parse(k));"), of("*", None));
        assert_eq!(writes("delete o.v;"), of("v", None));
    }
}
