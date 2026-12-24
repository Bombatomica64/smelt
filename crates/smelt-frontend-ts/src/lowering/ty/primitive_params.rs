//! Function type parameters bounded by one primitive, read as that primitive.
//!
//! # The rule
//!
//! A type parameter of a function-like declaration or of a type alias (the
//! two scopes `ty/element_params.rs` pushes) whose constraint admits values of
//! one primitive only (`S extends string`, `N extends number`,
//! `M extends "get" | "post"`, `E extends Color` with a string enum,
//! `K extends keyof Shape` with a declared `Shape` whose keys are all strings)
//! resolves, in that declaration, to the primitive itself:
//! `function shout<S extends string>(text: S): S` lowers as
//! `(text: string) => string`.
//!
//! This is what a hand port writes. TypeScript uses such a parameter to carry
//! a LITERAL type (`"a"`, `42`) through the signature; Rust has no literal
//! types, so every instantiation is the same Rust type, and a generic
//! parameter would have nothing to range over. Without the rule the
//! parameter reached Rust as the erased value, because codegen lifts only
//! unbounded parameters and class- or interface-bounded ones.
//!
//! # Requirements
//!
//! - Behaviour: unchanged. Every value a caller may pass for the parameter is
//!   a value of the primitive, because the constraint says so, and every
//!   operation the body may apply to it is one the primitive admits.
//! - Type preservation: a value of the parameter's type is the primitive
//!   (`JsString`, `f64`, `bool`, a bigint) instead of the erased value. The
//!   literal type TypeScript tracks through it has no Rust counterpart and is
//!   widened to the primitive, as it is everywhere else in the lowering.
//!   No caller sees a different type for it: every type that can instantiate
//!   such a parameter (a literal, a union of literals, a string or numeric
//!   enum) already lowers to the same primitive at the call site, so a result
//!   typed `S` arrives as the `JsString` the caller's `"a" | "b"` or
//!   `Color` local is declared with, where it used to arrive erased and be
//!   converted back (example `201_primitive_bounded_type_parameter`).
//!
//! # Scope
//!
//! The primitive is the one the constraint's evaluated type names: the
//! checker's, every arm of which must be a string, or a number, and so on; or
//! the bare keyword, where no checker facts are present. What the constraint
//! LOWERS to does not decide it: `K extends keyof T` over another parameter and
//! `K extends PropertyKey` may lower to a string-like type but stand for
//! property keys (numbers and symbols included), and a union of primitives
//! (`string | number`) has no single Rust type. Those keep the ordinary
//! scope. Closures and class methods already read every bounded parameter as
//! its bound (`push_closure_type_parameter_scope`).
//!
//! The parameter stays declared on the item (its position still receives an
//! explicit type argument at a call); it simply no longer occurs in any type.

use std::collections::HashMap;

use oxc::ast::ast::{TSType, TSTypeParameterDeclaration};
use oxc::span::GetSpan;
use smelt_hir::{Type, TypeId, TypeParamDef};
use smelt_ts_model::{TsTypeId, TsTypeKind, TsTypeTable};

use crate::lowering::ModuleBuilder;

impl ModuleBuilder<'_> {
    /// The parameters of `params` bounded by one primitive, by source name,
    /// with the lowered primitive (`defs` are `params` lowered in the ordinary
    /// scope, in order).
    pub(in crate::lowering) fn primitive_bounded_params(
        &self,
        params: &TSTypeParameterDeclaration<'_>,
        defs: &[TypeParamDef],
    ) -> HashMap<String, TypeId> {
        params
            .params
            .iter()
            .zip(defs)
            .filter_map(|(param, def)| {
                let bound = def.constraint?;
                let primitive = self.sole_primitive(param.constraint.as_ref()?)?;
                (self.ctx.krate.types.get(bound) == Some(&primitive))
                    .then(|| (param.name.name.to_string(), bound))
            })
            .collect()
    }

    /// The one primitive every value of the annotation `ty` is.
    fn sole_primitive(&self, ty: &TSType<'_>) -> Option<Type> {
        match ty {
            TSType::TSStringKeyword(_) => return Some(Type::String),
            TSType::TSNumberKeyword(_) => return Some(Type::Float),
            TSType::TSBooleanKeyword(_) => return Some(Type::Bool),
            TSType::TSBigIntKeyword(_) => return Some(Type::BigInt),
            _ => {}
        }
        let facts = self.ts_facts?;
        let span = ty.span();
        let evaluated = facts.type_node_id_at(&self.path, span.start, span.end)?;
        checker_primitive(&facts.types, evaluated)
    }
}

/// The one primitive every value of the checker type `ty` is.
pub(in crate::lowering) fn checker_primitive(types: &TsTypeTable, ty: TsTypeId) -> Option<Type> {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: every other type admits a value that is no primitive, or an absent one"
    )]
    match &types.get(ty)?.kind {
        TsTypeKind::String | TsTypeKind::StringLiteral(_) => Some(Type::String),
        TsTypeKind::Number | TsTypeKind::NumberLiteral(_) => Some(Type::Float),
        TsTypeKind::Boolean | TsTypeKind::BooleanLiteral(_) => Some(Type::Bool),
        TsTypeKind::BigInt | TsTypeKind::BigIntLiteral(_) => Some(Type::BigInt),
        TsTypeKind::EnumMember { value, .. } => checker_primitive(types, *value),
        TsTypeKind::Union { members, .. } => {
            let (first, rest) = members.split_first()?;
            let primitive = checker_primitive(types, *first)?;
            rest.iter()
                .all(|member| checker_primitive(types, *member).as_ref() == Some(&primitive))
                .then_some(primitive)
        }
        _ => None,
    }
}
