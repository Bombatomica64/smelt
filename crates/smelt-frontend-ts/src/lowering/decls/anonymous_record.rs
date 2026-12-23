//! Anonymous heterogeneous object types lower to a synthesized struct.
//!
//! An inline object type in a type position (`options: { times?: number;
//! backoff?: (n: number) => number }`) has no source name. Smelt lowers such a
//! literal to `Dict<String, V>`, where `V` is the flat union of the field
//! types. That is a faithful layout only when one value type describes every
//! field (`{ a: string; b?: string }` is `Dict<String, Optional<String>>`).
//! When the fields have *different* types the merged `V` is a union that no
//! field actually has: reading `options.times` yields
//! `Optional<Float | fn(Float) -> Float>`, so a number field turns into a
//! number-or-function value and every use of it loses its type.
//!
//! The rule, stated once: a plain-data type literal (named property
//! signatures only: no index signature, call or construct signature, or
//! method) whose fields do not share one value type, or that is an arm of a
//! discriminated union (every object-literal arm has a required literal-typed
//! field such as `kind: "b"`, whose literal a `Dict` value type cannot carry),
//! lowers to a synthesized
//! interface, exactly as the alias spelling `type O = { … }` does. Its name is
//! derived from the structure, so the same shape written in several places, in
//! one file or in several, shares one generated struct.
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
//!
//! The one object type whose name is not its structure is the one that lies on
//! the cycle of a recursive alias (`{ k: "g"; o: E }` in `type E = { k: "n"; v:
//! number } | { k: "g"; o: E }`): its structure holds itself, so it is named by
//! its declaration (`crate::recursive_aliases`), as an interface is.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use oxc::ast::ast::{TSSignature, TSTypeLiteral};
use smelt_hir::{Field, Type};

use crate::SmeltError;
use crate::lowering::{ModuleBuilder, TypeOrigin};

use crate::recursive_aliases::RecursiveLiteral;

use super::types_iface::StructuralMembers;

/// The struct an object type on the cycle of a recursive alias declares.
struct RecursiveRecord {
    /// Its name, derived from where it is declared.
    name: smelt_hir::SynthesizedName,
    /// The type parameters of the alias, in declaration order.
    params: Vec<String>,
}

