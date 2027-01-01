//! The `==` of a Python `@dataclass` stored behind a shared handle.
//!
//! The generated `__eq__` answers only for two instances of one class, and
//! compares that class's fields in declaration order:
//! `(self.a, self.b) == (other.a, other.b)`. A subclass inherits the method, so
//! a plain subclass compares the fields of the dataclass above it, and a base
//! and a subclass instance are never equal. A value dataclass derives the
//! field-wise equality; a handle's is written here over the cells.
//!
//! A handle of a class with subclasses may hold any of their cells
//! (`crate::class_polymorphism`), so its `==` finds the class both sides are of
//! and compares as that class does.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-private helpers, called from the class emitters"
)]

use std::collections::HashSet;

use smelt_hir::{Step, Symbol, TypeId};
use smelt_mir::{Mir, MirClass, MirField};

use crate::EmitError;
use crate::class_polymorphism::{concrete_classes, descendant_handles, upcast_handle_expr};
use crate::classes::{effective_class_fields, find_class};
use crate::emitter::py_text_protocol::protocol_method_call;
use crate::emitter::{EmitContext, FunctionEmitter};
use crate::rust::{RustExpr, RustType};
use crate::type_substitution::TypeSubstitution;

/// The fields `==` compares of two instances of exactly `class`
/// ([`declared_compared_fields`]).
///
/// `None`, keeping identity, when no class of the order does and when a
/// compared field's type has no value equality (a callable, an erased value).
pub(crate) fn compared_fields(mir: &Mir, class: Symbol) -> Option<Vec<MirField>> {
    declared_compared_fields(mir, class).filter(|compared| {
        compared
            .iter()
            .all(|field| type_has_value_equality(mir, field.ty))
    })
}

/// The fields the generated `__eq__` of `class` compares: those of the nearest
/// dataclass of its method resolution order that generates one, at the types
/// `class` has them. `None` when no class of the order does.
fn declared_compared_fields(mir: &Mir, class: Symbol) -> Option<Vec<MirField>> {
    let names = mir
        .class_mro(class)
        .into_iter()
        .filter_map(|name| find_class(mir, name))
        .find_map(|found| {
            if let smelt_hir::ClassKind::DataclassLike { compared, .. } = &found.kind {
                compared.as_ref()
            } else {
                None
            }
        })?;
    let fields = effective_class_fields(mir, find_class(mir, class)?);
    let compared = names
        .iter()
        .filter_map(|name| fields.iter().find(|field| field.name == *name).cloned())
        .collect();
    Some(compared)
}

/// The `eq` body of the handle of class `class`, or `None` when every instance
/// it can hold compares by identity.
///
/// `compare` writes the comparison of one field, given where each of the two objects
/// has it. The caller has already excluded the widened and view-target
/// classes, whose handles may hold a view.
pub(crate) fn contents_equality(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
    compare: &dyn Fn(&MirField, (&str, &str)) -> Result<String, EmitError>,
) -> Result<Option<String>, EmitError> {
    // The comparison of two objects of the class `concrete`, whose cells are `cells` and
    // whose `RefCell`s `smelt_left` and `smelt_right` borrow.
    let compared = |concrete: Symbol, cells: (&str, &str)| -> Result<Option<String>, EmitError> {
        let Some(fields) = compared_fields(mir, concrete) else {
            return Ok(None);
        };
        if fields.is_empty() {
            return Ok(Some("true".to_owned()));
        }
        let compared_field = |field: &MirField| {
            let place = |cell: &str, guard: &str| {
                crate::record_cell::held_place(mir, context, concrete, (cell, guard), field.name)
            };
            let sides = (
                &*place(cells.0, "smelt_left"),
                &*place(cells.1, "smelt_right"),
            );
            compare(field, sides)
        };
        let texts = fields
            .iter()
            .map(compared_field)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(texts.join(" && ")))
    };
    if !context.is_polymorphic_class(class) {
        return Ok(compared(class, ("self.0", "other.0"))?.map(|fields| {
            format!(
                "::std::rc::Rc::ptr_eq(&self.0, &other.0) || {{ {}{}{fields} }}",
                crate::record_cell::hold(context, class, "self.0", "smelt_left"),
                crate::record_cell::hold(context, class, "other.0", "smelt_right")
            )
        }));
    }
    let mut arms = String::new();
    for concrete in concrete_classes(mir, context.polymorphic_classes(), class) {
        let (Some(fields), Some(found)) = (
            compared(concrete, ("smelt_one", "smelt_other"))?,
            find_class(mir, class),
        ) else {
            continue;
        };
        for handle in descendant_handles(mir, context, found, concrete)? {
            let cell = crate::record_cell::cell_type(&handle.name, &handle.args);
            arms.push_str(&format!(
                "if let (Some(smelt_one), Some(smelt_other)) = (smelt_left.downcast_ref::<{cell}>(), smelt_right.downcast_ref::<{cell}>()) {{ let (smelt_left, smelt_right) = (::std::cell::RefCell::borrow(smelt_one), ::std::cell::RefCell::borrow(smelt_other)); return {fields}; }} "
            ));
        }
    }
    if arms.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!(
        "if ::std::ptr::addr_eq(::std::rc::Rc::as_ptr(&self.0), ::std::rc::Rc::as_ptr(&other.0)) {{ return true; }} let (smelt_left, smelt_right) = (self.0.clone().smelt_any(), other.0.clone().smelt_any()); {arms}false"
    )))
}

