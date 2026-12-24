//! Anonymous object types lower to a synthesized struct.
//!
//! An inline object type in a type position (`options: { times?: number;
//! backoff?: (n: number) => number }`, `value: { length: number }`) has no
//! source name, but it declares named properties, exactly as the alias
//! spelling `type O = { … }` and an interface do. A hand-written port gives
//! it a struct, so that is what it becomes.
//!
//! The rule, stated once: a plain-data type literal (one or more named
//! property signatures only: no index signature, call or construct signature,
//! or method) lowers to a synthesized interface. Its name is derived from the
//! structure, so the same shape written in several places, in one file or in
//! several, shares one generated struct.
//!
//! Old requirement: a literal whose fields share one value type stayed a
//! `Dict<String, V>`, "a faithful layout". It is not: a dictionary is built
//! by copying the object's entries, so a class instance or another record
//! passed as `{ length: number }` was a copy and a write through the
//! parameter was lost, while the interface spelling shared the object
//! (`crate::structural_views` in the codegen). It also read `slot.option` as
//! a map lookup that could fail, and needed exceptions for discriminated
//! union arms and symbol keys.
//!
//! A literal that mentions type parameters (`{ value: V; rest: string }`, as
//! in `type ParseResult<V> = { value: V; rest: string } | null`) lowers to a
//! GENERIC synthesized struct: it declares the parameters it mentions, in
//! first-mention order, and the reference passes them through as its type
//! arguments (`SmeltRecord…<V>`). Substituting the enclosing scope's
//! parameters (an alias instantiation `ParseResult<number>`, a generic call)
//! then instantiates the struct (`SmeltRecord…<f64>`), as a hand-written
//! `struct ParseResult<V> { value: V, rest: String }` would be. The `Dict`
//! lowering it replaces merged `V | string` into every field, and an alias
//! reference over it resolved to a nominal record no struct backs, so the
//! value erased to `SmeltUnknown`. Derived records (`Partial<T>`, `Pick<..>`)
//! bind their parameters the same way (`type_params_mentioned`).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use oxc::ast::ast::{TSSignature, TSTypeLiteral};
use smelt_hir::{Field, Type};

use crate::SmeltError;
use crate::lowering::ModuleBuilder;

use super::types_iface::StructuralMembers;

