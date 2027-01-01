//! One lowering for every spelling of a *callable object* surface.
//!
//! TypeScript can describe "a value that is called like a function and also
//! carries named members" in several interchangeable ways:
//!
//! ```ts
//! interface F { (x: number): string; tag: string }        // interface
//! type F = { (x: number): string; tag: string };          // alias to a type literal
//! type F = ((x: number) => string) & { tag: string };     // intersection
//! function make(): ((x: number) => string) & { tag: string } { … }  // inline, anonymous
//! ```
//!
//! Property writes onto a callable local (`wrapper.tag = …`, see
//! `stmt::assignments::try_collect_callable_local_prop`) are consumed into a
//! typed [`smelt_hir::ExprKind::CallableObjectAssign`]. Same shape, several
//! spellings, one behaviour: this module routes them all through the interface
//! synthesis that carries the `__smelt_call` field.
//!
//! The rule, stated once:
//!
//! * a *named* surface (an alias declaration whose right-hand side is a
//!   callable object) lowers to the interface it is structurally equal to,
//!   under its own name and its own type parameters — exactly as if the source
//!   had spelled `interface`; and
//! * an *anonymous* surface (an inline type literal or intersection in a type
//!   position) lowers to a synthetic interface, named from the structure so two
//!   occurrences of the same shape share one generated struct.
//!
//! An anonymous surface that mentions a type parameter keeps its previous
//! lowering: a synthetic interface has no declaration site at which to bind
//! that parameter, so there is nowhere honest to put it. Named surfaces have no
//! such limit — the alias declaration supplies the binder.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use oxc::ast::ast::TSType;
use smelt_hir::{FunctionType, Interface, Step, Type, TypeParamDef};

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::state::interface_registry::LoweredInterface;

use super::types_iface::StructuralMembers;