/// The `eq` body of the handle of class `class` where its `==` runs a method
/// ([`smelt_mir::MirClassProtocol::Eq`]): a container takes an item that is the
/// other for equal, then asks the method of the class it is declared on.
pub(crate) fn method_equality(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
) -> Result<Option<String>, EmitError> {
    let Some(method) = equality_method(mir, class) else {
        return Ok(None);
    };
    let smelt_mir::HirOrigin::ClassMethod { class: owner, .. } = method.origin else {
        return Err(EmitError::new("a Python `==` is not an instance method"));
    };
    let held = |value: &str| held_as(mir, context, (class, owner), value);
    let call = protocol_method_call(mir, context, method, ("smelt_left", &held("other")?))?;
    Ok(Some(format!(
        "if ::std::ptr::addr_eq(::std::rc::Rc::as_ptr(&self.0), ::std::rc::Rc::as_ptr(&other.0)) {{ return true; }} let smelt_left = {}; {call}",
        held("self")?
    )))
}

/// `value`, a handle of class `class`, as one of the class `owner` above it.
fn held_as(
    mir: &Mir,
    context: &EmitContext,
    (class, owner): (Symbol, Symbol),
    value: &str,
) -> Result<String, EmitError> {
    if owner == class {
        Ok(format!("{value}.clone()"))
    } else {
        upcast_handle_expr(mir, context, class, owner, &RustExpr::chain(value))
    }
}

/// Whether the dataclass `class` compares a field whose own `==` may deny that
/// a value equals itself: the generated `__eq__` answers `True` for one object
/// before it asks, which an instance held by value cannot tell.
pub(crate) fn asks_a_field(mir: &Mir, class: Symbol) -> bool {
    mir.classes
        .iter()
        .any(|found| equality_method(mir, found.name).is_some())
        && compared_fields(mir, class)
            .into_iter()
            .flatten()
            .any(|field| match mir.types.get(field.ty) {
                Some(smelt_hir::Type::PyValue) => true,
                Some(smelt_hir::Type::Class { name, .. }) => equality_method(mir, *name).is_some(),
                _ => false,
            })
}

