//! `value instanceof C` for an object behind a view: the class it was built as.
//!
//! ```ts
//! interface Named { name: string }
//! const all: Named[] = [new Pet(), new Cat(), { name: "own" }];
//! all[1] instanceof Pet;
//! ```
//!
//! The static type says nothing of it, the record behind the view does. An enum has a
//! case for every record: `matches!(named.0, NamedSmeltView::Pet(_) |
//! NamedSmeltView::Cat(_))`. A trait object is asked for the name of its class
//! ([`CLASS_METHOD`]), which only a view some program test reads declares.

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId, UnknownKind};
use smelt_mir::{Mir, Rvalue, Statement};

use super::cases::Method;
use crate::EmitError;
use crate::emitter::EmitContext;

/// The name of [`CLASS_METHOD`].
pub(super) const CLASS_METHOD_NAME: &str = "smelt_viewed_class";

/// The method that answers the source name of the object's class.
pub(crate) const CLASS_METHOD: &str = "fn smelt_viewed_class(&self) -> &'static str";

/// What [`CLASS_METHOD`] answers for a class read as an object. No class has the name.
const STATIC_SIDE: &str = "\"class\"";

/// What a test asks of the object behind a view.
#[derive(Clone, Copy)]
pub(crate) enum Tested<'test> {
    /// Whether its class is one of these.
    Instance(&'test dyn Fn(Symbol) -> bool),
    /// Whether it is a class itself, which is a function.
    Function,
}

/// The views that a value some `instanceof` or `typeof` of the program tests may be, or
/// whose class the error of a refused change names.
pub(super) fn tested_types(mir: &Mir) -> HashSet<Symbol> {
    let mut found = HashSet::new();
    let bodies = mir
        .functions
        .iter()
        .map(|function| (&function.locals, &function.blocks))
        .chain(
            mir.closures
                .iter()
                .map(|closure| (&closure.locals, &closure.blocks)),
        );
    for (locals, blocks) in bodies {
        for statement in blocks.iter().flat_map(|block| &block.statements) {
            if let Statement::Assign {
                value:
                    Rvalue::InstanceOf { value, .. }
                    | Rvalue::TypeofValue { value }
                    | Rvalue::UnknownIs {
                        value,
                        kind: UnknownKind::Function | UnknownKind::Object,
                    },
                ..
            } = statement
                && let Some(ty) = crate::place_types::operand_ty(mir, locals, value)
            {
                named_types(mir, ty, &mut found);
            }
        }
    }
    for ty in crate::place_types::guarded_types(mir) {
        named_types(mir, ty, &mut found);
    }
    found
}

/// Adds the records a value of type `ty` can be to `found`.
fn named_types(mir: &Mir, ty: TypeId, found: &mut HashSet<Symbol>) {
    match mir.types.get(ty) {
        Some(Type::Class { name, .. }) => {
            found.insert(*name);
        }
        Some(Type::Optional(inner, _)) => named_types(mir, *inner, found),
        Some(Type::Union(arms)) => {
            for arm in arms {
                named_types(mir, *arm, found);
            }
        }
        _ => {}
    }
}

/// How an object built as the record `concrete` answers [`CLASS_METHOD`].
pub(super) fn record_method(mir: &Mir, concrete: Symbol) -> Method {
    let name = if mir.has_class(concrete) {
        crate::class_identity::identity_literal(mir, concrete)
    } else {
        "\"\"".to_owned()
    };
    Method::new(CLASS_METHOD.to_owned(), name)
}

/// How a class read as an object answers [`CLASS_METHOD`].
pub(super) fn static_side_method() -> Method {
    Method::new(CLASS_METHOD.to_owned(), STATIC_SIDE.to_owned())
}

/// The test of the object behind the handle `value` of the view `target`; `None` when
/// no object behind it passes.
pub(crate) fn test_text(
    mir: &Mir,
    context: &EmitContext,
    (value, target): (&str, Symbol),
    tested: Tested<'_>,
) -> Result<Option<String>, EmitError> {
    let views = context.structural_views();
    let closed = views.is_closed(target);
    let seen = context.names().type_name(target)?.as_str().to_owned();
    let mut patterns = Vec::new();
    match tested {
        Tested::Instance(is_instance) => {
            for class in views.implementors(target) {
                if !mir.has_class(*class) || !is_instance(*class) {
                    continue;
                }
                patterns.push(if closed {
                    let case = context.names().type_name(*class)?;
                    super::cases::case_text(&seen, case.as_str(), "_")
                } else {
                    crate::class_identity::identity_literal(mir, *class)
                });
            }
        }
        Tested::Function => {
            for (class, _) in views.static_sides_of(mir, target) {
                patterns.push(if closed {
                    let side = super::static_side_name(context.names().type_name(class)?.as_str());
                    super::cases::case_text(&seen, &side, "_")
                } else {
                    STATIC_SIDE.to_owned()
                });
            }
        }
    }
    patterns.dedup();
    if patterns.is_empty() {
        return Ok(None);
    }
    let held = if closed {
        format!("{value}.0")
    } else {
        format!("{value}.0.{CLASS_METHOD_NAME}()")
    };
    Ok(Some(format!("matches!({held}, {})", patterns.join(" | "))))
}

/// The source name of the class of the object behind the handle `value` of the view
/// `target`, `Object` for a record; `None` when every object behind it is a record.
pub(crate) fn class_name_text(
    mir: &Mir,
    context: &EmitContext,
    (value, target): (&str, Symbol),
) -> Result<Option<String>, EmitError> {
    let views = context.structural_views();
    if !views.is_target(target) {
        return Ok(None);
    }
    let seen = context.names().type_name(target)?.as_str().to_owned();
    let mut arms = String::new();
    for class in views.implementors(target) {
        if !mir.has_class(*class) {
            continue;
        }
        let name = crate::class_identity::identity_literal(mir, *class);
        let pattern = if views.is_closed(target) {
            super::cases::case_text(&seen, context.names().type_name(*class)?.as_str(), "_")
        } else {
            name.clone()
        };
        arms.push_str(&format!("{pattern} => {name}, "));
    }
    if arms.is_empty() {
        return Ok(None);
    }
    let held = if views.is_closed(target) {
        format!("{value}.0")
    } else {
        format!("{value}.0.{CLASS_METHOD_NAME}()")
    };
    Ok(Some(format!("match {held} {{ {arms}_ => \"Object\" }}")))
}
