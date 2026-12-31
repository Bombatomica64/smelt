//! Shared callback helpers: return-type checks, the call forms of `.call` and
//! `.apply`, and what a receiver's type declares as a method.

use crate::RestParam;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::param_prelude::BoundParam;
use crate::lowering::state::fn_ctx::BodyKind;
use crate::lowering::state::local_scope::ScopeGroups;
use crate::lowering::support::source_spelling;
use crate::lowering::{
    BindingPattern, Body, CaptureMode, ClosureCapture, Expr, ExprKind, FunctionType, HashSet,
    InitializerLowering, Literal, LocalDecl, ModuleBuilder, Param, SmeltError, Span, Type,
};
use smelt_hir::ErasureReason;
impl ModuleBuilder<'_> {
    /// Validate the inferred callback return type for an array method.
    pub(in crate::lowering) fn require_callback_ty(
        &self,
        actual: smelt_hir::TypeId,
        expected: smelt_hir::TypeId,
        call: &oxc::ast::ast::CallExpression<'_>,
        context: &'static str,
    ) -> Result<(), SmeltError> {
        if actual == expected {
            Ok(())
        } else {
            Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                format!("{context} callback returns an unsupported type"),
            ))
        }
    }

    /// Whether the class named `name` itself (not its bases) declares
    /// `method` as a method; see [`Self::receiver_declares_method`].
    pub(in crate::lowering) fn class_symbol_declares_method(
        &self,
        name: smelt_hir::Symbol,
        method: smelt_hir::Symbol,
    ) -> bool {
        let item_method = self.class_by_symbol(name).is_some_and(|class| {
            class.methods.iter().any(|item| {
                self.ctx
                    .krate
                    .items
                    .get(usize::try_from(item.0).unwrap_or(usize::MAX))
                    .is_some_and(|item| {
                        matches!(item, smelt_hir::Item::Function(function) if function.name == method)
                    })
            })
        });
        let sidecar_method = source_spelling(&self.ctx.krate, name)
            .and_then(|class_name| self.classes.methods(class_name))
            .is_some_and(|methods| methods.iter().any(|candidate| candidate.name == method));
        // `type_alias_fields` mixes two producers: genuine object-type
        // aliases (structural closure fields) and class method surfaces
        // predeclared by `predeclare_class_method_fields` for barrel
        // cycles. Only the class-backed entries name real methods; an
        // alias-typed receiver (e.g. remeda's `Funnel.flush`) stores a
        // closure field with no class item behind it, so routing it to
        // `ExprKind::Method` makes MIR method resolution fail. A lowered
        // `Item::TypeAlias` with this symbol identifies the alias case.
        let predeclared_method = self.find_type_alias(name).is_none()
            && self
                .types
                .alias_fields(name)
                .and_then(|fields| fields.iter().find(|field| field.name == method))
                .is_some_and(|field| {
                    matches!(self.ctx.krate.types.get(field.ty), Some(Type::Function(_)))
                });
        item_method || sidecar_method || predeclared_method
    }

    /// Return whether every concrete receiver arm declares a source method.
    ///
    /// Callback migration normally treats structural callable fields as
    /// closure calls. A class method—and a method common to every class arm of
    /// a union—must remain `ExprKind::Method` so MIR can dispatch it through the
    /// concrete class or tagged-union representation.
    ///
    /// The ordinary (non-callback) member-call path applies the same rule, so
    /// this is shared rather than duplicated: see
    /// `static_member_is_concrete_class_method`.
    pub(in crate::lowering) fn receiver_declares_method(
        &self,
        receiver_ty: smelt_hir::TypeId,
        method: smelt_hir::Symbol,
    ) -> bool {
        match self.ctx.krate.types.get(receiver_ty) {
            Some(Type::Union(items)) => {
                !items.is_empty()
                    && items
                        .iter()
                        .all(|item| self.receiver_declares_method(*item, method))
            }
            // An inherited method is the receiver's method too: JavaScript
            // finds it on the prototype chain before `Array.prototype` is ever
            // consulted (`class Nums extends Base {}` where `Base` declares
            // `map`), so the walk follows `extends` to the root.
            Some(Type::Class { name, .. }) => {
                let mut current = Some(*name);
                let mut seen = HashSet::new();
                while let Some(class_name) = current
                    && seen.insert(class_name)
                {
                    if self.class_symbol_declares_method(class_name, method) {
                        return true;
                    }
                    current = self.declared_base(class_name).map(|(base, _)| base);
                }
                false
            }
            // A class- or interface-bounded type parameter declares what its
            // bound declares, so the call stays an `ExprKind::Method` that MIR
            // dispatches through the bound. An interface counts only for a METHOD
            // signature with a typed result: a function-valued property is still a
            // callable field, and an erased result would have `member_call` drop the
            // call.
            Some(Type::TypeParam { .. } | Type::Mapped(_)) => {
                let Some(bound) = self.type_param_member_bound(receiver_ty) else {
                    return false;
                };
                if self.receiver_declares_method(bound, method) {
                    return true;
                }
                let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(bound) else {
                    return false;
                };
                self.find_interface(*name).is_some_and(|interface| {
                    interface.methods.iter().any(|signature| {
                        signature.name == method
                            && !matches!(
                                self.ctx.krate.types.get(signature.return_ty),
                                Some(Type::Unknown)
                            )
                    })
                })
            }
            _ => false,
        }
    }

    /// Lower a `Function.prototype.apply` call inside a closure body.
    ///
    /// `fn.apply(thisArg, argsArray)` invokes `fn` with the elements of
    /// `argsArray` as positional arguments. A plain function or closure has no
    /// receiver parameter, so the leading `thisArg` is not passed positionally;
    /// it is installed as the callee's `this` for this one call via `BindThis`
    /// (see [`Self::bind_this_receiver`], which elides the bind for a
    /// null/undefined receiver and for a concrete callable-object callee), and
    /// the trailing array is spread through `ClosureCallSpread`, mirroring the
    /// spread branch of the `call` method lowering. This
    /// generalizes the closure-body method table to the `apply` form the same way
    /// `call` is already supported, without special-casing any particular library
    /// function.
    pub(in crate::lowering) fn callback_apply_method_to_body_expr(
        &mut self,
        receiver: smelt_hir::ExprId,
        receiver_ty: smelt_hir::TypeId,
        args: &[smelt_hir::ExprId],
        ty: smelt_hir::TypeId,
        body: &mut Body,
        span: Span,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // `fn.apply(thisArg, argsArray)` binds `this` from the LEADING operand.
        // The operand is not a positional argument -- a plain function or
        // closure has no receiver parameter -- but it is not nothing either: it
        // is the receiver the callee's `this` resolves to, installed for the
        // duration of this one call by `ExprKind::BindThis`. Dropping it used to
        // be the whole story, which made `func.apply(this, args)` in a wrapper
        // such as es-toolkit's `ary` silently lose the caller's receiver.
        let callee = args.first().copied().map_or(receiver, |this_arg| {
            self.bind_this_receiver(receiver, this_arg, body, span)
        });
        // `fn.apply(thisArg)` (or `fn.apply()`) forwards no positional
        // arguments, so it is an ordinary zero-argument closure call.
        if args.len() <= 1 {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCall {
                    callee,
                    args: Vec::new(),
                },
                ty,
                span,
            }));
        }
        // The trailing operand is the array whose elements become the call
        // arguments; spread it through the packed-argument closure-call ABI.
        let arguments = *args.last().ok_or_else(|| {
            SmeltError::unsupported(span, "callback apply call requires an arguments array")
        })?;
        // A callee that is one argument list (`(...args: A) => R`, Rule A of
        // `docs/design/variadic-callable-generics.md`) takes the array as that
        // list, whole: it is the value the slot holds, not elements of it.
        if let Some(Type::Function(function)) = self.ctx.krate.types.get(receiver_ty).cloned()
            && matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, callee)),
                Some(Type::Function(_))
            )
            && function.rest == Some(0)
            && let [list_param] = function.params.as_slice()
            && self.is_argument_list_param(*list_param)
        {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCall {
                    callee,
                    args: vec![arguments],
                },
                ty,
                span,
            }));
        }
        // A callee that is all rest takes the array as that rest list.
        if let Some(Type::Function(function)) = self.ctx.krate.types.get(receiver_ty).cloned()
            && matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, callee)),
                Some(Type::Function(_))
            )
            && function.params.len() == 1
            && let Some(rest) = self.list_rest_param(&function)
            && rest.index == 0
        {
            let rest_ty = self.ctx.krate.types.intern(Type::List(rest.item_ty));
            let list = self.rest_spread_value_at_span(arguments, rest_ty, span, body);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCall {
                    callee,
                    args: vec![list],
                },
                ty,
                span,
            }));
        }
        // A callee of fixed parameters takes a tuple's elements as its
        // arguments, as `f(...args)` does: how many there are is in the type.
        if let Some(Type::Function(function)) = self.ctx.krate.types.get(receiver_ty).cloned()
            && matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, callee)),
                Some(Type::Function(_))
            )
            && function.rest.is_none()
            && let Some(mut elements) = self.tuple_value_elements(arguments, span, body)
        {
            elements.truncate(function.params.len());
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ClosureCall {
                    callee,
                    args: elements,
                },
                ty,
                span,
            }));
        }
        // A `ClosureCallSpread`'s runtime argument list is a `SmeltList<SmeltUnknown>`,
        // and the emitter resolves `List(Unknown)` out of the type table to render it.
        // Intern it here — at the one site that creates such a call from `apply` — so a
        // program whose only erased value is this argument list still declares the
        // carrier it is about to emit, instead of failing at emit time with
        // "type table does not contain literal operand type Unknown".
        // not a new erasure: names the runtime call-ABI carrier type only.
        let unknown_ty = self.unknown_type(NotNewErasure::ErasedUpstream);
        self.ctx.krate.types.intern(Type::List(unknown_ty));
        Ok(body.push_expr(Expr {
            kind: ExprKind::ClosureCallSpread {
                callee,
                args: arguments,
            },
            ty,
            span,
        }))
    }

    /// Wrap a callable so `receiver` becomes the `this` its body observes.
    ///
    /// The result keeps the callee's own type: binding a receiver does not
    /// change what the value IS, only what `this` resolves to inside one call,
    /// so a typed function stays a typed function and never degrades to
    /// `SmeltUnknown` at the bind.
    pub(in crate::lowering) fn bind_this_receiver(
        &mut self,
        callee: smelt_hir::ExprId,
        receiver: smelt_hir::ExprId,
        body: &mut Body,
        span: Span,
    ) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, callee);
        // Only a value that is CALLED through a function value can carry a
        // receiver: a plain function (`Type::Function`, in either of its two
        // Rust spellings) or a dynamic call surface (`unknown`, a type
        // parameter, a union), or a callable OBJECT, whose call slot is wrapped.
        // A callable OBJECT -- a class or interface type with a call signature,
        // such as es-toolkit's `DebouncedFunction<F>` -- binds through a copy
        // whose call slot installs the receiver (codegen's `bind_this_expr`).
        let callable_object = matches!(self.ctx.krate.types.get(ty), Some(Type::Class { .. }))
            && self.function_member_type(ty).is_some();
        // A function a slot may not hold yet (`static run: F;`) takes the receiver
        // where it is there.
        let maybe_function = matches!(
            self.ctx.krate.types.get(ty),
            Some(&Type::Optional(present, _))
                if matches!(self.ctx.krate.types.get(present), Some(Type::Function(_)))
        );
        if !callable_object
            && !maybe_function
            && !matches!(
                self.ctx.krate.types.get(ty),
                Some(
                    Type::Function(_)
                        | Type::Unknown
                        | Type::TypeParam { .. }
                        | Type::Mapped(_)
                        | Type::Union(_)
                )
            )
        {
            return callee;
        }
        // `fn.apply(null, args)` / `fn.call(undefined, ..)` supply NO receiver.
        // That is what the channel already answers, so there is nothing to
        // install: eliding the bind keeps the callee's own Rust value (and
        // therefore its call ABI) untouched for the single most common `apply`
        // spelling, instead of wrapping it to install a binding that equals the
        // default.
        if matches!(
            body.expr_at(receiver).map(|expr| &expr.kind),
            Some(ExprKind::Literal(Literal::None))
        ) {
            return callee;
        }
        // Forwarding the function's own `this` binds the receiver its frame
        // took, read where it is installed: no value of its own.
        if matches!(
            body.expr_at(receiver).map(|expr| &expr.kind),
            Some(ExprKind::ThisRead)
        ) {
            return body.push_expr(Expr {
                kind: ExprKind::BindOwnThis { callee },
                ty,
                span,
            });
        }
        body.push_expr(Expr {
            kind: ExprKind::BindThis { callee, receiver },
            ty,
            span,
        })
    }

    /// Coerce a callback-body expression to `String` when it is not already one.
    ///
    /// Erased (`unknown`) and type-param receivers reaching string-only methods
    /// (such as `startsWith`/`endsWith`) are routed through a `TypeAssert` to the
    /// string type, mirroring the direct `string_affix_call` coercion.
    pub(in crate::lowering) fn callback_coerce_to_string(
        value: smelt_hir::ExprId,
        string_ty: smelt_hir::TypeId,
        body: &mut Body,
        span: Span,
    ) -> smelt_hir::ExprId {
        if Self::expr_ty(body, value) == string_ty {
            value
        } else {
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value },
                ty: string_ty,
                span,
            })
        }
    }

    /// Lower a function-valued object property into a closure expression.
    ///
    /// Object tables such as date-fns `formatters` use `key: function (...) {}`
    /// entries. Contextual object types provide the function parameter and
    /// return types when the function expression omits annotations.
    pub(in crate::lowering) fn function_expression_value(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        span: oxc::span::Span,
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // Its own type parameters are in scope as an arrow's are, at the types
        // the contextual signature gives them.
        let declared = function.type_parameters.as_deref();
        let mut own = self.push_closure_type_parameter_scope(declared)?;
        let declared_params = own.clone();
        let mut expected_ty = type_hint;
        let contextual = type_hint
            .map(|hint| self.contextual_function_member_type(hint).unwrap_or(hint))
            .and_then(|hint| match self.ctx.krate.types.get(hint) {
                Some(Type::Function(contextual)) => Some(contextual.clone()),
                _ => None,
            });
        let contextual = contextual.map(|context| {
            if context.type_params.is_empty() {
                return context;
            }
            let at = self.span(span.start, span.end);
            let context = self.context_in_body(context, at, &mut own);
            let expected = Type::Function(context.clone());
            expected_ty = Some(self.ctx.krate.types.intern(expected));
            context
        });
        let instantiated = match (declared, contextual) {
            (Some(params), Some(at)) => self.instantiate_closure_type_params_at(
                (params, &declared_params),
                &function.params,
                &at,
            ),
            _ => Ok(()),
        };
        let value = instantiated.and_then(|()| {
            self.function_expression_in_scope(function, expected_ty, span, outer_body)
        });
        self.pop_type_parameter_scope();
        value.inspect(|closure| self.close_signature(*closure, &own, outer_body))
    }

    /// [`Self::function_expression_value`] with its type parameters in scope.
    fn function_expression_in_scope(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        span: oxc::span::Span,
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(function_body) = &function.body else {
            return Err(SmeltError::unsupported(
                self.span(function.span.start, function.span.end),
                "function expressions must have a body",
            ));
        };
        // A NAMED function expression binds its own name inside its own body, and
        // that is how JavaScript spells a self-recursive callback:
        //
        //     mergeWith(cloneDeep(target), source, function mergeRecursively(a, b) {
        //       … return mergeWith(clone(a), b, mergeRecursively); …
        //     })
        //
        // The closure path never bound the name, so the self-reference fell through
        // identifier resolution to the forward-callable fallback and lowered to an
        // EMPTY OBJECT — and calling an empty object collapses to a null callback
        // instead of failing, so the recursion silently did nothing. All eight
        // es-toolkit `toMerged` specs are that one defect.
        //
        // One that reads nothing of the enclosing body is lifted to a
        // module-owned function item, which is what a hand port would write:
        // recursion becomes ordinary `fn` recursion and the value handed to the
        // caller is the same item-closure wrapper a named top-level function
        // reference already produces. One that does read the enclosing body
        // stays a closure, held by a local it captures (`self_named_closure`).
        if let Some(id) = &function.id
            && self.function_expression_is_self_recursive(function, id.name.as_str())
        {
            let name = id.name.as_str();
            // A probe keeps no item (`type_before_slots`).
            if self.initializer_lowering == InitializerLowering::TypeOnly
                || self.function_expression_captures_enclosing_scope(function, name)
            {
                return self.self_named_closure(
                    name,
                    function,
                    type_hint,
                    outer_body,
                    |this, body| {
                        this.function_expression_closure(
                            function,
                            function_body,
                            type_hint,
                            span,
                            body,
                        )
                    },
                );
            }
            return self.lift_self_recursive_function_expression(
                name, function, type_hint, span, outer_body,
            );
        }
        self.function_expression_closure(function, function_body, type_hint, span, outer_body)
    }

    /// The function type a contextual type gives a function expression, with
    /// the type itself.
    pub(in crate::lowering) fn function_expression_hint(
        &mut self,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Option<(smelt_hir::TypeId, FunctionType)> {
        let hint = type_hint?;
        let ty = self
            .contextual_function_member_type(hint)
            .unwrap_or_else(|| self.type_param_constraint_or_self(hint));
        match self.ctx.krate.types.get(ty) {
            Some(Type::Function(function_ty)) => Some((ty, function_ty.clone())),
            _ => None,
        }
    }

    /// Lower a function expression's own signature and body into a closure.
    fn function_expression_closure(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        function_body: &oxc::ast::ast::FunctionBody<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        span: oxc::span::Span,
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let hint_function = self.function_expression_hint(type_hint);
        // A contextual return that spells a CALLEE's type parameter (one not
        // in scope here, which the call has not resolved) is what the body is
        // about to answer: `firstK(function* () { yield "a" }, 5)` against
        // `mk: () => Generator<T>` binds `T` from the yields, so the checker's
        // `Generator<string, void, unknown>` types them instead of the
        // callee's bare `T`. The enclosing declaration's own `T` (es-toolkit's
        // `over<T>` returning `function (...args) { .. }` at `T[]`) is a real
        // type here and keeps the hint.
        let body_answered_return = match (&function.return_type, &hint_function) {
            (None, Some((_, function_ty)))
                if self.type_mentions_out_of_scope_type_param(function_ty.return_ty) =>
            {
                self.checker_function_return_type(function.span.start, function.span.end)
            }
            _ => None,
        };
        let return_ty = if let Some(return_type) = &function.return_type {
            self.ts_type_to_hir(&return_type.type_annotation)?
        } else if let Some(answered) = body_answered_return {
            answered
        } else if let Some((_, function_ty)) = &hint_function
            && (!function.generator
                || matches!(
                    self.ctx.krate.types.get(function_ty.return_ty),
                    Some(Type::Generator { .. })
                ))
        {
            function_ty.return_ty
        } else if let Some(checker_return) =
            self.checker_function_return_type(function.span.start, function.span.end)
        {
            // Also a generator whose contextual return is no generator
            // (`mk: () => Iterable<T>` lowers its return to a thunk): the
            // body yields, so it returns its own `Generator`, which the
            // call site adapts to the slot (`callback_iterable_at_slot`).
            // With no annotation and no contextual signature, the checker's
            // inferred return stands in for the annotation the source left
            // out, exactly as for an unannotated arrow
            // (`checker_function_return_type`).
            checker_return
        } else if function.generator {
            // Its body says what it yields (`inferred_generator_type`, below).
            self.unknown_type(NotNewErasure::Comparison)
        } else if self.checker_function_returns_any(function.span.start, function.span.end) {
            // The checker inferred `any` from a body returning an `any`
            // value: the return is the author's `any`, not a missing
            // annotation (`checker_function_returns_any`).
            self.erase_with(ErasureReason::ExplicitAny, "function expression return")
        } else {
            self.erase_with(
                ErasureReason::MissingAnnotation,
                "function expression return",
            )
        };
        // An async function returns a promise of what its body returns. When
        // neither an annotation nor a contextual signature already says
        // `Promise<T>` (an unannotated method of an object literal typed `any`,
        // or a hint whose return is erased), the body's return type is the
        // awaited value and the closure's return is its `Future`, exactly as
        // for an async arrow. Without this the closure ran synchronously and
        // handed back the bare value, so `.then` on its result was read off a
        // number.
        let async_wrapped = function.r#async
            && !function.generator
            && !matches!(self.ctx.krate.types.get(return_ty), Some(Type::Future(_)));
        let return_ty = if async_wrapped {
            self.ctx.krate.types.intern(Type::Future(return_ty))
        } else {
            return_ty
        };

        // A postfix update inside this body belongs to this body, not to the
        // deferral list of a declaration this expression initializes (`const
        // bound = function () { … a[k++] … };`), and the enclosing statement's
        // block names nothing in this body: `FnCtx::nested` starts both fresh,
        // so neither crosses the function boundary.
        let ctx = self.nested_fn_ctx(BodyKind::Function, function.r#async, Some(return_ty));
        let scope = ScopeGroups::BINDINGS.with(ScopeGroups::NARROWINGS);
        // A function expression has its own `this` (its frame takes it): the
        // enclosing binding is hidden from its body, so it is never captured
        // (`own_this`), and restored afterwards.
        // A class method installed as a field keeps its instance's `this`.
        let prior_this = if std::mem::take(&mut self.keep_enclosing_this) {
            None
        } else {
            self.shadow_enclosing_this()
        };
        let (body, params, rest, required_params, captures, forwards_arguments, errors) =
            self.with_nested_body(ctx, scope, |this, frame| {
            let mut body = Body::new(
                None,
                this.span(function_body.span.start, function_body.span.end),
            );
            body.set_generator(function.generator);
            let mut params = Vec::new();
            let mut param_names = HashSet::new();
            let mut errors = Vec::new();
            let mut bound_params: Vec<BoundParam<'_>> = Vec::new();
            // A `function` expression that reads its own `arguments` is variadic: the
            // object is the ACTUAL argument list, which a declared-arity signature
            // cannot carry (see `lowering::arguments_forwarding`). Replace the parameter
            // list with one rest list and re-bind each declared name from it.
            // es-toolkit's `partial`/`partialRight`/`flow` spec helpers are this shape.
            let mut arguments_forwarding = match this.arguments_forwarding_params(
                function,
                &mut body,
                &mut |builder, index, param| {
                    let contextual = hint_function
                        .as_ref()
                        .and_then(|(_, hinted)| builder.contextual_param_type_at(hinted, index));
                    let declared = builder.function_expression_param_abi(param, contextual)?;
                    Ok(declared.unwrap_or_else(|| {
                        let erased = builder.erase_with(
                            ErasureReason::MissingAnnotation,
                            "function expression param",
                        );
                        (erased, None)
                    }))
                },
            ) {
                Ok(forwarding) => forwarding,
                Err(error) => {
                    errors.push(error);
                    None
                }
            };
            if let Some(forwarding) = &mut arguments_forwarding {
                params.push(forwarding.param.clone());
                let mut names = Vec::new();
                for param in &function.params.items {
                    Self::binding_pattern_names(&param.pattern, &mut names);
                }
                if let Some(rest) = &function.params.rest {
                    Self::binding_pattern_names(&rest.rest.argument, &mut names);
                }
                param_names.extend(names);
                for (name, local) in std::mem::take(&mut forwarding.bound) {
                    param_names.insert(name.clone());
                    this.scope.bind(name, local);
                }
                bound_params.append(&mut forwarding.preludes);
            }
            for (index, param) in function
                .params
                .items
                .iter()
                .enumerate()
                .take(if arguments_forwarding.is_some() { 0 } else { usize::MAX })
            {
                let result = (|| {
                    // The parameter ABI and its default follow
                    // `function_expression_param_abi`; see there.
                    let contextual = hint_function
                        .as_ref()
                        .and_then(|(_, hinted)| this.contextual_param_type_at(hinted, index));
                    let (ty, default_initializer) = if let Some(abi) =
                        this.function_expression_param_abi(param, contextual)?
                    {
                        abi
                    } else if hint_function.is_some() {
                        return Err(SmeltError::unsupported(
                            this.span(param.span.start, param.span.end),
                            "function expression has more parameters than its type hint",
                        ));
                    } else {
                        let erased = this.erase_with(ErasureReason::MissingAnnotation, "function expression param");
                        (erased, None)
                    };
                    let (param_name, param_span) = this.received_param_name(param, index);
                    let local = body.push_local(LocalDecl {
                        name: Some(param_name),
                        ty,
                        mutable: false,
                        span: param_span,
                    });
                    body.params.push(local);
                    if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                        this.scope.bind(binding.name.to_string(), local);
                    }
                    let mut names = Vec::new();
                    Self::binding_pattern_names(&param.pattern, &mut names);
                    param_names.extend(names);
                    bound_params.extend(BoundParam::new(
                        param,
                        default_initializer,
                        (local, ty),
                        (param_name, param_span),
                    ));
                    params.push(Param {
                        name: param_name,
                        local,
                        ty,
                        span: param_span,
                    });
                    Ok(())
                })();
                if let Err(error) = result {
                    errors.push(error);
                    break;
                }
            }
            // Lower an optional `...rest` parameter the same way top-level functions
            // and arrow expressions do: resolve its array element type, push a packed
            // list local/param, and record the rest index on the closure so codegen
            // collects the trailing source arguments into one list. Function
            // expressions appear as object property values, returned values, and call
            // arguments, so this keeps rest semantics for all of them.
            let mut rest = arguments_forwarding
                .as_ref()
                .map(|forwarding| forwarding.rest_at(0));
            let mut fixed_by_tuple = None;
            if rest.is_none()
                && let Some(rest_param) = &function.params.rest
            {
                let result = (|| {
                    let BindingPattern::BindingIdentifier(binding) = &rest_param.rest.argument else {
                        return Err(SmeltError::unsupported(
                            this.span(rest_param.span.start, rest_param.span.end),
                            "function expression destructured rest parameters need rest binding lowering",
                        ));
                    };
                    let annotated_ty = rest_param
                        .type_annotation
                        .as_ref()
                        .map(|annotation| this.ts_type_to_hir(&annotation.type_annotation))
                        .transpose()?
                        .or_else(|| this.counted_rest_type(rest_param));
                    let rest_index = params.len();
                    let hint_rest_ty = hint_function.as_ref().and_then(|(_, function_ty)| {
                        function_ty
                            .rest
                            .filter(|index| *index == rest_index)
                            .and_then(|index| function_ty.params.get(index).copied())
                    });
                    let annotated_ty = this.contextual_argument_list_rest(annotated_ty, hint_rest_ty);
                    // A fixed-width tuple is fixed parameters plus a tuple
                    // binding of them (`lowering::tuple_rest`), as in an arrow.
                    let tuple = annotated_ty.or_else(|| {
                        let hinted = hint_function.as_ref().map(|(_, hinted)| hinted);
                        this.contextual_tuple_rest(hinted, rest_index)
                    });
                    if let Some(tuple_ty) = tuple
                        && let Some(elements) = this.fixed_tuple_rest_elements(tuple_ty)
                    {
                        let bound_at = this.span(binding.span.start, binding.span.end);
                        let required = crate::lowering::tuple_rest::tuple_rest_required(
                            rest_param.type_annotation.as_deref(),
                        );
                        fixed_by_tuple = Some(params.len() + required.unwrap_or(elements.len()));
                        for param in this.bind_tuple_rest_params(
                            binding.name.as_str(),
                            tuple_ty,
                            &elements,
                            required,
                            bound_at,
                            &mut body,
                        ) {
                            params.push(Param {
                                name: param.name,
                                local: param.local,
                                ty: param.ty,
                                span: bound_at,
                            });
                        }
                        param_names.insert(binding.name.to_string());
                        return Ok(());
                    }
                    let source_ty = annotated_ty
                        .or(hint_rest_ty)
                        .unwrap_or_else(|| this.erase_with(ErasureReason::MissingAnnotation, "function expression rest"));
                    let Ok((ty, item_ty)) = this.rest_param_array_type(source_ty) else {
                        return Err(SmeltError::unsupported(
                            this.span(rest_param.span.start, rest_param.span.end),
                            "function expression rest parameter type must be an array type",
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
                    param_names.insert(binding.name.to_string());
                    params.push(Param {
                        name: param_name,
                        local,
                        ty,
                        span: this.span(binding.span.start, binding.span.end),
                    });
                    rest = Some(RestParam {
                        index: rest_index,
                        item_ty,
                    });
                    Ok(())
                })();
                if let Err(error) = result {
                    errors.push(error);
                }
            }
            let required_params = fixed_by_tuple
                .unwrap_or_else(|| Self::required_parameter_count(&function.params));
            let mut captures = Vec::new();
            if errors.is_empty()
                && let Some(saved_locals) = frame.enclosing_bindings()
            {
                let mut capture_names = Vec::new();
                let function_locals = this.scope.snapshot_bindings();
                this.scope.restore_bindings(saved_locals.clone());
                for statement in &function_body.statements {
                    this.collect_statement_capture_names(statement, &param_names, &mut capture_names);
                }
                // A default initializer runs in the callee, so what it reads
                // from the enclosing scope is captured like a body read.
                for initializer in bound_params.iter().filter_map(BoundParam::default) {
                    this.collect_expression_capture_names(initializer, &param_names, &mut capture_names);
                }
                this.scope.restore_bindings(function_locals);
                capture_names.sort();
                capture_names.dedup();
                // A name standing for a statics-frame field (`FrameAlias`)
                // is reached through the frame's local, which the closure
                // captures once for every such name.
                let mut captured_frames: Vec<(smelt_hir::LocalId, smelt_hir::LocalId)> = Vec::new();
                for name in &capture_names {
                    let Some(alias) = saved_locals.alias(name.as_str()) else {
                        continue;
                    };
                    let body_base = if let Some((_, inner)) =
                        captured_frames.iter().find(|(outer, _)| *outer == alias.base)
                    {
                        *inner
                    } else {
                        let Some(source_decl) = outer_body.local_at(alias.base) else {
                            continue;
                        };
                        let symbol = source_decl
                            .name
                            .unwrap_or_else(|| this.ctx.krate.symbols.intern("__smelt_frame"));
                        let inner = body.push_local(LocalDecl {
                            name: Some(symbol),
                            ty: source_decl.ty,
                            mutable: false,
                            span: source_decl.span,
                        });
                        captures.push(ClosureCapture {
                            source_local: alias.base,
                            body_local: Some(inner),
                            symbol,
                            ty: source_decl.ty,
                            mode: CaptureMode::ByRef,
                        });
                        captured_frames.push((alias.base, inner));
                        inner
                    };
                    this.scope.bind_alias(
                        name.clone(),
                        crate::lowering::state::local_scope::FrameAlias {
                            base: body_base,
                            ..alias
                        },
                    );
                }
                for name in capture_names {
                    let Some(source_local) = saved_locals.lookup(name.as_str()) else {
                        continue;
                    };
                    let Some(source_decl) = outer_body.local_at(source_local)
                    else {
                        continue;
                    };
                    let symbol = source_decl
                        .name
                        .unwrap_or_else(|| this.ctx.krate.symbols.intern(name.as_str()));
                    let body_local = body.push_local(LocalDecl {
                        name: Some(symbol),
                        ty: source_decl.ty,
                        mutable: source_decl.mutable,
                        span: source_decl.span,
                    });
                    this.scope.bind(name, body_local);
                    captures.push(ClosureCapture {
                        source_local,
                        body_local: Some(body_local),
                        symbol,
                        ty: source_decl.ty,
                        mode: CaptureMode::ByRef,
                    });
                }
            }
            let generator_yields = function
                .generator
                .then(|| this.initialize_generator_yield_accumulator(function, &mut body));
            this.fn_ctx.generator = generator_yields;
            if arguments_forwarding.is_none() {
                this.bind_arguments_to_rest(&function.params);
            }
            if let Err(error) = this.bind_parameters(bound_params, &mut body) {
                errors.push(error);
            }
            if let Err(error) = this.predeclare_body(&function_body.statements, &mut body) {
                errors.push(error);
            }
            for statement in crate::lowering::hoisting::hoisted_statements(&function_body.statements) {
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
            let forwards_arguments = arguments_forwarding.is_some();
            (body, params, rest, required_params, captures, forwards_arguments, errors)
        });
        if let Some(local) = prior_this {
            self.scope.bind("this".to_owned(), local);
        }
        if let Some(error) = errors.into_iter().next() {
            return Err(error);
        }

        let return_ty = if function.generator
            && matches!(self.ctx.krate.types.get(return_ty), Some(Type::Unknown))
        {
            self.inferred_generator_type(&body, function.r#async, function)
        } else {
            return_ty
        };
        let body_id = self.ctx.krate.push_body(body);
        let rest_index = rest.as_ref().map(|rest| rest.index);
        // A contextual type describes the signature the SOURCE wrote. The
        // variadic rewrite above replaced that signature with a single rest list
        // (`lowering::arguments_forwarding`), so a hint taken here would type the
        // closure at an arity its body does not have. The rewritten signature is
        // the only one that describes what was lowered.
        // An async wrap above changed the return the hint describes, so the
        // hint no longer types the closure either, nor does a generator whose
        // return the hint did not give. A rest list the hint does not have
        // (`function (...args) { .. }` at `(a: number, b: number) => number`)
        // is what the body reads, so the use converts it to the hint. So are
        // fixed parameters where the hint has a rest list (`function (x) { .. }`
        // at `(...args: number[]) => number`), unless the list and they are all
        // untyped: the slot passes any arguments on by position. And so is a
        // parameter with a type where the hint's is untyped
        // (`function (of: Person) { .. }` at `(of: any) => void`).
        let is_untyped =
            |ty: smelt_hir::TypeId| matches!(self.ctx.krate.types.get(ty), Some(Type::Unknown));
        let is_untyped_list = |list: &smelt_hir::TypeId| matches!(self.ctx.krate.types.get(*list), Some(&Type::List(item)) if is_untyped(item));
        let function_ty = match hint_function {
            Some((ty, hinted))
                if !forwards_arguments
                    && !async_wrapped
                    && (!function.generator || hinted.return_ty == return_ty)
                    && hinted.rest.is_none_or(|index| {
                        rest_index.is_some()
                            || params.len() <= index
                            || hinted.params.get(index).is_some_and(is_untyped_list)
                                && params.iter().skip(index).all(|param| is_untyped(param.ty))
                    })
                    && rest_index.is_none_or(|index| {
                        let own = params.get(index).map(|param| param.ty);
                        hinted.rest == rest_index && hinted.params.get(index).copied() == own
                    })
                    && !params.iter().zip(&hinted.params).any(|(own, at)| {
                        self.type_holds_erased_part(*at) && !self.type_holds_erased_part(own.ty)
                    }) =>
            {
                ty
            }
            _ => self.ctx.krate.types.intern(Type::Function(FunctionType {
                rest: rest_index,
                required_params: Some(required_params),
                is_async: function.r#async,
                ..FunctionType::new(params.iter().map(|param| param.ty).collect(), return_ty)
            })),
        };
        Ok(outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params,
                rest: rest_index,
                required_params: Some(required_params),
                return_ty,
                captures,
                body: body_id,
                name: self.closure_name_at(function.span.start),
                // The SOURCE parameters' length, whatever the variadic rewrite
                // above made of the lowered signature.
                length: Some(smelt_hir::FunctionLength::Declared(
                    Self::formal_parameters_function_length(&function.params),
                )),
                function_item: None,
                this_binding: function_this_binding(function),
                span: self.span(function.span.start, function.span.end),
            }),
            ty: function_ty,
            span: self.span(span.start, span.end),
        }))
    }
}

/// Where the `this` of `function`'s closure comes from. The syntax tree gives
/// an object literal's method (`{ run() {} }`) as a function that starts at its
/// parameters, having no `function` before them; `new` does not take it.
fn function_this_binding(function: &oxc::ast::ast::Function<'_>) -> smelt_hir::ClosureThis {
    let signature = function
        .type_parameters
        .as_ref()
        .map_or(function.params.span.start, |declared| declared.span.start);
    if function.span.start == signature {
        smelt_hir::ClosureThis::Own
    } else {
        smelt_hir::ClosureThis::Constructor
    }
}
