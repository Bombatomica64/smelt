//! What `T[K]` is in the body that a generic function has for one type.
//!
//! ```ts
//! function column<T, K extends keyof T>(rows: T[], key: K): T[K][] {
//!     return rows.map((row) => row[key]);
//! }
//! column(sales, "qty");  // number[]
//! ```
//!
//! The body for `Sale` reads a property of a `Sale`, and its key alone does not say which:
//! `K` is a string there. The signature of the call does: its result is a `number[]`, so
//! `T[K]` is a `number`. The read has that type, and the key is one of the properties of
//! that type (`lowering/literal_texts.rs`), so nothing else is read.
//!
//! The type is in what asks for the body (`smelt_hir::instances`), which has the types of
//! the parameters and the result. Calls with other keys of the same type share the body.
//! Where a signature names `T[K]` nowhere, as `total<T, K extends keyof T>(rows: T[], key:
//! K): number` does, the read is of any property.

use std::collections::{HashMap, HashSet};

use oxc::ast::ast::{
    BindingPattern, ComputedMemberExpression, Expression, FormalParameter, Function,
    TSIndexedAccessType, TSType, TSTypeName,
};
use oxc::ast_visit::Visit;
use oxc::ast_visit::walk::walk_computed_member_expression;
use oxc::span::{GetSpan, Span};
use smelt_hir::{Symbol, Type, TypeId};
use smelt_ts_model::model::TsDeferredKind;
use smelt_ts_model::{Instantiation, TsTypeFacts, TsTypeId, TsTypeKind};

use crate::lowering::ModuleBuilder;
use crate::lowering::support::source_spelling;
use crate::{BoundAccess, OverloadSignature};

/// A [`BoundAccess`] by the names its type parameters have in the source.
pub(in crate::lowering) struct NamedAccess {
    /// The name of what is read.
    pub(in crate::lowering) object: String,
    /// The name of the key.
    pub(in crate::lowering) key: String,
    /// The type of the property.
    pub(in crate::lowering) ty: TypeId,
}