/// The comparison of one field of two objects, which is at `left` and at `right`: `==`
/// itself, where two items of a container are equal when they are
/// one object.
pub(crate) fn field_equality(
    mir: &Mir,
    context: &EmitContext,
    field: &MirField,
    (left, right): (&str, &str),
) -> Result<String, EmitError> {
    match mir.types.get(field.ty) {
        Some(smelt_hir::Type::PyValue) => return Ok(format!("{left}.py_eq(&{right})")),
        Some(smelt_hir::Type::Class { name, .. }) if !holds_objects(mir, context, field) => {
            if let Some(method) = equality_method(mir, *name)
                && let smelt_mir::HirOrigin::ClassMethod { class: owner, .. } = method.origin
            {
                let one = held_as(mir, context, (*name, owner), left)?;
                let other = held_as(mir, context, (*name, owner), right)?;
                let call = protocol_method_call(mir, context, method, ("smelt_field", &other))?;
                return Ok(format!("({{ let smelt_field = {one}; {call} }})"));
            }
        }
        _ if holds_objects(mir, context, field) => {
            return Ok(format!(
                "SmeltPyTyped::into_py_value({left}.clone()).py_eq(&SmeltPyTyped::into_py_value({right}.clone()))"
            ));
        }
        _ => {}
    }
    Ok(format!("{left} == {right}"))
}

/// Whether `field` holds a value of a Python protocol, of which the object it is
/// says what it equals (`crate::protocol_objects`).
fn holds_objects(mir: &Mir, context: &EmitContext, field: &MirField) -> bool {
    crate::protocol_objects::are_kept(context)
        && crate::protocol_objects::compares_protocol_value(mir, field.ty)
}

/// Whether two instances of `class`, held as values of no static type, are
/// equal: its own `==`, or for a class that has none because of the functions
/// it stores, the fields a dataclass compares, and otherwise only itself.
pub(crate) fn same_value(mir: &Mir, context: &EmitContext, class: &MirClass) -> String {
    let is_comparable = |field: &MirField| {
        !holds_objects(mir, context, field)
            && crate::derive_impls::type_supports_partial_eq(
                mir,
                context,
                field.ty,
                &mut Vec::new(),
            )
    };
    let stored = effective_class_fields(mir, class);
    if context.is_reference_class(class.name) || stored.iter().all(is_comparable) {
        return "|left, right| left == right".to_owned();
    }
    let Some(fields) = declared_compared_fields(mir, class.name) else {
        return "|left, right| ::std::ptr::eq(left, right)".to_owned();
    };
    let compared = fields
        .iter()
        .map(|field| {
            let name = context.names().field_text(mir, field.name);
            let (left, right) = (format!("smelt_left.{name}"), format!("smelt_right.{name}"));
            if is_comparable(field) {
                format!("{left} == {right}")
            } else {
                same_functions(mir, field.ty, (&left, &right), 0)
            }
        })
        .collect::<Vec<_>>();
    format!("|smelt_left, smelt_right| {}", compared.join(" && "))
}

/// Whether the places `left` and `right` of type `ty`, which has no `==`, hold
/// the same functions, `depth` bindings deep.
fn same_functions(mir: &Mir, ty: TypeId, (left, right): (&str, &str), depth: usize) -> String {
    let (one, other) = (format!("smelt_one_{depth}"), format!("smelt_other_{depth}"));
    let next = depth.saturating_add(1);
    match mir.types.get(ty) {
        Some(smelt_hir::Type::Function(_)) => format!(
            "::std::ptr::addr_eq(::std::rc::Rc::as_ptr(&{left}), ::std::rc::Rc::as_ptr(&{right}))"
        ),
        Some(smelt_hir::Type::Optional(held, _)) => format!(
            "match (&{left}, &{right}) {{ (Some({one}), Some({other})) => {}, (None, None) => true, _ => false }}",
            same_functions(mir, *held, (&one, &other), next)
        ),
        Some(smelt_hir::Type::List(item)) => format!(
            "({left}.len() == {right}.len() && {left}.borrow().iter().zip({right}.borrow().iter()).all(|({one}, {other})| {}))",
            same_functions(mir, *item, (&one, &other), next)
        ),
        // A future is equal to itself.
        Some(smelt_hir::Type::Future(_)) => format!("{left} == {right}"),
        // Any other holds its functions, or is an iterator, as a dynamic value
        // of its type does.
        _ => format!(
            "SmeltPyTyped::into_py_value({left}.clone()) == SmeltPyTyped::into_py_value({right}.clone())"
        ),
    }
}

