//! Named function-declaration lowering: signatures, overloads, assertion and
//! type-predicate returns, parameter types and defaults, and function bodies.
//!
//! Function expressions, inferred result types and classes are sibling
//! modules of `decls`.

use crate::SmeltError;
use crate::lowering::state::fn_ctx::BodyKind;
use crate::lowering::state::local_scope::ScopeGroups;
use crate::lowering::{AssertionNarrowing, ModuleBuilder, RestParam};
use oxc::ast::ast::{BindingPattern, Expression, Statement};
use oxc::span::GetSpan;
use smelt_hir::{
    Body, ErasureReason, Expr, ExprKind, Function, FunctionOwner, FunctionType, Item, LocalDecl,
    Param, Pattern, Span, Stmt, Type,
};

/// A function declaration lowered by
/// [`ModuleBuilder::lower_function_declaration`], before it is registered.
pub(in crate::lowering) struct LoweredDeclaration {
    /// The lowered function item.
    pub(in crate::lowering) function: Function,
    /// Its rest parameter, when it keeps one.
    pub(in crate::lowering) rest: Option<RestParam>,
    /// An `asserts x is T` return: the parameter name and the asserted type.
    pub(in crate::lowering) assertion_return: Option<(String, Option<smelt_hir::TypeId>)>,
    /// An `x is T` predicate return: the parameter name and the narrowed type.
    pub(in crate::lowering) predicate_return: Option<(String, smelt_hir::TypeId)>,
}