impl ModuleBuilder<'_> {
    /// What each `T[K]` of `declared` is where the arguments have the types `params`, and
    /// the result `return_ty`.
    pub(in crate::lowering) fn bound_accesses(
        &mut self,
        declared: &OverloadSignature,
        params: &[TypeId],
        return_ty: TypeId,
    ) -> Vec<BoundAccess> {
        let slots = declared.deferred_params.iter().zip(params);
        let slots = slots.filter_map(|(deferred, ty)| Some(((*deferred)?, *ty)));
        let mut found = Vec::new();
        for (deferred, ty) in slots.chain(declared.deferred_return.map(|own| (own, return_ty))) {
            self.collect_accesses(deferred, ty, &mut found);
        }
        found
    }

    /// Adds what the accesses of `deferred` are where it is `actual`.
    fn collect_accesses(&mut self, deferred: TypeId, actual: TypeId, found: &mut Vec<BoundAccess>) {
        if !self.mentions_indexed_access(deferred) || self.type_holds_erased_part(actual) {
            return;
        }
        let types = &self.ctx.krate.types;
        let (Some(declared), Some(given)) =
            (types.get(deferred).cloned(), types.get(actual).cloned())
        else {
            return;
        };
        match declared {
            Type::IndexedAccess { object, index } => {
                let (Some(Type::TypeParam { name: object }), Some(Type::TypeParam { name: key })) =
                    (types.get(object), types.get(index))
                else {
                    return;
                };
                let access = BoundAccess {
                    object: *object,
                    key: *key,
                    ty: actual,
                };
                let same =
                    |own: &&mut BoundAccess| own.object == access.object && own.key == access.key;
                match found.iter_mut().find(same) {
                    Some(known) if self.type_accepts_all_of(known.ty, actual) => {}
                    Some(known) => known.ty = self.union_of_member_types(&[known.ty, actual]),
                    None => found.push(access),
                }
            }
            Type::Optional(inner, _) => {
                let present = match given {
                    Type::Optional(present, _) => present,
                    _ => actual,
                };
                self.collect_accesses(inner, present, found);
            }
            _ if self.same_shape(deferred, actual) => {
                for (part, own) in declared.children().zip(given.children()) {
                    self.collect_accesses(part, own, found);
                }
            }
            _ => {}
        }
    }

    /// What `object[key]` is in the body being lowered, for two type parameters that have
    /// types there.
    fn bound_access(&self, object: &str, key: &str) -> Option<TypeId> {
        let mut known = self.named_accesses.iter();
        known
            .find(|own| own.object == object && own.key == key)
            .map(|own| own.ty)
    }

    /// What the annotation `indexed` is in the body being lowered, if it is a [`BoundAccess`].
    pub(in crate::lowering) fn bound_access_type(
        &self,
        indexed: &TSIndexedAccessType<'_>,
    ) -> Option<TypeId> {
        let name = |ty: &TSType<'_>| match ty {
            TSType::TSTypeReference(named) if named.type_arguments.is_none() => {
                match &named.type_name {
                    TSTypeName::IdentifierReference(own) => Some(own.name.to_string()),
                    _ => None,
                }
            }
            _ => None,
        };
        self.bound_access(&name(&indexed.object_type)?, &name(&indexed.index_type)?)
    }

    /// What the read at `key` of the value at `object` is in the body being lowered, if the
    /// types of the two are type parameters that have types there.
    pub(in crate::lowering) fn bound_access_read(&self, object: Span, key: Span) -> Option<TypeId> {
        if self.named_accesses.is_empty() {
            return None;
        }
        let facts = self.ts_facts?;
        let name = |at: Span| {
            let id = facts.type_id_at(&self.path, at.start, at.end)?;
            match &facts.types.get(id)?.kind {
                TsTypeKind::TypeParameter { name, .. } => Some(name.as_str()),
                _ => None,
            }
        };
        self.bound_access(name(object)?, name(key)?)
    }

    /// The parameters of `function` typed as the keys of one of its type parameters,
    /// `key: keyof T` and `key: K` for `K extends keyof T`, each with the name of that.
    pub(in crate::lowering) fn keys_among_parameters(
        &self,
        function: &Function<'_>,
    ) -> HashMap<String, String> {
        let Some(facts) = self.ts_facts else {
            return HashMap::new();
        };
        let named = |parameter: &FormalParameter<'_>| {
            let BindingPattern::BindingIdentifier(name) = &parameter.pattern else {
                return None;
            };
            let written = parameter.type_annotation.as_ref()?.type_annotation.span();
            let own = facts.type_node_id_at(&self.path, written.start, written.end)?;
            Some((name.name.to_string(), whose_keys(facts, own)?.to_owned()))
        };
        function.params.items.iter().filter_map(named).collect()
    }

    /// The type parameters `T` of `function` of which its body has an access `row[key]`, to
    /// a `row` of type `T` at a `key` that is a `keyof T`.
    pub(in crate::lowering) fn type_params_read_by_key(
        &mut self,
        function: &Function<'_>,
    ) -> Vec<Symbol> {
        let (Some(facts), Some(body)) = (self.ts_facts, &function.body) else {
            return Vec::new();
        };
        let path = self.path.clone();
        let mut accesses = KeyedAccesses {
            facts,
            path: &path,
            objects: HashSet::new(),
        };
        accesses.visit_function_body(body);
        let declared = function.type_parameters.iter().flat_map(|own| &own.params);
        declared
            .filter(|param| accesses.objects.contains(param.name.name.as_str()))
            .map(|param| self.intern_declared_type_param(param))
            .collect()
    }

    /// Whether a body for `signature`, a signature of a function at a call, has anything
    /// over the declaration ([`OverloadSignature::read_by_key`]).
    pub(in crate::lowering) fn names_what_it_reads(&self, signature: &OverloadSignature) -> bool {
        signature.read_by_key.iter().all(|object| {
            let mut bindings = signature.bindings.iter();
            bindings.any(|(own, ty)| own == object && self.names_its_properties(*ty))
        })
    }

    /// Whether `member` is `row[key]` for a `row` of a type parameter `T` and a parameter
    /// `key` that is a key of `T`, in the body made for one `T`.
    ///
    /// Each call of that body gives the name of a property that `T` declares, or goes
    /// elsewhere (`smelt-mir/src/lower/passes/tested_keys.rs`). So the access is typed also
    /// where an object may own other properties (`HirCtx::closed_records`).
    pub(in crate::lowering) fn is_by_key_parameter(
        &self,
        member: &ComputedMemberExpression<'_>,
    ) -> bool {
        let Expression::Identifier(key) = member.expression.get_inner_expression() else {
            return false;
        };
        let (Some(of), Some(facts)) = (self.key_parameters.get(key.name.as_str()), self.ts_facts)
        else {
            return false;
        };
        let object = member.object.span();
        let ty = facts.type_id_at(&self.path, object.start, object.end);
        let ty = ty.and_then(|id| facts.types.get(id));
        ty.is_some_and(
            |own| matches!(&own.kind, TsTypeKind::TypeParameter { name, .. } if name == of),
        )
    }

    /// Whether a call at `signature` may ask for a property that its object lacks, though
    /// the checker says it is there. `instance` is what the type parameters are at the call.
    ///
    /// The checker says `string` of `get({} as { name: string }, "name")`, and the
    /// property, which a value can lack (`smelt-ts-types/src/missing_members.rs`), is a
    /// `string | undefined`. The body for a `string` does not read it, and the erased one
    /// answers what is there, which the call then claims (`lowering/claimed_results.rs`).
    pub(in crate::lowering) fn may_read_a_missing_field(
        &self,
        signature: &OverloadSignature,
        instance: Option<&Instantiation>,
    ) -> bool {
        let bound = |name| {
            let mut bindings = signature.bindings.iter();
            bindings.find(|(own, _)| *own == name).map(|(_, ty)| *ty)
        };
        signature.accesses.iter().any(|access| {
            let read =
                bound(access.object).and_then(|record| self.names_of_type(record, access.ty));
            let key = self.ctx.krate.symbols.get(access.key);
            let given = instance.and_then(|own| {
                let mut arguments = own.arguments.iter();
                arguments.find(|(name, _)| Some(name.as_str()) == key)
            });
            let (Some(read), Some((_, given))) = (read, given) else {
                return false;
            };
            let asked = self.literal_texts_of(*given);
            asked.iter().any(|name| !read.contains(name))
        })
    }

    /// The names of the properties of a record of type `record` that a key of the type
    /// parameter `key`, one of the names of `object`, can be: those of the type that
    /// `object[key]` is. `None` where that is not known.
    pub(in crate::lowering) fn names_read_as(
        &self,
        record: TypeId,
        (object, key): (&str, &str),
    ) -> Option<Vec<String>> {
        self.names_of_type(record, self.bound_access(object, key)?)
    }

    /// The names of the properties of a record of type `record` whose values are all of type
    /// `read`. `None` where `record` declares none.
    fn names_of_type(&self, record: TypeId, read: TypeId) -> Option<Vec<String>> {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(record) else {
            return None;
        };
        let fields = match self.class_by_symbol(name) {
            Some(class) => &class.fields,
            None => &self.find_interface(name)?.fields,
        };
        let of_type = fields
            .iter()
            .filter(|field| self.type_accepts_all_of(read, field.ty));
        of_type
            .map(|field| source_spelling(&self.ctx.krate, field.name).map(str::to_owned))
            .collect()
    }
}

