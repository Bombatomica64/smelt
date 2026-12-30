//! Named function-declaration lowering: signatures, overloads, assertion and
//! type-predicate returns, parameter types and defaults, and function bodies.
//!
//! Function expressions, inferred result types and classes are sibling
//! modules of `decls`.

use crate::SmeltError;
use crate::declared_types::is_lib_file;
use crate::lowering::param_prelude::BoundParam;
use crate::lowering::state::fn_ctx::BodyKind;
use crate::lowering::state::local_scope::ScopeGroups;
use crate::lowering::{AssertionNarrowing, ModuleBuilder, RestParam};
use oxc::ast::ast::{BindingPattern, Expression, Statement};
use oxc::span::GetSpan;
use smelt_hir::{
    Body, ErasureReason, Function, FunctionOwner, FunctionType, Item, LocalDecl, Param, Type,
};
use smelt_ts_model::TsTypeKind;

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
    pub(in crate::lowering) fn method_signature_function_type(
        &mut self,
        method: &oxc::ast::ast::MethodDefinition<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        self.with_method_type_parameter_scope(
            method.value.type_parameters.as_deref(),
            |this, own| {
                let ty = this.method_signature_function_type_in_scope(method)?;
                Ok(this.listing_own_params(ty, &own))
            },
        )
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
        let arguments_list = self.arguments_list_type(&method.value);
        let mut params: Vec<_> = arguments_list.into_iter().collect();
        let declared = if arguments_list.is_some() {
            &[][..]
        } else {
            &method.value.params.items[..]
        };
        for param in declared {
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
        let required_params = Self::required_parameter_count(&method.value.params);
        // The rest parameter is the LAST entry of `params`, at index
        // `items.len()`, as in every other function type.
        let rest = match method.value.params.rest.as_ref() {
            _ if arguments_list.is_some() => Some(0),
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
            rest,
            required_params: Some(required_params),
            is_async: method.value.r#async,
            ..FunctionType::new(params, return_ty)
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
        // `const fact = function self(n) { .. self(n - 1) .. }`: the name the
        // function gives itself names the same item, inside its body only.
        let own_name = function
            .id
            .as_ref()
            .map(|id| id.name.as_str())
            .filter(|own| {
                *own != name_text && self.function_expression_is_self_recursive(function, own)
            });
        let reserved = self.scope.function_item(name_text).or_else(|| {
            own_name.map(|_| self.reserve_self_recursive_function_slot(name_text, function, None))
        });
        let shadowed = own_name
            .zip(reserved)
            .map(|(own, item)| (own, self.items.insert(own.to_owned(), item)));
        let recorded = self.ctx.krate.erasures.len();
        let outer = self.instance_wants.replace(Vec::new());
        let lowered = self.lower_function_declaration(function, name_text, None);
        let wants = std::mem::replace(&mut self.instance_wants, outer).unwrap_or_default();
        self.unsettled_calls = (wants, recorded..self.ctx.krate.erasures.len());
        if let Some((own, previous)) = shadowed {
            if let Some(item) = previous {
                self.items.insert(own.to_owned(), item);
            } else {
                self.items.remove(own);
            }
        }
        let LoweredDeclaration {
            function: function_item,
            rest,
            assertion_return,
            predicate_return,
        } = lowered?;
        let item = if let Some(item) = reserved {
            let index = usize::try_from(item.0).unwrap_or(usize::MAX);
            if let Some(slot) = self.ctx.krate.items.get_mut(index) {
                *slot = Item::Function(function_item);
            }
            item
        } else {
            self.declare_item(name_text, Item::Function(function_item))
        };
        self.items.insert(name_text.to_owned(), item);
        // `const f = function named() {}`: `f.name` is `"named"`.
        if function.is_expression()
            && let Some(id) = &function.id
        {
            let own = self.intern_source_name(id.name.as_str());
            self.ctx.krate.function_js_names.push((item, own));
        }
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
            self.lower_overload_bodies(function, name_text, (item, &implementation));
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
    /// parameters, and the return the overload's declared return. One that
    /// keeps the declared arity leaves the parameters as they are written.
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
        // The signature that says what the parameters are.
        let shaped = overload.filter(|overload| !overload.keeps_arity);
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

                let mut bound_params = Vec::new();
                // A `function` that reads its own `arguments` is variadic: the object is the
                // ACTUAL argument list, which a declared-arity signature cannot carry (see
                // `lowering::arguments_forwarding`). Replace the parameter list with one rest
                // list and re-bind each declared name from it. Every other function keeps its
                // declared parameters untouched.
                let mut arguments_forwarding = this.arguments_forwarding_params(
                    function,
                    &mut body,
                    &mut |builder, index, param| {
                        let (ty, default) = builder.function_parameter_abi(param)?;
                        Ok((builder.overload_omitted_param_type(name_text, index, param, ty), default))
                    },
                )?;
                if let Some(forwarding) = &mut arguments_forwarding {
                    params.push(forwarding.param.clone());
                    for (source, local) in std::mem::take(&mut forwarding.bound) {
                        this.scope.bind(source, local);
                    }
                    bound_params.append(&mut forwarding.preludes);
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
                    let omitted = shaped.is_some_and(|own| index >= own.params.len());
                    let (ty, default_initializer) = if let Some(&ty) =
                        shaped.and_then(|own| own.params.get(index))
                    {
                        // The original takes an absent value where its body
                        // asks for one or a call passes one, and so does this.
                        let ty = this.presence_widened_param_type(param, ty);
                        (ty, this.instance_parameter_default(param, ty))
                    } else if omitted {
                        // The calls this body answers leave the parameter out: it
                        // is a local that holds `undefined`.
                        this.omitted_parameter_abi(param)?
                    } else if overload.is_some_and(|overload| overload.given.contains(&index)) {
                        (this.function_parameter_type(param)?, None)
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
                    if omitted {
                        this.bind_omitted_parameter(local, ty, span, &mut body);
                    } else {
                        body.params.push(local);
                    }
                    if this.type_is_known_date_value(ty) {
                        this.scope.mark_date_value(local);
                    }
                    if let Some(source_name) = source_name {
                        this.scope.bind(source_name, local);
                    }
                    bound_params.extend(BoundParam::new(
                        param,
                        default_initializer,
                        (local, ty),
                        (param_name, span),
                    ));
                    if !omitted {
                        params.push(Param {
                            name: param_name,
                            local,
                            ty,
                            span,
                        });
                    }
                }
                let rest = if let Some(forwarding) = &arguments_forwarding {
                    Some(forwarding.rest_at(0))
                } else if let Some(rest) = &function.params.rest {
                    let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument else {
                        return Err(SmeltError::unsupported(
                            this.span(rest.span.start, rest.span.end),
                            "destructured rest parameters need rest binding lowering",
                        ));
                    };
                    let ty = if let Some(own) = shaped {
                        let elements = own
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
                                if shaped.is_some() {
                                    None
                                } else {
                                    crate::lowering::tuple_rest::tuple_rest_required(rest.type_annotation.as_deref())
                                },
                                shaped.map(|own| overload_rest_names(own, function.params.items.len())),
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
                        // A body made for one call has the arguments of that call.
                        if overload.is_some_and(crate::OverloadSignature::supplies_every_param)
                            && let Some(list) = this.scope.lookup(binding.name.as_str())
                        {
                            this.scope.mark_supplied_tuple(list);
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
                let required_params = shaped.map_or_else(
                    || {
                        let given = overload.and_then(|overload| overload.given.last());
                        Self::required_parameter_count(&function.params)
                            .max(given.map_or(0, |last| last.saturating_add(1)))
                    },
                    |overload| overload.params.len(),
                );

                if arguments_forwarding.is_none() {
                    this.bind_arguments_to_rest(&function.params);
                }
                let mut errors = Vec::new();
                if let Err(error) = this.bind_parameters(bound_params, &mut body) {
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

    /// Whether a parameter default is the zero value of the parameter's type.
    ///
    /// An omitted argument already synthesizes the zero value of the type, so
    /// such a parameter keeps its plain (non-`Optional`) ABI. This also
    /// preserves mutable-reference threading for parameters that accumulate
    /// state across recursive calls.
    ///
    /// Both have to match: `""` is the zero value of `string`, but the one of
    /// `string | null` is `null`, the one of a union is its first member's,
    /// and the one of an erased or generic type is `undefined`, an object type
    /// without a declaration of its own included.
    ///
    /// `= 0` is never one: JavaScript applies a default exactly when the
    /// argument is `undefined`, and the `number` carrier spells `undefined` as
    /// the hole (`smelt_number_hole`), not `0`. An omitted argument padded
    /// with `undefined` (a call through a function value) or an explicit
    /// `undefined` would otherwise reach the body as the hole and read as
    /// `NaN`; the ordinary defaulted ABI answers both with the default.
    pub(in crate::lowering) fn initializer_is_type_zero_default(
        &self,
        initializer: &Expression<'_>,
        ty_id: smelt_hir::TypeId,
    ) -> bool {
        let Some(ty) = self.ctx.krate.types.get(ty_id) else {
            return false;
        };
        match initializer {
            Expression::StringLiteral(literal) => {
                literal.value.is_empty() && matches!(ty, Type::String)
            }
            Expression::BooleanLiteral(literal) => !literal.value && matches!(ty, Type::Bool),
            Expression::NullLiteral(_) => matches!(
                ty,
                Type::Optional(_, smelt_hir::Absence::Null) | Type::None(smelt_hir::Absence::Null)
            ),
            Expression::ArrayExpression(array) => {
                array.elements.is_empty() && matches!(ty, Type::List(_))
            }
            Expression::ObjectExpression(object) => {
                object.properties.is_empty()
                    && match ty {
                        Type::Dict(..) => true,
                        Type::Class { .. } => !self.class_type_erases_to_unknown(ty_id),
                        _ => false,
                    }
            }
            Expression::NewExpression(new_expr) => {
                let Expression::Identifier(callee) = &new_expr.callee else {
                    return false;
                };
                let host = match ty {
                    Type::JsMap(..) | Type::Dict(..) => "Map",
                    Type::Set(_) => "Set",
                    _ => return false,
                };
                new_expr.arguments.is_empty() && self.names_host(callee.name.as_str(), host)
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
        self.unwritten_binding_type(binding.span)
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
        let ty = self.annotated_parameter_type(param)?;
        let widened = self.presence_widened_param_type(param, ty);
        Ok(self.omittable_parameter_type(param, widened))
    }

    /// The type of the field a parameter property declares: the parameter's as
    /// its annotation says, whatever wider value the constructor accepts.
    pub(in crate::lowering) fn parameter_property_type(
        &mut self,
        param: &oxc::ast::ast::FormalParameter<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let ty = self.annotated_parameter_type(param)?;
        Ok(self.omittable_parameter_type(param, ty))
    }

    /// `ty`, admitting `undefined` when `param` is optional.
    fn omittable_parameter_type(
        &mut self,
        param: &oxc::ast::ast::FormalParameter<'_>,
        ty: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        if param.optional {
            smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, ty)
        } else {
            ty
        }
    }

    /// The type `param`'s annotation, default or context gives it.
    fn annotated_parameter_type(
        &mut self,
        param: &oxc::ast::ast::FormalParameter<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let ty = if let Some(annotation) = &param.type_annotation {
            self.ts_type_to_hir(&annotation.type_annotation)?
        } else if let Some(initializer) = &param.initializer {
            // A default can read a name an earlier pattern binds (`([p]: T, z =
            // p)`), which no signature pass has bound yet.
            self.declared_initializer_type(initializer, param.pattern.span())?
        } else if let Some(contextual) = self.contextual_parameter_type(param) {
            contextual
        } else {
            return Err(SmeltError::unsupported(
                self.span(param.span.start, param.span.end),
                "function parameters must have explicit type annotations or default initializers",
            ));
        };
        Ok(ty)
    }

    /// The type a parameter annotated `ty` takes: what the function really
    /// accepts, where that is wider than the annotation.
    ///
    /// A parameter of a function in an `as any` object accepts any value
    /// (`unchecked_params`, the erased type). A parameter annotated as a
    /// record is `Option` when the body tests the parameter for presence (`presence_tested_locals`): such a function
    /// accepts an absent value whatever its annotation says (`if (!obj) return
    /// {}`), and a record has no way to hold one. So is one an `any` value
    /// reaches (`TsTypeFacts::unchecked_absences`), and a union of typed arms
    /// there, with an option for each absent value that can
    /// arrive: where both can, they are held apart, because the error a use
    /// throws names the one found. A use of the parameter as an object where no
    /// test covers it throws on an absent one.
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
        // Where the parameter's name or pattern is, and what its local is
        // declared at (`received_param_name`).
        let (binding, declaration) = match &param.pattern {
            BindingPattern::BindingIdentifier(binding) => (binding.span, binding.span),
            BindingPattern::ObjectPattern(pattern) => (pattern.span, param.span),
            _ => return ty,
        };
        let unchecked = self
            .ts_facts
            .map_or_default(|facts| facts.unchecked_absences(&self.path, binding.start));
        if unchecked.is_empty() && !self.presence_tests.widened.contains_key(&binding.start) {
            return ty;
        }
        // A union keeps to the absences that arrive: a test of its presence
        // says less than one of a record, since `A | string` is falsy at `""`.
        if self.is_record_parameter(param, ty)
            || !unchecked.is_empty() && self.is_typed_union_parameter(param, ty)
        {
            let declaration = self.span(declaration.start, declaration.end);
            self.note_absent_local(declaration);
            let types = &mut self.ctx.krate.types;
            let (present, undefined, null) = smelt_hir::type_normalize::peel_optional(types, ty);
            smelt_hir::type_normalize::rebuild_optional(
                types,
                present,
                undefined || unchecked.undefined || unchecked.is_empty(),
                null || unchecked.null,
            )
        } else {
            ty
        }
    }

    /// Whether `param`, annotated `ty`, takes a record:
    /// a class or interface of the program, an object type or a dictionary.
    ///
    /// A type imported with `import type` orders no modules, so the item of `ty`
    /// may not be lowered yet; the checker answers for that one. (The name of an
    /// alias that already admits `null` is no record.)
    fn is_record_parameter(
        &self,
        param: &oxc::ast::ast::FormalParameter<'_>,
        ty: smelt_hir::TypeId,
    ) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Class { name, .. }) => {
                self.is_lowered_record(*name)
                    || self
                        .annotated_type(param)
                        .is_some_and(|fact| is_program_record(&fact.kind))
            }
            Some(Type::Dict(..)) => true,
            _ => false,
        }
    }

    /// Whether `param`, annotated `ty`, takes a union whose every arm is typed
    /// (`A | B`, `string | number[]`), with or without an absence of its own.
    ///
    /// DYNAMIC BOUNDARY: a union with an arm that is not (`unknown`, a type
    /// parameter, a callback over one) is stored erased, and an erased value
    /// holds `null` and `undefined` as they are: it needs no option. An instance
    /// of a function whose union has a type parameter takes what the function
    /// does, so its union, though typed, needs none either.
    fn is_typed_union_parameter(
        &self,
        param: &oxc::ast::ast::FormalParameter<'_>,
        ty: smelt_hir::TypeId,
    ) -> bool {
        let (present, ..) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        let Some(Type::Union(arms)) = self.ctx.krate.types.get(present) else {
            return false;
        };
        let is_record = |arm: smelt_hir::TypeId| match self.ctx.krate.types.get(arm) {
            Some(Type::Class { name, .. }) => {
                self.is_lowered_record(*name) || self.annotation_names_record(param, *name)
            }
            Some(Type::Dict(..)) => true,
            _ => false,
        };
        arms.iter().all(|arm| self.is_typed_arm(*arm, &is_record))
            && !self.annotates_type_parameter(param)
    }

    /// Whether a value of type `ty`, an arm of a union or a part of one, is
    /// stored as its own type; `is_record` answers for a class.
    fn is_typed_arm(
        &self,
        ty: smelt_hir::TypeId,
        is_record: &dyn Fn(smelt_hir::TypeId) -> bool,
    ) -> bool {
        match self.ctx.krate.types.get(ty) {
            None
            | Some(
                Type::Unknown
                | Type::TypeParam { .. }
                | Type::IndexedAccess { .. }
                | Type::Never
                | Type::None(_)
                | Type::Optional(..),
            ) => false,
            Some(Type::Class { name, .. }) => {
                is_record(ty)
                    || self
                        .ctx
                        .krate
                        .symbols
                        .get(*name)
                        .and_then(smelt_stdlib::typescript_stdlib_class)
                        .is_some_and(smelt_stdlib::StdlibClass::has_concrete_runtime_type)
            }
            Some(kind) => kind
                .children()
                .all(|part| self.is_typed_arm(part, is_record)),
        }
    }

    /// Whether the class or interface `name` of the program is lowered already.
    fn is_lowered_record(&self, name: smelt_hir::Symbol) -> bool {
        self.find_interface(name).is_some() || self.class_by_symbol(name).is_some()
    }

    /// Whether the union `param` is annotated as names the record `name`, by
    /// its own name or an alias.
    fn annotation_names_record(
        &self,
        param: &oxc::ast::ast::FormalParameter<'_>,
        name: smelt_hir::Symbol,
    ) -> bool {
        let (Some(facts), Some(name)) = (self.ts_facts, self.ctx.krate.symbols.get(name)) else {
            return false;
        };
        let Some(TsTypeKind::Union { members, .. }) =
            self.annotated_type(param).map(|fact| &fact.kind)
        else {
            return false;
        };
        members
            .iter()
            .filter_map(|member| facts.types.get(*member))
            .any(|member| {
                let named = match (&member.alias, &member.kind) {
                    (Some(alias), _) => alias.symbol.name == name,
                    (None, TsTypeKind::Named { symbol, .. }) => symbol.name == name,
                    _ => false,
                };
                named && is_program_record(&member.kind)
            })
    }

    /// The checker's type of `param`'s annotation.
    fn annotated_type(
        &self,
        param: &oxc::ast::ast::FormalParameter<'_>,
    ) -> Option<&smelt_ts_model::TsType> {
        let node = param.type_annotation.as_ref()?.type_annotation.span();
        self.ts_facts?
            .type_node_at(&self.path, node.start, node.end)
    }

    /// Whether the union `param` is annotated with has an arm that names a type
    /// parameter.
    fn annotates_type_parameter(&self, param: &oxc::ast::ast::FormalParameter<'_>) -> bool {
        let (Some(facts), Some(annotated)) = (self.ts_facts, self.annotated_type(param)) else {
            return false;
        };
        let TsTypeKind::Union { members, .. } = &annotated.kind else {
            return false;
        };
        members.iter().any(|arm| {
            matches!(
                facts.types.get(*arm).map(|ty| &ty.kind),
                Some(TsTypeKind::TypeParameter { .. })
            )
        })
    }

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
        // Only `undefined` (an omitted argument included) takes the default;
        // `null` is a value. So the ABI admits `undefined` on top of what the
        // annotation admits: `x: T | null = d` is `Option<Option<T>>`, whose
        // outer `None` alone runs the default.
        Ok(self.defaulted_parameter_abi(param, ty))
    }

    /// The default a body lowered for calls that pass `param` at type `ty`
    /// applies: none where those calls never pass `undefined`.
    fn instance_parameter_default<'src>(
        &self,
        param: &'src oxc::ast::ast::FormalParameter<'src>,
        ty: smelt_hir::TypeId,
    ) -> Option<&'src Expression<'src>> {
        let (_, admits_undefined, _) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        self.parameter_default(param, ty)
            .filter(|_| admits_undefined || self.holds_undefined(ty))
    }

    /// The type and default of `param` in a body whose calls leave it out.
    fn omitted_parameter_abi<'src>(
        &mut self,
        param: &'src oxc::ast::ast::FormalParameter<'src>,
    ) -> Result<(smelt_hir::TypeId, Option<&'src Expression<'src>>), SmeltError> {
        let ty = self.function_parameter_type(param)?;
        let ty = smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, ty);
        Ok((ty, self.parameter_default(param, ty)))
    }

    /// `let local = undefined;`, for a parameter no call passes.
    fn bind_omitted_parameter(
        &self,
        local: smelt_hir::LocalId,
        ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) {
        let undefined = body.push_expr(smelt_hir::Expr {
            kind: smelt_hir::ExprKind::Literal(smelt_hir::Literal::Undefined),
            ty,
            span,
        });
        let pat = body.push_pattern(smelt_hir::Pattern::Binding(local));
        self.push_stmt_to_sink(
            body,
            smelt_hir::Stmt::Let {
                pat,
                ty,
                value: Some(undefined),
            },
        );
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

/// Whether a type the checker describes as `kind` is a record of the program:
/// an object type, or a class or interface no lib file declares.
fn is_program_record(kind: &TsTypeKind) -> bool {
    match kind {
        TsTypeKind::Named { symbol, .. } => symbol
            .declaration
            .as_ref()
            .is_some_and(|declaration| !is_lib_file(&declaration.file)),
        TsTypeKind::Object(_) => true,
        _ => false,
    }
}
