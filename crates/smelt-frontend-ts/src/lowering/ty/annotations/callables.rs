//! Function, constructor and call-signature annotations, and the assertion and
//! predicate return types of type guards.

use crate::SmeltError;
use crate::context::VoidAnswers;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::TSType;
use smelt_hir::{FunctionType, Type};

impl ModuleBuilder<'_> {
    /// Extract assertion-signature metadata from a TypeScript return annotation.
    ///
    /// Two assertion forms are recognized:
    /// - `asserts value is T` carries a narrowing target `T` and yields
    ///   `Some(Ok((value, Some(T))))`.
    /// - `asserts value` (a bare condition assertion, e.g. `invariant`) has no
    ///   structural narrowing target and yields `Some(Ok((value, None)))`.
    ///
    /// In both cases the function's runtime return type is void; the `Option`
    /// target only drives optional parameter narrowing at call sites.
    pub(in crate::lowering) fn assertion_return_type(
        &mut self,
        ty: &TSType<'_>,
    ) -> Option<Result<(String, Option<smelt_hir::TypeId>), SmeltError>> {
        let TSType::TSTypePredicate(predicate) = ty else {
            return None;
        };
        if !predicate.asserts {
            return None;
        }
        let oxc::ast::ast::TSTypePredicateName::Identifier(parameter) = &predicate.parameter_name
        else {
            return Some(Err(SmeltError::unsupported(
                self.span(predicate.span.start, predicate.span.end),
                "assertion functions on `this` are not lowered yet",
            )));
        };
        let Some(annotation) = &predicate.type_annotation else {
            return Some(Ok((parameter.name.to_string(), None)));
        };
        Some(
            self.ts_type_to_hir(&annotation.type_annotation)
                .map(|target| {
                    (
                        parameter.name.to_string(),
                        Some(self.narrowing_target(target)),
                    )
                }),
        )
    }

    /// Extract `value is T` metadata from a TypeScript return annotation.
    pub(in crate::lowering) fn predicate_return_type(
        &mut self,
        ty: &TSType<'_>,
    ) -> Option<Result<(String, smelt_hir::TypeId), SmeltError>> {
        let TSType::TSTypePredicate(predicate) = ty else {
            return None;
        };
        if predicate.asserts {
            return None;
        }
        let oxc::ast::ast::TSTypePredicateName::Identifier(parameter) = &predicate.parameter_name
        else {
            return Some(Err(SmeltError::unsupported(
                self.span(predicate.span.start, predicate.span.end),
                "predicate functions on `this` are not lowered yet",
            )));
        };
        let Some(annotation) = &predicate.type_annotation else {
            return Some(Err(SmeltError::unsupported(
                self.span(predicate.span.start, predicate.span.end),
                "predicate functions must use `value is T`",
            )));
        };
        Some(
            self.ts_type_to_hir(&annotation.type_annotation)
                .map(|target| (parameter.name.to_string(), self.narrowing_target(target))),
        )
    }

    /// A predicate's or assertion's target as the type it narrows to. A
    /// narrowing names a view of the value it tests, never a conversion of
    /// it, so an `Iterable<T>` target (`value is Iterable<unknown>`) is read as
    /// the array view `T[]` (`iterable_member_as_array`): the lazy thunk an
    /// `Iterable<T>` slot builds is no representation a tested value already
    /// has, while reading a narrowed erased value as an array iterates it
    /// through the same erased protocol.
    fn narrowing_target(&mut self, target: smelt_hir::TypeId) -> smelt_hir::TypeId {
        match self.ctx.krate.types.get(target).cloned() {
            Some(Type::Optional(inner, absence)) => {
                let inner = self.iterable_member_as_array(inner);
                self.ctx.krate.types.intern(Type::Optional(inner, absence))
            }
            _ => self.iterable_member_as_array(target),
        }
    }

    /// Convert a TypeScript function type node into HIR callable metadata.
    pub(in crate::lowering) fn function_type_to_hir(
        &mut self,
        function: &oxc::ast::ast::TSFunctionType<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        // An explicit `this` parameter in a function *type* is purely type-level:
        // JavaScript drops the bound receiver at call sites, so the runtime signature
        // is just the declared `params`. oxc keeps `this_param` separate from
        // `params.items`, so erasing it here needs no further filtering.
        let _ = &function.this_param;
        if self
            .hoisted_return_signatures
            .contains_key(&function.span.start)
        {
            // Its type parameters are its declaration's
            // (`push_hoisted_return_type_params`).
            return self.callable_parts_to_hir(&function.params, &function.return_type);
        }
        self.callable_type_to_hir(
            function.type_parameters.as_deref(),
            &function.params,
            &function.return_type,
        )
    }

    /// Convert a TypeScript constructor type node into HIR callable metadata.
    ///
    /// A `new (args) => T` constructor type is, at runtime, an ordinary
    /// callable value: JavaScript classes *are* constructor functions, and
    /// `new ctor(args)` invokes that function to produce a `T`. So the honest
    /// lowering is the same `Type::Function` a plain `(args) => T` produces —
    /// its parameters are the constructor parameters and its return type is the
    /// constructed type. This lets a value typed with a constructor type flow
    /// through the existing closure / indirect-call machinery (see the
    /// value-callee path in `new_expr.rs`). The `abstract` marker is purely
    /// type-level (it forbids `new` on the *type-name* itself, not on values of
    /// this callable type) and carries no runtime signature, so it is erased.
    pub(in crate::lowering) fn constructor_type_to_hir(
        &mut self,
        constructor: &oxc::ast::ast::TSConstructorType<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        self.callable_type_to_hir(
            constructor.type_parameters.as_deref(),
            &constructor.params,
            &constructor.return_type,
        )
    }

    /// Lower the shared parts of a callable type annotation (function type or
    /// constructor type) into an HIR [`FunctionType`].
    ///
    /// `TSFunctionType` and `TSConstructorType` differ only in surface spelling
    /// (`(args) => T` vs `new (args) => T`) and a couple of type-level-only
    /// fields (`this_param`, `abstract`) that do not affect the runtime
    /// signature. Both reduce to the same ordinary callable value, so their
    /// parameter/return lowering is factored here to keep the two entry points
    /// in lockstep. A caller-supplied type-parameter scope wraps the lowering so
    /// generic callable types resolve their own parameters.
    ///
    /// A callable TYPE's own type parameters (`<K extends string>(key: K) => K`)
    /// describe a value that is stored and passed as one `Rc<dyn Fn(..)>`, which
    /// cannot be generic, so a constrained one resolves to its constraint — the
    /// rule `push_closure_type_parameter_scope` documents, shared with generic
    /// arrow closures and callable-interface call signatures so the three agree.
    pub(super) fn callable_type_to_hir(
        &mut self,
        type_parameters: Option<&oxc::ast::ast::TSTypeParameterDeclaration<'_>>,
        params: &oxc::ast::ast::FormalParameters<'_>,
        return_type: &oxc::ast::ast::TSTypeAnnotation<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let own = self.push_closure_type_parameter_scope(type_parameters)?;
        let result = self.callable_parts_to_hir(params, return_type);
        self.pop_type_parameter_scope();
        Ok(self.listing_own_params(result?, &own))
    }

    /// Take the type parameters of a generic function type the declaration
    /// returns (`take(n: number): <T>(array: readonly T[]) => T[]`) as the
    /// declaration's own, in its type-parameter scope (the innermost, which
    /// the caller pushed), and return their definitions for the caller to
    /// append to its own; empty when the return is no generic function type.
    ///
    /// The returned closure is one `Rc<dyn Fn ..>`, which cannot be generic,
    /// so read as a callable type its parameters would resolve to their
    /// constraints. TypeScript defers them to where the value is used, and
    /// that use fixes them once per call of the declaration (the checker's
    /// instance there, `TsTypeFacts::consumed_instance_type_id_at`), so they
    /// are the declaration's: a hand port writes
    /// `fn take<T>(n: f64) -> Rc<dyn Fn(&SmeltList<T>) -> SmeltList<T>>`.
    /// Lowering the return annotation afterwards resolves its names in that
    /// scope ([`Self::function_type_to_hir`]).
    pub(in crate::lowering) fn push_hoisted_return_type_params(
        &mut self,
        return_type: Option<&oxc::ast::ast::TSTypeAnnotation<'_>>,
    ) -> Result<Vec<smelt_hir::TypeParamDef>, SmeltError> {
        let Some(annotation) = return_type.map(|annotation| &annotation.type_annotation) else {
            return Ok(Vec::new());
        };
        let TSType::TSFunctionType(function) = annotation else {
            return self.push_hoisted_named_return_type_params(annotation);
        };
        let Some(type_parameters) = function.type_parameters.as_deref() else {
            return Ok(Vec::new());
        };
        let signature = crate::lowering::ty::element_params::FunctionSignature {
            params: &function.params,
            return_type: Some(&function.return_type),
            body: None,
        };
        let hoisted = self.push_function_type_parameter_scope(Some(type_parameters), signature)?;
        self.types.merge_param_scope_into_enclosing();
        self.hoisted_return_signatures
            .insert(function.span.start, None);
        Ok(hoisted)
    }

    /// [`Self::push_hoisted_return_type_params`] for a return that NAMES a
    /// generic function type (`type IdentityFunction = <T>(x: T) => T;`,
    /// `identity(): IdentityFunction`), declared here or in another module.
    ///
    /// The declaration has parameters for those the alias's signature lists, as
    /// `identity<T>(): (x: T) => T` would, in its scope, so a closure it returns
    /// can be instantiated at them; the annotation is the signature at them.
    fn push_hoisted_named_return_type_params(
        &mut self,
        annotation: &TSType<'_>,
    ) -> Result<Vec<smelt_hir::TypeParamDef>, SmeltError> {
        let TSType::TSTypeReference(reference) = annotation else {
            return Ok(Vec::new());
        };
        let oxc::ast::ast::TSTypeName::IdentifierReference(name) = &reference.type_name else {
            return Ok(Vec::new());
        };
        // Read off the alias as declared, without lowering the annotation a
        // second time or interning a name the declaration has not (it lowers
        // the annotation itself, afterwards): a type parameter in scope, and
        // a name never interned, name no alias.
        let spelling = name.name.as_str();
        if reference.type_arguments.is_some()
            || self.types.param_type(spelling).is_some()
            || self
                .ctx
                .krate
                .symbols
                .lookup_rendered(spelling, spelling)
                .is_none()
        {
            return Ok(Vec::new());
        }
        let symbol = self.resolve_type_reference_symbol(name.name.as_str());
        if self.find_interface(symbol).is_some()
            && !self.alias_shadows_interface(symbol, name.name.as_str())
        {
            return Ok(Vec::new());
        }
        let Some(lowered) = self
            .visible_type_alias(symbol, name.name.as_str())
            .filter(|alias| alias.type_params.is_empty())
            .map(|alias| alias.ty)
        else {
            return Ok(Vec::new());
        };
        let Some(Type::Function(signature)) = self.ctx.krate.types.get(lowered).cloned() else {
            return Ok(Vec::new());
        };
        let span = self.span(reference.span.start, reference.span.end);
        let mut hoisted = Vec::new();
        let opened = self.context_in_body(signature, span, &mut hoisted);
        if !hoisted.is_empty() {
            let opened = self.ctx.krate.types.intern(Type::Function(opened));
            self.hoisted_return_signatures
                .insert(reference.span.start, Some(opened));
        }
        Ok(hoisted)
    }

    /// The function type of `params` and `return_type`, in the type-parameter
    /// scope the caller set up.
    fn callable_parts_to_hir(
        &mut self,
        params: &oxc::ast::ast::FormalParameters<'_>,
        return_type: &oxc::ast::ast::TSTypeAnnotation<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let mut lowered_params = Vec::new();
        {
            for param in &params.items {
                let param_ty = param
                    .type_annotation
                    .as_ref()
                    .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                    .transpose()?
                    .ok_or_else(|| {
                        SmeltError::unsupported(
                            self.span(param.span.start, param.span.end),
                            "function type parameters require explicit type annotations",
                        )
                    })?;
                let param_ty = if param.optional {
                    smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, param_ty)
                } else {
                    param_ty
                };
                lowered_params.push(param_ty);
            }
            let rest_index = if let Some(rest) = &params.rest {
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
                            "rest function type parameters require explicit array types",
                        )
                    })?;
                self.push_rest_param_type(&mut lowered_params, rest_ty)?
            } else {
                None
            };
            let return_ty = self.answered_type(&return_type.type_annotation)?;
            let mutable_params =
                self.mutable_params_from_returned_tuple_state(&lowered_params, return_ty);
            let required_params = Some(Self::formal_parameters_required_count(params));
            Ok(self.ctx.krate.types.intern(Type::Function(FunctionType {
                rest: rest_index,
                required_params,
                mutable_params,
                ..FunctionType::new(lowered_params, return_ty)
            })))
        }
    }

    /// The type of what a function answers whose return is annotated `annotation`, where
    /// `returned` gives the expressions its body returns: `return h()` of an `h` that
    /// answers `void` hands on what it answers.
    pub(in crate::lowering) fn body_answer_type(
        &mut self,
        annotation: &TSType<'_>,
        returned: impl FnOnce() -> Vec<(u32, u32)>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        if matches!(annotation, TSType::TSVoidKeyword(_)) && !returned().is_empty() {
            self.answered_type(annotation)
        } else {
            self.ts_type_to_hir(annotation)
        }
    }

    /// The type of what a function type, or a method of an object type, annotated
    /// `annotation` answers. One that answers `void` takes a function that answers
    /// anything, which is what a call gives where the program reads it
    /// (`TsTypeFacts::reads_void_results`).
    pub(in crate::lowering) fn answered_type(
        &mut self,
        annotation: &TSType<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        // Asked of the program, since a library's declarations have no facts of their own.
        if matches!(annotation, TSType::TSVoidKeyword(_))
            && self.ctx.void_answers == VoidAnswers::Read
        {
            return Ok(self.erase(smelt_hir::erasure::ErasureReason::SourceUnknown));
        }
        self.ts_type_to_hir(annotation)
    }

    /// How many of the parameters before a rest a call may not omit: those up
    /// to the last one that is neither optional nor defaulted. A default before
    /// it (`(a = 1, b: string)`) can still only be skipped by an `undefined`.
    pub(in crate::lowering) fn required_parameter_count(
        params: &oxc::ast::ast::FormalParameters<'_>,
    ) -> usize {
        params
            .items
            .iter()
            .rposition(|param| !(param.optional || Self::formal_parameter_has_default(param)))
            .map_or(0, |last| last.saturating_add(1))
    }

    /// Count the leading required parameters of an oxc callable signature.
    ///
    /// Counts the parameters [`Self::required_parameter_count`] does, as concrete
    /// function declarations do, so callable *type* annotations
    /// (`(a: T, b?: U) => V`, aliases, callable fields) preserve the exact
    /// under-application semantics that assignability and call lowering depend
    /// on instead of falling back to `params.len()`.
    ///
    /// A rest parameter annotated with a literal tuple (`...args: [A, B?]`)
    /// is lowered to one fixed parameter per element (`lowering::tuple_rest`),
    /// and TypeScript requires its leading non-optional elements just like
    /// plain parameters: `(...h: [A, B]) => R` takes exactly two arguments.
    /// Those elements count when every parameter before the rest is required.
    pub(in crate::lowering) fn formal_parameters_required_count(
        params: &oxc::ast::ast::FormalParameters<'_>,
    ) -> usize {
        let required = Self::required_parameter_count(params);
        if required < params.items.len() {
            return required;
        }
        required.saturating_add(params.rest.as_ref().map_or(0, |rest| {
            Self::tuple_rest_leading_required(rest.type_annotation.as_deref())
        }))
    }

    /// The leading required elements of a fixed-width literal tuple rest
    /// annotation: those before its first optional element (`B?`, `b?: B`).
    /// Zero for any other annotation, including a tuple with a variadic
    /// element (`[A, ...B[]]`), whose rest parameter stays a list.
    fn tuple_rest_leading_required(
        annotation: Option<&oxc::ast::ast::TSTypeAnnotation<'_>>,
    ) -> usize {
        use oxc::ast::ast::{TSTupleElement, TSType};
        let Some(TSType::TSTupleType(tuple)) =
            annotation.map(|annotation| &annotation.type_annotation)
        else {
            return 0;
        };
        let variadic = |element: &TSTupleElement<'_>| match element {
            TSTupleElement::TSRestType(_) => true,
            TSTupleElement::TSNamedTupleMember(member) => {
                matches!(member.element_type, TSTupleElement::TSRestType(_))
            }
            _ => false,
        };
        if tuple.element_types.iter().any(variadic) {
            return 0;
        }
        tuple
            .element_types
            .iter()
            .take_while(|element| match element {
                TSTupleElement::TSOptionalType(_) => false,
                TSTupleElement::TSNamedTupleMember(member) => !member.optional,
                _ => true,
            })
            .count()
    }

    /// JavaScript `Function.prototype.length` of a function defined with
    /// these formal parameters.
    ///
    /// Rule (ECMA-262 `FunctionLength`/`ExpectedArgumentCount`): the count of
    /// formal parameters before the first one with an initializer (`b = 2`);
    /// the rest parameter is never counted (oxc keeps it outside `items`). A
    /// TypeScript optional parameter without an initializer (`b?: T`) is an
    /// ordinary formal parameter at runtime, so it is counted, unlike in
    /// [`Self::formal_parameters_required_count`], which answers how many
    /// arguments a call may not omit. Requirement: `f.length` of the emitted
    /// value equals Node's for every function, method and constructor
    /// declared with these parameters; the static call arity is unaffected.
    pub(in crate::lowering) fn formal_parameters_function_length(
        params: &oxc::ast::ast::FormalParameters<'_>,
    ) -> usize {
        params
            .items
            .iter()
            .position(Self::formal_parameter_has_default)
            .unwrap_or(params.items.len())
    }
}
