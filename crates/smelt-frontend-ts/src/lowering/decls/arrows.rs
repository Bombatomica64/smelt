//! Arrow-function const-declaration lowering and related helpers.

use crate::SmeltError;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::js_text::{js_str_literal, js_str_text};
use crate::lowering::state::fn_ctx::BodyKind;
use crate::lowering::state::local_scope::ScopeGroups;
use crate::lowering::stdlib::symbols;
use crate::lowering::support::{const_literal_from_item, single_arg, two_args};
use crate::lowering::{ConstLiteral, ModuleBuilder, RestParam, ambient_globals, stdlib_dispatch};
use oxc::ast::ast::{Argument, BindingPattern, Expression};
use oxc::span::GetSpan;
use oxc::syntax::operator::{BinaryOperator, UnaryOperator};
use smelt_hir::{
    Body, ErasureReason, Expr, ExprKind, Function, FunctionOwner, FunctionType, Item, Literal,
    LocalDecl, Param, Stmt, Type,
};
use smelt_stdlib::MathFunction;
use std::borrow::Cow;

impl ModuleBuilder<'_> {
    /// Lower a `const name = (...) => ...` declaration into a HIR function item.
    pub(in crate::lowering) fn arrow_function_const_declaration(
        &mut self,
        name_text: &str,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        self.arrow_function_const_declaration_inner(name_text, arrow, type_hint, false, false)
    }

    /// Lower a module-private arrow constant with a crate-unique internal function symbol.
    ///
    /// Multiple TypeScript modules legitimately use helper spellings such as
    /// `lazyImplementation`; their Rust items must remain distinct after all
    /// source modules are emitted into one generated crate.
    pub(in crate::lowering) fn private_arrow_function_const_declaration(
        &mut self,
        name_text: &str,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        self.arrow_function_const_declaration_inner(name_text, arrow, type_hint, false, true)
    }

    /// Lower a synthetic object-table arrow function while preserving exact key spelling.
    pub(in crate::lowering) fn arrow_function_const_declaration_with_source_name(
        &mut self,
        name_text: &str,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        self.arrow_function_const_declaration_inner(name_text, arrow, type_hint, true, false)
    }

    /// Shared implementation for arrow function constants.
    pub(in crate::lowering) fn arrow_function_const_declaration_inner(
        &mut self,
        name_text: &str,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        preserve_source_name: bool,
        qualify_private_name: bool,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        let function_hint = self.contextual_function_type(type_hint);
        let reserved_return_ty =
            self.reserved_return_type(name_text, self.span(arrow.span.start, arrow.span.end));
        let (arrow_type_params, predeclared, body, params, rest, required_params, return_ty) = self.with_function_type_parameter_scope(arrow.type_parameters.as_deref(), crate::lowering::ty::element_params::FunctionSignature::of_arrow(arrow), |this, arrow_type_params| {
            let explicit_return_ty = match arrow
                .return_type
                .as_ref()
                .map(|annotation| this.ts_type_to_hir(&annotation.type_annotation))
                .transpose()
            {
                Ok(value) => value,
                Err(error) => {
                    return Err(error);
                }
            };
            let contextual_return_ty = function_hint.as_ref().map(|function| function.return_ty);
            let declared_return_ty = if arrow.r#async {
                explicit_return_ty.map_or_else(
                    || {
                        contextual_return_ty.filter(|ty| {
                        matches!(this.ctx.krate.types.get(*ty), Some(Type::Future(_)))
                        })
                    },
                    Some,
                )
            } else {
                explicit_return_ty.or(contextual_return_ty)
            }
            .or(reserved_return_ty);
            if arrow.r#async
                && explicit_return_ty.is_some()
                && !matches!(
                    explicit_return_ty.and_then(|ty| this.ctx.krate.types.get(ty)),
                    Some(Type::Future(_))
                )
            {
                return Err(SmeltError::unsupported(
                    this.span(arrow.span.start, arrow.span.end),
                    "async arrow function constants must declare a Promise<T> return type",
                ));
            }

            let ctx = this.nested_fn_ctx(BodyKind::Arrow, arrow.r#async, declared_return_ty);
            let scope = ScopeGroups::BINDINGS
                .with(ScopeGroups::CALLABLE_PROPS)
                .with(ScopeGroups::NARROWINGS);
            // Set once the body has predeclared its own item, so every error path
            // below can take that reservation back.
            let mut predeclared = None;
            let lowered = this.with_nested_body(ctx, scope, |this, _| {
                let arrow_body_span = arrow.body.span();
                let mut body = Body::new(None, this.span(arrow_body_span.start, arrow_body_span.end));
                let mut params = Vec::new();
                let mut defaulted_params = Vec::new();
                for (param_index, param) in arrow.params.items.iter().enumerate() {
                    let param_annotation_ty = match param
                        .type_annotation
                        .as_ref()
                        .map(|annotation| {
                            let annotated = this.ts_type_to_hir(&annotation.type_annotation)?;
                            Ok::<_, SmeltError>(this.presence_widened_param_type(param, annotated))
                        })
                        .transpose()
                    {
                        Ok(value) => value,
                        Err(error) => {
                            return Err(error);
                        }
                    };
                    // An unannotated parameter takes the contextual signature's
                    // parameter at its position; one at or past the signature's
                    // rest takes the rest's element (TypeScript assigns rest
                    // elements to the arrow's parameters positionally:
                    // `(a) => a + 1` at `(...args: number[]) => number` has
                    // `a: number`, not `number[]`).
                    let mut ty = param_annotation_ty
                        .or_else(|| {
                            function_hint
                                .as_ref()
                                .and_then(|function| this.contextual_param_type_at(function, params.len()))
                        })
                        .unwrap_or_else(|| {
                            let param_span = this.span(param.span.start, param.span.end);
                            this.erase_at(ErasureReason::MissingAnnotation, param_span, "")
                        });
                    if param.optional {
                        ty = smelt_hir::type_normalize::admit_undefined(&mut this.ctx.krate.types, ty);
                    }
                    // A default initializer (`size: number = 2`) gets the same ABI a
                    // function declaration's does: an `Optional<T>` parameter and a
                    // body prelude applying the default (see
                    // `apply_parameter_defaults`). Without it the default was dropped
                    // and an omitted argument arrived as the type's zero value.
                    let default_initializer = match &param.pattern {
                        BindingPattern::BindingIdentifier(_) => param
                            .initializer
                            .as_deref()
                            .filter(|initializer| !this.initializer_is_type_zero_default(initializer)),
                        _ => None,
                    };
                    // Only `undefined` takes the default, so a `T | null`
                    // parameter's ABI also admits `undefined` (see
                    // `function_parameter_abi`).
                    if default_initializer.is_some() {
                        ty = smelt_hir::type_normalize::admit_undefined(&mut this.ctx.krate.types, ty);
                    }
                    let (param_name, param_span) = match &param.pattern {
                        BindingPattern::BindingIdentifier(binding) => (
                            this.intern_source_name(binding.name.as_str()),
                            this.span(binding.span.start, binding.span.end),
                        ),
                        _ => (
                            this.synthetic_param_symbol(param_index),
                            this.span(param.span.start, param.span.end),
                        ),
                    };
                    let local = body.push_local(LocalDecl {
                        name: Some(param_name),
                        ty,
                        mutable: false,
                        span: param_span,
                    });
                    body.params.push(local);
                    params.push(Param {
                        name: param_name,
                        local,
                        ty,
                        span: param_span,
                    });
                    match &param.pattern {
                        BindingPattern::BindingIdentifier(binding) => {
                            this.scope.bind(binding.name.to_string(), local);
                            if let Some(initializer) = default_initializer {
                                defaulted_params.push((
                                    local,
                                    ty,
                                    initializer,
                                    param_name,
                                    binding.name.to_string(),
                                    param_span,
                                ));
                            }
                        }
                        pattern => {
                            let value = body.push_expr(Expr {
                                kind: ExprKind::Local(local),
                                ty,
                                span: this.span(pattern.span().start, pattern.span().end),
                            });
                            let root = body.root;
                            this.binding_declaration(
                                pattern,
                                Some(value),
                                Some(ty),
                                false,
                                &mut body,
                                root,
                            )?;
                        }
                    }
                }
                let rest = if let Some(rest) = &arrow.params.rest {
                    let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument else {
                        return Err(SmeltError::unsupported(
                            this.span(rest.span.start, rest.span.end),
                            "destructured rest arrow function parameters need rest binding lowering",
                        ));
                    };
                    // An unannotated rest parameter is contextually typed: it
                    // takes the type the checker gave it, the rest of the
                    // contextual argument list (`(a, ...more) =>` at
                    // `(...args: number[]) => number` binds `more: number[]`).
                    let annotation = rest.type_annotation.as_deref();
                    let ty = match annotation {
                        Some(annotation) => this.ts_type_to_hir(&annotation.type_annotation)?,
                        None => this
                            .checker_binding_type(binding.span.start, binding.span.end)
                            .ok_or_else(|| {
                                SmeltError::unsupported(
                                    this.span(rest.span.start, rest.span.end),
                                    "rest arrow function parameters must have explicit array type annotations",
                                )
                            })?,
                    };
                    // A fixed-width tuple rest is fixed parameters plus a tuple binding
                    // of them (`lowering::tuple_rest`).
                    if let Some(elements) = this.fixed_tuple_rest_elements(ty) {
                        let span = this.span(binding.span.start, binding.span.end);
                        for param in
                            this.bind_tuple_rest_params(
                                binding.name.as_str(),
                                ty,
                                &elements,
                                crate::lowering::tuple_rest::tuple_rest_required(annotation),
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
                            "rest arrow function parameter type must be an array type",
                        ));
                    };
                    let param_name = this.intern_source_name(binding.name.as_str());
                    let span = this.span(binding.span.start, binding.span.end);
                    let local = body.push_local(LocalDecl {
                        name: Some(param_name),
                        ty,
                        mutable: false,
                        span,
                    });
                    body.params.push(local);
                    this.scope.bind(binding.name.to_string(), local);
                    let index = params.len();
                    params.push(Param {
                        name: param_name,
                        local,
                        ty,
                        span,
                    });
                    Some(RestParam { index, item_ty })
                    }
                } else {
                    None
                };

                let required_params = Self::arrow_required_params(arrow);
                // A this-recursive arrow calls its own item from its own body, so the
                // item has to exist (with its callable signature) before that body is
                // lowered — exactly as a function declaration is predeclared.
                predeclared = this.predeclare_self_recursive_arrow_item(
                    name_text,
                    arrow,
                    &params,
                    rest,
                    required_params,
                    declared_return_ty,
                    preserve_source_name,
                    qualify_private_name,
                );

                let mut errors = Vec::new();
                if let Err(error) = this.apply_parameter_defaults(defaulted_params, &mut body) {
                    errors.push(error);
                }
                let mut inferred_return_ty = None;
                // Since oxc 0.147 an arrow's body is an `ArrowFunctionBody` enum rather
                // than a `FunctionBody` plus a separate `expression` flag, so a concise
                // body is the expression itself instead of a lone `ExpressionStatement`.
                if let Some(body_expression) = arrow.get_expression() {
                    // An async expression-bodied arrow's declared return type is
                    // `Promise<Inner>`; the body expression produces `Inner` and
                    // the async wrapper adds the promise. Hint the body at the
                    // awaited inner type (unwrapping one `Future` layer for async
                    // bodies) so a literal array/tuple body keeps its own value
                    // type rather than being coerced to the future type.
                    let body_hint = this.return_statement_value_hint();
                    match this.expression_with_hint(body_expression, &mut body, body_hint) {
                        Ok(value) => {
                            inferred_return_ty = Some(Self::expr_ty(&body, value));
                            body.push_stmt(Stmt::Return(Some(value)));
                        }
                        Err(error) => errors.push(error),
                    }
                } else {
                    let statements = arrow
                        .get_function_body()
                        .map_or_else(|| [].as_slice(), |block| block.statements.as_slice());
                    if let Err(error) = this.predeclare_local_function_declarations(statements, &mut body) {
                        errors.push(error);
                    }
                    if let Err(error) = this.predeclare_forward_referenced_locals(statements, &mut body) {
                        errors.push(error);
                    }
                    for statement in crate::lowering::hoisting::hoisted_statements(statements) {
                        if let Err(error) = this.statement(statement, &mut body) {
                            errors.push(error);
                        }
                    }
                    inferred_return_ty = this.last_return_type(&body, arrow.r#async);
                }
                if arrow.r#async {
                    body.finish_async();
                }
                // Any `fn.prop = value` write this body collected must have been rebuilt
                // into a callable-interface struct by now; a leftover is a dropped write.
                this.report_unconsumed_callable_props(&mut errors);
                Ok((body, params, rest, required_params, inferred_return_ty, errors))
            });
            let lowered = lowered.and_then(|(body, params, rest, required_params, inferred, errors)| {
                errors
                    .into_iter()
                    .next()
                    .map_or(Ok((body, params, rest, required_params, inferred)), Err)
            });
            let (body, params, rest, required_params, inferred_return_ty) = match lowered {
                Ok(lowered) => lowered,
                Err(error) => {
                    this.unregister_predeclared_arrow_item(name_text, predeclared);
                    return Err(error);
                }
            };
            let inferred_return_ty = inferred_return_ty.or_else(|| {
                (arrow.r#async || !arrow.is_expression())
                    .then(|| this.ctx.krate.types.intern(Type::UNDEFINED))
            });
            let return_ty = if arrow.r#async {
                declared_return_ty.or_else(|| {
                    inferred_return_ty.map(|inner| this.promise_of(inner))
                })
            } else {
                this.arrow_const_return_type(declared_return_ty, inferred_return_ty)
            }
                .ok_or_else(|| {
                    this.unregister_predeclared_arrow_item(name_text, predeclared);
                    SmeltError::unsupported(
                        this.span(arrow.span.start, arrow.span.end),
                        "block-bodied arrow function constants must have an explicit return type",
                    )
                })?;
            Ok((arrow_type_params, predeclared, body, params, rest, required_params, return_ty))
        })?;

        let body_id = self.ctx.krate.push_body(body);
        let name = self.arrow_item_symbol(name_text, preserve_source_name, qualify_private_name);
        let function_item = Item::Function(Function {
            name,
            span: self.span(arrow.span.start, arrow.span.end),
            // A lifted `const f = <T>(..) => ..` is the same item a hand port
            // writes for `function f<T>(..)`, so it declares its own type
            // parameters exactly like a function declaration. Codegen's
            // crate-wide generic decision then emits them as Rust generics
            // where that is sound and erases them where it is not, and calls
            // instantiate them through `callee_own_type_params`. Leaving them
            // off the item left every mention of `T` in its signature free.
            type_params: arrow_type_params,
            params,
            rest: rest.map(|rest| rest.index),
            required_params: Some(required_params),
            length: Some(Self::formal_parameters_function_length(&arrow.params)),
            return_ty,
            is_async: arrow.r#async,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::Module,
        });
        // A predeclared (self-recursive) item is filled in place, so the calls
        // its own body already lowered keep naming it.
        let item = if let Some((item, _)) = predeclared {
            let index = usize::try_from(item.0).unwrap_or(usize::MAX);
            if let Some(slot) = self.ctx.krate.items.get_mut(index) {
                *slot = function_item;
            }
            item
        } else {
            self.declare_item(name_text, function_item)
        };
        self.items.insert(name_text.to_owned(), item);
        self.record_function_js_name(item, name_text);
        if let Some(rest) = rest {
            self.functions.set_rest(name_text.to_owned(), rest);
            self.publish_export(|ctx| &mut ctx.function_rests, name_text.to_owned(), rest);
        }
        Ok(item)
    }

    /// The Rust-facing symbol of a lifted arrow-const item.
    ///
    /// `preserve_source_name` keeps an object-table key's exact spelling;
    /// `qualify_private_name` suffixes a module-private arrow with the module's
    /// crate-unique identity so same-named helpers in different modules stay
    /// distinct items; otherwise the source name is interned as-is.
    fn arrow_item_symbol(
        &mut self,
        name_text: &str,
        preserve_source_name: bool,
        qualify_private_name: bool,
    ) -> smelt_hir::Symbol {
        if preserve_source_name {
            self.intern_exact_source_name(name_text)
        } else if qualify_private_name {
            // The module's crate-unique IDENTITY, not the path it was compiled
            // from: the same source has to emit the same Rust wherever it is
            // built (H55). Falls back to the path when the module is lowered on
            // its own, where there is no crate to be unique within.
            let qualifier = self
                .ctx
                .module_identities
                .get(&self.path)
                .cloned()
                .unwrap_or_else(|| self.path.clone());
            self.intern_source_name(&format!("{name_text}__module_{qualifier}"))
        } else {
            self.intern_source_name(name_text)
        }
    }

    /// Number of leading arrow parameters a caller must pass: everything before
    /// the first optional (`x?`) or defaulted (`x = 1`) parameter.
    pub(in crate::lowering) fn arrow_required_params(
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
    ) -> usize {
        arrow
            .params
            .items
            .iter()
            .position(|param| param.optional || Self::formal_parameter_has_default(param))
            .unwrap_or(arrow.params.items.len())
    }

    /// Reserve the function item of a SELF-RECURSIVE arrow const before its
    /// body is lowered, returning the item and the `items` entry it displaced.
    ///
    /// `const fact = (n: number): number => n <= 1 ? 1 : n * fact(n - 1)` names
    /// itself inside its own body. A hand-written port is a `fn` that calls itself,
    /// which is what a body-less item with the final callable signature gives the
    /// body to call; the caller fills the same slot once the body exists.
    ///
    /// Only an arrow whose return type is known before its body (an explicit
    /// annotation, or a contextual function type) is predeclared: the call's
    /// type is the item's return type. TypeScript itself rejects an
    /// unannotated self-recursive arrow under `noImplicitAny` (TS7023).
    #[expect(
        clippy::too_many_arguments,
        reason = "threads the already-lowered signature pieces the final item reuses"
    )]
    fn predeclare_self_recursive_arrow_item(
        &mut self,
        name_text: &str,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        params: &[Param],
        rest: Option<RestParam>,
        required_params: usize,
        declared_return_ty: Option<smelt_hir::TypeId>,
        preserve_source_name: bool,
        qualify_private_name: bool,
    ) -> Option<(smelt_hir::ItemId, Option<smelt_hir::ItemId>)> {
        let return_ty = declared_return_ty?;
        if !self.source_facts.mentions(arrow.body.span(), name_text) {
            return None;
        }
        let name = self.arrow_item_symbol(name_text, preserve_source_name, qualify_private_name);
        let item = self.declare_item(
            name_text,
            Item::Function(Function {
                name,
                span: self.span(arrow.span.start, arrow.span.end),
                type_params: Vec::new(),
                params: params.to_vec(),
                rest: rest.map(|rest| rest.index),
                required_params: Some(required_params),
                length: Some(Self::formal_parameters_function_length(&arrow.params)),
                return_ty,
                is_async: arrow.r#async,
                is_test: false,
                body: None,
                owner: FunctionOwner::Module,
            }),
        );
        let displaced = self.items.insert(name_text.to_owned(), item);
        if let Some(rest) = rest {
            self.functions.set_rest(name_text.to_owned(), rest);
            self.publish_export(|ctx| &mut ctx.function_rests, name_text.to_owned(), rest);
        }
        Some((item, displaced))
    }

    /// Undo `predeclare_self_recursive_arrow_item`'s `items` registration when
    /// the arrow's body failed to lower, so later reads do not call a body-less
    /// item.
    fn unregister_predeclared_arrow_item(
        &mut self,
        name_text: &str,
        predeclared: Option<(smelt_hir::ItemId, Option<smelt_hir::ItemId>)>,
    ) {
        let Some((_, displaced)) = predeclared else {
            return;
        };
        match displaced {
            Some(previous) => {
                self.items.insert(name_text.to_owned(), previous);
            }
            None => {
                self.items.remove(name_text);
            }
        }
    }

    /// Pick the public return type for a lowered arrow-const function item.
    pub(in crate::lowering) fn arrow_const_return_type(
        &mut self,
        declared_return_ty: Option<smelt_hir::TypeId>,
        inferred_return_ty: Option<smelt_hir::TypeId>,
    ) -> Option<smelt_hir::TypeId> {
        match (declared_return_ty, inferred_return_ty) {
            (Some(declared), Some(inferred))
                if matches!(self.ctx.krate.types.get(declared), Some(Type::Class { .. }))
                    && matches!(self.ctx.krate.types.get(inferred), Some(Type::Function(_))) =>
            {
                Some(self.erase_opaque_callable_return(inferred))
            }
            (Some(declared), _) => Some(declared),
            (None, inferred) => inferred,
        }
    }

    /// Preserve callable parameters from an erased API surface while dropping precise return data.
    pub(in crate::lowering) fn erase_opaque_callable_return(
        &mut self,
        inferred: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        let Some(Type::Function(function)) = self.ctx.krate.types.get(inferred).cloned() else {
            return inferred;
        };
        let unknown_ty = self.erase(ErasureReason::UnmodeledType);
        let return_ty = match self.ctx.krate.types.get(function.return_ty) {
            Some(Type::Future(_)) => self.ctx.krate.types.intern(Type::Future(unknown_ty)),
            _ => unknown_ty,
        };
        self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: function.params,
            rest: function.rest,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty,
            is_async: function.is_async,
            may_throw: false,
        }))
    }

    /// Create a stable internal symbol for a destructured parameter slot.
    pub(in crate::lowering) fn synthetic_param_symbol(
        &mut self,
        index: usize,
    ) -> smelt_hir::Symbol {
        self.ctx
            .krate
            .symbols
            .intern(format!("__param{index}").as_str())
    }

    /// Infer a block-bodied arrow return type from reachable direct returns.
    pub(in crate::lowering) fn last_return_type(
        &mut self,
        body: &Body,
        is_async: bool,
    ) -> Option<smelt_hir::TypeId> {
        let mut found = Vec::new();
        Self::collect_return_types_from_block(body, body.root, &mut found);
        if !found.is_empty() {
            return Some(self.joined_return_type(found, is_async));
        }
        let root = body.block_at(body.root)?;
        let last_stmt = root.stmts.last()?;
        match body.stmt_at(*last_stmt) {
            Some(Stmt::Return(Some(expr))) => Some(Self::expr_ty(body, *expr)),
            _ => None,
        }
    }

    /// Collect return value types from a block and nested control-flow blocks.
    pub(in crate::lowering) fn collect_return_types_from_block(
        body: &Body,
        block: smelt_hir::BlockId,
        out: &mut Vec<smelt_hir::TypeId>,
    ) {
        let Some(block) = body.block_at(block) else {
            return;
        };
        for stmt_id in &block.stmts {
            Self::collect_return_types_from_stmt(body, *stmt_id, out);
        }
    }

    /// Collect return value types from a statement and any nested statement bodies.
    pub(in crate::lowering) fn collect_return_types_from_stmt(
        body: &Body,
        stmt_id: smelt_hir::StmtId,
        out: &mut Vec<smelt_hir::TypeId>,
    ) {
        let Some(stmt) = body.stmt_at(stmt_id) else {
            return;
        };
        match stmt {
            Stmt::Return(Some(expr)) => out.push(Self::expr_ty(body, *expr)),
            Stmt::If {
                then_block,
                else_block,
                ..
            } => {
                Self::collect_return_types_from_block(body, *then_block, out);
                if let Some(else_block) = else_block {
                    Self::collect_return_types_from_block(body, *else_block, out);
                }
            }
            Stmt::While {
                body: loop_body, ..
            }
            | Stmt::WhileUpdate {
                body: loop_body, ..
            }
            | Stmt::WhileUpdateBlock {
                body: loop_body, ..
            }
            | Stmt::For {
                body: loop_body, ..
            } => {
                Self::collect_return_types_from_block(body, *loop_body, out);
            }
            Stmt::Match { arms, default, .. } => {
                for arm in arms {
                    Self::collect_return_types_from_block(body, arm.body, out);
                }
                if let Some(default) = default {
                    Self::collect_return_types_from_block(body, *default, out);
                }
            }
            Stmt::TryCatch {
                body: try_body,
                catch_body,
                finally_body,
                ..
            } => {
                Self::collect_return_types_from_block(body, *try_body, out);
                if let Some(catch_body) = catch_body {
                    Self::collect_return_types_from_block(body, *catch_body, out);
                }
                if let Some(finally_body) = finally_body {
                    Self::collect_return_types_from_block(body, *finally_body, out);
                }
            }
            _ => {}
        }
    }

    /// Resolve a bare identifier to a foldable const literal by name.
    ///
    /// Same-module exported consts are precomputed into the constant registry, but a
    /// const imported from another module (`import { stringTag } from
    /// './tags'`) is only registered as a HIR `Item::Const` in `self.items`
    /// until it is first read. Switch case labels and exported-const
    /// initializers that reference such an import must still fold to the same
    /// literal, so fall back to the lowered const item when the precomputed map
    /// misses the name.
    pub(in crate::lowering) fn resolve_const_literal_by_name(
        &self,
        name: &str,
    ) -> Option<ConstLiteral> {
        if let Some(value) = self.enum_folding_member(None, name) {
            return Some(value);
        }
        if let Some(value) = self.consts.literal(name) {
            return Some(value.clone());
        }
        let item = self.items.get(name).copied()?;
        let Item::Const(const_item) = self.item_ref(item) else {
            return None;
        };
        const_literal_from_item(&self.ctx.krate, const_item)
    }

    /// Convert a supported TypeScript literal expression into an importable const value.
    pub(in crate::lowering) fn literal_const_expression(
        &mut self,
        expression: &Expression<'_>,
    ) -> Result<ConstLiteral, SmeltError> {
        match expression {
            Expression::NumericLiteral(lit) => Ok(ConstLiteral {
                literal: Literal::Float(lit.value),
                ty: self.ctx.krate.types.intern(Type::Float),
            }),
            Expression::StringLiteral(lit) => Ok(ConstLiteral {
                literal: js_str_literal(lit.value),
                ty: self.ctx.krate.types.intern(Type::String),
            }),
            Expression::BooleanLiteral(lit) => Ok(ConstLiteral {
                literal: Literal::Bool(lit.value),
                ty: self.ctx.krate.types.intern(Type::Bool),
            }),
            Expression::NullLiteral(_) => Ok(ConstLiteral {
                literal: Literal::None,
                ty: self.ctx.krate.types.intern(Type::UNDEFINED),
            }),
            Expression::RegExpLiteral(lit) => Ok(ConstLiteral {
                literal: Literal::String(Self::regex_literal_pattern_text(lit)),
                ty: self.ctx.krate.types.intern(Type::String),
            }),
            Expression::Identifier(ident) => self
                .resolve_const_literal_by_name(ident.name.as_str())
                .ok_or_else(|| {
                    SmeltError::unsupported(
                        self.span(ident.span.start, ident.span.end),
                        format!(
                            "exported const expression references unresolved const `{}`",
                            ident.name
                        ),
                    )
                }),
            Expression::ParenthesizedExpression(parenthesized) => {
                self.literal_const_expression(&parenthesized.expression)
            }
            Expression::TSAsExpression(as_expr) => {
                self.literal_const_expression(&as_expr.expression)
            }
            Expression::TSSatisfiesExpression(satisfies) => {
                self.literal_const_expression(&satisfies.expression)
            }
            Expression::TSNonNullExpression(non_null) => {
                self.literal_const_expression(&non_null.expression)
            }
            Expression::UnaryExpression(unary) => self.unary_literal_const_expression(unary),
            Expression::BinaryExpression(binary) => self.binary_literal_const_expression(binary),
            Expression::CallExpression(call) => self.call_literal_const_expression(call),
            Expression::StaticMemberExpression(member) => {
                self.member_literal_const_expression(member)
            }
            _ => Err(SmeltError::unsupported(
                self.span(expression.span().start, expression.span().end),
                "exported const values currently support primitive literals and foldable primitive expressions",
            )),
        }
    }

    /// A regex literal as one JavaScript pattern string, for a site that takes
    /// a pattern rather than a `RegExp` value.
    ///
    /// The `i`, `m` and `s` flags fold into an ES2025 modifier group
    /// (`/a/i` is `(?i:a)`), which is JavaScript syntax with the flags' exact
    /// meaning, so the string is a pattern `new RegExp(text)` reads the same
    /// way. The other flags have no in-pattern spelling; a site that needs
    /// them takes the literal as a `RegExp` value (`regexp_literal_expression`).
    pub(in crate::lowering) fn regex_literal_pattern_text(
        literal: &oxc::ast::ast::RegExpLiteral<'_>,
    ) -> String {
        let flags = literal.regex.flags.to_string();
        let modifiers = flags
            .chars()
            .filter(|flag| matches!(flag, 'i' | 'm' | 's'))
            .collect::<String>();
        let pattern = Self::regex_literal_pattern_text_without_flags(literal);
        if modifiers.is_empty() {
            pattern
        } else {
            format!("(?{modifiers}:{pattern})")
        }
    }

    /// A regex literal's JavaScript pattern source, without its flags.
    ///
    /// The runtime `RegExp` (`SmeltRegExp`, on `regress`) reads ECMAScript
    /// pattern syntax itself, so the source is kept as written.
    pub(in crate::lowering) fn regex_literal_pattern_text_without_flags(
        literal: &oxc::ast::ast::RegExpLiteral<'_>,
    ) -> String {
        literal.regex.pattern.text.to_string()
    }

    /// Return whether an exported const has known metadata value that is safe to skip.
    ///
    /// Two recognized shapes are skippable because the bound name resolves to a
    /// builtin Smelt already models elsewhere, so re-emitting the const would only
    /// fail to fold:
    /// - `Symbol.for(...)` registry lookups (a runtime symbol value).
    /// - A host-constructor presence alias such as es-toolkit's
    ///   `export const DOMException = typeof globalThis.DOMException !== 'undefined'
    ///   ? globalThis.DOMException : (Error as ...)`. The conditional selects the
    ///   host constructor when present and an `Error` fallback otherwise; Smelt
    ///   always models the constructor (`new DOMException`, `instanceof
    ///   DOMException`), so the alias const is dropped and the identifier resolves
    ///   through the builtin path instead.
    pub(in crate::lowering) fn is_known_non_importable_exported_const(
        &self,
        expression: &Expression<'_>,
    ) -> bool {
        if let Expression::CallExpression(call) = expression
            && self.is_symbol_for_call(call)
        {
            return true;
        }
        Self::is_host_constructor_presence_alias(expression)
    }

    /// Return whether a call expression is `Symbol.for(...)`.
    ///
    /// Recognizes the global registry constructor by its `Symbol.for` callee
    /// shape, independent of the argument, so both the const-folding path and the
    /// non-importable-const check agree on what a registry symbol looks like.
    fn is_symbol_for_call(&self, call: &oxc::ast::ast::CallExpression<'_>) -> bool {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return false;
        };
        let Expression::Identifier(object) = &member.object else {
            return false;
        };
        self.names_host(object.name.as_str(), "Symbol") && member.property.name == "for"
    }

    /// Return the string-literal description of a `Symbol.for("desc")` call.
    ///
    /// Only a single string-literal argument folds to a stable registry
    /// description; a non-literal argument (a computed description) has no
    /// compile-time spelling and returns `None`, leaving the const on the runtime
    /// value path.
    pub(in crate::lowering) fn symbol_for_call_description<'a>(
        &self,
        call: &'a oxc::ast::ast::CallExpression<'a>,
    ) -> Option<Cow<'a, str>> {
        if !self.is_symbol_for_call(call) {
            return None;
        }
        let [Argument::StringLiteral(description)] = call.arguments.as_slice() else {
            return None;
        };
        Some(js_str_text(description.value))
    }

    /// Return whether an initializer is a `globalThis.X`-presence host-constructor
    /// alias, where `X` is a modeled builtin constructor.
    ///
    /// Matches the `<test> ? globalThis.X : <fallback>` ternary es-toolkit uses to
    /// re-export host globals with a fallback. Recognition keys on the consequent
    /// being a `globalThis.X` member access whose property names a builtin Smelt
    /// models (currently `DOMException`); the test and fallback shapes are not
    /// inspected because the modeled builtin makes them irrelevant.
    pub(in crate::lowering) fn is_host_constructor_presence_alias(
        expression: &Expression<'_>,
    ) -> bool {
        let Expression::ConditionalExpression(conditional) = expression else {
            return false;
        };
        let Expression::StaticMemberExpression(member) = &conditional.consequent else {
            return false;
        };
        Self::is_global_alias_member_host_constructor(member)
    }

    /// Return whether a member access is `globalThis.X` (or `global.X` / `self.X`)
    /// for a modeled builtin host constructor `X`.
    pub(in crate::lowering) fn is_global_alias_member_host_constructor(
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
    ) -> bool {
        let Expression::Identifier(object) = &member.object else {
            return false;
        };
        smelt_stdlib::GLOBAL_OBJECT_ALIASES.contains(&object.name.as_str())
            && member.property.name == "DOMException"
    }

    /// Fold a supported unary expression inside an exported const initializer.
    pub(in crate::lowering) fn unary_literal_const_expression(
        &mut self,
        unary: &oxc::ast::ast::UnaryExpression<'_>,
    ) -> Result<ConstLiteral, SmeltError> {
        let value = self.literal_const_expression(&unary.argument)?;
        match (unary.operator, value.literal) {
            (UnaryOperator::UnaryPlus, Literal::Float(number)) => Ok(ConstLiteral {
                literal: Literal::Float(number),
                ty: self.ctx.krate.types.intern(Type::Float),
            }),
            (UnaryOperator::UnaryNegation, Literal::Float(number)) => Ok(ConstLiteral {
                literal: Literal::Float(-number),
                ty: self.ctx.krate.types.intern(Type::Float),
            }),
            (UnaryOperator::BitwiseNot, Literal::Float(number)) => Ok(ConstLiteral {
                literal: Literal::Float(f64::from(!js_to_int32(number))),
                ty: self.ctx.krate.types.intern(Type::Float),
            }),
            (UnaryOperator::LogicalNot, Literal::Bool(value)) => Ok(ConstLiteral {
                literal: Literal::Bool(!value),
                ty: self.ctx.krate.types.intern(Type::Bool),
            }),
            _ => Err(SmeltError::unsupported(
                self.span(unary.span.start, unary.span.end),
                "exported const unary expressions currently support numeric plus, numeric negation, bitwise not, and boolean not",
            )),
        }
    }

    /// Fold a supported static member expression inside an exported const
    /// initializer into a numeric literal.
    ///
    /// Lodash-style compat code exports module constants that alias well-known
    /// global numeric members (`export const MAX_INTEGER = Number.MAX_VALUE`).
    /// These are compile-time constants, so they fold to the same `Float`
    /// literals that the runtime `Number.<constant>` reader produces.
    ///
    /// This folder only recognizes the well-known Number/Math numeric constants
    /// because they are the only member expressions with a stable primitive
    /// literal value. Other statically resolvable member expressions — an
    /// object-const field, a namespace member, or a builtin member such as
    /// `Array.prototype` / `Array.prototype.slice` — are routed through general
    /// expression lowering at the declaration site (see
    /// `const_item_declarations`) rather than folded here, so they resolve to
    /// their concrete or erased-`Unknown` value instead of erroring. The error
    /// returned here is therefore only reached when a member expression appears
    /// nested inside another foldable const expression (a binary operand or a
    /// switch-case label), where a primitive literal is required.
    pub(in crate::lowering) fn member_literal_const_expression(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
    ) -> Result<ConstLiteral, SmeltError> {
        // A `case EnumName.Member:` label or an enum-member operand inside
        // another foldable const expression resolves to the member's
        // const-folded value.
        let property = member.property.name.as_str();
        let folding = match &member.object {
            Expression::Identifier(object) => {
                self.enum_folding_member(Some(object.name.as_str()), property)
            }
            _ => None,
        };
        if let Some(value) = folding.or_else(|| self.enum_member_literal(&member.object, property))
        {
            return Ok(value);
        }
        if let Expression::Identifier(object) = &member.object
            && self.host_global_named(object.name.as_str()).is_some()
        {
            let value = match object.name.as_str() {
                "Number" => smelt_stdlib::number_constant(property),
                "Math" => smelt_stdlib::math_constant(property),
                _ => None,
            };
            if let Some(value) = value {
                return Ok(ConstLiteral {
                    literal: Literal::Float(value),
                    ty: self.ctx.krate.types.intern(Type::Float),
                });
            }
        }
        Err(SmeltError::unsupported(
            self.span(member.span.start, member.span.end),
            "exported const member expressions support well-known Number/Math numeric constants only",
        ))
    }

    /// Fold a supported binary expression inside an exported const initializer.
    pub(in crate::lowering) fn binary_literal_const_expression(
        &mut self,
        binary: &oxc::ast::ast::BinaryExpression<'_>,
    ) -> Result<ConstLiteral, SmeltError> {
        if let Some(value) = self.global_probe_const_value(binary) {
            return Ok(ConstLiteral {
                literal: Literal::Bool(value),
                ty: self.ctx.krate.types.intern(Type::Bool),
            });
        }
        let lhs = self.literal_const_expression(&binary.left)?;
        let rhs = self.literal_const_expression(&binary.right)?;
        match (lhs.literal, rhs.literal) {
            (Literal::Float(lhs), Literal::Float(rhs)) => {
                let value = match binary.operator {
                    BinaryOperator::Addition => lhs + rhs,
                    BinaryOperator::Subtraction => lhs - rhs,
                    BinaryOperator::Multiplication => lhs * rhs,
                    BinaryOperator::Division => lhs / rhs,
                    BinaryOperator::Remainder => lhs % rhs,
                    BinaryOperator::Exponential => lhs.powf(rhs),
                    // Bitwise operators work on the operands' ToInt32 (the
                    // shift count on its low five bits); `>>>` reads the left
                    // operand as ToUint32 and answers an unsigned value.
                    BinaryOperator::BitwiseOR => f64::from(js_to_int32(lhs) | js_to_int32(rhs)),
                    BinaryOperator::BitwiseAnd => f64::from(js_to_int32(lhs) & js_to_int32(rhs)),
                    BinaryOperator::BitwiseXOR => f64::from(js_to_int32(lhs) ^ js_to_int32(rhs)),
                    BinaryOperator::ShiftLeft => {
                        f64::from(js_to_int32(lhs).wrapping_shl(js_to_int32(rhs).cast_unsigned()))
                    }
                    BinaryOperator::ShiftRight => {
                        f64::from(js_to_int32(lhs).wrapping_shr(js_to_int32(rhs).cast_unsigned()))
                    }
                    BinaryOperator::ShiftRightZeroFill => f64::from(
                        js_to_int32(lhs)
                            .cast_unsigned()
                            .wrapping_shr(js_to_int32(rhs).cast_unsigned()),
                    ),
                    _ => {
                        return Err(SmeltError::unsupported(
                            self.span(binary.span.start, binary.span.end),
                            "exported numeric const expressions support arithmetic and bitwise operators only",
                        ));
                    }
                };
                Ok(ConstLiteral {
                    literal: Literal::Float(value),
                    ty: self.ctx.krate.types.intern(Type::Float),
                })
            }
            (Literal::String(lhs), Literal::String(rhs))
                if binary.operator == BinaryOperator::Addition =>
            {
                Ok(ConstLiteral {
                    literal: Literal::String(format!("{lhs}{rhs}")),
                    ty: self.ctx.krate.types.intern(Type::String),
                })
            }
            _ => Err(SmeltError::unsupported(
                self.span(binary.span.start, binary.span.end),
                "exported const binary expressions currently require matching primitive operands",
            )),
        }
    }

    /// Fold a global feature probe inside an exported const initializer.
    ///
    /// Exported consts are folded by a dedicated literal evaluator that never
    /// runs the general expression lowering, so the `typeof globalThis !==
    /// "undefined"` and `"Map" in globalThis` probes are folded here too, using
    /// the same registry-derived answers as the runtime-expression erasure. This
    /// keeps `export const supported = typeof globalThis === "object";` a foldable
    /// primitive instead of an "unresolved const" blocker. Returns `None` when the
    /// binary expression is not a recognized global probe.
    pub(in crate::lowering) fn global_probe_const_value(
        &self,
        binary: &oxc::ast::ast::BinaryExpression<'_>,
    ) -> Option<bool> {
        // `"<key>" in <global-alias>`.
        if binary.operator == BinaryOperator::In
            && self.expr_is_global_alias(&binary.right)
            && let Expression::StringLiteral(key_lit) = &binary.left
        {
            return match smelt_stdlib::global_member_presence(&js_str_text(key_lit.value)) {
                smelt_stdlib::GlobalPresence::Present => Some(true),
                smelt_stdlib::GlobalPresence::Absent => Some(false),
                // `Unknown` (and any future undecided presence) must not fold.
                _ => None,
            };
        }
        // `typeof <global-alias> ===/!== "<kind>"`, in either operand order.
        let is_equality = match binary.operator {
            BinaryOperator::StrictEquality | BinaryOperator::Equality => true,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality => false,
            _ => return None,
        };
        let (operand_name, literal) = ambient_globals::typeof_identifier_name(&binary.left)
            .map(|name| (name, &binary.right))
            .or_else(|| {
                ambient_globals::typeof_identifier_name(&binary.right)
                    .map(|name| (name, &binary.left))
            })?;
        let Expression::StringLiteral(kind_lit) = literal else {
            return None;
        };
        let operand_is_global_alias = self.is_ambient_global_alias(operand_name);
        ambient_globals::global_typeof_probe_value(
            operand_is_global_alias,
            &js_str_text(kind_lit.value),
            is_equality,
        )
    }

    /// Fold supported pure calls inside exported const initializers.
    ///
    /// `Symbol.for(<string literal>)` folds to a stable registry-symbol literal
    /// (`Symbol.for(<description>)`), matching the string the runtime `Symbol.for`
    /// value path produces. Registry symbols are globally interned by
    /// description, so this shared spelling lets a `const K = Symbol.for("k")`
    /// alias fold to the same synthetic computed-key member as an inline
    /// `[Symbol.for("k")]` key. A unique `Symbol(...)` gets a fresh
    /// span-tagged spelling because it has fresh identity each evaluation.
    pub(in crate::lowering) fn call_literal_const_expression(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> Result<ConstLiteral, SmeltError> {
        if let Some(description) = self.symbol_for_call_description(call) {
            return Ok(ConstLiteral {
                literal: Literal::Symbol(symbols::registry_symbol_spelling(&description)),
                ty: self.ctx.krate.types.intern(Type::Symbol),
            });
        }
        if matches!(&call.callee, Expression::Identifier(callee) if self.names_host(callee.name.as_str(), "Symbol"))
        {
            if call.arguments.len() > 1 {
                return Err(SmeltError::unsupported(
                    self.span(call.span.start, call.span.end),
                    "Symbol(...) supports at most one description argument",
                ));
            }
            // Same spelling the ordinary call path produces, description included:
            // a folded initializer and a directly lowered `Symbol('d')` at the same
            // source offset denote one symbol and must compare equal at runtime.
            let description = match call.arguments.first() {
                Some(Argument::StringLiteral(literal)) => js_str_text(literal.value),
                _ => Cow::Borrowed(""),
            };
            return Ok(ConstLiteral {
                literal: Literal::Symbol(symbols::unique_symbol_spelling(
                    &description,
                    self.span(call.span.start, call.span.end),
                )),
                ty: self.ctx.krate.types.intern(Type::Symbol),
            });
        }
        let Some(op) =
            stdlib_dispatch::pure_math_call(call, &|name, global| self.names_host(name, global))
        else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "exported const call expressions currently support only Symbol and selected Math calls",
            ));
        };
        let args = call
            .arguments
            .iter()
            .map(|argument| self.number_literal_const_argument(argument))
            .collect::<Result<Vec<_>, _>>()?;
        let value = Self::fold_pure_math_const(op, &args).ok_or_else(|| {
            SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "exported const Math call has an unsupported argument count",
            )
        })?;
        Ok(ConstLiteral {
            literal: Literal::Float(value),
            ty: self.ctx.krate.types.intern(Type::Float),
        })
    }

    /// Fold one pure numeric Math operation using JavaScript-compatible f64 behavior.
    pub(in crate::lowering) fn fold_pure_math_const(op: MathFunction, args: &[f64]) -> Option<f64> {
        match op {
            MathFunction::Abs => single_arg(args).map(f64::abs),
            MathFunction::Floor => single_arg(args).map(f64::floor),
            MathFunction::Ceil => single_arg(args).map(f64::ceil),
            MathFunction::Round => single_arg(args).map(f64::round),
            MathFunction::Trunc => single_arg(args).map(f64::trunc),
            MathFunction::Max => Some(args.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
            MathFunction::Min => Some(args.iter().copied().fold(f64::INFINITY, f64::min)),
            MathFunction::Hypot => Some(args.iter().map(|arg| arg * arg).sum::<f64>().sqrt()),
            MathFunction::Sqrt => single_arg(args).map(f64::sqrt),
            MathFunction::Cbrt => single_arg(args).map(f64::cbrt),
            MathFunction::Sign => single_arg(args).map(|arg| {
                if arg.is_nan() || arg == 0.0_f64 {
                    arg
                } else {
                    arg.signum()
                }
            }),
            MathFunction::Sin => single_arg(args).map(f64::sin),
            MathFunction::Cos => single_arg(args).map(f64::cos),
            MathFunction::Tan => single_arg(args).map(f64::tan),
            MathFunction::Asin => single_arg(args).map(f64::asin),
            MathFunction::Acos => single_arg(args).map(f64::acos),
            MathFunction::Atan => single_arg(args).map(f64::atan),
            MathFunction::Log => single_arg(args).map(f64::ln),
            MathFunction::Log10 => single_arg(args).map(f64::log10),
            MathFunction::Log2 => single_arg(args).map(f64::log2),
            MathFunction::Exp => single_arg(args).map(f64::exp),
            MathFunction::Pow => two_args(args).map(|(base, exponent)| base.powf(exponent)),
            MathFunction::Atan2 => two_args(args).map(|(y, x)| y.atan2(x)),
            _ => None,
        }
    }

    /// Fold one numeric argument in an exported const call expression.
    pub(in crate::lowering) fn number_literal_const_argument(
        &mut self,
        argument: &Argument<'_>,
    ) -> Result<f64, SmeltError> {
        let value = match argument {
            Argument::NumericLiteral(lit) => lit.value,
            Argument::Identifier(ident) => {
                let Some(ConstLiteral {
                    literal: Literal::Float(value),
                    ..
                }) = self.consts.literal(ident.name.as_str())
                else {
                    return Err(SmeltError::unsupported(
                        self.span(ident.span.start, ident.span.end),
                        format!(
                            "exported const Math.pow argument references non-numeric const `{}`",
                            ident.name
                        ),
                    ));
                };
                *value
            }
            Argument::CallExpression(call) => {
                let ConstLiteral {
                    literal: Literal::Float(value),
                    ..
                } = self.call_literal_const_expression(call)?
                else {
                    return Err(SmeltError::unsupported(
                        self.span(call.span.start, call.span.end),
                        "exported const Math arguments must be numeric",
                    ));
                };
                value
            }
            Argument::UnaryExpression(unary) => {
                let ConstLiteral {
                    literal: Literal::Float(value),
                    ..
                } = self.unary_literal_const_expression(unary)?
                else {
                    return Err(SmeltError::unsupported(
                        self.span(unary.span.start, unary.span.end),
                        "exported const Math.pow arguments must be numeric",
                    ));
                };
                value
            }
            Argument::BinaryExpression(binary) => {
                let ConstLiteral {
                    literal: Literal::Float(value),
                    ..
                } = self.binary_literal_const_expression(binary)?
                else {
                    return Err(SmeltError::unsupported(
                        self.span(binary.span.start, binary.span.end),
                        "exported const Math.pow arguments must be numeric",
                    ));
                };
                value
            }
            Argument::ParenthesizedExpression(parenthesized) => {
                let ConstLiteral {
                    literal: Literal::Float(value),
                    ..
                } = self.literal_const_expression(&parenthesized.expression)?
                else {
                    return Err(SmeltError::unsupported(
                        self.span(parenthesized.span.start, parenthesized.span.end),
                        "exported const Math arguments must be numeric",
                    ));
                };
                value
            }
            Argument::TSAsExpression(as_expr) => {
                let ConstLiteral {
                    literal: Literal::Float(value),
                    ..
                } = self.literal_const_expression(&as_expr.expression)?
                else {
                    return Err(SmeltError::unsupported(
                        self.span(as_expr.span.start, as_expr.span.end),
                        "exported const Math arguments must be numeric",
                    ));
                };
                value
            }
            Argument::TSSatisfiesExpression(satisfies) => {
                let ConstLiteral {
                    literal: Literal::Float(value),
                    ..
                } = self.literal_const_expression(&satisfies.expression)?
                else {
                    return Err(SmeltError::unsupported(
                        self.span(satisfies.span.start, satisfies.span.end),
                        "exported const Math arguments must be numeric",
                    ));
                };
                value
            }
            Argument::TSNonNullExpression(non_null) => {
                let ConstLiteral {
                    literal: Literal::Float(value),
                    ..
                } = self.literal_const_expression(&non_null.expression)?
                else {
                    return Err(SmeltError::unsupported(
                        self.span(non_null.span.start, non_null.span.end),
                        "exported const Math arguments must be numeric",
                    ));
                };
                value
            }
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(argument.span().start, argument.span().end),
                    "exported const Math arguments must be foldable numeric expressions",
                ));
            }
        };
        Ok(value)
    }

    // Continued in the next split builder file.
}

/// JavaScript's `ToInt32`: `value` truncated toward zero and wrapped modulo `2^32`
/// into the signed 32-bit range; `NaN` and the infinities are 0.
fn js_to_int32(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let wrapped = value.trunc().rem_euclid(4_294_967_296.0);
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`wrapped` is an integer in [0, 2^32), so it is a `u32` exactly"
    )]
    let bits = wrapped as u32;
    bits.cast_signed()
}
