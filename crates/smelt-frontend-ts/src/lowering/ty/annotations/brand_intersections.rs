//! Decision G: an intersection of a class with a type-only brand is the class.
//!
//! `Response & TypedResponse<T, 200, 'json'>` (hono's `c.json(..)` result),
//! or `Reply & { readonly __payload: T }`, describes a value that is, at run
//! time, an instance of the class: the brand's extra members exist only for
//! type inference, and the value reached the type through an `as any` cast.
//! A hand port types it as the class. This module does the same when the
//! whole program provably never observes a brand member
//! (`crate::type_only_brands` has the program-wide half and the argument).
//!
//! The requirement, per intersection `M1 & .. & Mn` (empty `{}` members
//! ignored), on the checker's type of each member:
//!
//! * exactly one member is a class: a class the program declares (a checker
//!   `Named` type declared as a class) or a modeled host class (`Response`,
//!   `Request`, `Headers`, .. with their own Rust representation);
//! * every other member is a property bag: an object type with properties
//!   and no index, call or construct signature, or a program interface with
//!   only property and method signatures;
//! * each property of those bags is one the program never touches at the
//!   value level, or one the class itself declares.
//!
//! The intersection then lowers to the class (with its type arguments), so a
//! `Response` stays a `SmeltResponse` and a `Reply` stays the `Reply` struct
//! instead of the erased carrier. When any condition fails the intersection
//! keeps its other lowerings (`intersection_object_type` keeps a host class
//! as the class, where an unmodeled member reads `undefined`). For a host
//! class written inline that is the same type; the rule matters for an
//! ALIAS of the intersection (hono's `JSONRespondReturn<T, U>`), which
//! otherwise records the brand's fields and becomes a nominal record no
//! struct backs.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::{TSIntersectionType, TSType};
use oxc::span::GetSpan;
use smelt_hir::Type;
use smelt_ts_model::TsTypeKind;
use smelt_ts_model::model::TsSymbolRef;

/// One member of a candidate intersection, as the rule classifies it.
enum BrandMember {
    /// The class side: its lowered type and, for a program class, its
    /// checker symbol (`None` for a modeled host class).
    Class(smelt_hir::TypeId, Option<TsSymbolRef>),
    /// A property bag, with its property names.
    Bag(Vec<String>),
}

impl ModuleBuilder<'_> {
    /// The class an intersection of a class with type-only brands lowers to
    /// (decision G, see the module documentation); `None` when it is not
    /// one.
    pub(in crate::lowering) fn type_only_brand_class(
        &mut self,
        intersection: &TSIntersectionType<'_>,
    ) -> Result<Option<smelt_hir::TypeId>, SmeltError> {
        if !self.ctx.type_only_brands.is_complete() {
            return Ok(None);
        }
        let mut class = None;
        let mut bags = Vec::new();
        for member in &intersection.types {
            let member = member.without_parenthesized();
            if matches!(member, TSType::TSTypeLiteral(literal) if literal.members.is_empty()) {
                continue;
            }
            match self.brand_member(member)? {
                Some(BrandMember::Class(ty, symbol)) if class.is_none() => {
                    class = Some((ty, symbol));
                }
                Some(BrandMember::Bag(names)) => bags.push(names),
                Some(BrandMember::Class(..)) | None => return Ok(None),
            }
        }
        let Some((class_ty, symbol)) = class else {
            return Ok(None);
        };
        if bags.is_empty() {
            return Ok(None);
        }
        let brands = &self.ctx.type_only_brands;
        let unobserved = bags
            .iter()
            .flatten()
            .all(|name| brands.brand_key_is_unobserved(symbol.as_ref(), name));
        Ok(unobserved.then_some(class_ty))
    }

    /// Classifies one member of an intersection for [`Self::type_only_brand_class`].
    fn brand_member(&mut self, member: &TSType<'_>) -> Result<Option<BrandMember>, SmeltError> {
        let Some(facts) = self.ts_facts else {
            return Ok(None);
        };
        let span = member.span();
        let Some(checker) = facts.type_node_at(&self.path, span.start, span.end) else {
            return Ok(None);
        };
        match &checker.kind {
            TsTypeKind::Named {
                symbol,
                call_signatures,
                ..
            } if call_signatures.is_empty() => {
                let lowered = self.ts_type_to_hir(member)?;
                if self.stdlib_class_of_type(lowered).is_some() {
                    return Ok(Some(BrandMember::Class(lowered, None)));
                }
                let brands = &self.ctx.type_only_brands;
                if brands.is_program_class(symbol) {
                    return Ok(matches!(
                        self.ctx.krate.types.get(lowered),
                        Some(Type::Class { .. })
                    )
                    .then(|| BrandMember::Class(lowered, Some(symbol.clone()))));
                }
                Ok(brands.interface_members(symbol).map(BrandMember::Bag))
            }
            // A symbol-keyed member (`__@iterator@54`) is observed by
            // protocols (`for..of`, spread), not by name.
            TsTypeKind::Object(object)
                if object.call_signatures.is_empty()
                    && object.construct_signatures.is_empty()
                    && object.index_signatures.is_empty()
                    && !object.properties.is_empty()
                    && object
                        .properties
                        .iter()
                        .all(|property| !property.name.starts_with("__@"))
                    && object.symbol.as_ref().is_none_or(|symbol| {
                        !self.ctx.type_only_brands.is_program_class(symbol)
                    }) =>
            {
                Ok(Some(BrandMember::Bag(
                    object
                        .properties
                        .iter()
                        .map(|property| property.name.clone())
                        .collect(),
                )))
            }
            _ => Ok(None),
        }
    }
}