/// What an instance of `class`, of Rust type `own_type`, says of a value of no
/// static type: the method two instances of related classes compare with, or
/// its `__eq__` for a value of any other kind.
pub(crate) fn object_equality(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
    own_type: &str,
) -> Result<String, EmitError> {
    let Some(method) = equality_method(mir, class) else {
        return Ok("|_, _| SmeltPyAsked::Unwritten".to_owned());
    };
    let smelt_mir::HirOrigin::ClassMethod { class: owner, .. } = method.origin else {
        return Err(EmitError::new("a Python `==` is not an instance method"));
    };
    let (left, related) = if owner == class {
        ("smelt_value.clone()".to_owned(), own_type.to_owned())
    } else {
        (
            upcast_handle_expr(mir, context, class, owner, &RustExpr::path("smelt_value"))?,
            context.names().type_name(owner)?.as_str().to_owned(),
        )
    };
    let compared = protocol_method_call(mir, context, method, ("smelt_left", "smelt_right"))?;
    let written = find_class(mir, class).and_then(|found| {
        found.protocols.iter().find_map(|protocol| {
            if let smelt_mir::MirClassProtocol::Eq { written, .. } = protocol {
                mir.function((*written)?)
            } else {
                None
            }
        })
    });
    let other = match written {
        Some(function) => {
            let call = protocol_method_call(
                mir,
                context,
                function,
                ("smelt_value", "smelt_other.clone()"),
            )?;
            if matches!(
                mir.types.get(function.return_ty),
                Some(smelt_hir::Type::Optional(..))
            ) {
                format!("{call}.map_or(SmeltPyAsked::Declined, SmeltPyAsked::Answer)")
            } else {
                format!("SmeltPyAsked::Answer({call})")
            }
        }
        None => "SmeltPyAsked::Unwritten".to_owned(),
    };
    Ok(format!(
        "|smelt_value, smelt_other| {{ if let Some(smelt_right) = <{related} as SmeltPyTyped>::from_py_value(smelt_other) {{ let smelt_left = {left}; return SmeltPyAsked::Answer({compared}); }} {other} }}"
    ))
}

/// The named tuple that `class` is, or is below.
pub(crate) fn named_tuple_of(mir: &Mir, class: Symbol) -> Option<&MirClass> {
    let order = mir.class_mro(class);
    let mut classes = order.iter().filter_map(|name| mir.class_named(*name));
    classes.find(|above| {
        let mut protocols = above.protocols.iter();
        protocols.any(|protocol| matches!(protocol, smelt_mir::MirClassProtocol::PyNamedTuple))
    })
}

/// Whether some class of the program is a named tuple.
pub(crate) fn has_named_tuple(mir: &Mir) -> bool {
    let mut classes = mir.classes.iter();
    classes.any(|class| named_tuple_of(mir, class.name).is_some())
}

/// Whether some named tuple, or enum whose members are `int`s or `str`s, writes an
/// `__eq__`.
pub(crate) fn writes_a_builtin_equality(mir: &Mir) -> bool {
    mir.classes.iter().any(|class| {
        (crate::int_enums::enum_data(class).is_some() || named_tuple_of(mir, class.name).is_some())
            && equality_method(mir, class.name).is_some()
    })
}

/// The method two instances of `class` compare with, when `==` runs one.
pub(crate) fn equality_method(mir: &Mir, class: Symbol) -> Option<&smelt_mir::MirFunction> {
    let found = find_class(mir, class)?;
    found.protocols.iter().find_map(|protocol| {
        if let smelt_mir::MirClassProtocol::Eq { method, .. } = protocol {
            mir.function(*method)
        } else {
            None
        }
    })
}

/// Whether some instance a handle of class `class` can hold compares by its
/// fields.
pub(crate) fn may_compare_contents(mir: &Mir, context: &EmitContext, class: Symbol) -> bool {
    if !context.is_polymorphic_class(class) {
        return compared_fields(mir, class).is_some();
    }
    concrete_classes(mir, context.polymorphic_classes(), class)
        .into_iter()
        .any(|concrete| compared_fields(mir, concrete).is_some())
}