impl ModuleBuilder<'_> {
    /// Build the HIR function type describing a method's own signature.
    ///
    /// Used when a reassigned method is carried as a function-typed field (see
    /// [`methods_assigned_on_this`]): the field's declared type has to be the
    /// signature the method itself declares, so a call through the field keeps
    /// the parameter and return types the source wrote rather than widening to
    /// the runtime carrier. Parameters and the return follow the same
    /// annotation, checker-inferred return, or `Unknown` rules as an abstract
    /// method signature.
    ///
    /// The method's own type parameters are in scope only while its signature
    /// lowers, so that a later item of the module does not resolve a same-named
    /// type to the method's parameter.
    pub(super) fn method_signature_function_type(
        &mut self,
        method: &oxc::ast::ast::MethodDefinition<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        self.with_method_type_parameter_scope(method.value.type_parameters.as_deref(), |this, _| {
            this.method_signature_function_type_in_scope(method)
        })
    }

    /// [`Self::method_signature_function_type`] with the method's type
    /// parameters already in scope.
    fn method_signature_function_type_in_scope(
        &mut self,
        method: &oxc::ast::ast::MethodDefinition<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let return_ty = method
            .value
            .return_type
            .as_ref()
            .map(|annotation| {
                self.ts_type_to_hir(&annotation.type_annotation)
                    .map(|annotated| {
                        self.open_step_return_type(
                            &method.value,
                            &annotation.type_annotation,
                            annotated,
                        )
                    })
            })
            .transpose()?
            .or_else(|| self.checker_method_return_type(method))
            .unwrap_or_else(|| {
                let unknown = self.erase(ErasureReason::MissingAnnotation);
                if method.value.r#async {
                    self.ctx.krate.types.intern(Type::Future(unknown))
                } else {
                    unknown
                }
            });
        let mut params = Vec::new();
        for param in &method.value.params.items {
            let ty = param
                .type_annotation
                .as_ref()
                .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                .transpose()?
                .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation));
            params.push(ty);
        }
        // `Function.length` counts the leading parameters before the first
        // optional or defaulted one, the same rule named-function lowering uses.
        let required_params = method
            .value
            .params
            .items
            .iter()
            .position(|param| param.optional || Self::formal_parameter_has_default(param))
            .unwrap_or(method.value.params.items.len());
        // The rest parameter is the LAST entry of `params`, at index
        // `items.len()`, as in every other function type.
        let rest = match method.value.params.rest.as_ref() {
            Some(rest) => {
                let declared = rest
                    .type_annotation
                    .as_ref()
                    .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                    .transpose()?
                    .unwrap_or_else(|| {
                        let item = self.erase(ErasureReason::MissingAnnotation);
                        self.ctx.krate.types.intern(Type::List(item))
                    });
                self.push_rest_param_type(&mut params, declared)?
            }
            None => None,
        };
        Ok(self.ctx.krate.types.intern(Type::Function(FunctionType {
            params,
            rest,
            required_params: Some(required_params),
            mutable_params: Vec::new(),
            return_ty,
            is_async: method.value.r#async,
            may_throw: false,
        })))
    }

    /// Lower a TypeScript function declaration into a HIR function item.
    pub(in crate::lowering) fn function_declaration(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        let id = function.id.as_ref().ok_or_else(|| {
            SmeltError::unsupported(
                self.span(function.span.start, function.span.end),
                "anonymous function declarations are not lowered yet",
            )
        })?;
        self.function_declaration_named(function, id.name.as_str())
    }

    /// Lower a TypeScript `Function` AST node into a HIR function item under an
    /// externally supplied name.
    ///
    /// A `function` *declaration* carries its own identifier, but an exported
    /// `const stub = function () { ... }` binds an otherwise-anonymous
    /// `FunctionExpression` to the const's name. Both forms are semantically a
    /// named module function, so they share this body; the only difference is
    /// where the name comes from.
    pub(in crate::lowering) fn function_declaration_named(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        let LoweredDeclaration {
            function: function_item,
            rest,
            assertion_return,
            predicate_return,
        } = self.lower_function_declaration(function, name_text, None)?;
        let item = if let Some(item) = self.scope.function_item(name_text) {
            let index = usize::try_from(item.0).unwrap_or(usize::MAX);
            if let Some(slot) = self.ctx.krate.items.get_mut(index) {
                *slot = Item::Function(function_item);
            }
            item
        } else {
            self.declare_item(name_text, Item::Function(function_item))
        };
        self.items.insert(name_text.to_owned(), item);
        if let Some(rest) = rest {
            self.functions.set_rest(name_text.to_owned(), rest);
            self.publish_export(|ctx| &mut ctx.function_rests, name_text.to_owned(), rest);
        }
        if let Some((parameter_name, Some(target))) = assertion_return
            && let Some(param_index) = function.params.items.iter().position(|param| {
                matches!(
                    &param.pattern,
                    BindingPattern::BindingIdentifier(binding)
                        if binding.name.as_str() == parameter_name
                )
            })
        {
            self.functions.set_assertion(
                name_text.to_owned(),
                AssertionNarrowing {
                    param_index,
                    target,
                },
            );
        }
        if let Some((parameter_name, target)) = predicate_return
            && let Some(param_index) = function.params.items.iter().position(|param| {
                matches!(
                    &param.pattern,
                    BindingPattern::BindingIdentifier(binding)
                        if binding.name.as_str() == parameter_name
                )
            })
        {
            self.functions.set_predicate(
                name_text.to_owned(),
                AssertionNarrowing {
                    param_index,
                    target,
                },
            );
        }
        // A plain (non-async, non-generator) `function` is a JavaScript
        // constructor: its value owns a `prototype`.
        if !function.r#async && !function.generator {
            self.ctx.krate.constructible_functions.push(item);
        }
        if let Item::Function(implementation) = self.item_ref(item).clone() {
            self.lower_overload_bodies(function, name_text, &implementation);
        }
        Ok(item)
    }

    /// Lower a function declaration's signature and body into a HIR function,
    /// without registering it.
    ///
    /// `overload` is `None` for the declaration itself. For one of its overload
    /// signatures it lowers the implementation AT that overload
    /// (`decls/overload_bodies.rs`): each parameter takes the overload's type
    /// at its position, a rest parameter the tuple of the overload's remaining
    /// parameters, and the return the overload's declared return.
    pub(in crate::lowering) fn lower_function_declaration(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
        overload: Option<&crate::OverloadSignature>,
    ) -> Result<LoweredDeclaration, SmeltError> {
        let Some(function_body) = &function.body else {
            return Err(SmeltError::unsupported(
                self.span(function.span.start, function.span.end),
                "declare functions are not lowered yet",
            ));
        };
        let name = self.intern_source_name(name_text);
        // Retain the declared type parameters so a generic free function such as
        // `function identity<T>(x: T): T` lowers to real Rust generics instead
        // of erasing `T` to `SmeltUnknown`. The scope is popped on every exit
        // path of the signature and body lowering; the lowered `TypeParamDef`s
        // survive on the item.
        let (mut type_params, assertion_return, predicate_return, declared_return_ty, lowered) = self
            .with_function_type_parameter_scope(function.type_parameters.as_deref().filter(|_| overload.is_none()), crate::lowering::ty::element_params::FunctionSignature::of_function(function), |this, mut type_params| {
            if overload.is_none() {
                type_params.extend(this.push_hoisted_return_type_params(function.return_type.as_deref())?);
            }
            let shadowed = this.bind_parameter_predicates(&function.params);
            let result = (|| {
            let assertion_return = match function
                .return_type
                .as_ref()
                .filter(|_| overload.is_none())
                .and_then(|annotation| this.assertion_return_type(&annotation.type_annotation))
                .transpose()
            {
                Ok(value) => value,
                Err(error) => {
                    return Err(error);
                }
            };
            let predicate_return = match function
                .return_type
                .as_ref()
                .filter(|_| overload.is_none())
                .and_then(|annotation| this.predicate_return_type(&annotation.type_annotation))
                .transpose()
            {
                Ok(value) => value,
                Err(error) => {
                    return Err(error);
                }
            };
            let declared_return_ty = if let Some(overload) = overload {
                Some(overload.return_ty)
            } else if assertion_return.is_some() {
                Some(this.ctx.krate.types.intern(Type::UNDEFINED))
            } else {
                match this.function_return_type_annotation_or_overload(function, name_text) {
                    Ok(value) => value.or_else(|| this.body_return_type(function, name_text)),
                    Err(error) => {
                        return Err(error);
                    }
                }
            };
            if function.r#async
                && !function.generator
                && declared_return_ty.is_some()
                && !matches!(
                    declared_return_ty.and_then(|ty| this.ctx.krate.types.get(ty)),
                    Some(Type::Future(_))
                )
            {
                return Err(SmeltError::unsupported(
                    this.span(function.span.start, function.span.end),
                    "async functions must declare a Promise<T> return type",
                ));
            }

            let ctx = this.nested_fn_ctx(BodyKind::Function, function.r#async, declared_return_ty);
            let lowered = this.with_nested_body(ctx, ScopeGroups::ALL, |this, _| {
                let mut body = Body::new(
                    None,
                    this.span(function_body.span.start, function_body.span.end),
                );
                body.set_generator(function.generator);
                let mut params = Vec::new();

                let mut destructured_params = Vec::new();
                let mut defaulted_params = Vec::new();
                // A `function` that reads its own `arguments` is variadic: the object is the
                // ACTUAL argument list, which a declared-arity signature cannot carry (see
                // `lowering::arguments_forwarding`). Replace the parameter list with one rest
                // list and re-bind each declared name from it. Every other function keeps its
                // declared parameters untouched.
                let arguments_forwarding = match this.arguments_forwarding_params(function, &mut body) {
                    Ok(forwarding) => forwarding,
                    Err(error) => {
                        return Err(error);
                    }
                };
                if let Some(forwarding) = &arguments_forwarding {
                    params.extend(forwarding.params.iter().cloned());
                    for (name, local) in forwarding.binding_pairs() {
                        this.scope.bind(name, local);
                    }
                }
                for (index, param) in function
                    .params
                    .items
                    .iter()
                    .enumerate()
                    .take(if arguments_forwarding.is_some() {
                        0
                    } else {
                        usize::MAX
                    })
                {
                    // The `Optional<T>` ABI of a defaulted parameter and its body
                    // prelude follow `function_parameter_abi`; see there.
                    let (ty, default_initializer) = if let Some(overload) = overload {
                        let ty = overload.params.get(index).copied().ok_or_else(|| {
                            SmeltError::unsupported(
                                this.span(param.span.start, param.span.end),
                                "an overload body needs a parameter at every implementation position",
                            )
                        })?;
                        (ty, None)
                    } else {
                        let (ty, default_initializer) = this.function_parameter_abi(param)?;
                        (this.overload_omitted_param_type(name_text, index, param, ty), default_initializer)
                    };
                    let (param_name, span, source_name) =
                        if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                            (
                                this.intern_source_name(binding.name.as_str()),
                                this.span(binding.span.start, binding.span.end),
                                Some(binding.name.to_string()),
                            )
                        } else {
                            let synthetic_name = format!("__param{index}");
                            (
                                this.intern_source_name(&synthetic_name),
                                this.span(param.span.start, param.span.end),
                                None,
                            )
                        };
                    // Defaults that equal the type's zero value keep the plain ABI,
                    // which also preserves mutable-reference threading for state
                    // accumulators such as Remeda's
                    // `cloneImplementation(value, refFrom = [], refTo = [])`, where
                    // recursive callees must observe the caller's array.
                    let local = body.push_local(LocalDecl {
                        name: Some(param_name),
                        ty,
                        mutable: false,
                        span,
                    });
                    body.params.push(local);
                    if this.type_is_known_date_value(ty) {
                        this.scope.mark_date_value(local);
                    }
                    if let Some(source_name) = source_name {
                        this.scope.bind(source_name.clone(), local);
                        if let Some(initializer) = default_initializer {
                            defaulted_params.push((local, ty, initializer, param_name, source_name, span));
                        }
                    } else {
                        destructured_params.push((&param.pattern, local, ty));
                    }
                    params.push(Param {
                        name: param_name,
                        local,
                        ty,
                        span,
                    });
                }
                let rest = if let Some(forwarding) = &arguments_forwarding {
                    Some(RestParam {
                        index: forwarding.rest_index,
                        item_ty: forwarding.item_ty,
                    })
                } else if let Some(rest) = &function.params.rest {
                    let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument else {
                        return Err(SmeltError::unsupported(
                            this.span(rest.span.start, rest.span.end),
                            "destructured rest parameters need rest binding lowering",
                        ));
                    };
                    let ty = if let Some(overload) = overload {
                        let elements = overload
                            .params
                            .get(function.params.items.len()..)
                            .unwrap_or_default()
                            .to_vec();
                        Ok(this.ctx.krate.types.intern(Type::Tuple(elements)))
                    } else {
                        rest
                        .type_annotation
                        .as_ref()
                        .map(|annotation| this.ts_type_to_hir(&annotation.type_annotation))
                        .transpose()
                        .and_then(|value| {
                            value.ok_or_else(|| {
                                SmeltError::unsupported(
                                    this.span(rest.span.start, rest.span.end),
                                    "rest function parameters must have explicit array type annotations",
                                )
                            })
                        })
                    };
                    let ty = match ty {
                        Ok(value) => value,
                        Err(error) => {
                            return Err(error);
                        }
                    };
                    // A fixed-width tuple rest is fixed parameters plus a tuple binding
                    // of them (`lowering::tuple_rest`).
                    if let Some(elements) = this.fixed_tuple_rest_elements(ty) {
                        let span = this.span(binding.span.start, binding.span.end);
                        for param in
                            this.bind_named_tuple_rest_params(
                                binding.name.as_str(),
                                ty,
                                &elements,
                                if overload.is_some() {
                                    None
                                } else {
                                    crate::lowering::tuple_rest::tuple_rest_required(rest.type_annotation.as_deref())
                                },
                                overload.map(|overload| overload_rest_names(overload, function.params.items.len())),
                                span,
                                &mut body,
                            )
                        {
                            params.push(Param {
                                name: param.name,
                                local: param.local,
                                ty: param.ty,
                                span,
                            });
                        }
                        None
                    } else {
                    let Ok((ty, item_ty)) = this.rest_param_array_type(ty) else {
                        return Err(SmeltError::unsupported(
                            this.span(rest.span.start, rest.span.end),
                            "rest function parameter type must be an array type",
                        ));
                    };
                    let param_name = this.intern_source_name(binding.name.as_str());
                    let local = body.push_local(LocalDecl {
                        name: Some(param_name),
                        ty,
                        mutable: false,
                        span: this.span(binding.span.start, binding.span.end),
                    });
                    body.params.push(local);
                    this.scope.bind(binding.name.to_string(), local);
                    let index = params.len();
                    params.push(Param {
                        name: param_name,
                        local,
                        ty,
                        span: this.span(binding.span.start, binding.span.end),
                    });
                    Some(RestParam { index, item_ty })
                    }
                } else {
                    None
                };
                let required_params = overload.map_or_else(
                    || {
                        function
                            .params
                            .items
                            .iter()
                            .position(|param| param.optional || Self::formal_parameter_has_default(param))
                            .unwrap_or(function.params.items.len())
                    },
                    |overload| overload.params.len(),
                );

                let mut errors = Vec::new();
                for (pattern, local, ty) in destructured_params {
                    let root = body.root;
                    let value = body.push_expr(Expr {
                        kind: ExprKind::Local(local),
                        ty,
                        span: this.span(pattern.span().start, pattern.span().end),
                    });
                    if let Err(error) =
                        this.binding_declaration(pattern, Some(value), Some(ty), false, &mut body, root)
                    {
                        errors.push(error);
                    }
                }
                if let Err(error) = this.apply_parameter_defaults(defaulted_params, &mut body) {
                    errors.push(error);
                }
                if let Err(error) =
                    this.predeclare_forward_referenced_locals(&function_body.statements, &mut body)
                {
                    errors.push(error);
                }
                if let Err(error) =
                    this.predeclare_local_function_declarations(&function_body.statements, &mut body)
                {
                    errors.push(error);
                }
                let generator_yields = function
                    .generator
                    .then(|| this.initialize_generator_yield_accumulator(function, &mut body));
                this.fn_ctx.generator = generator_yields;
                // With the variadic rewrite the whole argument list is the single rest
                // parameter, so the FIXED arity is zero — that is what tells
                // `arguments_object_expression` to read the list rather than the declared
                // parameters.
                this.fn_ctx.arguments_arity = Some(if arguments_forwarding.is_some() {
                        0
                    } else {
                        function.params.items.len()
                    });
                for statement in crate::lowering::hoisting::hoisted_statements(&function_body.statements) {
                    if Self::is_super_call_statement(statement) {
                        continue;
                    }
                    if let Err(error) = this.statement(statement, &mut body) {
                        errors.push(error);
                    }
                }
                if let Some(accumulator) = generator_yields {
                    Self::push_generator_return(accumulator, function, &mut body);
                }
                if function.r#async {
                    body.finish_async();
                }
                // Any `fn.prop = value` write this body collected must have been rebuilt
                // into a callable-interface struct by now; a leftover is a dropped write.
                this.report_unconsumed_callable_props(&mut errors);
                let rebuilt_params = arguments_forwarding.is_some();
                Ok((body, params, rest, required_params, errors, rebuilt_params))
            });
            Ok((type_params, assertion_return, predicate_return, declared_return_ty, lowered))
            })();
            this.restore_parameter_predicates(shadowed);
            result
        })?;
        let (body, params, rest, required_params, errors, rebuilt_params) = lowered?;

        if let Some(error) = errors.into_iter().next() {
            return Err(error);
        }
        if let Some(overload) = overload {
            type_params.clone_from(&overload.type_params);
        } else {
            let implicit =
                self.implicit_any_type_params(function, &type_params, &params, rebuilt_params);
            type_params.extend(implicit);
        }

        let mut return_ty = if function.generator && declared_return_ty.is_none() {
            self.inferred_generator_type(&body, function.r#async, function)
        } else {
            declared_return_ty
                .or_else(|| self.last_return_type(&body, function.r#async))
                .unwrap_or_else(|| self.ctx.krate.types.intern(Type::UNDEFINED))
        };
        if function.r#async
            && !function.generator
            && !matches!(self.ctx.krate.types.get(return_ty), Some(Type::Future(_)))
        {
            return_ty = self.ctx.krate.types.intern(Type::Future(return_ty));
        }
        if function.generator && declared_return_ty.is_some() {
            return_ty = self.generator_type_with_fallthrough(&body, return_ty);
        }
        let body_id = self.ctx.krate.push_body(body);
        let function_item = Function {
            name,
            span: self.span(function.span.start, function.span.end),
            type_params,
            params,
            rest: rest.map(|rest| rest.index),
            required_params: Some(required_params),
            length: Some(Self::formal_parameters_function_length(&function.params)),
            return_ty,
            is_async: function.r#async,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::Module,
        };
        Ok(LoweredDeclaration {
            function: function_item,
            rest,
            assertion_return,
            predicate_return,
        })
    }

    /// Return whether a TypeScript formal parameter has a default value.
    pub(in crate::lowering) fn formal_parameter_has_default(
        param: &oxc::ast::ast::FormalParameter<'_>,
    ) -> bool {
        param.initializer.is_some() || matches!(param.pattern, BindingPattern::AssignmentPattern(_))
    }

    /// Emit the body prelude that applies declared parameter defaults.
    ///
    /// Each defaulted parameter arrives on the ABI as `Optional<T>` and is
    /// shadowed by a body-scoped `T` local initialized to `param ?? <default>`,
    /// mirroring JavaScript's per-call evaluation of defaults in callee scope.
    /// Later defaults may reference earlier parameters, which by then already
    /// resolve to their applied-default locals.
    ///
    /// Shared by free functions, methods, and constructors so all three agree on
    /// the ABI and on when a default is applied.
    pub(in crate::lowering) fn apply_parameter_defaults<'src>(
        &mut self,
        defaulted_params: Vec<(
            smelt_hir::LocalId,
            smelt_hir::TypeId,
            &'src Expression<'src>,
            smelt_hir::Symbol,
            String,
            Span,
        )>,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let mut first_error = None;
        for (abi_local, abi_ty, initializer, param_name, source_name, span) in defaulted_params {
            let inner_ty = match self.ctx.krate.types.get(abi_ty) {
                Some(Type::Optional(inner, _)) => *inner,
                _ => abi_ty,
            };
            let optional = body.push_expr(Expr {
                kind: ExprKind::Local(abi_local),
                ty: abi_ty,
                span,
            });
            let fallback = match self.expression_with_hint(initializer, body, Some(inner_ty)) {
                Ok(value) => value,
                Err(error) => {
                    first_error = first_error.or(Some(error));
                    continue;
                }
            };
            let value = if matches!(
                smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, abi_ty),
                (_, true, true)
            ) {
                // `x: T | null = d`: `??` would replace a `null` too, so only
                // `undefined` selects the default and `null` passes through.
                self.undefined_default_expr(abi_local, abi_ty, inner_ty, fallback, span, body)
            } else {
                body.push_expr(Expr {
                    kind: ExprKind::OptionalCoalesce { optional, fallback },
                    ty: inner_ty,
                    span,
                })
            };
            let applied = body.push_local(LocalDecl {
                name: Some(param_name),
                ty: inner_ty,
                mutable: true,
                span,
            });
            if self.type_is_known_date_value(inner_ty) {
                self.scope.mark_date_value(applied);
            }
            self.scope.bind(source_name, applied);
            let pat = body.push_pattern(Pattern::Binding(applied));
            let root = body.root;
            body.push_stmt_to_block(
                root,
                Stmt::Let {
                    pat,
                    ty: inner_ty,
                    value: Some(value),
                },
            );
        }
        first_error.map_or(Ok(()), Err)
    }

    /// `param === undefined ? fallback : param`, with the present arm at
    /// `inner_ty` (the parameter's own type, which still admits `null`).
    ///
    /// The default of a parameter whose annotation admits `null` (an ABI of
    /// both absences, `Option<Option<T>>`): JavaScript applies a default for
    /// `undefined` only.
    fn undefined_default_expr(
        &mut self,
        abi_local: smelt_hir::LocalId,
        abi_ty: smelt_hir::TypeId,
        inner_ty: smelt_hir::TypeId,
        fallback: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let read = |target: &mut Body| {
            target.push_expr(Expr {
                kind: ExprKind::Local(abi_local),
                ty: abi_ty,
                span,
            })
        };
        let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let tested = read(body);
        let undefined = body.push_expr(Expr {
            kind: ExprKind::Literal(smelt_hir::Literal::Undefined),
            ty: none_ty,
            span,
        });
        let cond = body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: smelt_hir::BinOp::JsStrictEq,
                lhs: tested,
                rhs: undefined,
            },
            ty: bool_ty,
            span,
        });
        let present = read(body);
        let narrowed = body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: present },
            ty: inner_ty,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr: fallback,
                else_expr: narrowed,
            },
            ty: inner_ty,
            span,
        })
    }

    /// Return whether a parameter default is the type's zero value.
    ///
    /// For such defaults (`= ""`, `= false`, `= []`, `= {}`,
    /// `= new Map()`, `= new Set()`, `= undefined`) omitted call arguments
    /// already synthesize exactly the defaulted value, so the parameter keeps
    /// its plain (non-`Optional`) ABI. This also preserves mutable-reference
    /// threading for parameters that accumulate state across recursive calls.
    ///
    /// `= 0` is not one: JavaScript applies a default exactly when the
    /// argument is `undefined`, and the `number` carrier spells `undefined` as
    /// the hole (`smelt_number_hole`), not `0`. An omitted argument padded
    /// with `undefined` (a call through a function value) or an explicit
    /// `undefined` would otherwise reach the body as the hole and read as
    /// `NaN`; the ordinary defaulted ABI answers both with the default.
    pub(in crate::lowering) fn initializer_is_type_zero_default(
        &self,
        initializer: &Expression<'_>,
    ) -> bool {
        match initializer {
            Expression::StringLiteral(literal) => literal.value.is_empty(),
            Expression::BooleanLiteral(literal) => !literal.value,
            Expression::NullLiteral(_) => true,
            Expression::Identifier(identifier) => identifier.name == "undefined",
            Expression::ArrayExpression(array) => array.elements.is_empty(),
            Expression::ObjectExpression(object) => object.properties.is_empty(),
            Expression::NewExpression(new_expr) => {
                new_expr.arguments.is_empty()
                    && matches!(
                        &new_expr.callee,
                        Expression::Identifier(callee)
                            if self.names_host(callee.name.as_str(), "Map") || self.names_host(callee.name.as_str(), "Set")
                    )
            }
            _ => false,
        }
    }

    /// The checker's type for an unannotated parameter without a default.
    ///
    /// Strict TypeScript accepts one only where the function is contextually
    /// typed: a method that was an arrow-valued field typed by its annotation
    /// (`header: SetHeaders = (name, value) => ..`, see
    /// `crate::own_method_fields`) keeps the parameter types the checker gave
    /// the arrow. `None` without checker facts or for a destructured pattern.
    pub(in crate::lowering) fn contextual_parameter_type(
        &mut self,
        param: &oxc::ast::ast::FormalParameter<'_>,
    ) -> Option<smelt_hir::TypeId> {
        let BindingPattern::BindingIdentifier(binding) = &param.pattern else {
            return None;
        };
        self.checker_binding_type(binding.span.start, binding.span.end)
    }

    /// Resolve the HIR type for a function declaration parameter.
    ///
    /// Explicit TypeScript annotations remain the primary source of parameter
    /// types. For unannotated parameters with default initializers, TypeScript
    /// infers the in-body parameter type from the default expression, so Smelt
    /// mirrors that narrow case without weakening arbitrary untyped functions.
    /// A contextually typed one takes the checker's type
    /// ([`Self::contextual_parameter_type`]).
    pub(in crate::lowering) fn function_parameter_type(
        &mut self,
        param: &oxc::ast::ast::FormalParameter<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let ty = if let Some(annotation) = &param.type_annotation {
            self.ts_type_to_hir(&annotation.type_annotation)?
        } else if let Some(initializer) = &param.initializer {
            self.infer_module_global_initializer_type(initializer)?
        } else if let Some(contextual) = self.contextual_parameter_type(param) {
            contextual
        } else {
            return Err(SmeltError::unsupported(
                self.span(param.span.start, param.span.end),
                "function parameters must have explicit type annotations or default initializers",
            ));
        };
        let widened = self.presence_widened_param_type(param, ty);
        if param.optional {
            Ok(smelt_hir::type_normalize::admit_undefined(
                &mut self.ctx.krate.types,
                widened,
            ))
        } else {
            Ok(widened)
        }
    }

    /// Whether the checker reads `param`'s annotation as an object type with
    /// named properties.
    fn annotation_is_named_object_type(&self, param: &oxc::ast::ast::FormalParameter<'_>) -> bool {
        let (Some(annotation), Some(facts)) = (&param.type_annotation, self.ts_facts) else {
            return false;
        };
        let span = GetSpan::span(&annotation.type_annotation);
        facts
            .type_node_at(&self.path, span.start, span.end)
            .is_some_and(|ty| matches!(&ty.kind, smelt_ts_model::TsTypeKind::Object(object) if !object.properties.is_empty()))
    }

    /// The type a parameter annotated `ty` takes: what the function really
    /// accepts, where that is wider than the annotation.
    ///
    /// A parameter of a function in an `as any` object accepts any value
    /// (`unchecked_params`, the erased type). An annotated record type is
    /// `Option` when the body tests the parameter for presence
    /// (`presence_tested_locals`): such a function accepts an absent value
    /// whatever its annotation says, and a record struct has no way to hold
    /// one.
    pub(in crate::lowering) fn presence_widened_param_type(
        &mut self,
        param: &oxc::ast::ast::FormalParameter<'_>,
        ty: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        // DYNAMIC BOUNDARY: a parameter of a function defined in an object
        // literal cast `as any` (`unchecked_params`). Its callers reach it only
        // through `any`, so TypeScript checks no argument and the parameter
        // receives whatever value JavaScript passes (ts-pattern's
        // `P.string.regex(/re/)` passes a `RegExp` to `str: string`). The
        // annotation binds no caller; the value is the erased one.
        if self.unchecked_params.contains(&param.span.start) {
            let span = self.span(param.span.start, param.span.end);
            return self.erase_at(
                ErasureReason::ExplicitAny,
                span,
                "parameter of a function in an `as any` object",
            );
        }
        let tested = matches!(
            &param.pattern,
            BindingPattern::BindingIdentifier(binding)
                if self.presence_widened_bindings.contains_key(&binding.span.start)
        );
        // A `Dict` here is either a record struct (an object type with named
        // properties, spelled inline or through an alias) or a real `Record`,
        // which holds no fields to miss and keeps its plain ABI. The name of an
        // alias that already admits `null` is not a record item either.
        let record = match self.ctx.krate.types.get(ty) {
            Some(Type::Class { name, .. }) => {
                let item = *name;
                self.find_interface(item).is_some() || self.class_by_symbol(item).is_some()
            }
            Some(Type::Dict(..)) => self.annotation_is_named_object_type(param),
            _ => false,
        };
        if tested && record {
            self.ctx
                .krate
                .types
                .intern(Type::Optional(ty, smelt_hir::Absence::Undefined))
        } else {
            ty
        }
    }

    /// The ABI type of a `function` parameter together with the default
    /// initializer its body prelude must apply, if any.
    ///
    /// This is the one rule every `function` form (top-level item, nested
    /// local declaration, and the hoisting prepass that reserves the nested
    /// declaration's local) shares, so a caller sees the same signature
    /// wherever the callee is declared. A default initializer makes the
    /// parameter optional for callers: the ABI parameter is `Optional<T>` and
    /// [`Self::apply_parameter_defaults`] applies the default in the callee
    /// (JavaScript evaluates defaults per call, in callee scope). A default
    /// that equals the type's zero value keeps the plain ABI, because call
    /// sites already synthesize exactly that value for an omitted argument
    /// (see [`Self::initializer_is_type_zero_default`]). Only an identifier
    /// parameter carries a prelude default; a destructured one is bound by
    /// its own pattern lowering.
    /// The implementation parameter type at `index` of the overloaded
    /// function `name_text`, made optional when some overload omits it.
    ///
    /// `function toCamelCase(options?: Options): (data: string) => string`
    /// next to `function toCamelCase(dataOrOptions: Options | string,
    /// options?: Options)` lets a caller write `toCamelCase()`. JavaScript
    /// then runs the implementation with `dataOrOptions === undefined`, so the
    /// implementation's parameter admits `undefined` even though its own
    /// annotation does not say so (TypeScript only checks callers against the
    /// overloads). Without this the omitted argument was filled with the
    /// parameter type's default (`""`), and the implementation took the
    /// data-first branch. A parameter some overload leaves to a rest list is
    /// not counted: the rest decides its own arity. A parameter with a default
    /// initializer already answers its omission with that default.
    pub(in crate::lowering) fn overload_omitted_param_type(
        &mut self,
        name_text: &str,
        index: usize,
        param: &oxc::ast::ast::FormalParameter<'_>,
        ty: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        // An erased parameter already carries `undefined` in its runtime tag.
        if param.initializer.is_some()
            || matches!(
                self.ctx.krate.types.get(ty),
                Some(Type::Optional(..) | Type::Unknown)
            )
        {
            return ty;
        }
        let omitted = self
            .functions
            .overloads(name_text)
            .is_some_and(|overloads| {
                overloads.iter().any(|overload| {
                    overload.rest.is_none()
                        && overload.required_params.unwrap_or(overload.params.len()) <= index
                })
            });
        if omitted {
            self.ctx
                .krate
                .types
                .intern(Type::Optional(ty, smelt_hir::Absence::Undefined))
        } else {
            ty
        }
    }

    pub(in crate::lowering) fn function_parameter_abi<'src>(
        &mut self,
        param: &'src oxc::ast::ast::FormalParameter<'src>,
    ) -> Result<(smelt_hir::TypeId, Option<&'src Expression<'src>>), SmeltError> {
        let ty = self.function_parameter_type(param)?;
        let default_initializer = matches!(param.pattern, BindingPattern::BindingIdentifier(_))
            .then_some(param.initializer.as_deref())
            .flatten()
            .filter(|initializer| !self.initializer_is_type_zero_default(initializer));
        // Only `undefined` (an omitted argument included) takes the default;
        // `null` is a value. So the ABI admits `undefined` on top of what the
        // annotation admits: `x: T | null = d` is `Option<Option<T>>`, whose
        // outer `None` alone runs the default.
        let (_, admits_undefined, _) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        let ty = if default_initializer.is_some() && !admits_undefined {
            smelt_hir::type_normalize::wrap_optional(
                &mut self.ctx.krate.types,
                ty,
                smelt_hir::Absence::Undefined,
            )
        } else {
            ty
        };
        Ok((ty, default_initializer))
    }

    /// Return whether a constructor statement is a bare `super(...)` call.
    pub(in crate::lowering) fn is_super_call_statement(statement: &Statement<'_>) -> bool {
        let Statement::ExpressionStatement(statement) = statement else {
            return false;
        };
        let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
            return false;
        };
        matches!(call.callee, Expression::Super(_))
    }
}

/// The names of the overload parameters an implementation's rest parameter
/// receives in the body lowered at `overload` (those from `fixed` on).
fn overload_rest_names(overload: &crate::OverloadSignature, fixed: usize) -> &[Option<String>] {
    overload.param_names.get(fixed..).unwrap_or_default()
}
