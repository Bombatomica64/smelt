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

use smelt_hir::{Symbol, TypeId};
use smelt_mir::{Mir, MirClass, MirField};

use crate::EmitError;
use crate::class_polymorphism::{concrete_classes, descendant_binding, upcast_handle_expr};
use crate::classes::{effective_class_fields, find_class, type_param_idents};
use crate::emitter::EmitContext;
use crate::emitter::py_text_protocol::protocol_method_call;
use crate::emitter::record_absence::listed_param;

/// The fields `==` compares of two instances of exactly `class`
/// ([`declared_compared_fields`]).
///
/// `None`, keeping identity, when no class of the order does and when a
/// compared field's type has no value equality (a callable, an erased value).
pub(crate) fn compared_fields(mir: &Mir, class: Symbol) -> Option<Vec<MirField>> {
    declared_compared_fields(mir, class).filter(|compared| {
        compared
            .iter()
            .all(|field| type_has_value_equality(mir, field.ty, 0))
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
/// `compare` writes the comparison of one field of `smelt_left` and
/// `smelt_right`. The caller has already excluded the widened and view-target
/// classes, whose handles may hold a view.
pub(crate) fn contents_equality(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
    compare: &dyn Fn(&MirField) -> Result<String, EmitError>,
) -> Result<Option<String>, EmitError> {
    let compared = |concrete: Symbol| -> Result<Option<String>, EmitError> {
        let Some(fields) = compared_fields(mir, concrete) else {
            return Ok(None);
        };
        if fields.is_empty() {
            return Ok(Some("true".to_owned()));
        }
        let texts = fields.iter().map(compare).collect::<Result<Vec<_>, _>>()?;
        Ok(Some(texts.join(" && ")))
    };
    if !context.is_polymorphic_class(class) {
        return Ok(compared(class)?.map(|fields| {
            format!(
                "::std::rc::Rc::ptr_eq(&self.0, &other.0) || {{ let (smelt_left, smelt_right) = (self.0.borrow(), other.0.borrow()); {fields} }}"
            )
        }));
    }
    let mut arms = String::new();
    for concrete in concrete_classes(mir, context.polymorphic_classes(), class) {
        let (Some(fields), Some(args)) = (
            compared(concrete)?,
            concrete_args(mir, context, concrete, class)?,
        ) else {
            continue;
        };
        let cell = format!(
            "::std::cell::RefCell<{}Inner{args}>",
            context.names().type_name(concrete)?.as_str()
        );
        arms.push_str(&format!(
            "if let (Some(smelt_left), Some(smelt_right)) = (smelt_left.downcast_ref::<{cell}>(), smelt_right.downcast_ref::<{cell}>()) {{ let (smelt_left, smelt_right) = (::std::cell::RefCell::borrow(smelt_left), ::std::cell::RefCell::borrow(smelt_right)); return {fields}; }} "
        ));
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
    let held = |value: &str| held_as(context, (class, owner), value);
    let call = protocol_method_call(mir, context, method, ("smelt_left", &held("other")?))?;
    Ok(Some(format!(
        "if ::std::ptr::addr_eq(::std::rc::Rc::as_ptr(&self.0), ::std::rc::Rc::as_ptr(&other.0)) {{ return true; }} let smelt_left = {}; {call}",
        held("self")?
    )))
}

/// `value`, a handle of class `class`, as one of the class `owner` above it.
fn held_as(
    context: &EmitContext,
    (class, owner): (Symbol, Symbol),
    value: &str,
) -> Result<String, EmitError> {
    if owner == class {
        Ok(format!("{value}.clone()"))
    } else {
        upcast_handle_expr(context, class, owner, value)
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

/// The comparison of one field of `smelt_left` and `smelt_right`, spelled
/// `slot`: `==` itself, where two items of a container are equal when they are
/// one object.
pub(crate) fn field_equality(
    mir: &Mir,
    context: &EmitContext,
    field: &MirField,
    slot: &str,
) -> Result<String, EmitError> {
    let (left, right) = (format!("smelt_left.{slot}"), format!("smelt_right.{slot}"));
    match mir.types.get(field.ty) {
        Some(smelt_hir::Type::PyValue) => return Ok(format!("{left}.py_eq(&{right})")),
        Some(smelt_hir::Type::Class { name, .. }) => {
            if let Some(method) = equality_method(mir, *name)
                && let smelt_mir::HirOrigin::ClassMethod { class: owner, .. } = method.origin
            {
                let one = held_as(context, (*name, owner), &left)?;
                let other = held_as(context, (*name, owner), &right)?;
                let call = protocol_method_call(mir, context, method, ("smelt_field", &other))?;
                return Ok(format!("({{ let smelt_field = {one}; {call} }})"));
            }
        }
        _ => {}
    }
    Ok(format!("{left} == {right}"))
}

/// Whether two instances of `class`, held as values of no static type, are
/// equal: its own `==`, or for a class that has none because of the functions
/// it stores, the fields a dataclass compares.
pub(crate) fn same_value(mir: &Mir, context: &EmitContext, class: &MirClass) -> String {
    let is_comparable = |field: &MirField| {
        crate::derive_impls::type_supports_partial_eq(mir, context, field.ty, &mut Vec::new())
    };
    let stored = effective_class_fields(mir, class);
    if context.is_reference_class(class.name) || stored.iter().all(is_comparable) {
        return "|left, right| left == right".to_owned();
    }
    let Some(fields) = declared_compared_fields(mir, class.name) else {
        // The object is the value, and one that is held as `Any` is a reference.
        return "|_, _| false".to_owned();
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
        // A dict of functions, an iterator or a future: the same value only
        // when it is the same object, which a copy no longer tells.
        _ => "false".to_owned(),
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
        return Ok("|_, _| None".to_owned());
    };
    let smelt_mir::HirOrigin::ClassMethod { class: owner, .. } = method.origin else {
        return Err(EmitError::new("a Python `==` is not an instance method"));
    };
    let (left, related) = if owner == class {
        ("smelt_value.clone()".to_owned(), own_type.to_owned())
    } else {
        (
            upcast_handle_expr(context, class, owner, "smelt_value")?,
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
                call
            } else {
                format!("Some({call})")
            }
        }
        None => "None".to_owned(),
    };
    Ok(format!(
        "|smelt_value, smelt_other| {{ if let Some(smelt_right) = <{related} as SmeltPyTyped>::from_py_value(smelt_other) {{ let smelt_left = {left}; return Some({compared}); }} {other} }}"
    ))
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

/// The type arguments of `concrete`, `class` itself or one below it, in terms
/// of `class`'s own parameters, as `<A, B>` or nothing; `None` when they do not
/// follow from them. An argument `concrete` fixes needs no check: the cell of
/// another instantiation of `class` is no cell of `concrete`.
fn concrete_args(
    mir: &Mir,
    context: &EmitContext,
    concrete: Symbol,
    class: Symbol,
) -> Result<Option<String>, EmitError> {
    let Some(found) = find_class(mir, class) else {
        return Ok(None);
    };
    let idents = type_param_idents(mir, &found.type_params, "class")?
        .into_iter()
        .map(|(name, ident)| listed_param(mir, context, class, name, ident))
        .collect::<Result<Vec<_>, _>>()?;
    let sources = if concrete == class {
        (0..idents.len()).collect()
    } else {
        let Some(binding) = descendant_binding(mir, concrete, class) else {
            return Ok(None);
        };
        binding.param_sources
    };
    let args: Vec<String> = sources
        .iter()
        .filter_map(|source| idents.get(*source).cloned())
        .collect();
    let kept = context.type_param_elision().retain_carried(concrete, args);
    Ok(Some(if kept.is_empty() {
        String::new()
    } else {
        format!("<{}>", kept.join(", "))
    }))
}

/// Whether values of `ty` compare by value with `==` in generated Rust: no
/// callable and no erased value anywhere in the type. One of a type parameter
/// compares as its type argument does, which the impl's `where` clause asks.
fn type_has_value_equality(mir: &Mir, ty: TypeId, depth: u32) -> bool {
    use smelt_hir::Type;
    if depth > 32 {
        return false;
    }
    match mir.types.get(ty) {
        Some(Type::Function(_) | Type::Unknown | Type::Future(_) | Type::Generator { .. })
        | None => false,
        Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => {
            type_has_value_equality(mir, *item, depth.saturating_add(1))
        }
        Some(Type::Dict(key, value)) => {
            type_has_value_equality(mir, *key, depth.saturating_add(1))
                && type_has_value_equality(mir, *value, depth.saturating_add(1))
        }
        Some(Type::Tuple(items) | Type::Union(items)) => items
            .iter()
            .all(|item| type_has_value_equality(mir, *item, depth.saturating_add(1))),
        Some(_) => true,
    }
}