impl ModuleBuilder<'_> {
    /// Lower a plain-data type literal to its synthesized struct.
    ///
    /// `fields` are the literal's fields as `type_literal_fields` returned them
    /// (the declared type, not yet wrapped in `Optional` for an optional
    /// field). Returns `None`, leaving the caller's `Dict` lowering in charge,
    /// when the literal declares no property (`{}`, which every non-nullish
    /// value satisfies) or anything other than named property signatures. A
    /// literal whose fields mention type parameters yields a generic struct
    /// reference (see the module docs).
    pub(in crate::lowering) fn anonymous_record_literal_type(
        &mut self,
        literal: &TSTypeLiteral<'_>,
        fields: &[Field],
    ) -> Option<smelt_hir::TypeId> {
        let plain_properties = literal.members.iter().all(|member| {
            matches!(member, TSSignature::TSPropertySignature(prop)
                if !prop.computed || self.is_resolvable_property_key(&prop.key))
        });
        if fields.is_empty() || !plain_properties || fields.len() != literal.members.len() {
            return None;
        }
        // An interface field of an optional property stores `Optional<T>`, as
        // `lower_structural_members` records it for the alias spelling.
        let fields = fields
            .iter()
            .map(|field| {
                let ty = if field.optional {
                    smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, field.ty)
                } else {
                    field.ty
                };
                Field {
                    ty,
                    ..field.clone()
                }
            })
            .collect::<Vec<_>>();
        let decode_facts: Vec<smelt_hir::FieldDecodeFacts> = literal
            .members
            .iter()
            .zip(&fields)
            .filter_map(|(member, field)| {
                let TSSignature::TSPropertySignature(prop) = member else {
                    return None;
                };
                let annotation = prop.type_annotation.as_ref()?;
                Some(self.field_decode_facts(
                    field.name,
                    self.member_is_optional(prop),
                    &annotation.type_annotation,
                ))
            })
            .collect();
        Some(self.mint_anonymous_record(fields, decode_facts))
    }

    /// The synthesized struct of the anonymous record with `fields` (an
    /// optional field already admitting `undefined`), named by its structure
    /// (see [`Self::anonymous_record_name`]): the same shape shares one struct.
    pub(in crate::lowering) fn mint_anonymous_record(
        &mut self,
        fields: Vec<Field>,
        decode_facts: Vec<smelt_hir::FieldDecodeFacts>,
    ) -> smelt_hir::TypeId {
        let minted = self.anonymous_record_name(&fields, &decode_facts);
        let name = self.intern_synthesized_type_name(&minted);
        let name_text = minted.as_str().to_owned();
        let span = self.span(0, 0);
        // The struct is generic over exactly the parameters its fields name;
        // the reference forwards them, so the enclosing scope binds them.
        let type_params = self.type_params_mentioned(&fields, span);
        let args = type_params
            .iter()
            .map(|param| {
                self.ctx
                    .krate
                    .types
                    .intern(Type::TypeParam { name: param.name })
            })
            .collect();
        let members = StructuralMembers {
            fields,
            decode_facts,
            ..Default::default()
        };
        self.declare_synthesized_interface(name, name_text, type_params, members);
        self.ctx.krate.types.intern(Type::Class { name, args })
    }

    /// Lower an inline type literal that declares a METHOD to its synthesized
    /// struct, exactly as the alias spelling `type O = { v: number; get():
    /// number }` lowers to an interface whose methods are function fields.
    ///
    /// A method is a member like any field: `x as { v: number; get(): number }`
    /// reads `x.get` and calls it. The uniform `Dict` lowering has no slot for
    /// it, so it dropped the method, typed the literal as a dictionary of the
    /// remaining fields, and `x.get()` then lowered as `Map.get`. A method
    /// therefore always takes the struct route, even when every member shares
    /// one value type.
    ///
    /// Returns `Ok(None)`, leaving the caller in charge, when the literal has no
    /// method or declares anything but named property and method signatures
    /// (an index, call or construct signature, a runtime-computed key), or a
    /// method whose own type parameters or `this` parameter a struct field
    /// cannot carry.
    pub(in crate::lowering) fn anonymous_method_record_type(
        &mut self,
        literal: &TSTypeLiteral<'_>,
    ) -> Result<Option<smelt_hir::TypeId>, SmeltError> {
        let mut has_method = false;
        for member in &literal.members {
            match member {
                TSSignature::TSPropertySignature(prop)
                    if !prop.computed || self.is_resolvable_property_key(&prop.key) => {}
                TSSignature::TSMethodSignature(method)
                    if (!method.computed || self.is_resolvable_property_key(&method.key))
                        && method.this_param.is_none()
                        && method.type_parameters.is_none() =>
                {
                    has_method = true;
                }
                _ => return Ok(None),
            }
        }
        if !has_method {
            return Ok(None);
        }
        let mut members = StructuralMembers::default();
        self.lower_structural_members(&literal.members, &mut members)?;
        // The struct's fields, method fields included, name its shape and the
        // type parameters it declares; registration adds the same method fields.
        let mut shape = members.fields.clone();
        self.add_interface_method_fields(&mut shape, &members.methods);
        let minted = self.anonymous_record_name(&shape, &members.decode_facts);
        let name = self.intern_synthesized_type_name(&minted);
        let name_text = minted.as_str().to_owned();
        let span = self.span(0, 0);
        let type_params = self.type_params_mentioned(&shape, span);
        let args = type_params
            .iter()
            .map(|param| {
                self.ctx
                    .krate
                    .types
                    .intern(Type::TypeParam { name: param.name })
            })
            .collect();
        self.declare_synthesized_interface(name, name_text, type_params, members);
        Ok(Some(
            self.ctx.krate.types.intern(Type::Class { name, args }),
        ))
    }

    /// Derive the generated name of an anonymous record from its structure.
    ///
    /// The name is a pure function of the field names, interned types and
    /// optionality, so it is stable across the modules of one build and equal
    /// shapes deduplicate onto one struct. The `SmeltRecord` prefix cannot
    /// collide with a source type name reaching this path, since the source
    /// declared no name for the shape.
    ///
    /// A field name enters as its SOURCE spelling: the interned symbol is the
    /// Rust field name, which folds `userId` and `user_id` together, so
    /// `{ userId: number }` and `{ user_id: number }` would share one struct
    /// and a value of one would be read through the other's keys.
    ///
    /// A field's LITERAL type is part of the shape too: HIR stores
    /// `type: 'a'` as its primitive `string` and keeps the literal in the
    /// field's decode facts, so `{ type: 'a'; v: number }` and
    /// `{ type: 'b'; v: number }` would otherwise share one struct whose facts
    /// named only the first literal. A union of such shapes then recovered a
    /// `'b'` value through the `'a'` guard (ts-pattern's select specs, where
    /// another test declared the `'a'` shape first).
    fn anonymous_record_name(
        &self,
        fields: &[Field],
        decode_facts: &[smelt_hir::FieldDecodeFacts],
    ) -> smelt_hir::SynthesizedName {
        let mut hasher = DefaultHasher::new();
        for field in fields {
            crate::lowering::support::source_spelling(&self.ctx.krate, field.name)
                .hash(&mut hasher);
            field.ty.hash(&mut hasher);
            field.optional.hash(&mut hasher);
            if let Some(facts) = decode_facts.iter().find(|facts| facts.name == field.name)
                && !facts.literals.is_empty()
            {
                format!("{:?}", facts.literals).hash(&mut hasher);
            }
        }
        smelt_hir::SynthesizedName::new(format!("SmeltRecord{:016x}", hasher.finish()))
    }
}
