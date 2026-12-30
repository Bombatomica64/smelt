//! User-defined type predicates: `value is T` guards and `asserts value is T`.
//!
//! A TypeScript type predicate is a *signature* fact: whichever callable carries
//! it — a function declaration, an arrow or function expression bound to a
//! variable, a variable annotated with a predicate function type, or a class
//! method — a call to it proves `T` for the named argument when it answers
//! `true` (a guard) or when it returns at all (an assertion). This module owns
//! both halves of that rule:
//!
//! * **Recording.** [`ModuleBuilder::collect_type_predicate_signatures`] runs as
//!   a prepass before any body is lowered, so a hoisted function body that calls
//!   a predicate declared further down still narrows through it.
//!   [`ModuleBuilder::register_variable_type_predicates`] is also called for
//!   block-local variable declarations as they are lowered.
//! * **Applying.** [`ModuleBuilder::call_type_predicate`] resolves a call's
//!   callee — a plain name, or a member read on a class-typed receiver /
//!   class name — to the recorded predicate and names the local it narrows.
//!   The positive fact feeds `guard_narrowing`; the NEGATIVE fact
//!   ([`ModuleBuilder::predicate_call_inverse_guard`]) removes the proven
//!   members from the local's union, exactly as `tsc` narrows the false branch,
//!   and feeds `inverse_guard_narrowing` (else branches and early exits).
//!
//! The representation follows the type: a narrowed local whose declared type is
//! a generated union is read through the existing narrowing cast, which the
//! emitter lowers to a `match` that unwraps the member — never an erasure.

use crate::lowering::body_arena::BodyArena;
use crate::lowering::js_text::js_str_text;
use crate::lowering::support::source_spelling;
use oxc::ast::ast::{
    Argument, BindingPattern, CallExpression, ClassElement, Expression, FormalParameters,
    MethodDefinitionKind, PropertyKey, Statement, TSType, TSTypeAnnotation,
    TSTypeParameterDeclaration,
};
use smelt_hir::type_normalize::{peel_optional, rebuild_optional};
use smelt_hir::type_tests::decide_call;
use smelt_hir::{Absence, Body, Type, TypeId};
use std::borrow::Cow;

use crate::lowering::state::function_registry::{ImportedPredicate, SavedNarrowings};
use crate::lowering::{AssertionNarrowing, ModuleBuilder};

/// Which runtime effect a type-predicate signature proves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::lowering) enum PredicateKind {
    /// `value is T`: the fact holds where the call answered `true`.
    Guard,
    /// `asserts value is T`: the fact holds after the call returns.
    Assertion,
}

/// Whether every value of the type `ty` is of one runtime kind that no object
/// type shares.
fn has_known_kind(ty: &Type) -> bool {
    matches!(
        ty,
        Type::String
            | Type::Float
            | Type::Bool
            | Type::BigInt
            | Type::Symbol
            | Type::None(_)
            | Type::Function(_)
            | Type::Future(_)
            | Type::List(_)
            | Type::Set(_)
            | Type::JsMap(..)
    )
}

/// Return the plain (non-computed, non-private) name of a class member key.
fn member_key_name<'a>(key: &'a PropertyKey<'a>) -> Option<Cow<'a, str>> {
    match key {
        PropertyKey::StaticIdentifier(ident) => Some(Cow::Borrowed(ident.name.as_str())),
        PropertyKey::StringLiteral(literal) => Some(js_str_text(literal.value)),
        _ => None,
    }
}