impl ModuleBuilder<'_> {
    /// Collect the members of a callable-object surface written in any spelling.
    ///
    /// Returns `Some` only for a surface that is *both* callable (it declares at
    /// least one call signature) and an object (it declares at least one data
    /// field or method): a bare function type stays a [`Type::Function`], and a
    /// plain object type stays a record. Any member the walk does not
    /// understand (a named reference inside an intersection, a mapped type, a
    /// construct-only signature) makes the whole surface unrecognised, and the
    /// ordinary lowering handles it.
    ///
    /// Errors raised while lowering the members are treated as "not a
    /// callable-object surface" by the callers, which fall back to the ordinary
    /// lowering rather than failing the file.
    pub(in crate::lowering) fn callable_object_surface_members(
        &mut self,
        ty: &TSType<'_>,
    ) -> Result<Option<StructuralMembers>, SmeltError> {
        let mut members = StructuralMembers::default();
        if !self.collect_callable_object_surface(ty, &mut members)? {
            return Ok(None);
        }
        if members.call_signatures.is_empty() {
            return Ok(None);
        }
        if members.fields.is_empty() && members.methods.is_empty() {
            return Ok(None);
        }
        Ok(Some(members))
    }

    /// Walk one arm of a callable-object surface, appending what it declares.
    ///
    /// Returns `false` as soon as an arm is a shape this synthesis does not
    /// model, which makes the whole surface unrecognised (see
    /// [`Self::callable_object_surface_members`]).
    fn collect_callable_object_surface(
        &mut self,
        ty: &TSType<'_>,
        members: &mut StructuralMembers,
    ) -> Result<bool, SmeltError> {
        match ty {
            TSType::TSParenthesizedType(parenthesized) => {
                self.collect_callable_object_surface(&parenthesized.type_annotation, members)
            }
            TSType::TSTypeLiteral(literal) => {
                self.lower_structural_members(&literal.members, members)?;
                Ok(true)
            }
            TSType::TSFunctionType(function) => {
                // A function-type arm of an intersection is the surface's call
                // signature, the same role a `(x: T): R` member plays inside a
                // type literal.
                let function_ty = self.function_type_to_hir(function)?;
                let Some(Type::Function(signature)) = self.ctx.krate.types.get(function_ty) else {
                    return Ok(false);
                };
                members.call_signatures.push(signature.clone());
                Ok(true)
            }
            TSType::TSIntersectionType(intersection) => {
                for arm in &intersection.types {
                    if !self.collect_callable_object_surface(arm, members)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            TSType::TSTypeReference(reference) => {
                self.collect_named_surface_arm(reference, members)
            }
            _ => Ok(false),
        }
    }

    /// Collect a named arm of a callable-object surface (`… & Named`).
    ///
    /// Two names are meaningful here and both keep the surface concrete:
    ///
    /// * an interface (or an alias already lowered as one) contributes its
    ///   members and its call signatures, with the reference's type arguments
    ///   substituted — the object half of `T & MemoizedFunction`; and
    /// * a generic type parameter contributes the call signature of its
    ///   constraint, the same erase-to-constraint rule the rest of type lowering
    ///   applies (`type_param_constraint_or_self`) — the callable half of
    ///   `T & MemoizedFunction`, where the constraint is `(...args: any) => any`.
    ///
    /// The synthetic `__smelt_call` slot a referenced interface already carries
    /// is skipped: the surface re-derives its own from the collected call
    /// signatures, so an interface that is itself callable does not contribute
    /// two call slots.
    fn collect_named_surface_arm(
        &mut self,
        reference: &oxc::ast::ast::TSTypeReference<'_>,
        members: &mut StructuralMembers,
    ) -> Result<bool, SmeltError> {
        let oxc::ast::ast::TSTypeName::IdentifierReference(identifier) = &reference.type_name
        else {
            return Ok(false);
        };
        let name_text = identifier.name.as_str();
        if let Some(param_ty) = self.types.param_type(name_text) {
            let constraint = self.type_param_constraint_or_self(param_ty);
            let Some(Type::Function(signature)) = self.ctx.krate.types.get(constraint) else {
                return Ok(false);
            };
            members.call_signatures.push(signature.clone());
            return Ok(true);
        }
        let name = self.intern_type_name(name_text);
        let Some(interface) = self.find_interface(name).cloned() else {
            return Ok(false);
        };
        let args = reference
            .type_arguments
            .as_ref()
            .map(|args| {
                args.params
                    .iter()
                    .map(|arg| self.ts_type_to_hir(arg))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?
            .unwrap_or_default();
        let substitutions = self.type_argument_substitution(
            &interface.type_params,
            &args,
            self.span(reference.span.start, reference.span.end),
        )?;
        let call_slot = self
            .ctx
            .krate
            .symbols
            .intern_synthesized(&smelt_hir::SynthesizedName::new("__smelt_call"));
        let inherited = interface
            .fields
            .iter()
            .filter(|field| field.name != call_slot)
            .cloned()
            .collect::<Vec<_>>();
        members
            .fields
            .extend(self.substituted_fields(&inherited, &substitutions));
        let signatures = self
            .interfaces
            .call_signatures(name)
            .cloned()
            .unwrap_or_default();
        for signature in signatures {
            let substituted = self.substituted_function_type(&signature, &substitutions);
            members.call_signatures.push(substituted);
        }
        Ok(true)
    }

    /// Apply interface type-argument substitutions to a call signature.
    pub(in crate::lowering) fn substituted_function_type(
        &mut self,
        signature: &FunctionType,
        substitutions: &std::collections::HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> FunctionType {
        FunctionType {
            params: signature
                .params
                .iter()
                .map(|param| self.substitute_type_params(*param, substitutions))
                .collect(),
            return_ty: self.substitute_type_params(signature.return_ty, substitutions),
            ..signature.clone()
        }
    }

    /// Register a callable-object surface as an interface item under `name`.
    ///
    /// This is the same construction [`ModuleBuilder::interface_declaration`]
    /// performs once its members are collected: method fields, the synthetic
    /// `__smelt_call` storage field, the HIR item, the module-local registry and
    /// the shared-context sidecars. Sharing it is what makes the alias and
    /// `interface` spellings produce one class rather than two shapes.
    pub(in crate::lowering) fn register_callable_object_interface(
        &mut self,
        name: smelt_hir::Symbol,
        name_text: &str,
        type_params: Vec<TypeParamDef>,
        members: StructuralMembers,
        span: smelt_hir::Span,
    ) -> smelt_hir::ItemId {
        let interface = self.synthesized_interface(name, type_params, &members, span);
        let item = self.ctx.krate.upsert_interface(interface);
        let StructuralMembers {
            call_signatures,
            construct_signatures,
            index_value_ty,
            ..
        } = members;
        self.interfaces.register_lowered(LoweredInterface {
            name,
            name_text: name_text.to_owned(),
            item,
            extends: Vec::new(),
            call_signatures: call_signatures.clone(),
            construct_signatures: construct_signatures.clone(),
            index_value_ty,
        });
        self.ctx.interface_extends.write().insert(name, Vec::new());
        self.ctx
            .interface_call_signatures
            .write()
            .insert(name, call_signatures);
        if !construct_signatures.is_empty() {
            self.ctx
                .interface_construct_signatures
                .write()
                .insert(name, construct_signatures);
        }
        if let Some(index_value_ty) = index_value_ty {
            self.ctx
                .interface_index_values
                .write()
                .insert(name, index_value_ty);
        }
        item
    }

    /// Declare the interface of a synthesized object shape, unless an equal
    /// shape already did. A shape only a type argument names is recorded as
    /// mentioned and declares nothing.
    pub(in crate::lowering) fn declare_synthesized_interface(
        &mut self,
        name: smelt_hir::Symbol,
        name_text: String,
        type_params: Vec<TypeParamDef>,
        members: StructuralMembers,
    ) {
        if self.find_interface(name).is_some() {
            return;
        }
        let span = self.span(0, 0);
        if !self.ctx.krate.types.is_mentioning() {
            let item = self.register_callable_object_interface(
                name,
                &name_text,
                type_params,
                members,
                span,
            );
            self.items.insert(name_text, item);
            return;
        }
        let shapes = &self.ctx.krate.mentioned_shapes;
        if !shapes.iter().any(|shape| shape.name == name) {
            let shape = self.synthesized_interface(name, type_params, &members, span);
            self.ctx.krate.mentioned_shapes.push(shape);
        }
    }

    /// The interface with `members`, its methods and call signatures stored as
    /// fields.
    fn synthesized_interface(
        &mut self,
        name: smelt_hir::Symbol,
        type_params: Vec<TypeParamDef>,
        members: &StructuralMembers,
        span: smelt_hir::Span,
    ) -> Interface {
        let mut fields = members.fields.clone();
        self.add_interface_method_fields(&mut fields, &members.methods);
        self.add_interface_call_signature_field(&mut fields, &members.call_signatures);
        Interface {
            name,
            span,
            type_params,
            extends: Vec::new(),
            fields,
            methods: members.methods.clone(),
            index: members.index,
            decode_facts: members.decode_facts.clone(),
        }
    }

    /// Lower an anonymous callable-object surface to its interface class type.
    ///
    /// The surface has no source name, so one is derived from the structure
    /// itself: two occurrences of the same call signature and the same members —
    /// in the same file or in different ones — hash to the same name and share a
    /// single generated struct, and the second occurrence reuses the interface
    /// the first registered.
    ///
    /// Returns `None` when the type is not a callable-object surface, or when
    /// the surface mentions a type parameter (see the module docs), leaving the
    /// caller's existing lowering in charge.
    pub(in crate::lowering) fn anonymous_callable_object_type(
        &mut self,
        ty: &TSType<'_>,
    ) -> Option<smelt_hir::TypeId> {
        let members = self.callable_object_surface_members(ty).ok().flatten()?;
        self.anonymous_callable_object_from_members(members)
    }

    /// Lower an anonymous callable-object *type literal* to its interface class.
    ///
    /// The type-literal spelling (`{ (): void; m(): boolean }`) reaches lowering
    /// through `type_literal_to_hir` rather than as a whole `TSType`, so it gets
    /// its own entry point into the same synthesis.
    pub(in crate::lowering) fn anonymous_callable_object_literal_type(
        &mut self,
        literal: &oxc::ast::ast::TSTypeLiteral<'_>,
    ) -> Option<smelt_hir::TypeId> {
        let mut members = StructuralMembers::default();
        self.lower_structural_members(&literal.members, &mut members)
            .ok()?;
        if members.call_signatures.is_empty()
            || (members.fields.is_empty() && members.methods.is_empty())
        {
            return None;
        }
        self.anonymous_callable_object_from_members(members)
    }

    /// Register (or reuse) the synthetic interface for collected anonymous members.
    fn anonymous_callable_object_from_members(
        &mut self,
        members: StructuralMembers,
    ) -> Option<smelt_hir::TypeId> {
        if self.structural_members_mention_type_param(&members) {
            return None;
        }
        let minted = self.anonymous_callable_object_name(&members);
        let name = self.intern_synthesized_type_name(&minted);
        let name_text = minted.as_str().to_owned();
        self.declare_synthesized_interface(name, name_text, Vec::new(), members);
        Some(self.ctx.krate.types.intern(Type::Class {
            name,
            args: Vec::new(),
        }))
    }

    /// Derive the generated name of an anonymous callable-object surface.
    ///
    /// The name is a pure function of the structure (member names and types as they
    /// are spelled, plus the call signatures), so it is stable across the modules of
    /// one build and identical shapes deduplicate onto one struct. The
    /// `SmeltCallableObject` prefix cannot collide with a source type name,
    /// which TypeScript would have had to declare to reach this path.
    fn anonymous_callable_object_name(
        &self,
        members: &StructuralMembers,
    ) -> smelt_hir::SynthesizedName {
        let mut hasher = DefaultHasher::new();
        for field in &members.fields {
            self.ctx.krate.symbols.get(field.name).hash(&mut hasher);
            self.hash_spelling(field.ty, &mut hasher);
            field.optional.hash(&mut hasher);
        }
        for method in &members.methods {
            self.ctx.krate.symbols.get(method.name).hash(&mut hasher);
            self.hash_spelling(method.return_ty, &mut hasher);
            for param in &method.params {
                self.hash_spelling(param.ty, &mut hasher);
            }
        }
        for signature in &members.call_signatures {
            self.hash_function_signature(signature, &mut hasher);
        }
        smelt_hir::SynthesizedName::new(format!("SmeltCallableObject{:016x}", hasher.finish()))
    }

    /// Fold one call signature into the structural name hash.
    fn hash_function_signature(&self, signature: &FunctionType, hasher: &mut DefaultHasher) {
        signature.params.len().hash(hasher);
        for param in &signature.params {
            self.hash_spelling(*param, hasher);
        }
        signature.rest.hash(hasher);
        signature.required_params.hash(hasher);
        self.hash_spelling(signature.return_ty, hasher);
        signature.is_async.hash(hasher);
    }

    /// Return whether any member of a surface mentions a generic type parameter.
    fn structural_members_mention_type_param(&self, members: &StructuralMembers) -> bool {
        members
            .fields
            .iter()
            .any(|field| self.type_mentions_type_param(field.ty))
            || members.methods.iter().any(|method| {
                self.type_mentions_type_param(method.return_ty)
                    || method
                        .params
                        .iter()
                        .any(|param| self.type_mentions_type_param(param.ty))
            })
            || members.call_signatures.iter().any(|signature| {
                self.type_mentions_type_param(signature.return_ty)
                    || signature
                        .params
                        .iter()
                        .any(|param| self.type_mentions_type_param(*param))
            })
    }

    /// Return whether a type mentions a generic type parameter anywhere inside.
    pub(in crate::lowering) fn type_mentions_type_param(&self, ty: smelt_hir::TypeId) -> bool {
        self.type_mentions_type_param_where(ty, &|_| true)
    }

    /// Whether `ty` names a type parameter no enclosing declaration of the
    /// code being lowered declares (`type_param_is_out_of_scope`).
    ///
    /// A callback's contextual signature comes from its callee's declaration:
    /// `mapValue<A, B>(r: R<A>, f: (a: A) => B)` hands `(n) => n * 2` the
    /// parameter type `A`, which is `mapValue`'s own parameter, uninstantiated.
    /// At the call site `A` is `number` (TypeScript inferred it from `r`), but
    /// the lowered closure kept the bare `A`: a name nothing in its scope
    /// binds, so the backend erased it, and the erased callback then poisoned
    /// the call's binding of `A` (`F0: Fn(&A) -> B` met `Fn(&SmeltUnknown)`,
    /// E0631). Such a type is the callee's signature, not a fact about this
    /// binding, so the checker's instantiated type for the binding answers.
    /// A parameter of an enclosing generic (`function outer<T>() { f((x: T)
    /// => ..) }`) is in scope and stays.
    pub(in crate::lowering) fn type_mentions_out_of_scope_type_param(
        &self,
        ty: smelt_hir::TypeId,
    ) -> bool {
        self.type_mentions_type_param_where(ty, &|param| self.type_param_is_out_of_scope(param))
    }

    /// Return whether a type mentions, anywhere inside, a type parameter
    /// (given as its interned `TypeParam` type) that `selected` accepts.
    fn type_mentions_type_param_where(
        &self,
        ty: smelt_hir::TypeId,
        selected: &dyn Fn(smelt_hir::TypeId) -> bool,
    ) -> bool {
        let types = &self.ctx.krate.types;
        types.search(ty, |part, kind| match kind {
            Type::TypeParam { .. } => Step::found(selected(part)),
            Type::Function(signature) if !signature.type_params.is_empty() => {
                let selected = |param| {
                    !matches!(types.get(param), Some(Type::TypeParam { name })
                        if signature.type_params.contains(name))
                        && selected(param)
                };
                let mut parts = signature.params.iter().chain([&signature.return_ty]);
                Step::found(
                    parts.any(|inside| self.type_mentions_type_param_where(*inside, &selected)),
                )
            }
            _ => Step::Into,
        })
    }
}
