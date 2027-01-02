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
    BindingIdentifier, BindingPattern, ComputedMemberExpression, Expression, ForOfStatement,
    ForStatementLeft, FormalParameter, Function, TSIndexedAccessType, TSType, TSTypeName,
    VariableDeclaration, VariableDeclarationKind,
};
use oxc::ast_visit::Visit;
use oxc::ast_visit::walk::{
    walk_computed_member_expression, walk_for_of_statement, walk_variable_declaration,
};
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

    /// The variables of `function` that hold a key of one of its type parameters which a
    /// call gave, each with the name of that type parameter: a parameter `key: keyof T`, or
    /// `key: K` for `K extends keyof T`, and a constant that is an item of a parameter
    /// `keys: (keyof T)[]`. Beside the key may stand a callback (`keyof T | ((row: T) =>
    /// unknown)`), which a test told apart where the key is read.
    ///
    /// A name that the function declares twice is none of them.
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
            let (of, is_list) = match &facts.types.get(own)?.kind {
                TsTypeKind::Array { element, .. } => {
                    (keys_beside_callbacks(facts, *element)?, true)
                }
                _ => (keys_beside_callbacks(facts, own)?, false),
            };
            Some((name.name.to_string(), (of.to_owned(), is_list)))
        };
        let parameters: HashMap<_, _> = function.params.items.iter().filter_map(named).collect();
        if parameters.is_empty() {
            return HashMap::new();
        }
        let mut items = ItemsOfLists::default();
        items.visit_formal_parameters(&function.params);
        if let Some(body) = &function.body {
            items.visit_function_body(body);
        }
        let from_lists = items.taken.iter().filter_map(|(name, list)| {
            let (of, is_list) = parameters.get(list)?;
            is_list.then(|| (name.clone(), of.clone()))
        });
        let keys = (parameters.iter()).filter(|(_, (_, is_list))| !is_list);
        keys.map(|(name, (of, _))| (name.clone(), of.clone()))
            .chain(from_lists)
            .filter(|(name, _)| items.declared.get(name) == Some(&1))
            .collect()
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

    /// Whether `member` is `row[key]` for a `row` of a type parameter `T` and a `key` of `T`
    /// that the call gave ([`Self::keys_among_parameters`]), in the body made for one `T`.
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
        let type_at = |at: Span| facts.type_id_at(&self.path, at.start, at.end);
        let object = type_at(member.object.span()).and_then(|id| facts.types.get(id));
        object.is_some_and(
            |own| matches!(&own.kind, TsTypeKind::TypeParameter { name, .. } if name == of),
        ) && type_at(key.span).and_then(|own| whose_keys(facts, own)) == Some(of.as_str())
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

/// The type parameter that the type `keys` names the keys of, by itself or beside
/// functions in a union.
fn keys_beside_callbacks(facts: &TsTypeFacts, keys: TsTypeId) -> Option<&str> {
    let TsTypeKind::Union { members, .. } = &facts.types.get(keys)?.kind else {
        return whose_keys(facts, keys);
    };
    let mut others = members
        .iter()
        .filter(|member| !is_callback(facts, **member));
    let only = others.next().filter(|_| others.next().is_none())?;
    whose_keys(facts, *only)
}

/// Whether every value of the type `id` is a function.
pub(in crate::lowering) fn is_callback(facts: &TsTypeFacts, id: TsTypeId) -> bool {
    facts.types.get(id).is_some_and(
        |ty| matches!(&ty.kind, TsTypeKind::Object(own) if !own.call_signatures.is_empty()),
    )
}

/// The constants that take an item of a list, each with the name of the list.
#[derive(Default)]
struct ItemsOfLists {
    /// Those found so far.
    taken: Vec<(String, String)>,
    /// How often each name is declared.
    declared: HashMap<String, usize>,
}

impl ItemsOfLists {
    /// Adds the variable `pattern` names, which takes an item of the list `of`.
    fn add(&mut self, pattern: &BindingPattern<'_>, of: &Expression<'_>) {
        if let BindingPattern::BindingIdentifier(name) = pattern
            && let Expression::Identifier(list) = of.get_inner_expression()
        {
            self.taken
                .push((name.name.to_string(), list.name.to_string()));
        }
    }
}

impl<'a> Visit<'a> for ItemsOfLists {
    fn visit_binding_identifier(&mut self, name: &BindingIdentifier<'a>) {
        *self.declared.entry(name.name.to_string()).or_default() += 1;
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind == VariableDeclarationKind::Const {
            for own in &declaration.declarations {
                if let Some(Expression::ComputedMemberExpression(item)) =
                    own.init.as_ref().map(Expression::get_inner_expression)
                {
                    self.add(&own.id, &item.object);
                }
            }
        }
        walk_variable_declaration(self, declaration);
    }

    fn visit_for_of_statement(&mut self, each: &ForOfStatement<'a>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = &each.left
            && declaration.kind == VariableDeclarationKind::Const
            && let [own] = declaration.declarations.as_slice()
        {
            self.add(&own.id, &each.right);
        }
        walk_for_of_statement(self, each);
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