impl ModuleBuilder<'_> {
    /// Resolve the narrowing a callable signature's return annotation declares.
    ///
    /// Returns `None` unless the annotation is `param is T` or
    /// `asserts param is T` naming one of `params` by a plain identifier. The
    /// target is lowered inside the signature's own type-parameter scope so a
    /// generic predicate's `T` resolves the way its body sees it. A bare
    /// `asserts condition` has no target type and proves nothing structural.
    pub(in crate::lowering) fn signature_type_predicate(
        &mut self,
        type_params: Option<&TSTypeParameterDeclaration<'_>>,
        params: &FormalParameters<'_>,
        return_type: Option<&TSTypeAnnotation<'_>>,
    ) -> Option<(PredicateKind, AssertionNarrowing)> {
        let annotation = return_type?;
        let TSType::TSTypePredicate(predicate) = &annotation.type_annotation else {
            return None;
        };
        let kind = if predicate.asserts {
            PredicateKind::Assertion
        } else {
            PredicateKind::Guard
        };
        self.push_function_type_parameter_scope(
            type_params,
            crate::lowering::ty::element_params::FunctionSignature {
                params,
                return_type: Some(annotation),
                body: None,
            },
        )
        .ok()?;
        let resolved = match kind {
            PredicateKind::Guard => self
                .predicate_return_type(&annotation.type_annotation)
                .and_then(Result::ok),
            PredicateKind::Assertion => self
                .assertion_return_type(&annotation.type_annotation)
                .and_then(Result::ok)
                .and_then(|(name, target)| target.map(|target| (name, target))),
        };
        self.pop_type_parameter_scope();
        let (parameter_name, target) = resolved?;
        let param_index = params.items.iter().position(|param| {
            matches!(
                &param.pattern,
                BindingPattern::BindingIdentifier(binding)
                    if binding.name.as_str() == parameter_name
            )
        })?;
        Some((
            kind,
            AssertionNarrowing {
                param_index,
                target,
            },
        ))
    }

    /// Record the predicate signatures of a module's top-level declarations.
    ///
    /// Runs before any body is lowered (function declarations register theirs
    /// in `predeclare_function_item`), covering the callables that are not
    /// function declarations: variables bound to arrows / function expressions
    /// or annotated with a predicate function type, and class methods (and
    /// arrow-valued class properties).
    pub(in crate::lowering) fn collect_type_predicate_signatures(
        &mut self,
        program: &oxc::ast::ast::Program<'_>,
    ) {
        use oxc::ast::ast::Declaration;
        for statement in &program.body {
            match statement {
                Statement::VariableDeclaration(variable) => {
                    self.register_variable_type_predicates(variable);
                }
                Statement::ClassDeclaration(class) => self.register_class_type_predicates(class),
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::VariableDeclaration(variable) => {
                        self.register_variable_type_predicates(variable);
                    }
                    Declaration::ClassDeclaration(class) => {
                        self.register_class_type_predicates(class);
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    /// Record the predicate signatures of the callables a declaration binds.
    ///
    /// A binding is a predicate when its initializer is an arrow or function
    /// expression whose return annotation is a predicate, or when the binding
    /// itself is annotated with a function type whose return is one (the only
    /// spelling TypeScript accepts for an arrow ASSERTION function).
    pub(in crate::lowering) fn register_variable_type_predicates(
        &mut self,
        decl: &oxc::ast::ast::VariableDeclaration<'_>,
    ) {
        for declarator in &decl.declarations {
            let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                continue;
            };
            if decl.kind.is_const()
                && let Some(Expression::StaticMemberExpression(member)) = &declarator.init
                && self.names_array_test(member)
            {
                self.functions.set_array_test(binding.name.to_string());
                continue;
            }
            let from_initializer = match &declarator.init {
                Some(Expression::ArrowFunctionExpression(arrow)) => self.signature_type_predicate(
                    arrow.type_parameters.as_deref(),
                    &arrow.params,
                    arrow.return_type.as_deref(),
                ),
                Some(Expression::FunctionExpression(function)) => self.signature_type_predicate(
                    function.type_parameters.as_deref(),
                    &function.params,
                    function.return_type.as_deref(),
                ),
                _ => None,
            };
            let found = from_initializer.or_else(|| {
                let annotation = declarator.type_annotation.as_ref()?;
                let TSType::TSFunctionType(function_ty) = &annotation.type_annotation else {
                    return None;
                };
                self.signature_type_predicate(
                    function_ty.type_parameters.as_deref(),
                    &function_ty.params,
                    Some(&function_ty.return_type),
                )
            });
            let Some((kind, narrowing)) = found else {
                continue;
            };
            let name = binding.name.to_string();
            match kind {
                PredicateKind::Guard => self.functions.set_predicate(name, narrowing),
                PredicateKind::Assertion => self.functions.set_assertion(name, narrowing),
            }
        }
    }

    /// Have each parameter of `params` narrow as its annotation says while
    /// the function's body lowers: one annotated with a predicate function
    /// type (`predicate: (value: T) => value is S`) proves `S` for the
    /// argument where a call of it answers `true`, as a named predicate does;
    /// any other parameter hides a predicate of its name declared outside.
    /// The target lowers in the scope the body lowers in, so the body of a
    /// generic function instantiated at a call (`decls/overload_bodies.rs`)
    /// narrows to the call's type. Undo it with
    /// [`Self::restore_parameter_predicates`].
    pub(in crate::lowering) fn bind_parameter_predicates(
        &mut self,
        params: &FormalParameters<'_>,
    ) -> Vec<(String, SavedNarrowings)> {
        let mut shadowed = Vec::new();
        for param in &params.items {
            let BindingPattern::BindingIdentifier(binding) = &param.pattern else {
                continue;
            };
            let found = param.type_annotation.as_ref().and_then(|annotation| {
                let TSType::TSFunctionType(function_ty) = &annotation.type_annotation else {
                    return None;
                };
                self.signature_type_predicate(
                    function_ty.type_parameters.as_deref(),
                    &function_ty.params,
                    Some(&function_ty.return_type),
                )
            });
            let name = binding.name.to_string();
            shadowed.push((name.clone(), self.functions.take_narrowings(&name)));
            match found {
                Some((PredicateKind::Guard, narrowing)) => {
                    self.functions.set_predicate(name, narrowing);
                }
                Some((PredicateKind::Assertion, narrowing)) => {
                    self.functions.set_assertion(name, narrowing);
                }
                None => {}
            }
        }
        shadowed
    }

    /// Put back what [`Self::bind_parameter_predicates`] hid.
    pub(in crate::lowering) fn restore_parameter_predicates(
        &mut self,
        shadowed: Vec<(String, SavedNarrowings)>,
    ) {
        for (name, saved) in shadowed.into_iter().rev() {
            self.functions.restore_narrowings(&name, saved);
        }
    }

    /// Record the predicate signatures of a class's methods.
    ///
    /// Methods are keyed by the class's SOURCE name, whether they are static,
    /// and the method name; [`Self::call_type_predicate`] rebuilds the same key
    /// from a receiver's class type (or a class-name receiver for statics). An
    /// arrow-valued property (`isRaw = (r): r is Raw => ...`) is called exactly
    /// like a method, so it registers the same way.
    fn register_class_type_predicates(&mut self, class: &oxc::ast::ast::Class<'_>) {
        let Some(id) = &class.id else {
            return;
        };
        let class_name = id.name.to_string();
        if self
            .push_type_parameter_scope(class.type_parameters.as_deref())
            .is_err()
        {
            return;
        }
        for element in &class.body.body {
            let (key, is_static, found) = match element {
                ClassElement::MethodDefinition(method)
                    if method.kind == MethodDefinitionKind::Method && !method.computed =>
                {
                    let found = self.signature_type_predicate(
                        method.value.type_parameters.as_deref(),
                        &method.value.params,
                        method.value.return_type.as_deref(),
                    );
                    (&method.key, method.r#static, found)
                }
                ClassElement::PropertyDefinition(property) if !property.computed => {
                    let found = match &property.value {
                        Some(Expression::ArrowFunctionExpression(arrow)) => self
                            .signature_type_predicate(
                                arrow.type_parameters.as_deref(),
                                &arrow.params,
                                arrow.return_type.as_deref(),
                            ),
                        _ => None,
                    };
                    (&property.key, property.r#static, found)
                }
                _ => continue,
            };
            let (Some(method_name), Some((kind, narrowing))) = (member_key_name(key), found) else {
                continue;
            };
            self.functions.set_method_type_predicate(
                (class_name.clone(), is_static, method_name.into_owned()),
                kind,
                narrowing,
            );
        }
        self.pop_type_parameter_scope();
    }

    /// Resolve which class a member-call receiver dispatches to.
    ///
    /// A receiver that is a local (including `this`) answers its class type's
    /// source name as an INSTANCE receiver; a bare identifier that is not a
    /// local is taken as a class name for a STATIC call. Anything else — or a
    /// local whose type is not a class — has no statically known method table.
    fn predicate_receiver_class(
        &self,
        object: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, bool)> {
        let name = match object {
            Expression::Identifier(identifier) => identifier.name.as_str(),
            Expression::ThisExpression(_) => "this",
            _ => return None,
        };
        let Some(local) = self.scope.lookup(name) else {
            return matches!(object, Expression::Identifier(_)).then(|| (name.to_owned(), true));
        };
        let ty = self
            .narrowed_type(name)
            .or_else(|| Self::local_ty_checked(body, local))?;
        let Some(Type::Class { name: symbol, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        let class_name = source_spelling(&self.ctx.krate, *symbol)?;
        Some((class_name.to_owned(), false))
    }

    /// Resolve a call to a recorded type predicate of `kind`.
    ///
    /// Returns the source name of the local the call narrows and the proven
    /// type. Only a plain-identifier argument names a local that flow facts can
    /// attach to.
    pub(in crate::lowering) fn call_type_predicate(
        &mut self,
        call: &CallExpression<'_>,
        body: &Body,
        kind: PredicateKind,
    ) -> Option<(String, TypeId)> {
        if let Some(proven) = self.receiver_call_predicate(call, body, kind) {
            return Some(proven);
        }
        let narrowing = match &call.callee {
            Expression::Identifier(callee) => match kind {
                PredicateKind::Guard => self.functions.predicate(callee.name.as_str()),
                PredicateKind::Assertion => self.functions.assertion(callee.name.as_str()),
            },
            Expression::StaticMemberExpression(member) => {
                let (class_name, is_static) =
                    self.predicate_receiver_class(&member.object, body)?;
                self.functions.method_type_predicate(
                    &(class_name, is_static, member.property.name.to_string()),
                    kind,
                )
            }
            _ => None,
        }?;
        let Argument::Identifier(identifier) = call.arguments.get(narrowing.param_index)? else {
            return None;
        };
        // A guard proving the global `Object` type (`value is Object`) does not
        // narrow an erased value, as in tsc (`narrowTypeByTypePredicate` keeps
        // `any` for the global `Object` and `Function` types). Every
        // non-primitive is an `Object`, an array included, so the narrowed
        // value is still any object at all, which the erased value already
        // represents. Narrowed to the `Object` class it lost what it is:
        // `Array.isArray(value)` folded to `false` (ts-pattern's `isObject`
        // guard, ahead of its array and record pattern matching).
        if self.type_is_global_object(narrowing.target)
            && let Some(local) = self.scope.lookup(identifier.name.as_str())
            && body.local_at(local).is_some()
            && matches!(
                self.ctx.krate.types.get(
                    self.narrowed_type(identifier.name.as_str())
                        .unwrap_or_else(|| Self::local_ty(body, local))
                ),
                Some(Type::Unknown)
            )
        {
            return None;
        }
        Some((identifier.name.to_string(), narrowing.target))
    }

    /// The receiver a call of a method declared `this is T` narrows, by its
    /// local's name, and the class it proves.
    fn receiver_call_predicate(
        &mut self,
        call: &CallExpression<'_>,
        body: &Body,
        kind: PredicateKind,
    ) -> Option<(String, TypeId)> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return None;
        };
        let name = match &member.object {
            Expression::Identifier(identifier) => identifier.name.as_str(),
            Expression::ThisExpression(_) => "this",
            _ => return None,
        };
        let local = self.scope.lookup(name)?;
        let receiver_ty = self
            .narrowed_type(name)
            .or_else(|| Self::local_ty_checked(body, local))?;
        let method = self.intern_source_name(member.property.name.as_str());
        let asserts = kind == PredicateKind::Assertion;
        self.receiver_predicate(receiver_ty, method, asserts)
            .map(|target| (name.to_owned(), target))
    }

    /// Whether `ty` is the global `Object` type: the class `Object` with no
    /// declaration of that name in this lowering unit.
    fn type_is_global_object(&self, ty: TypeId) -> bool {
        self.type_is_global_class(ty, "Object")
    }

    /// Whether `ty` is the global class `global`, which takes no arguments.
    fn type_is_global_class(&self, ty: TypeId, global: &str) -> bool {
        matches!(
            self.ctx.krate.types.get(ty),
            Some(Type::Class { name, args }) if args.is_empty()
                && self.ctx.krate.symbols.get(*name) == Some(global)
                && !self.symbol_names_concrete_nominal_type(*name)
        )
    }

    /// Recognize a call to a user-defined `value is T` predicate.
    pub(in crate::lowering) fn predicate_call_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, TypeId)> {
        let Expression::CallExpression(call) = expression else {
            return None;
        };
        let Some((name, target)) = self.call_type_predicate(call, body, PredicateKind::Guard)
        else {
            return self.arms_left_by_predicate(call, body, true);
        };
        let proven = self.predicate_true_branch_type(&name, target, body);
        Some((name, proven.unwrap_or(target)))
    }

    /// The predicate of another module that `call` calls.
    fn called_imported_predicate(&self, call: &CallExpression<'_>) -> Option<ImportedPredicate> {
        let Expression::Identifier(callee) = &call.callee else {
            return None;
        };
        self.functions.imported_predicate(callee.name.as_str())
    }

    /// The local a predicate of another module tests, without the arms of its
    /// type for whose every value the predicate's own body gives the other
    /// answer than `answer`: `isFunction(values)` is `true` for each function,
    /// so `values: V | ((key: K) => V)` is a `V` where it answered `false`.
    ///
    /// The body is asked, not the signature: `isKey(path): path is PropertyKey`
    /// may answer `false` for a string.
    fn arms_left_by_predicate(
        &mut self,
        call: &CallExpression<'_>,
        body: &Body,
        answer: bool,
    ) -> Option<(String, TypeId)> {
        let predicate = self.called_imported_predicate(call)?;
        if call.arguments.iter().any(Argument::is_spread) {
            return None;
        }
        let Argument::Identifier(argument) = call.arguments.get(predicate.param_index)? else {
            return None;
        };
        let name = argument.name.to_string();
        let local = self.scope.lookup(&name)?;
        let ty = self
            .narrowed_type(&name)
            .or_else(|| Self::local_ty_checked(body, local))?;
        let arms = self.flatten_union_member_types(ty);
        let ruled_out = arms
            .iter()
            .copied()
            .filter(|arm| {
                let given = (0..call.arguments.len())
                    .map(|index| (index == predicate.param_index).then_some(*arm))
                    .collect::<Vec<_>>();
                decide_call(&self.ctx.krate, predicate.item, &given) == Some(!answer)
            })
            .collect::<Vec<_>>();
        if ruled_out.is_empty() || ruled_out.len() == arms.len() {
            return None;
        }
        self.without_arms(ty, &ruled_out).map(|left| (name, left))
    }

    /// `ty` without the arms `ruled_out`, absent values among them.
    pub(in crate::lowering) fn without_arms(
        &mut self,
        ty: TypeId,
        ruled_out: &[TypeId],
    ) -> Option<TypeId> {
        let (present, undefined, null) = peel_optional(&self.ctx.krate.types, ty);
        let left = self.remove_proven_members(present, ruled_out);
        let types = &mut self.ctx.krate.types;
        let mut stays = |absence| !ruled_out.contains(&types.intern(Type::None(absence)));
        let (undefined, null) = (
            undefined && stays(Absence::Undefined),
            null && stays(Absence::Null),
        );
        let left = left.unwrap_or(present);
        // Only absent values are left: no type of the present ones says so.
        if ruled_out.contains(&left) {
            return None;
        }
        Some(rebuild_optional(types, left, undefined, null))
    }

    /// The type the local `name` keeps where a `value is target` predicate
    /// answered `true`, where that says more than `target`: the arms of its own
    /// type that are of `target`'s kind (`(key: K) => V` of `V | V[] | ((key:
    /// K) => V)` for `Function`, `Promise<Order>` for `Promise<any>`).
    ///
    /// `None` when an arm may or may not be a `target`: an object can hold more
    /// than its type declares. A type parameter may be a function too, but says
    /// nothing of how it is called: beside the one arm that does (`T | ((at:
    /// number) => T)`), a call is a call of that arm.
    fn predicate_true_branch_type(
        &mut self,
        name: &str,
        target: TypeId,
        body: &Body,
    ) -> Option<TypeId> {
        let is_function = self.type_is_global_function(target);
        if !is_function && !self.type_holds_erased_part(target) {
            return None;
        }
        let local = self.scope.lookup(name)?;
        let ty = self
            .narrowed_type(name)
            .or_else(|| Self::local_ty_checked(body, local))?;
        let types = &self.ctx.krate.types;
        let arms = match types.get(ty)? {
            Type::Union(arms) => arms.clone(),
            _ => vec![ty],
        };
        let is_callable = |arm: &&TypeId| matches!(types.get(**arm), Some(Type::Function(_)));
        let says_how_to_call = is_function && arms.iter().filter(is_callable).count() == 1;
        let mut kept = Vec::new();
        for arm in arms {
            let kind = types.get(arm)?;
            if says_how_to_call && matches!(kind, Type::TypeParam { .. }) {
                continue;
            }
            if !has_known_kind(kind) {
                return None;
            }
            let is_of_kind = if is_function {
                matches!(kind, Type::Function(_))
            } else {
                let target_kind = types.get(target)?;
                if !has_known_kind(target_kind) {
                    return None;
                }
                std::mem::discriminant(kind) == std::mem::discriminant(target_kind)
            };
            if is_of_kind {
                if !is_function && !self.type_accepts_all_of(target, arm) {
                    return None;
                }
                kept.push(arm);
            }
        }
        match kept.as_slice() {
            [] => None,
            [only] => Some(*only),
            _ => Some(self.ctx.krate.types.intern(Type::Union(kept))),
        }
    }

    /// Whether `ty` is the global `Function` type.
    pub(in crate::lowering) fn type_is_global_function(&self, ty: TypeId) -> bool {
        self.type_is_global_class(ty, "Function")
    }

    /// The type a local keeps where a `value is T` predicate answered `false`.
    ///
    /// `tsc` narrows the false branch by removing the proven members from the
    /// local's union; this does the same over interned member identity. A local
    /// that is not a union (or keeps every member, or would keep none) gains no
    /// fact, so the false branch reads it at its declared type as before.
    pub(in crate::lowering) fn predicate_call_inverse_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, TypeId)> {
        let Expression::CallExpression(call) = expression else {
            return None;
        };
        if self.called_imported_predicate(call).is_some() {
            return self.arms_left_by_predicate(call, body, false);
        }
        let (name, target) = self.call_type_predicate(call, body, PredicateKind::Guard)?;
        let local = self.scope.lookup(&name)?;
        let ty = self
            .narrowed_type(&name)
            .or_else(|| Self::local_ty_checked(body, local))?;
        let proven = self.predicate_true_branch_type(&name, target, body);
        let remaining = self.predicate_false_branch_type(ty, proven.unwrap_or(target))?;
        Some((name, remaining))
    }

    /// Discover the narrowing applied by a successful assertion call statement.
    pub(in crate::lowering) fn assertion_call_narrowing(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, TypeId)> {
        let Expression::CallExpression(call) = expression else {
            return None;
        };
        self.call_type_predicate(call, body, PredicateKind::Assertion)
    }

    /// The type a local of type `ty` keeps where a predicate proving
    /// `proven` answered `false`: `ty` without `proven`'s members.
    ///
    /// An optional union keeps its optionality around the remaining members.
    /// Returns `None` when `ty` is not a union, when nothing was removed, or
    /// when nothing would remain.
    fn predicate_false_branch_type(&mut self, ty: TypeId, proven: TypeId) -> Option<TypeId> {
        let proven = self.flatten_union_member_types(proven);
        self.remove_proven_members(ty, &proven)
    }

    /// [`Self::predicate_false_branch_type`] over a flattened member list.
    fn remove_proven_members(&mut self, ty: TypeId, proven: &[TypeId]) -> Option<TypeId> {
        match self.ctx.krate.types.get(ty).cloned()? {
            Type::Union(items) => {
                let remaining = items
                    .iter()
                    .copied()
                    .filter(|item| !proven.contains(item))
                    .collect::<Vec<_>>();
                if remaining.is_empty() || remaining.len() == items.len() {
                    return None;
                }
                Some(match remaining.as_slice() {
                    [single] => *single,
                    _ => self.ctx.krate.types.intern(Type::Union(remaining)),
                })
            }
            Type::Optional(inner, absence) => {
                let remaining = self.remove_proven_members(inner, proven)?;
                Some(
                    self.ctx
                        .krate
                        .types
                        .intern(Type::Optional(remaining, absence)),
                )
            }
            _ => None,
        }
    }
}