/// The type parameter `T` that the type `keys` names the keys of: it is `keyof T`, or a
/// type parameter bounded by that.
fn whose_keys(facts: &TsTypeFacts, keys: TsTypeId) -> Option<&str> {
    let kind = |id| facts.types.get(id).map(|ty| &ty.kind);
    let keys = match kind(keys)? {
        TsTypeKind::TypeParameter { constraint, .. } => kind((*constraint)?)?,
        keys => keys,
    };
    let TsTypeKind::Deferred(TsDeferredKind::Index(object)) = keys else {
        return None;
    };
    match kind(*object)? {
        TsTypeKind::TypeParameter { name, .. } => Some(name),
        _ => None,
    }
}

/// Looks for the accesses of [`ModuleBuilder::type_params_read_by_key`].
struct KeyedAccesses<'f> {
    /// What the checker says of the sources.
    facts: &'f TsTypeFacts,
    /// The path of the source.
    path: &'f str,
    /// The type parameters they are to.
    objects: HashSet<&'f str>,
}

impl<'f> KeyedAccesses<'f> {
    /// The type parameter `member` is an access to, where it is one.
    fn object_of(&self, member: &ComputedMemberExpression<'_>) -> Option<&'f str> {
        let (object, key) = (member.object.span(), member.expression.span());
        let object = self.facts.type_id_at(self.path, object.start, object.end)?;
        let TsTypeKind::TypeParameter { name, .. } = &self.facts.types.get(object)?.kind else {
            return None;
        };
        let key = self.facts.type_id_at(self.path, key.start, key.end)?;
        (whose_keys(self.facts, key)? == name).then_some(name)
    }
}

impl<'a> Visit<'a> for KeyedAccesses<'_> {
    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        self.objects.extend(self.object_of(member));
        walk_computed_member_expression(self, member);
    }
}