/// The ` where` clause the `PartialEq` of polymorphic class `class` needs: its
/// body compares the fields of every class below it, so each type parameter one
/// of them mentions compares too.
pub(crate) fn polymorphic_bounds(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
    params: &[String],
) -> String {
    let generic = |field: &MirField| {
        let mut mentioned = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(mir, field.ty, &mut mentioned);
        !mentioned.is_empty()
    };
    let asks = concrete_classes(mir, context.polymorphic_classes(), class)
        .into_iter()
        .filter_map(|concrete| compared_fields(mir, concrete))
        .flatten()
        .any(|field| generic(&field));
    if !asks || params.is_empty() {
        return String::new();
    }
    let bounds: Vec<String> = params
        .iter()
        .map(|listed| {
            let ident = listed
                .split_once(", ")
                .map_or(listed.as_str(), |(ident, _)| ident);
            format!("{ident}: PartialEq")
        })
        .collect();
    format!(" where {}", bounds.join(", "))
}

/// The Rust types that must compare for the `fields` of the class `owner`,
/// which declares `params`, to compare: the type of a field, or the type
/// parameters it mentions when it holds `owner` again. A bound on such a type
/// would ask for the very `impl` it stands on, which rustc never finishes
/// (E0275).
pub(crate) fn types_that_must_compare<'a>(
    mir: &Mir,
    context: &EmitContext,
    (owner, params): (Symbol, &[Symbol]),
    fields: impl IntoIterator<Item = &'a MirField>,
) -> Result<Vec<RustType>, EmitError> {
    let carried = context
        .type_param_elision()
        .retain_carried(owner, params.to_vec());
    let mut compared = Vec::new();
    for field in fields {
        if holds_class(mir, field.ty, owner) {
            let mentioned = carried
                .iter()
                .filter(|name| crate::generic_bindings::type_param_occurs(mir, field.ty, **name))
                .map(|name| {
                    mir.types
                        .intern_late(smelt_hir::Type::TypeParam { name: *name })
                });
            compared.extend(mentioned);
        } else {
            compared.push(field.ty);
        }
    }
    let scoped = params.iter().copied().collect();
    let lexical = TypeSubstitution::lexical(&scoped);
    compared
        .into_iter()
        .map(|ty| FunctionEmitter::rust_type_with_scoped_type_params(mir, context, ty, &lexical))
        .collect()
}

/// Whether a value of `ty` may hold an instance of `class`, itself or in the
/// fields of the classes it mentions.
pub(crate) fn holds_class(mir: &Mir, ty: TypeId, class: Symbol) -> bool {
    let mut seen = HashSet::new();
    let mut open = vec![ty];
    while let Some(next) = open.pop() {
        if !seen.insert(next) {
            continue;
        }
        let Some(found) = mir.types.get(next) else {
            continue;
        };
        open.extend(found.children());
        if let smelt_hir::Type::Class { name, .. } = found {
            if *name == class {
                return true;
            }
            if let Some(held) = find_class(mir, *name) {
                let fields = effective_class_fields(mir, held);
                open.extend(fields.into_iter().map(|field| field.ty));
            }
        }
    }
    false
}

/// Whether values of `ty` compare by value with `==` in generated Rust: no
/// callable and no erased value anywhere in the type. One of a type parameter
/// compares as its type argument does, which the impl's `where` clause asks.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a walk names the types it is about"
)]
fn type_has_value_equality(mir: &Mir, ty: TypeId) -> bool {
    use smelt_hir::Type;
    !mir.types.search(ty, |_, kind| match kind {
        Type::Function(_) | Type::Unknown | Type::Future(_) | Type::Generator { .. } => Step::Found,
        Type::List(_)
        | Type::Set(_)
        | Type::Optional(..)
        | Type::Dict(..)
        | Type::Tuple(_)
        | Type::Union(_) => Step::Into,
        _ => Step::Past,
    })
}
