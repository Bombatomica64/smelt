//! Object-shaped annotations: type literals, `Partial` records, object
//! intersections, and the callable-object and opaque-object surface tests.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::decls::types_iface::StructuralMembers;
use crate::lowering::js_text::{has_lone_surrogate, js_str_text};
use oxc::ast::ast::{TSSignature, TSType, TSTypeName};
use smelt_hir::{ErasureReason, FunctionType, Type};

impl ModuleBuilder<'_> {
    /// Return whether a source type is a callable value with object fields.
    pub(in crate::lowering) fn ts_type_is_known_callable_object_surface(
        &mut self,
        ty: &TSType<'_>,
    ) -> bool {
        if Self::ts_type_is_callable_object_surface(ty) {
            return true;
        }
        let TSType::TSTypeReference(reference) = ty else {
            return false;
        };
        let TSTypeName::IdentifierReference(name) = &reference.type_name else {
            return false;
        };
        let symbol = self.intern_type_name(name.name.as_str());
        self.types.is_callable_object_alias(symbol)
    }

    /// Return whether a type's syntax is an intersection of callable and object surfaces.
    pub(in crate::lowering) fn ts_type_is_callable_object_surface(ty: &TSType<'_>) -> bool {
        let TSType::TSIntersectionType(intersection) = ty else {
            return false;
        };
        let mut has_callable = false;
        let mut has_object = false;
        for member in &intersection.types {
            match member {
                TSType::TSFunctionType(_) => has_callable = true,
                TSType::TSTypeLiteral(literal) => {
                    has_object |= !literal.members.is_empty();
                }
                TSType::TSTypeReference(_) => has_object = true,
                TSType::TSParenthesizedType(parenthesized) => {
                    if matches!(
                        &parenthesized.type_annotation,
                        TSType::TSFunctionType(_) | TSType::TSConstructorType(_)
                    ) {
                        has_callable = true;
                    } else {
                        has_object = true;
                    }
                }
                _ => {}
            }
        }
        has_callable && has_object
    }

    /// Return whether an intersection mixes an opaque reference with object fields.
    ///
    /// Smelt cannot currently preserve both halves of `Alias & { field: ... }`
    /// unless the alias resolves locally to a concrete class or dict. Erasing the
    /// surface to `unknown` keeps runtime field access and callable-object values
    /// intact instead of collapsing the value to only the object-literal fields.
    pub(in crate::lowering) fn ts_type_is_opaque_object_intersection_surface(
        ty: &TSType<'_>,
    ) -> bool {
        let TSType::TSIntersectionType(intersection) = ty else {
            return false;
        };
        let mut has_reference = false;
        let mut has_object_literal_fields = false;
        for member in &intersection.types {
            match member {
                TSType::TSTypeReference(_) => has_reference = true,
                TSType::TSTypeLiteral(literal) => {
                    has_object_literal_fields |= !literal.members.is_empty();
                }
                TSType::TSParenthesizedType(parenthesized) => {
                    if matches!(&parenthesized.type_annotation, TSType::TSTypeReference(_)) {
                        has_reference = true;
                    }
                }
                _ => {}
            }
        }
        has_reference && has_object_literal_fields
    }

    /// Whether every member of a type literal names an `Object.prototype`
    /// member, so that every object satisfies it (see `type_literal_to_hir`).
    fn type_literal_is_object_prototype_surface(
        literal: &oxc::ast::ast::TSTypeLiteral<'_>,
    ) -> bool {
        const OBJECT_PROTOTYPE_MEMBERS: [&str; 6] = [
            "toString",
            "toLocaleString",
            "valueOf",
            "hasOwnProperty",
            "isPrototypeOf",
            "propertyIsEnumerable",
        ];
        !literal.members.is_empty()
            && literal.members.iter().all(|member| {
                let key = match member {
                    TSSignature::TSPropertySignature(property) if !property.computed => {
                        &property.key
                    }
                    TSSignature::TSMethodSignature(method) if !method.computed => &method.key,
                    _ => return false,
                };
                let name = match key {
                    oxc::ast::ast::PropertyKey::StaticIdentifier(identifier) => {
                        std::borrow::Cow::Borrowed(identifier.name.as_str())
                    }
                    oxc::ast::ast::PropertyKey::StringLiteral(quoted)
                        if !has_lone_surrogate(quoted.value) =>
                    {
                        js_str_text(quoted.value)
                    }
                    _ => return false,
                };
                OBJECT_PROTOTYPE_MEMBERS.contains(&name.as_ref())
            })
    }

    /// An object type written in place as the structural record it declares.
    pub(in crate::lowering) fn type_literal_to_hir(
        &mut self,
        literal: &oxc::ast::ast::TSTypeLiteral<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        // A type literal every member of which `Object.prototype` already
        // supplies (`{ toString: () => string }`, `{ valueOf(): number }`)
        // states no layout: EVERY object satisfies it through its prototype,
        // a `Date` or a class instance included, so it is the open-layout
        // boundary `object` is (`ErasureReason::OpenLayout`), not a record of
        // those members. Lowering it as a record rebuilt any value reaching it
        // from its own entries and lost the rest: remeda's `Comparable`
        // (`... | { valueOf(): ComparablePrimitive }`) turned each `Date` into
        // a record of no-op callbacks, so `firstBy`/`sortBy` compared `NaN`s.
        // The empty object literal of a literal binding being retyped from the
        // checker (`ModuleBuilder::empty_literal_lowering`) is a record with no
        // field: one JavaScript object of known, empty, layout.
        // Written in the source, `{}` asks for no member at all: a number, a list and
        // a function are of that type, and only `null` and `undefined` are not.
        if literal.members.is_empty() {
            return Ok(match self.empty_literal_lowering {
                crate::lowering::EmptyLiteralLowering::NoFieldRecord => {
                    self.mint_anonymous_record(Vec::new(), Vec::new())
                }
                crate::lowering::EmptyLiteralLowering::OpenType => {
                    self.erase(ErasureReason::OpenLayout)
                }
            });
        }
        if Self::type_literal_is_object_prototype_surface(literal) {
            return Ok(self.erase(ErasureReason::OpenLayout));
        }
        // A type literal that is callable *and* carries named members is a
        // callable object, not a bare function: it lowers to the same
        // callable-interface class the `interface` spelling produces (see
        // `decls::callable_object`) so its members survive. A literal with only
        // call signatures stays a plain function type below.
        if let Some(class_ty) = self.anonymous_callable_object_literal_type(literal) {
            return Ok(class_ty);
        }
        if let Some(TSSignature::TSCallSignatureDeclaration(signature)) = literal
            .members
            .iter()
            .find(|member| matches!(member, TSSignature::TSCallSignatureDeclaration(_)))
        {
            let _type_params =
                self.push_type_parameter_scope(signature.type_parameters.as_deref())?;
            let result = (|| {
                let return_ty = signature
                    .return_type
                    .as_ref()
                    .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                    .transpose()?
                    .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation));
                let mut params = Vec::new();
                for param in &signature.params.items {
                    let ty = param
                        .type_annotation
                        .as_ref()
                        .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                        .transpose()?
                        .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation));
                    params.push(if param.optional {
                        self.ctx
                            .krate
                            .types
                            .intern(Type::Optional(ty, smelt_hir::Absence::Undefined))
                    } else {
                        ty
                    });
                }
                let rest = if let Some(rest) = &signature.params.rest {
                    let rest_ty = rest
                        .type_annotation
                        .as_ref()
                        .map(|annotation| {
                            self.function_type_rest_param_to_hir(&annotation.type_annotation)
                        })
                        .transpose()?
                        .ok_or_else(|| {
                            SmeltError::unsupported(
                                self.span(rest.span.start, rest.span.end),
                                "call signature rest parameters require explicit array types",
                            )
                        })?;
                    self.push_rest_param_type(&mut params, rest_ty)?
                } else {
                    None
                };
                Ok::<_, SmeltError>(self.ctx.krate.types.intern(Type::Function(FunctionType {
                    mutable_params:
                        self.mutable_params_from_returned_tuple_state(&params, return_ty),
                    params,
                    rest,
                    required_params: Some(Self::formal_parameters_required_count(
                        &signature.params,
                    )),
                    return_ty,
                    is_async: matches!(self.ctx.krate.types.get(return_ty), Some(Type::Future(_))),
                    may_throw: false,
                })))
            })();
            self.pop_type_parameter_scope();
            return result;
        }
        if let [TSSignature::TSConstructSignatureDeclaration(signature)] =
            literal.members.as_slice()
        {
            let _type_params =
                self.push_type_parameter_scope(signature.type_parameters.as_deref())?;
            let result = (|| {
                let return_ty = signature
                    .return_type
                    .as_ref()
                    .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                    .transpose()?
                    .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation));
                let mut params = Vec::new();
                for param in &signature.params.items {
                    let ty = param
                        .type_annotation
                        .as_ref()
                        .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                        .transpose()?
                        .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation));
                    params.push(ty);
                }
                let rest = if let Some(rest) = &signature.params.rest {
                    let rest_ty = rest
                        .type_annotation
                        .as_ref()
                        .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                        .transpose()?
                        .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation));
                    let index = params.len();
                    params.push(rest_ty);
                    Some(index)
                } else {
                    None
                };
                Ok::<_, SmeltError>(self.ctx.krate.types.intern(Type::Function(FunctionType {
                    mutable_params:
                        self.mutable_params_from_returned_tuple_state(&params, return_ty),
                    params,
                    rest,
                    required_params: Some(Self::formal_parameters_required_count(
                        &signature.params,
                    )),
                    return_ty,
                    is_async: false,
                    may_throw: false,
                })))
            })();
            self.pop_type_parameter_scope();
            return result;
        }
        // A literal with a method is a struct with function fields, never a
        // dictionary (see `decls::anonymous_record`).
        if let Some(record_ty) = self.anonymous_method_record_type(literal)? {
            return Ok(record_ty);
        }
        // Named properties are a struct's fields (see
        // `decls::anonymous_record`); what is left has a key only the running
        // program knows, or none at all.
        let fields = self.type_literal_fields(literal)?;
        if let Some(record_ty) = self.anonymous_record_literal_type(literal, &fields) {
            return Ok(record_ty);
        }
        if Self::is_record_literal(&literal.members)
            && fields.len()
                == literal
                    .members
                    .iter()
                    .filter(|member| !matches!(member, TSSignature::TSIndexSignature(_)))
                    .count()
        {
            let mut members = StructuralMembers::default();
            self.lower_structural_members(&literal.members, &mut members)?;
            return Ok(self.mint_structural_record(members));
        }
        let mut key_ty = self.ctx.krate.types.intern(Type::String);
        let mut member_tys = Vec::new();
        for member in &literal.members {
            if let TSSignature::TSIndexSignature(index) = member {
                member_tys.push(self.ts_type_to_hir(&index.type_annotation.type_annotation)?);
                if self.is_symbol_index(index) {
                    key_ty = self.ctx.krate.types.intern(Type::PropKey);
                }
            }
            // A member under a runtime key (`[k]: V` with a block-local
            // `const k = Symbol()`) has no field name, but its value is still
            // one of the record's values, and its key may be a symbol: the
            // record is keyed by property key, as the literal that builds it.
            if let TSSignature::TSPropertySignature(property) = member
                && property.computed
                && !self.is_resolvable_property_key(&property.key)
                && let Some(annotation) = &property.type_annotation
            {
                let value_ty = self.ts_type_to_hir(&annotation.type_annotation)?;
                member_tys.push(if self.member_is_optional(property) {
                    self.ctx
                        .krate
                        .types
                        .intern(Type::Optional(value_ty, smelt_hir::Absence::Undefined))
                } else {
                    value_ty
                });
                key_ty = self.ctx.krate.types.intern(Type::PropKey);
            }
        }
        for field in &fields {
            member_tys.push(if field.optional {
                self.ctx
                    .krate
                    .types
                    .intern(Type::Optional(field.ty, smelt_hir::Absence::Undefined))
            } else {
                field.ty
            });
        }
        Ok(self.dictionary_of(key_ty, member_tys))
    }

    /// The dictionary with keys of `key_ty` whose values are of the types
    /// `member_tys`.
    pub(in crate::lowering) fn dictionary_of(
        &mut self,
        key_ty: smelt_hir::TypeId,
        member_tys: Vec<smelt_hir::TypeId>,
    ) -> smelt_hir::TypeId {
        if member_tys.is_empty() {
            let value_ty = self.erase(ErasureReason::OpenLayout);
            return self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty));
        }
        // The value type is the FLAT union of the members' types, as a union
        // annotation lowers: `{ a: string; b?: string }` holds `string` or
        // nothing, which is `Optional<String>`. Collecting the raw member types
        // gave `String | Optional<String>`, a union with an optional arm, which
        // has no concrete representation and erased every record of the alias.
        let mut value_tys = Vec::new();
        let mut nullable = false;
        // The absent values the members admit: the record's value type
        // admits them too, so a member's `null` stays `null` and its
        // `undefined` stays `undefined`, whether the member spells it as an
        // optional's tag or as a bare arm (`{ foo: null }`).
        let (mut admits_undefined, mut admits_null) = (false, false);
        for member_ty in member_tys {
            let (_, member_undefined, member_null) =
                smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, member_ty);
            admits_undefined |= member_undefined;
            admits_null |= member_null;
            for arm in self.flatten_union_member_types(member_ty) {
                if let Some(Type::None(absence)) = self.ctx.krate.types.get(arm) {
                    match absence {
                        smelt_hir::Absence::Undefined => admits_undefined = true,
                        smelt_hir::Absence::Null | smelt_hir::Absence::Declined => {
                            admits_null = true;
                        }
                    }
                    nullable = true;
                } else if !value_tys.contains(&arm) {
                    value_tys.push(arm);
                }
            }
        }
        // Every member absent (`{ foo: null }`): the value is the absent
        // values themselves, `null`, `undefined` or the optional `null` of
        // `null | undefined`, as a union of them normalizes.
        let value_ty = match value_tys.as_slice() {
            [] if admits_null => self.ctx.krate.types.intern(Type::NULL),
            [] => self.ctx.krate.types.intern(Type::UNDEFINED),
            [single] => *single,
            _ => self.ctx.krate.types.intern(Type::Union(value_tys)),
        };
        let value_ty = if nullable {
            // A bare `undefined` value needs no `undefined` layer of its own.
            let undefined = admits_undefined
                && !matches!(
                    self.ctx.krate.types.get(value_ty),
                    Some(Type::None(smelt_hir::Absence::Undefined))
                );
            smelt_hir::type_normalize::rebuild_optional(
                &mut self.ctx.krate.types,
                value_ty,
                undefined,
                admits_null,
            )
        } else {
            value_ty
        };
        self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty))
    }

    /// Lower an object-shaped intersection `A & B` structurally.
    ///
    /// An intersection is **not** a union: a value of `A & B` has all the
    /// members of both, so it inhabits neither arm of `A | B`. Lowering it to
    /// `Type::Union` forced codegen to recover the value by picking an arm --
    /// which for two object arms is undecidable from the runtime tag alone, and
    /// the chosen arm then retyped every leaf (`age: 36` came back as `"36"`).
    ///
    /// HIR spells a record as `Dict(String, V)`, so when every member is a
    /// known record the structural merge is: the union of their keys (always
    /// `String`) against the per-field union of their value types -- which
    /// collapses to the shared value type when the members agree and to
    /// `Unknown` when they do not. Members that all declare their properties one
    /// by one never get here: they are a struct (module `record_intersections`).
    ///
    /// A `Class` member beside a dictionary is object-shaped but names no
    /// members here, so it contributes the erased value type.
    ///
    /// A MODELED host class (`Response`, `Request`, `Headers`, ... -- one the
    /// stdlib registry gives its own Rust representation) intersected with
    /// other object shapes (records, or aliases of them such as a generic
    /// `TypedResponse<T>`) is that class. Its values are never records, so spelling
    /// `Response & TypedResponse<T>` as a record retyped a real response as an
    /// empty `SmeltRecord` (which then could not even be returned where a
    /// `Response` is expected). And the record half cannot live on the value
    /// either way: a host `Response` carries exactly its modeled members, so
    /// the extra keys of such an intersection are type-level brands
    /// (`TypedResponse`'s `_data`/`_status`/`_format`) no runtime value of this
    /// representation can hold. The class is the precise type a hand port
    /// writes; a read of a brand member is then a loud lowering blocker rather
    /// than an erased `undefined`.
    ///
    /// Anything else makes the merged shape genuinely unknown, and there the
    /// honest answer is the erased boundary type. In particular an intersection
    /// of *type parameters* (`merge<T, S>(..): T & S`) must not be claimed as a
    /// record: `merge` is called on arrays too and returns one, so asserting a
    /// record would force the value into a record and lose the array.
    pub(super) fn intersection_object_type(
        &mut self,
        members: &[smelt_hir::TypeId],
    ) -> smelt_hir::TypeId {
        let modeled = members
            .iter()
            .copied()
            .filter(|member| self.stdlib_class_of_type(*member).is_some())
            .collect::<Vec<_>>();
        if let [host_class] = modeled.as_slice()
            && members.iter().all(|member| {
                member == host_class
                    || matches!(
                        self.ctx.krate.types.get(*member),
                        Some(Type::Dict(..) | Type::Class { .. })
                    )
            })
        {
            return *host_class;
        }
        let mut value_ty: Option<smelt_hir::TypeId> = None;
        for member in members {
            let member_value = match self.ctx.krate.types.get(*member) {
                Some(Type::Dict(_, field_ty)) => *field_ty,
                Some(Type::Class { .. }) => self.erase(ErasureReason::TypeLevel),
                _ => return self.erase(ErasureReason::TypeLevel),
            };
            match value_ty {
                None => value_ty = Some(member_value),
                Some(existing) if existing == member_value => {}
                // Two different field types under one key: the merged record's
                // value type is their union, which for unrelated shapes is the
                // erased boundary.
                Some(_) => value_ty = Some(self.erase(ErasureReason::TypeLevel)),
            }
        }
        let Some(value_ty) = value_ty else {
            return self.erase(ErasureReason::TypeLevel);
        };
        let key_ty = self.ctx.krate.types.intern(Type::String);
        self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty))
    }
}
