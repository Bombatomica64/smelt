//! Array-like objects: a `length` and elements under the keys below it.
//!
//! `ArrayLike<T>` is a list here. An object literal in such a slot, or given to
//! `Array.from`, is the list of the elements it writes out. What is only known
//! at run time is read by `smelt_array_from`, which asks the value for its
//! iterator first and for its `length` when it has none, as `Array.from` does.

use crate::lowering::js_text::{js_str_text, number_text};
use crate::lowering::{
    Body, Expr, ExprKind, Expression, ModuleBuilder, ObjectPropertyKind, PropertyKey, PropertyKind,
    SmeltError, Span, Type,
};
use oxc::ast::ast::{ObjectExpression, ObjectProperty};
use smelt_hir::{ErasureReason, ExprId, TypeId};

/// A property of an array-like literal.
enum Slot {
    /// Its `length`.
    Length,
    /// The element at this index.
    Element(usize),
}

impl ModuleBuilder<'_> {
    /// Whether `object` writes a `length`, as an array-like literal does.
    pub(in crate::lowering) fn writes_a_length(object: &ObjectExpression<'_>) -> bool {
        object.properties.iter().any(|property| match property {
            ObjectPropertyKind::ObjectProperty(entry) => {
                matches!(literal_slot(entry), Some(Slot::Length))
            }
            ObjectPropertyKind::SpreadProperty(_) => false,
        })
    }

    /// The array-like `object` as the list of its elements, of type `item`
    /// where the slot gives one.
    ///
    /// # Errors
    /// When a property is not lowered.
    pub(in crate::lowering) fn array_like_literal(
        &mut self,
        object: &ObjectExpression<'_>,
        item: Option<TypeId>,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let span = self.span(object.span.start, object.span.end);
        let Some(elements) = written_elements(object) else {
            let value = self.object_expression(object, body, None)?;
            let read = self.array_like_items(value, span, body);
            let Some(item) = item else {
                return Ok(read);
            };
            let ty = self.ctx.krate.types.intern(Type::List(item));
            return Ok(body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: read,
                    target: ty,
                },
                ty,
                span,
            }));
        };
        let mut items = Vec::with_capacity(elements.len());
        for element in elements {
            items.push(self.object_property_value_expr(element, body, item)?);
        }
        let item_ty = item.unwrap_or_else(|| {
            let mut types: Vec<TypeId> = Vec::new();
            for value in &items {
                let ty = Self::expr_ty(body, *value);
                if !types.contains(&ty) {
                    types.push(ty);
                }
            }
            self.union_of_types_or_unknown(types)
        });
        let ty = self.ctx.krate.types.intern(Type::List(item_ty));
        Ok(body.push_expr(Expr {
            kind: ExprKind::ListLit(items),
            ty,
            span,
        }))
    }

    /// The elements `Array.from` reads of `value`, whose type does not say
    /// whether it is iterable or only array-like.
    pub(in crate::lowering) fn array_like_items(
        &mut self,
        value: ExprId,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        let unknown_ty = self.erase_with(ErasureReason::UntypedBuiltin, "Array.from(items)");
        let ty = self.ctx.krate.types.intern(Type::List(unknown_ty));
        body.push_expr(Expr {
            kind: ExprKind::ErasedArrayLike { value },
            ty,
            span,
        })
    }

    /// Whether the type `source_ty` alone says how `Array.from` reads a value: a
    /// list, a string, or an iterable Smelt drives.
    pub(in crate::lowering) fn iterates_by_type(&self, source_ty: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        match types.get(source_ty) {
            Some(
                Type::List(_)
                | Type::Set(_)
                | Type::JsMap(..)
                | Type::String
                | Type::Generator {
                    is_async: false, ..
                },
            ) => true,
            Some(Type::Optional(..)) => matches!(
                types.get(smelt_hir::type_normalize::peel_optional(types, source_ty).0),
                Some(Type::List(_))
            ),
            _ => false,
        }
    }
}

/// What the property `entry` of an array-like literal is; `None` for any other
/// key, or one only known at run time.
fn literal_slot(entry: &ObjectProperty<'_>) -> Option<Slot> {
    if entry.kind != PropertyKind::Init || entry.computed {
        return None;
    }
    let text = match &entry.key {
        PropertyKey::StaticIdentifier(name) => name.name.to_string(),
        PropertyKey::StringLiteral(text) => js_str_text(text.value).into_owned(),
        PropertyKey::NumericLiteral(number) => number_text(number.value),
        _ => return None,
    };
    if text == "length" {
        return Some(Slot::Length);
    }
    // Only the canonical spelling of an index is one: `"01"` is a plain key.
    let index = text.parse::<usize>().ok()?;
    (index.to_string() == text).then_some(Slot::Element(index))
}

/// The properties that hold the elements of `object`, in order, when it writes
/// out each one below a literal `length` and nothing else. `None` where an
/// element is missing or the order of the properties could be observed.
fn written_elements<'a, 'b>(
    object: &'b ObjectExpression<'a>,
) -> Option<Vec<&'b ObjectProperty<'a>>> {
    let mut length = None;
    let mut elements = Vec::new();
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(entry) = property else {
            return None;
        };
        match literal_slot(entry)? {
            Slot::Length => {
                let Expression::NumericLiteral(number) = &entry.value else {
                    return None;
                };
                length = Some(number.value.to_string());
            }
            Slot::Element(index) if index == elements.len() => elements.push(&**entry),
            Slot::Element(_) => return None,
        }
    }
    (length? == elements.len().to_string()).then_some(elements)
}