impl ModuleBuilder<'_> {
    /// Lower a heterogeneous plain-data type literal to its synthesized struct.
    ///
    /// `fields` are the literal's fields as `type_literal_fields` returned them
    /// (the declared type, not yet wrapped in `Optional` for an optional
    /// field). Returns `None`, leaving the caller's
    /// `Dict` lowering in charge, when the fields share one value type and
    /// the literal is no discriminated union arm, or when
    /// the literal declares anything other than named property signatures. A
    /// literal whose fields mention type parameters yields a generic struct
    /// reference (see the module docs).
    pub(in crate::lowering) fn anonymous_record_literal_type(
        &mut self,
        literal: &TSTypeLiteral<'_>,
        fields: &[Field],
    ) -> Option<smelt_hir::TypeId> {
        // Optionality is a per-field fact a `Dict` value can still carry
        // (`Optional<V>`); only differing value types make it lossy.
        let mut value_tys = Vec::new();
        for field in fields {
            let mut ty = field.ty;
            while let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(ty) {
                ty = *inner;
            }
            if !value_tys.contains(&ty) {
                value_tys.push(ty);
            }
        }
        let plain_properties = literal.members.iter().all(|member| {
            matches!(member, TSSignature::TSPropertySignature(prop)
                if !prop.computed || self.is_resolvable_property_key(&prop.key))
        });
        if !plain_properties || fields.len() != literal.members.len() {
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
                    prop.optional,
                    &annotation.type_annotation,
                ))
            })
            .collect();
        // An object-literal arm of a discriminated union (every such arm has
        // a required literal-typed field, `kind: "b"`) keeps its own struct,
        // carrying the literal in its decode facts, even when every field
        // shares one value type: the `Dict` spelling keeps only the field's
        // primitive, so `e.kind === "b"` could no longer tell the arms of
        // `{ kind: "a"; n: number } | { kind: "b"; msg: string }` apart and
        // every narrowed read erased. Outside such a union (an options bag
        // `{ width?: "narrow" | "wide" }`) a literal field discriminates
        // nothing. The union decides (`ts_type_to_hir`).
        let has_discriminant = self.union_arm_literal == Some(literal.span.start);
        // A member keyed by a symbol (`[Symbol.iterator]: () => Iterator<T>`)
        // is no entry of a string-keyed map: a `Dict` would store it under a
        // string and iterate it as one. Such a literal is its own struct
        // whatever its value types, the member a field of it.
        let has_symbol_key = literal.members.iter().any(|member| {
            matches!(member, TSSignature::TSPropertySignature(prop)
                if prop.computed
                    && matches!(self.resolve_static_computed_key_name(&prop.key), Some((_, true))))
        });
        // An object type on the cycle of a recursive alias is a struct whatever
        // its value types: a dictionary cannot be the type its values are of.
        let recursive = self.recursive_literal(literal);
        if value_tys.len() < 2
            && recursive.is_none()
            && !has_discriminant
            && !has_symbol_key
            && self.uniform_literal_lowering == super::super::UniformLiteralLowering::Dictionary
        {
            return None;
        }
        Some(match recursive {
            Some(declared) => self.declare_recursive_record(
                &declared,
                StructuralMembers {
                    fields,
                    decode_facts,
                    ..Default::default()
                },
            ),
            None => self.mint_anonymous_record(fields, decode_facts),
        })
    }

    /// The recursive alias `literal` lies on the cycle of, when it is one of
    /// this module's own type literals.
    fn recursive_literal(&self, literal: &TSTypeLiteral<'_>) -> Option<RecursiveRecord> {
        if self.type_origin == TypeOrigin::Respelled {
            return None;
        }
        let RecursiveLiteral {
            alias,
            path,
            params,
        } = self.recursive_literals.get(&literal.span.start)?;
        // The module as the project spells it, the alias and the place inside
        // it: neither where the project lies nor an edit elsewhere in the file
        // renames the struct.
        let mut hasher = DefaultHasher::new();
        (self.ctx.project_relative(&self.path), alias, path).hash(&mut hasher);
        Some(RecursiveRecord {
            name: smelt_hir::SynthesizedName::new(format!("SmeltRecord{:016x}", hasher.finish())),
            params: params.clone(),
        })
    }

    /// The struct of an object type on the cycle of a recursive alias.
    ///
    /// Its name is its declaration's, so the field that refers back to the alias
    /// refers to this same struct, and every lowering of the alias (its
    /// predeclarations, before each alias it names is known, and its own) fills
    /// in the one definition instead of adding another. It declares the
    /// parameters it mentions in the alias's order: the order of first mention
    /// is another one while a field still names an alias that is not lowered.
    ///
    /// The name of the shape its fields spell is recorded as a second name of
    /// it, so the same object type written elsewhere, by the source or by the
    /// checker, is this struct ([`Self::mint_anonymous_record`]).
    fn declare_recursive_record(
        &mut self,
        declared: &RecursiveRecord,
        members: StructuralMembers,
    ) -> smelt_hir::TypeId {
        let mut shape = members.fields.clone();
        self.add_interface_method_fields(&mut shape, &members.methods);
        let name = self.intern_synthesized_type_name(&declared.name);
        let span = self.span(0, 0);
        let mut type_params = self.type_params_mentioned(&shape, span);
        type_params.sort_by_key(|param| {
            let source = crate::lowering::support::source_spelling(&self.ctx.krate, param.name);
            declared
                .params
                .iter()
                .position(|known| Some(known.as_str()) == source)
                .unwrap_or(usize::MAX)
        });
        let args = self.type_params_as_arguments(&type_params);
        let spelled = self.anonymous_record_name(&shape, &members.decode_facts);
        let ty = self.ctx.krate.types.intern(Type::Class { name, args });
        self.ctx
            .recursive_records
            .insert(spelled.as_str().to_owned(), ty);
        let name_text = declared.name.as_str().to_owned();
        let item =
            self.register_callable_object_interface(name, &name_text, type_params, members, span);
        self.items.insert(name_text, item);
        ty
    }

    /// Each of `type_params` as the argument that passes it through.
    fn type_params_as_arguments(
        &mut self,
        type_params: &[smelt_hir::TypeParamDef],
    ) -> Vec<smelt_hir::TypeId> {
        type_params
            .iter()
            .map(|param| {
                self.ctx
                    .krate
                    .types
                    .intern(Type::TypeParam { name: param.name })
            })
            .collect()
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
        if let Some(declared) = self.ctx.recursive_records.get(minted.as_str()) {
            return *declared;
        }
        let name = self.intern_synthesized_type_name(&minted);
        let name_text = minted.as_str().to_owned();
        let span = self.span(0, 0);
        // The struct is generic over exactly the parameters its fields name;
        // the reference forwards them, so the enclosing scope binds them.
        let type_params = self.type_params_mentioned(&fields, span);
        let args = self.type_params_as_arguments(&type_params);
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
        if let Some(declared) = self.recursive_literal(literal) {
            return Ok(Some(self.declare_recursive_record(&declared, members)));
        }
        // The struct's fields, method fields included, name its shape and the
        // type parameters it declares; registration adds the same method fields.
        let mut shape = members.fields.clone();
        self.add_interface_method_fields(&mut shape, &members.methods);
        let minted = self.anonymous_record_name(&shape, &members.decode_facts);
        if let Some(declared) = self.ctx.recursive_records.get(minted.as_str()) {
            return Ok(Some(*declared));
        }
        let name = self.intern_synthesized_type_name(&minted);
        let name_text = minted.as_str().to_owned();
        let span = self.span(0, 0);
        let type_params = self.type_params_mentioned(&shape, span);
        let args = self.type_params_as_arguments(&type_params);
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
