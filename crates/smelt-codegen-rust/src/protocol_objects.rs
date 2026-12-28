//! The object behind a value held at a Python `Protocol`.
//!
//! ```python
//! class Named(Protocol):
//!     name: str
//!
//! def shown(who: Named) -> str:
//!     return f"{type(who).__name__} {isinstance(who, Robot)} {who}"
//! ```
//!
//! A protocol is an interface, and a value held at one is a view of the instance
//! (`crate::structural_views`) or a record built from it
//! (`emitter::coercion::record_adapter`). Either answers the members the protocol
//! declares. What Python asks of the object itself (its class, its text, whether it
//! equals another) no member answers, so the value says which object it is:
//!
//! - a view asks the record it has, by one more method ([`OBJECT_METHOD`]);
//! - a record keeps the instance in the token that already says which object it was
//!   built from (`crate::function_identity`, `SmeltFunctionToken`).
//!
//! `SmeltPyTyped` of the interface is written over those (`emitter::protocol_value`), as a
//! class's is over its instance. A program with no Python value of no static type asks
//! none of this, and has neither.
//!
//! The other way, a value of no static type goes into a slot of the protocol as an
//! instance of the class it has, when that class fits the protocol
//! ([`fitting_classes`]). The program may convert no instance of that class anywhere
//! else, so the conversion counts as one for each of them ([`for_each_dynamic_flow`]).
#![expect(
    clippy::redundant_pub_crate,
    reason = "called from the storage emitters and the view planner"
)]

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirClass, MirField, MirInterface, Rvalue};

use crate::emitter::EmitContext;
use crate::runtime_demand::Need;

/// The method by which a view answers the object it shows.
pub(crate) const OBJECT_METHOD: &str = "smelt_py_object";

/// The signature of [`OBJECT_METHOD`] in a view trait.
pub(crate) const OBJECT_SIGNATURE: &str =
    "fn smelt_py_object(self: ::std::rc::Rc<Self>) -> SmeltPyValue";

/// What a record that was built from no object answers.
pub(crate) const NO_OBJECT: &str = "SmeltPyValue::None";

/// Whether values held at an interface say which Python object they are.
pub(crate) fn are_kept(context: &EmitContext) -> bool {
    context.demand().has(Need::PyValue)
}

/// The body of [`OBJECT_METHOD`] for the cell `taken` of `concrete`, whose handle is a
/// `concrete_type`. A protocol's own record is no object of the program.
pub(crate) fn view_body(mir: &Mir, concrete: Symbol, concrete_type: &str, taken: &str) -> String {
    if mir.has_class(concrete) {
        format!("SmeltPyTyped::into_py_value({concrete_type}({taken}))")
    } else {
        NO_OBJECT.to_owned()
    }
}

/// The interface a value of type `ty` is held at, an optional one's included.
fn interface_of(mir: &Mir, ty: TypeId) -> Option<&MirInterface> {
    let present = smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
    let Some(Type::Class { name, .. }) = mir.types.get(present) else {
        return None;
    };
    (!mir.has_class(*name))
        .then(|| mir.interface_named(*name))
        .flatten()
}

/// Whether a value of type `ty` is held at a protocol, or is a container or a
/// dataclass that compares one: what it equals, the objects say.
pub(crate) fn compares_protocol_value(mir: &Mir, ty: TypeId) -> bool {
    let mut seen = HashSet::new();
    let mut pending = vec![ty];
    while let Some(next) = pending.pop() {
        if !seen.insert(next) {
            continue;
        }
        if interface_of(mir, next).is_some() {
            return true;
        }
        match mir.types.get(next) {
            Some(Type::Class { name, .. }) => {
                let fields = crate::dataclass_equality::compared_fields(mir, *name);
                pending.extend(fields.into_iter().flatten().map(|field| field.ty));
            }
            Some(Type::Function(_)) | None => {}
            Some(kind) => pending.extend(kind.children()),
        }
    }
    false
}

/// Every class of the program whose instances have the members of `interface` at the
/// types it declares. Neither has type parameters: the type arguments of a value of
/// no static type are not known.
pub(crate) fn fitting_classes<'mir>(
    mir: &'mir Mir,
    interface: &MirInterface,
) -> Vec<&'mir MirClass> {
    if !interface.type_params.is_empty() || crate::classify::is_callable_shape(mir, interface) {
        return Vec::new();
    }
    let wanted = crate::classes::effective_interface_fields(mir, interface);
    mir.classes
        .iter()
        .filter(|class| class.type_params.is_empty() && !class.is_abstract)
        .filter(|class| {
            let fields = crate::classes::effective_class_fields(mir, class);
            wanted
                .iter()
                .all(|member| answers(mir, (class, &fields), member))
        })
        .collect()
}

/// Whether an instance of `class`, which stores `fields`, has the member `wanted`.
fn answers(mir: &Mir, (class, fields): (&MirClass, &[MirField]), wanted: &MirField) -> bool {
    if let Some(field) = fields.iter().find(|field| field.name == wanted.name) {
        return field.ty == wanted.ty;
    }
    if let Some(getter) = crate::class_getter_slots::instance_getter(mir, class.name, wanted.name) {
        return getter.read_ty == wanted.ty;
    }
    let Some(Type::Function(asked)) = mir.types.get(wanted.ty) else {
        return false;
    };
    crate::classes::effective_class_methods(mir, class)
        .into_iter()
        .filter_map(|method| mir.function(method))
        .find(|function| crate::classes::class_method_name(function) == Some(wanted.name))
        .is_some_and(|function| {
            let given = function.params.iter().skip(1).map(|param| {
                usize::try_from(param.0)
                    .ok()
                    .and_then(|index| function.locals.get(index))
                    .map(|local| local.ty)
            });
            function.return_ty == asked.return_ty
                && given.eq(asked.params.iter().map(|param| Some(*param)))
        })
}

/// Every flow of an instance into an interface that a read of a value of no static
/// type at that interface stands for.
pub(crate) fn for_each_dynamic_flow(mir: &Mir, mut flow: impl FnMut(TypeId, TypeId)) {
    let mut seen = HashSet::new();
    let bodies = mir
        .functions
        .iter()
        .map(|function| &function.blocks)
        .chain(mir.closures.iter().map(|closure| &closure.blocks));
    for value in bodies.flatten().flat_map(smelt_mir::BasicBlock::values) {
        let Rvalue::PyValueRead { target, .. } = value else {
            continue;
        };
        if !seen.insert(*target) {
            continue;
        }
        let Some(interface) = interface_of(mir, *target) else {
            continue;
        };
        for class in fitting_classes(mir, interface) {
            if let Some(own) = crate::classes::class_self_type(mir, class.name) {
                flow(own, *target);
            }
        }
    }
}
