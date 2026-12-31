//! Callback body lowering: block/terminating/side-effect statements, guard
//! narrowing, param-pattern binding and inference, arrow closure bodies,
//! throw analysis, and capture-name collection over expressions/statements.

use super::super::support::{arrow_block_statements, statement_terminates};
use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::param_prelude::BoundParam;
use crate::lowering::record_reads::source_span;
use crate::lowering::speculation::SpeculationMark;
use crate::lowering::state::fn_ctx::BodyKind;
use crate::lowering::state::local_scope::ScopeGroups;
use crate::lowering::stmt::destructured_pattern::{DestructuringPattern, PatternShape};
use crate::lowering::{
    Argument, ArrayExpressionElement, AssignmentTarget, BinaryOperator, BindingPattern, Body,
    CaptureMode, ChainElement, ClosureCapture, Expr, ExprKind, Expression, ForStatementInit,
    ForStatementLeft, FunctionType, HashMap, HashSet, LocalDecl, ModuleBuilder, ObjectPropertyKind,
    Param, SimpleAssignmentTarget, SmeltError, Span, Statement, Stmt, Type,
};
use smelt_hir::{ErasureReason, TypeParamDef};
/// The body form of a callback lowered through a real HIR closure body.
///
/// Selects how [`ModuleBuilder::closure_body_expr_from_parts`] lowers the
/// callback body: an arrow expression body (`x => x + 1`) whose single
/// expression becomes the closure's return, or a statement block (`{ ... }`)
/// shared by block-bodied arrows and `function` expression callbacks.
///
/// The variants hold only borrowed AST references, so the enum is `Copy` and is
/// passed by value.
#[derive(Clone, Copy)]
enum ClosureBodyKind<'a, 'src> {
    /// An expression-bodied arrow; its return expression is lowered with a
    /// contextual type hint and may drive return-type inference.
    ArrowExpression(&'a oxc::ast::ast::ArrowFunctionExpression<'src>),
    /// A statement block, used by block-bodied arrows and function expressions.
    Statements(&'a [Statement<'src>]),
}

impl ModuleBuilder<'_> {
    /// The type of `param`, the parameter `index` of `arrow`: the one rule for an
    /// arrow in any place, a module's constant included. The annotation says it,
    /// else the contextual signature, else the checker's type of the binding,
    /// which it takes from the default (`(d = new Date(0)) => ..`), else the
    /// default's own type (`(o = { a: 1 }) => ..`, a type without a name).
    pub(in crate::lowering) fn arrow_parameter_type(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        index: usize,
        param: &oxc::ast::ast::FormalParameter<'_>,
        contextual_function: Option<&FunctionType>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let ty = param
            .type_annotation
            .as_ref()
            .map(|annotation| {
                let written = self.ts_type_to_hir(&annotation.type_annotation)?;
                let annotated = contextual_function
                    .and_then(|function| function.params.get(index))
                    .map_or(written, |slot| self.tuple_stored_as_context(written, *slot));
                Ok::<_, SmeltError>(self.presence_widened_param_type(param, annotated))
            })
            .transpose()?
            .or_else(|| {
                contextual_function
                    .and_then(|function| self.contextual_param_type_at(function, index))
            });
        // An unannotated identifier parameter whose context Smelt lost (or
        // erased) takes the type TypeScript's contextual typing gave it.
        let ty = match (&param.pattern, ty) {
            (BindingPattern::BindingIdentifier(binding), contextual)
                if param.type_annotation.is_none()
                    && contextual.is_none_or(|contextual_ty| {
                        matches!(self.ctx.krate.types.get(contextual_ty), Some(Type::Unknown))
                            || self.type_mentions_out_of_scope_type_param(contextual_ty)
                    }) =>
            {
                let checked = self.checker_binding_type(binding.span.start, binding.span.end);
                // An instantiation at `never` (`flatMapDeep([], n => [[n]])`
                // infers `T = never`) says the callback is never called; it
                // gives `n` no type a value can have, so the parameter keeps
                // the callee's signature as before rather than becoming an
                // uninhabited local its body cannot build values from.
                let checked = checked.filter(|checked_ty| {
                    contextual.is_none_or(|contextual_ty| {
                        !self.type_mentions_out_of_scope_type_param(contextual_ty)
                    }) || !matches!(self.ctx.krate.types.get(*checked_ty), Some(Type::Never))
                });
                checked.unwrap_or_else(|| {
                    contextual
                        .unwrap_or_else(|| self.infer_unannotated_arrow_param_type(arrow, index))
                })
            }
            (_, Some(ty)) => ty,
            (BindingPattern::BindingIdentifier(_), None) => {
                self.infer_unannotated_arrow_param_type(arrow, index)
            }
            (_, None) => self.default_value_type(param).unwrap_or_else(|| {
                self.erase_with(
                    ErasureReason::MissingAnnotation,
                    "destructured closure parameter",
                )
            }),
        };
        let ty = self.open_record_parameter((arrow.span.start, index), param, ty);
        // An optional parameter (`x?: T`) has type `T | undefined` inside the
        // body, matching the function-type lowering in `function_type_to_hir`
        // (`lowering/ty/annotations.rs`). Without
        // this the param looks non-nullable, so an `x === undefined` guard
        // constant-folds to `false`.
        // A default the caller may omit has the same ABI, as for a function
        // declaration; a contextual signature that always passes a value keeps
        // its own parameter.
        let omittable_default = contextual_function
            .is_none_or(|function| self.may_pass_undefined(function, index))
            && self.parameter_default(param, ty).is_some()
            && !self.holds_undefined(ty);
        Ok(if param.optional || omittable_default {
            smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, ty)
        } else {
            ty
        })
    }

    /// `ty`, the type of the parameter `index` of the callback at `start`, or that of what
    /// the callback is passed, where it is a property of an open record or what a promise
    /// settled with: one that the type does not declare is no `ty`. Each read of the parameter claims
    /// that it is ([`super::super::claimed_results`]).
    fn open_record_parameter(
        &mut self,
        (start, index): (u32, usize),
        param: &oxc::ast::ast::FormalParameter<'_>,
        ty: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        let passed = self
            .open_record_callbacks
            .get(&start)
            .and_then(|callback| callback.params.get(index).copied());
        match (&param.pattern, passed) {
            (BindingPattern::BindingIdentifier(binding), Some(passed))
                if param.type_annotation.is_none() && self.is_claim(passed, ty) =>
            {
                let declared = source_span(self.span(binding.span.start, binding.span.end));
                self.ctx.record_reads.assertion_views.insert(declared, ty);
                passed
            }
            _ => ty,
        }
    }

    /// Whether a call at `signature` can leave its argument `index` out, or
    /// pass `undefined` there: past the declared parameters, in a rest of any
    /// length, or at a parameter that admits `undefined`.
    fn may_pass_undefined(&self, signature: &FunctionType, index: usize) -> bool {
        signature.rest.is_some_and(|rest| index >= rest)
            || signature.params.get(index).is_none_or(|param| {
                self.holds_undefined(*param)
                    || smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, *param).1
            })
    }

    /// The tuple a rest parameter at `rest_index` with no annotation holds: the
    /// parameters left of `signature`, which has no rest of its own.
    pub(in crate::lowering) fn contextual_tuple_rest(
        &mut self,
        signature: Option<&FunctionType>,
        rest_index: usize,
    ) -> Option<smelt_hir::TypeId> {
        let function = signature.filter(|function| function.rest.is_none())?;
        let elements = function.params.get(rest_index..).unwrap_or_default();
        let tuple = Type::Tuple(elements.to_vec());
        let ty = self.ctx.krate.types.intern(tuple);
        self.is_typed_tuple(ty).then_some(ty)
    }

    /// Whether `ty` is a tuple whose elements all have a type.
    ///
    /// A tuple the source did not write is taken only then: splitting an erased
    /// context (`(x: any, y: any) =>`) into one erased parameter per element
    /// types nothing and erases more values than the one list did.
    fn is_typed_tuple(&self, ty: smelt_hir::TypeId) -> bool {
        self.fixed_tuple_rest_elements(ty).is_some_and(|elements| {
            elements
                .iter()
                .all(|element| !self.type_contains_unknown(*element))
        })
    }

    /// Read arrow parameter types, using contextual function types for omitted annotations.
    pub(in crate::lowering) fn arrow_callback_param_types_with_hint(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        contextual_function: Option<&FunctionType>,
    ) -> Result<Vec<smelt_hir::TypeId>, SmeltError> {
        let mut params = Vec::new();
        for (index, param) in arrow.params.items.iter().enumerate() {
            params.push(self.arrow_parameter_type(arrow, index, param, contextual_function)?);
        }
        if let Some(rest) = &arrow.params.rest {
            let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument else {
                return Err(SmeltError::unsupported(
                    self.span(rest.span.start, rest.span.end),
                    "destructured rest closure parameters need closure-body lowering",
                ));
            };
            let rest_index = arrow.params.items.len();
            // The rest parameter's type: its annotation; else the tuple of the
            // contextual signature's remaining parameters when that signature
            // has none of its own (TypeScript's rule, and the slot ABI the
            // closure is adapted into); else the checker's type for the
            // binding. A fixed-width tuple becomes fixed parameters
            // (`lowering::tuple_rest`).
            let annotated = rest
                .type_annotation
                .as_ref()
                .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                .transpose()?
                .or_else(|| self.counted_rest_type(rest));
            let contextual_rest = contextual_function.and_then(|function| {
                function
                    .rest
                    .filter(|index| *index == rest_index)
                    .and_then(|index| function.params.get(index).copied())
            });
            let annotated = self.contextual_argument_list_rest(annotated, contextual_rest);
            let contextual_tuple = self.contextual_tuple_rest(contextual_function, rest_index);
            let tuple_ty = match annotated {
                Some(ty) => self.fixed_tuple_rest_elements(ty).map(|_| ty),
                None => contextual_tuple.or_else(|| {
                    if contextual_function.is_some() {
                        return None;
                    }
                    self.checker_binding_type(binding.span.start, binding.span.end)
                        .filter(|ty| self.is_typed_tuple(*ty))
                }),
            };
            if let Some(tuple_ty) = tuple_ty
                && let Some(elements) = self.fixed_tuple_rest_elements(tuple_ty)
            {
                self.tuple_rest_arrows
                    .insert((arrow.params.span.start, arrow.params.span.end), tuple_ty);
                params.extend(elements);
                return Ok(params);
            }
            self.tuple_rest_arrows
                .remove(&(arrow.params.span.start, arrow.params.span.end));
            let ty = annotated
                .or_else(|| {
                    contextual_function.map(|function| {
                        // A contextual rest at the arrow's own rest position
                        // is its type. Past a contextual LIST rest, the
                        // arrow's rest collects the remaining elements of that
                        // same list: `(a, ...more) =>` at `(...args:
                        // number[]) => number` binds `more: number[]`, as
                        // TypeScript types it (the union below finds no
                        // parameter after the rest and erased the element).
                        if let Some(signature_rest) = function.rest
                            && signature_rest <= rest_index
                            && let Some(rest_ty) = function.params.get(signature_rest)
                            && (signature_rest == rest_index
                                || matches!(
                                    self.ctx.krate.types.get(*rest_ty),
                                    Some(Type::List(_))
                                ))
                        {
                            return *rest_ty;
                        }
                        // The element type is the union of the remaining
                        // parameters' types, FLAT: a parameter that is itself
                        // a union (`detail: number | string`) contributes its
                        // arms, as TypeScript's unions are flat. A nested
                        // union cannot be a concrete Rust enum, so leaving it
                        // nested erased the whole rest list.
                        let mut item_tys = Vec::new();
                        for param_ty in function.params.iter().skip(rest_index).copied() {
                            for arm in self.flatten_union_member_types(param_ty) {
                                if !item_tys.contains(&arm) {
                                    item_tys.push(arm);
                                }
                            }
                        }
                        let item_ty = match item_tys.as_slice() {
                            [single] => *single,
                            [] => self.erase_with(
                                ErasureReason::MissingAnnotation,
                                "closure rest parameter",
                            ),
                            _ => self.ctx.krate.types.intern(Type::Union(item_tys)),
                        };
                        self.ctx.krate.types.intern(Type::List(item_ty))
                    })
                })
                .unwrap_or_else(|| {
                    let item_ty =
                        self.erase_with(ErasureReason::MissingAnnotation, "closure rest parameter");
                    self.ctx.krate.types.intern(Type::List(item_ty))
                });
            let Ok((ty, _)) = self.rest_param_array_type(ty) else {
                return Err(SmeltError::unsupported(
                    self.span(rest.span.start, rest.span.end),
                    "rest closure parameter type must be an array type",
                ));
            };
            params.push(ty);
        }
        Ok(params)
    }

    /// Resolve the contextual type for a *fixed* arrow parameter at `index`
    /// against a callback signature that may end in a rest parameter.
    ///
    /// A user callback can spell fewer, fixed parameters than a variadic
    /// contextual signature (e.g. `(item, item2, item3)` against
    /// `(...args: T[]) => R`, as in `unzipWith`). A fixed parameter that lands
    /// at or past the signature's rest position takes the rest's *element*
    /// type, not the rest list/tuple type itself — otherwise `item` would be
    /// typed `T[]` and arithmetic on it fails (E0369/E0308). Parameters before
    /// the rest position resolve positionally as before.
    ///
    /// `None` when the rest slot gives no element type (an unbound argument
    /// list).
    pub(in crate::lowering) fn contextual_param_type_at(
        &self,
        function: &FunctionType,
        index: usize,
    ) -> Option<smelt_hir::TypeId> {
        if let Some(rest_index) = function.rest
            && index >= rest_index
            && let Some(rest_ty) = function.params.get(rest_index).copied()
        {
            return match self.ctx.krate.types.get(rest_ty) {
                Some(Type::List(item)) => Some(*item),
                // An argument list (`(...args: A) => R`, Rule A of
                // `docs/design/variadic-callable-generics.md`) not yet bound
                // to a tuple has no element type of its own: the parameter
                // takes the type the checker gave it, as a lost context does.
                Some(Type::TypeParam { .. } | Type::Mapped(_))
                    if self.is_argument_list_param(rest_ty) =>
                {
                    None
                }
                Some(Type::Tuple(items)) => items
                    .get(index - rest_index)
                    .copied()
                    .or_else(|| items.last().copied()),
                _ => Some(rest_ty),
            };
        }
        function.params.get(index).copied()
    }

    /// Record a `MissingAnnotation` erasure when a closure lowered with no
    /// return annotation and no contextual return type still returns `unknown`
    /// (or `Promise<unknown>`).
    ///
    /// Such closures are lowered with the `unknown` "no hint" sentinel so the
    /// body's own returns can be inferred; only when that inference fails is
    /// the return value actually erased, and that is recorded here at the
    /// current anchor. `closure` must be the closure expression in `body`,
    /// lowered from the source function spanning `source`. A return the
    /// checker inferred as `any` is recorded as `explicit-any`
    /// ([`Self::checker_function_returns_any`]).
    pub(in crate::lowering) fn record_unhinted_closure_return(
        &mut self,
        closure: smelt_hir::ExprId,
        source: oxc::span::Span,
        body: &Body,
    ) {
        if self.closure_return_erased(closure, body) {
            let reason = if self.checker_function_returns_any(source.start, source.end) {
                ErasureReason::ExplicitAny
            } else {
                ErasureReason::MissingAnnotation
            };
            let _ = self.erase_with(reason, "closure return");
        }
    }

    /// Whether the closure expression `closure` in `body` returns `unknown`
    /// (or `Promise<unknown>`): the "no hint" sentinel its body inference
    /// could not replace.
    pub(in crate::lowering) fn closure_return_erased(
        &self,
        closure: smelt_hir::ExprId,
        body: &Body,
    ) -> bool {
        let return_ty = match self.ctx.krate.types.get(Self::expr_ty(body, closure)) {
            Some(Type::Function(function)) => function.return_ty,
            _ => return false,
        };
        match self.ctx.krate.types.get(return_ty) {
            Some(Type::Unknown) => true,
            Some(Type::Future(inner)) => {
                matches!(self.ctx.krate.types.get(*inner), Some(Type::Unknown))
            }
            _ => false,
        }
    }

    /// Infer a conservative type for an unannotated arrow parameter.
    ///
    /// TypeScript normally gets these from contextual typing. When Smelt loses
    /// that context through imported generic helpers, arithmetic use inside the
    /// callback is still enough to recover a numeric parameter; other cases use
    /// `unknown` so typed library code can keep lowering.
    pub(in crate::lowering) fn infer_unannotated_arrow_param_type(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        index: usize,
    ) -> smelt_hir::TypeId {
        let Some(param_name) = arrow
            .params
            .items
            .get(index)
            .and_then(|param| Self::simple_binding_pattern_name(&param.pattern))
        else {
            return self.erase_with(ErasureReason::MissingAnnotation, "closure parameter");
        };
        let default = arrow.params.items.get(index);
        if let Some(ty) = default.and_then(|param| self.default_value_type(param)) {
            return ty;
        }
        if self.arrow_param_used_as_number(arrow, param_name) {
            self.ctx.krate.types.intern(Type::Float)
        } else {
            self.erase_with(ErasureReason::MissingAnnotation, param_name)
        }
    }

    /// The type of `param`'s default, as a function declaration's parameter takes
    /// it (`annotated_parameter_type`), unless it is erased.
    fn default_value_type(
        &mut self,
        param: &oxc::ast::ast::FormalParameter<'_>,
    ) -> Option<smelt_hir::TypeId> {
        let default = param.initializer.as_deref()?;
        self.infer_module_global_initializer_type(default)
            .ok()
            .filter(|ty| !matches!(self.ctx.krate.types.get(*ty), Some(Type::Unknown)))
    }

    /// Return a simple identifier name from a binding or defaulted binding pattern.
    pub(in crate::lowering) fn simple_binding_pattern_name<'a>(
        pattern: &'a BindingPattern<'a>,
    ) -> Option<&'a str> {
        match pattern {
            BindingPattern::BindingIdentifier(binding) => Some(binding.name.as_str()),
            BindingPattern::AssignmentPattern(assign) => {
                Self::simple_binding_pattern_name(&assign.left)
            }
            _ => None,
        }
    }

    /// Return true when an arrow parameter participates in arithmetic.
    pub(in crate::lowering) fn arrow_param_used_as_number(
        &self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        param_name: &str,
    ) -> bool {
        self.arrow_return_expression(arrow)
            .is_ok_and(|expr| Self::expression_uses_identifier_in_arithmetic(expr, param_name))
    }

    /// Scan an expression for arithmetic involving a named identifier.
    pub(in crate::lowering) fn expression_uses_identifier_in_arithmetic(
        expression: &Expression<'_>,
        name: &str,
    ) -> bool {
        match expression {
            Expression::BinaryExpression(binary)
                if matches!(
                    binary.operator,
                    BinaryOperator::Subtraction
                        | BinaryOperator::Multiplication
                        | BinaryOperator::Division
                        | BinaryOperator::Remainder
                        | BinaryOperator::Exponential
                ) =>
            {
                Self::expression_contains_identifier(&binary.left, name)
                    || Self::expression_contains_identifier(&binary.right, name)
            }
            Expression::BinaryExpression(binary) => {
                Self::expression_uses_identifier_in_arithmetic(&binary.left, name)
                    || Self::expression_uses_identifier_in_arithmetic(&binary.right, name)
            }
            Expression::NewExpression(new_expr) => {
                matches!(
                    &new_expr.callee,
                    Expression::Identifier(identifier)
                        if Self::is_ts_stdlib_class_name(
                            identifier.name.as_str(),
                            smelt_stdlib::StdlibClass::Date
                        )
                ) && new_expr.arguments.iter().any(|argument| {
                    argument
                        .as_expression()
                        .is_some_and(|expr| Self::expression_contains_identifier(expr, name))
                })
            }
            Expression::ParenthesizedExpression(parenthesized) => {
                Self::expression_uses_identifier_in_arithmetic(&parenthesized.expression, name)
            }
            Expression::TSAsExpression(as_expr) => {
                Self::expression_uses_identifier_in_arithmetic(&as_expr.expression, name)
            }
            _ => false,
        }
    }

    /// Return true when an expression contains a named identifier.
    pub(in crate::lowering) fn expression_contains_identifier(
        expression: &Expression<'_>,
        name: &str,
    ) -> bool {
        match expression {
            Expression::Identifier(identifier) => identifier.name == name,
            Expression::BinaryExpression(binary) => {
                Self::expression_contains_identifier(&binary.left, name)
                    || Self::expression_contains_identifier(&binary.right, name)
            }
            Expression::ParenthesizedExpression(parenthesized) => {
                Self::expression_contains_identifier(&parenthesized.expression, name)
            }
            Expression::TSAsExpression(as_expr) => {
                Self::expression_contains_identifier(&as_expr.expression, name)
            }
            _ => false,
        }
    }

    /// Type an unannotated rest parameter of `argument` that is called with the
    /// FIXED arguments `param_tys` (an array method calls its callback with
    /// `value, index, array`) as the tuple of those arguments, as TypeScript
    /// does; its elements become fixed parameters (`lowering::tuple_rest`).
    /// Typing it as a list of the last argument (the array) did not compile.
    /// Only for argument lists known to be fixed: a contextual signature that
    /// ends in its own rest keeps that rest.
    pub(in crate::lowering) fn type_rest_from_fixed_arguments(
        &mut self,
        argument: &Argument<'_>,
        param_tys: &[smelt_hir::TypeId],
    ) {
        let Argument::ArrowFunctionExpression(arrow) = argument else {
            return;
        };
        let rest_index = arrow.params.items.len();
        let Some(rest) = &arrow.params.rest else {
            return;
        };
        if rest.type_annotation.is_some()
            || param_tys.len() <= rest_index
            || self.counted_rest_type(rest).is_some()
        {
            return;
        }
        let elements = param_tys.get(rest_index..).unwrap_or_default().to_vec();
        let tuple_ty = self.ctx.krate.types.intern(Type::Tuple(elements.clone()));
        if self.fixed_tuple_rest_elements(tuple_ty).is_some()
            && elements
                .iter()
                .all(|element| !self.type_contains_unknown(*element))
        {
            self.tuple_rest_arrows
                .insert((arrow.params.span.start, arrow.params.span.end), tuple_ty);
        }
    }

    /// The list an unannotated rest parameter holds when its contextual type is a
    /// tuple the program stores as one (`TsTypeFacts::tuple_is_shared`):
    /// `(...given) => given.length` where `(a?: number, b?: number)` is expected
    /// asks how many arguments came.
    pub(in crate::lowering) fn counted_rest_type(
        &mut self,
        rest: &oxc::ast::ast::FormalParameterRest<'_>,
    ) -> Option<smelt_hir::TypeId> {
        let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument else {
            return None;
        };
        if rest.type_annotation.is_some() {
            return None;
        }
        let ty = self.checker_binding_type(binding.span.start, binding.span.end)?;
        (matches!(self.ctx.krate.types.get(ty), Some(Type::List(_)))
            && !self.ctx.krate.types.tuple_list_positions(ty).is_empty())
        .then_some(ty)
    }

    /// Lower a local arrow function through a real HIR closure body.
    ///
    /// Async arrows use the same body lowering as async function items: the
    /// closure body is lowered with `fn_ctx.is_async` enabled, receives the
    /// contextual return type for return-expression hints, and records async
    /// state metadata after await expressions have been collected.
    ///
    /// This is a thin wrapper over [`Self::closure_body_expr_from_parts`], which
    /// carries the shared parameter-binding, capture-collection and closure-
    /// emission logic used by both arrow and `function` expression callbacks.
    pub(in crate::lowering) fn arrow_closure_body_expr(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        param_tys: &[smelt_hir::TypeId],
        return_ty: smelt_hir::TypeId,
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let declares_erased_return =
            self.declares_erased_return(arrow.return_type.as_deref(), return_ty)?;
        self.arrow_closure_body_answering(
            arrow,
            param_tys,
            (return_ty, declares_erased_return),
            outer_body,
        )
    }

    /// [`Self::arrow_closure_body_expr`], with whether an erased return is what the
    /// arrow answers and no missing hint ([`Self::declares_erased_return`]).
    pub(in crate::lowering) fn arrow_closure_body_answering(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        param_tys: &[smelt_hir::TypeId],
        (return_ty, declares_erased_return): (smelt_hir::TypeId, bool),
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(arrow.span.start, arrow.span.end);
        let body_kind = if arrow.is_expression() {
            ClosureBodyKind::ArrowExpression(arrow)
        } else {
            ClosureBodyKind::Statements(arrow_block_statements(arrow))
        };
        self.closure_body_expr_from_parts(
            &arrow.params,
            body_kind,
            BodyKind::Arrow,
            arrow.r#async,
            span,
            param_tys,
            return_ty,
            declares_erased_return,
            outer_body,
        )
    }

    /// Lower a `function (...) { ... }` expression callback through a real HIR
    /// closure body.
    ///
    /// Function expressions are the non-arrow sibling of the callback surface
    /// accepted by array methods. They always have a block body (never an
    /// expression body) and reuse the same shared closure-body machinery as
    /// arrow callbacks, so a `function`-form callback is lowered identically to
    /// the equivalent arrow. The callback's own `arguments` binding is not modeled here; array-method callbacks that
    /// reference `arguments` are rejected by the general body lowering as usual.
    pub(in crate::lowering) fn function_closure_body_expr(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        param_tys: &[smelt_hir::TypeId],
        return_ty: smelt_hir::TypeId,
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(function.span.start, function.span.end);
        let Some(function_body) = &function.body else {
            return Err(SmeltError::unsupported(
                span,
                "function expression callbacks must have a body",
            ));
        };
        let declares_erased_return =
            self.declares_erased_return(function.return_type.as_deref(), return_ty)?;
        let lower = |this: &mut Self, body: &mut Body| {
            this.closure_body_expr_from_parts(
                &function.params,
                ClosureBodyKind::Statements(&function_body.statements),
                BodyKind::Function,
                function.r#async,
                span,
                param_tys,
                return_ty,
                declares_erased_return,
                body,
            )
        };
        match &function.id {
            Some(id) if self.function_expression_is_self_recursive(function, id.name.as_str()) => {
                // An erased return is also the "no hint" answer, which the
                // name's own type then takes from the checker.
                let hint = (self.ctx.krate.types.get(return_ty) != Some(&Type::Unknown)
                    || declares_erased_return)
                    .then(|| {
                        self.ctx.krate.types.intern(Type::Function(FunctionType {
                            required_params: Some(Self::required_parameter_count(&function.params)),
                            is_async: function.r#async,
                            ..FunctionType::new(param_tys.to_vec(), return_ty)
                        }))
                    });
                self.self_named_closure(id.name.as_str(), function, hint, outer_body, lower)
            }
            Some(_) | None => lower(self, outer_body),
        }
    }

    /// Whether the source itself declares `any`/`unknown` as this closure's return.
    ///
    /// `Unknown` is also closure-body lowering's "no hint" sentinel, which asks it
    /// to infer the return from the body. A declared return is the source's answer
    /// and is not inferred over: `(v: any): any => null` hands its caller the value
    /// `null` at an erased type, where inference would type it `void`.
    fn declares_erased_return(
        &mut self,
        annotation: Option<&oxc::ast::ast::TSTypeAnnotation<'_>>,
        return_ty: smelt_hir::TypeId,
    ) -> Result<bool, SmeltError> {
        let Some(annotation) = annotation else {
            return Ok(false);
        };
        if self.ctx.krate.types.get(return_ty) != Some(&Type::Unknown) {
            return Ok(false);
        }
        let declared = self.ts_type_to_hir(&annotation.type_annotation)?;
        Ok(self.ctx.krate.types.get(declared) == Some(&Type::Unknown))
    }

    /// Lower a callback closure body from its constituent parts.
    ///
    /// Shared implementation behind [`Self::arrow_closure_body_expr`] and
    /// [`Self::function_closure_body_expr`]. It binds the formal parameters into
    /// closure locals, collects the captured outer locals referenced by the
    /// body, lowers the body (an arrow expression body or a statement block) and
    /// emits the closure expression with the inferred/annotated return type.
    ///
    /// `body_kind` selects the body form: [`ClosureBodyKind::ArrowExpression`]
    /// lowers the single expression through the return-expression hint path (and
    /// may infer the return type when it is left `Unknown`), while
    /// [`ClosureBodyKind::Statements`] lowers a statement block — the form used
    /// by block-bodied arrows and by `function` expression callbacks.
    #[expect(
        clippy::too_many_arguments,
        reason = "shared closure-body lowering threads the params, body form, async flag, span and both contextual types through one call"
    )]
    fn closure_body_expr_from_parts<'src>(
        &mut self,
        params: &'src oxc::ast::ast::FormalParameters<'src>,
        body_kind: ClosureBodyKind<'_, '_>,
        kind: BodyKind,
        is_async: bool,
        span: Span,
        param_tys: &[smelt_hir::TypeId],
        return_ty: smelt_hir::TypeId,
        declares_erased_return: bool,
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let shadowed = self.bind_parameter_predicates(params);
        let lowered = self.closure_body_expr_with_params(
            params,
            body_kind,
            kind,
            is_async,
            span,
            param_tys,
            return_ty,
            declares_erased_return,
            outer_body,
        );
        self.restore_parameter_predicates(shadowed);
        lowered
    }

    /// [`Self::closure_body_expr_from_parts`] with the parameters' type
    /// predicates in place.
    #[expect(
        clippy::too_many_arguments,
        reason = "shared closure-body lowering threads the params, body form, async flag, span and both contextual types through one call"
    )]
    fn closure_body_expr_with_params<'src>(
        &mut self,
        params: &'src oxc::ast::ast::FormalParameters<'src>,
        body_kind: ClosureBodyKind<'_, '_>,
        kind: BodyKind,
        is_async: bool,
        span: Span,
        param_tys: &[smelt_hir::TypeId],
        return_ty: smelt_hir::TypeId,
        declares_erased_return: bool,
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let is_expression_body = matches!(body_kind, ClosureBodyKind::ArrowExpression(_));
        let mut closure_body = Body::new(None, span);
        let mut closure_params = Vec::new();
        let mut param_names = HashSet::new();
        let mut saved_locals = Vec::new();
        // Names standing for statics-frame fields (`FrameAlias`), which the
        // in-place rebinding below must not lose.
        let saved_aliases = self.scope.alias_snapshot();
        let mut bound_params = Vec::new();

        for (index, param) in params.items.iter().enumerate() {
            let ty = param_tys.get(index).copied().ok_or_else(|| {
                SmeltError::unsupported(
                    self.span(param.span.start, param.span.end),
                    "closure parameter count does not match its type",
                )
            })?;
            let (symbol, param_span) = match &param.pattern {
                BindingPattern::BindingIdentifier(binding) => (
                    self.intern_source_name(binding.name.as_str()),
                    self.span(binding.span.start, binding.span.end),
                ),
                _ => (
                    self.synthetic_param_symbol(index),
                    self.span(param.span.start, param.span.end),
                ),
            };
            let local = closure_body.push_local(LocalDecl {
                name: Some(symbol),
                ty,
                mutable: false,
                span: param_span,
            });
            closure_body.params.push(local);
            closure_params.push(Param {
                name: symbol,
                local,
                ty,
                span: param_span,
            });
            match &param.pattern {
                BindingPattern::BindingIdentifier(binding) => {
                    param_names.insert(binding.name.as_str().to_owned());
                    saved_locals.push((
                        binding.name.as_str().to_owned(),
                        self.scope.bind(binding.name.as_str().to_owned(), local),
                    ));
                }
                pattern => {
                    let mut names = Vec::new();
                    Self::binding_pattern_names(pattern, &mut names);
                    for name in &names {
                        param_names.insert(name.clone());
                        saved_locals.push((name.clone(), self.scope.lookup(name.as_str())));
                    }
                }
            }
            // A contextual signature that never passes `undefined` never
            // reaches the default.
            let (_, admits_undefined, _) =
                smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
            let default = self
                .parameter_default(param, ty)
                .filter(|_| admits_undefined || self.holds_undefined(ty));
            bound_params.extend(BoundParam::new(
                param,
                default,
                (local, ty),
                (symbol, param_span),
            ));
        }

        let tuple_rest = self
            .tuple_rest_arrows
            .get(&(params.span.start, params.span.end))
            .copied();
        if let Some(rest) = &params.rest
            && let Some(tuple_ty) = tuple_rest
        {
            // A fixed-width tuple rest: the trailing parameter types are its
            // elements, bound as the tuple (`lowering::tuple_rest`).
            let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument else {
                return Err(SmeltError::unsupported(
                    self.span(rest.span.start, rest.span.end),
                    "destructured rest closure parameters need closure-body lowering",
                ));
            };
            let elements = self.fixed_tuple_rest_elements(tuple_ty).unwrap_or_default();
            let span = self.span(binding.span.start, binding.span.end);
            let previous = self.scope.lookup(binding.name.as_str());
            for param in self.bind_tuple_rest_params(
                binding.name.as_str(),
                tuple_ty,
                &elements,
                crate::lowering::tuple_rest::tuple_rest_required(rest.type_annotation.as_deref()),
                span,
                &mut closure_body,
            ) {
                closure_params.push(Param {
                    name: param.name,
                    local: param.local,
                    ty: param.ty,
                    span,
                });
            }
            param_names.insert(binding.name.as_str().to_owned());
            saved_locals.push((binding.name.as_str().to_owned(), previous));
        } else if let Some(rest) = &params.rest {
            let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument else {
                return Err(SmeltError::unsupported(
                    self.span(rest.span.start, rest.span.end),
                    "destructured rest closure parameters need closure-body lowering",
                ));
            };
            let ty = param_tys.last().copied().ok_or_else(|| {
                SmeltError::unsupported(
                    self.span(rest.span.start, rest.span.end),
                    "rest closure parameter count does not match its type",
                )
            })?;
            let symbol = self.intern_source_name(binding.name.as_str());
            let local = closure_body.push_local(LocalDecl {
                name: Some(symbol),
                ty,
                mutable: false,
                span: self.span(binding.span.start, binding.span.end),
            });
            closure_body.params.push(local);
            closure_params.push(Param {
                name: symbol,
                local,
                ty,
                span: self.span(binding.span.start, binding.span.end),
            });
            param_names.insert(binding.name.as_str().to_owned());
            saved_locals.push((
                binding.name.as_str().to_owned(),
                self.scope.bind(binding.name.as_str().to_owned(), local),
            ));
        }

        // The arguments a call may not omit: those before the first optional one.
        let required_params = Some(Self::formal_parameters_required_count(params));
        // JavaScript's `Function.length`, which an optional `b?` does not stop.
        let length = Some(Self::formal_parameters_function_length(params));
        // A non-arrow function has its own `this` (its frame takes it), never
        // the enclosing one: it is not a capture, and the enclosing binding is
        // shadowed for its body (`own_this`), restored with the parameters.
        if matches!(kind, BodyKind::Function) {
            param_names.insert("this".to_owned());
            let prior = self.shadow_enclosing_this();
            saved_locals.push(("this".to_owned(), prior));
        }
        let mut capture_names = Vec::new();
        for initializer in bound_params.iter().filter_map(BoundParam::default) {
            self.collect_expression_capture_names(initializer, &param_names, &mut capture_names);
        }
        match body_kind {
            ClosureBodyKind::ArrowExpression(arrow) => {
                let return_expression = self.arrow_return_expression(arrow)?;
                self.collect_expression_capture_names(
                    return_expression,
                    &param_names,
                    &mut capture_names,
                );
            }
            ClosureBodyKind::Statements(statements) => {
                for statement in statements {
                    self.collect_statement_capture_names(
                        statement,
                        &param_names,
                        &mut capture_names,
                    );
                }
            }
        }
        capture_names.sort();
        capture_names.dedup();

        let mut captures = Vec::new();
        // A capture the source never reassigns keeps the facts proven around the
        // closure, as TypeScript's own control flow does: the type the guard
        // established still holds whenever the closure runs.
        let mut captured_narrowings = HashMap::new();
        // A name standing for a statics-frame field is reached through the
        // frame's local, which the closure captures once for every such name.
        let mut captured_frames: Vec<(smelt_hir::LocalId, smelt_hir::LocalId)> = Vec::new();
        for name in &capture_names {
            let Some(alias) = self.scope.alias(name.as_str()) else {
                continue;
            };
            let body_base = if let Some((_, inner)) = captured_frames
                .iter()
                .find(|(outer, _)| *outer == alias.base)
            {
                *inner
            } else {
                let Some(source_decl) = outer_body.local_at(alias.base) else {
                    continue;
                };
                let symbol = source_decl
                    .name
                    .unwrap_or_else(|| self.ctx.krate.symbols.intern("__smelt_frame"));
                let inner = closure_body.push_local(LocalDecl {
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
            self.scope.bind_alias(
                name.clone(),
                crate::lowering::state::local_scope::FrameAlias {
                    base: body_base,
                    ..alias
                },
            );
        }
        for name in capture_names {
            let Some(source_local) = saved_locals
                .iter()
                .find_map(|(saved_name, prior)| (saved_name == &name).then_some(*prior).flatten())
                .or_else(|| self.scope.lookup(name.as_str()))
            else {
                continue;
            };
            // Two names of one variable (a class's own, and its frame's) are one
            // capture.
            if let Some(body_local) = captures
                .iter()
                .find(|capture: &&ClosureCapture| capture.source_local == source_local)
                .and_then(|capture| capture.body_local)
            {
                saved_locals.push((name.clone(), self.scope.bind(name, body_local)));
                continue;
            }
            let Some(source_decl) = outer_body.local_at(source_local) else {
                continue;
            };
            let symbol = source_decl
                .name
                .unwrap_or_else(|| self.ctx.krate.symbols.intern(name.as_str()));
            let body_local = closure_body.push_local(LocalDecl {
                name: Some(symbol),
                ty: source_decl.ty,
                mutable: source_decl.mutable,
                span: source_decl.span,
            });
            if !source_decl.mutable
                && let Some(narrowed) = self.narrowed_type(name.as_str())
            {
                captured_narrowings.insert(name.clone(), narrowed);
            }
            saved_locals.push((name.clone(), self.scope.bind(name, body_local)));
            captures.push(ClosureCapture {
                source_local,
                body_local: Some(body_local),
                symbol,
                ty: source_decl.ty,
                mode: CaptureMode::ByRef,
            });
        }

        let infer_expression_return = is_expression_body
            && !declares_erased_return
            && matches!(self.ctx.krate.types.get(return_ty), Some(Type::Unknown));
        // The same inference for a BLOCK-bodied callback.
        //
        // `return_ty` here is the CALLER's fallback, and for `map` that is
        // `Unknown` — the element type of the mapped list is exactly what the
        // callback is supposed to answer, so the caller has nothing better to
        // offer. An expression-bodied arrow already inferred its own type; a
        // block-bodied one keeping the fallback would be typed `-> Unknown`, and
        // its `map` would produce a `List<Unknown>`.
        //
        // That is how Hono's `buildRegExpStr` got a `List<Unknown>` out of a
        // `map` whose every arm is a string, and the erasure only surfaced two
        // frames later as `list unshift item must match the list element type`
        // (H54). Reading the body's own returns is what the source says.
        // ... and only when the body cannot fall off its end.
        //
        // A body that can reach its closing brace without a `return` answers
        // `undefined` on that path, which is NOT part of the join of its
        // explicit returns. Inferring from the returns alone typed such a
        // callback as if the fall-through could not happen, and for a
        // customizer protocol that path is the whole contract: es-toolkit's
        // `mergeWith` customizer returns a value to override and falls through
        // to mean "not handled". Eight of its tests went red on the first
        // version of this inference, which is what taught the condition.
        //
        // `statement_terminates` is the same conservative test the switch
        // lowering uses for "can control reach the next case": a `return` or
        // `throw`, an `if` whose every arm terminates, a `try` whose block and
        // handler both do, and a `switch` with a `default` whose every clause
        // terminates. It still says NO for shapes that do terminate but need
        // real flow analysis to prove it (a `while (true)`, a `switch` without a
        // `default` that nonetheless covers its scrutinee), and a `no` here only
        // means the caller's fallback is kept.
        let body_always_returns = match &body_kind {
            ClosureBodyKind::ArrowExpression(_) => false,
            ClosureBodyKind::Statements(statements) => statements
                .iter()
                .any(|statement| statement_terminates(statement)),
        };
        let infer_block_return = !is_expression_body
            && body_always_returns
            && !declares_erased_return
            && matches!(self.ctx.krate.types.get(return_ty), Some(Type::Unknown));
        // A return HINT of `Unknown` erases the returned value on the way out
        // (`return_statement_value_hint`), which would make the inference below
        // read back the very `Unknown` it is trying to replace. With no hint the
        // returns keep their own types and the join is the source's answer.
        let ctx_return_ty = if infer_block_return {
            None
        } else {
            Some(return_ty)
        };
        // A closure body is a fresh body: no statement block or postfix-update
        // deferral of the enclosing statement crosses into it (`FnCtx::nested`).
        let ctx = self.nested_fn_ctx(kind, is_async, ctx_return_ty);
        // `LocalId`s are per body, so the callable-write registry is too.
        let scoped_state = ScopeGroups::NARROWINGS.with(ScopeGroups::CALLABLE_PROPS);
        let (lowering_result, actual_return_ty) =
            self.with_nested_body(ctx, scoped_state, |this, _| {
                this.scope.seed_narrowings(captured_narrowings);
                let mut actual_return_ty = return_ty;
                // A binding declared inside a function body is not in scope outside it.
                //
                // The `saved_locals` bookkeeping above restores only the names THIS
                // lowering bound (the parameters and the captures); every `const`/`let`
                // the body's own statements declare — and every slot
                // `predeclare_forward_referenced_locals` reserves for one — stayed bound
                // in the enclosing scope after the closure was finished. A later SIBLING
                // closure then saw them, and because a `LocalId` is an index into the
                // body that owns it, a stale one silently named a DIFFERENT slot of the
                // new body: `local_arrow_existing_body_local` can only check that the
                // index exists. Two `test(() => { const add = .. })` closures in one
                // `describe` therefore aliased their locals onto each other's slots
                // (radash `curry.test.ts`, where the second test's `add` and `repeatX`
                // shared one slot and the emitted callback adapter was handed the other
                // binding's type).
                //
                // Snapshotting here — after the parameters and captures are bound, so
                // the body still sees everything it legitimately captures — and
                // restoring once the body is lowered drops exactly the bindings the body
                // introduced, and nothing else.
                let bindings_before_body = this.scope.snapshot_bindings();
                let predeclare_result = this
                    .bind_parameters(bound_params, &mut closure_body)
                    .and_then(|()| match body_kind {
                        ClosureBodyKind::ArrowExpression(_) => Ok(()),
                        ClosureBodyKind::Statements(statements) => this
                            .predeclare_local_function_declarations(statements, &mut closure_body)
                            .and_then(|()| {
                                this.predeclare_forward_referenced_locals(
                                    statements,
                                    &mut closure_body,
                                )
                            }),
                    });
                let lowering_result = if let Err(error) = predeclare_result {
                    Err(error)
                } else {
                    match body_kind {
                        ClosureBodyKind::ArrowExpression(arrow) => {
                            match this.arrow_return_expression(arrow) {
                                Ok(return_expression) => {
                                    // For an async expression-bodied arrow the closure
                                    // return type is `Promise<Inner>` (`Type::Future`),
                                    // but the body expression itself produces `Inner` —
                                    // the async wrapper adds the promise. Hint the body
                                    // at the awaited inner type (via
                                    // `return_statement_value_hint`, which unwraps one
                                    // `Future` layer for async bodies) so an array or
                                    // tuple literal body keeps its own value type instead
                                    // of being coerced to the future type.
                                    let hint = if infer_expression_return {
                                        None
                                    } else {
                                        this.return_statement_value_hint()
                                    };
                                    this.expression_at_slot(
                                        return_expression,
                                        &mut closure_body,
                                        hint,
                                    )
                                    .map(|value| {
                                        if infer_expression_return {
                                            actual_return_ty = Self::expr_ty(&closure_body, value);
                                        }
                                        closure_body.push_stmt(Stmt::Return(Some(value)));
                                    })
                                }
                                Err(error) => Err(error),
                            }
                        }
                        ClosureBodyKind::Statements(statements) => {
                            let mut result = Ok(());
                            for statement in
                                crate::lowering::hoisting::hoisted_statements(statements)
                            {
                                if let Err(error) = this.statement(statement, &mut closure_body) {
                                    result = Err(error);
                                    break;
                                }
                            }
                            result
                        }
                    }
                };
                if infer_block_return
                    && lowering_result.is_ok()
                    && let Some(inferred) = this.inferred_block_return_ty(&closure_body, is_async)
                {
                    actual_return_ty = inferred;
                }
                if is_async && actual_return_ty != return_ty {
                    // Inferred from the body, which answers the settled value;
                    // calling the closure answers the promise of it.
                    actual_return_ty = this.promise_of(actual_return_ty);
                }
                if is_async {
                    closure_body.finish_async();
                }
                this.scope.restore_bindings(bindings_before_body);
                let mut unconsumed = Vec::new();
                this.report_unconsumed_callable_props(&mut unconsumed);
                let lowering_result = match unconsumed.into_iter().next() {
                    Some(error) if lowering_result.is_ok() => Err(error),
                    _ => lowering_result,
                };
                (lowering_result, actual_return_ty)
            });
        for (name, prior) in saved_locals.into_iter().rev() {
            if let Some(local) = prior {
                self.scope.bind(name, local);
            } else {
                self.scope.unbind(name.as_str());
            }
        }
        for (name, alias) in saved_aliases {
            if self.scope.lookup(name.as_str()).is_none() {
                self.scope.bind_alias(name, alias);
            }
        }
        lowering_result?;
        let may_throw = Self::body_contains_uncaught_throw(&closure_body);
        let body_id = self.ctx.krate.push_body(closure_body);
        let rest_index = params
            .rest
            .as_ref()
            .filter(|_| tuple_rest.is_none())
            .map(|_| params.items.len());
        let closure_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            rest: rest_index,
            required_params,
            is_async,
            may_throw,
            ..FunctionType::new(param_tys.to_vec(), actual_return_ty)
        }));
        Ok(outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: closure_params,
                rest: rest_index,
                required_params,
                return_ty: actual_return_ty,
                captures,
                body: body_id,
                name: self.closure_name_at(span.start),
                length: length.map(smelt_hir::FunctionLength::Declared),
                function_item: None,
                this_binding: if matches!(kind, BodyKind::Arrow) {
                    smelt_hir::ClosureThis::Lexical
                } else {
                    smelt_hir::ClosureThis::Constructor
                },
                span,
            }),
            ty: closure_ty,
            span,
        }))
    }

    /// Returns whether a lowered body directly contains an `await` expression.
    ///
    /// Only this body's own expression arena is scanned; awaits inside nested
    /// closure bodies live in their own [`Body`] arenas and belong to those
    /// closures, not to this one. A body that directly awaits must itself be
    /// async — HIR validation rejects `await` outside an async function. Some
    /// lowerings (notably the Vitest `expect(...).rejects.toThrow(...)` async
    /// matcher) desugar into an inline `await` even when the source callback was
    /// not spelled `async`, because in JavaScript the test returns the pending
    /// promise for the framework to await; inlining that await makes the body
    /// genuinely async, so callers use this to mark the function accordingly.
    pub(in crate::lowering) fn body_contains_await(body: &Body) -> bool {
        body.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Await(_)))
    }

    /// Returns whether a lowered closure body can throw past its own boundary.
    ///
    /// Try bodies with a catch handler are considered locally handled here: the
    /// MIR lowering attaches exception edges for nested calls and explicit
    /// throws, so only statements that can escape the closure need to widen the
    /// closure ABI to `Result`.
    pub(in crate::lowering) fn body_contains_uncaught_throw(body: &Body) -> bool {
        Self::block_contains_uncaught_throw(body, body.root)
    }

    /// Returns whether a HIR block contains a throw not protected by catch.
    pub(in crate::lowering) fn block_contains_uncaught_throw(
        body: &Body,
        block: smelt_hir::BlockId,
    ) -> bool {
        let Some(block_data) = body.block_at(block) else {
            return false;
        };
        block_data.stmts.iter().any(|stmt_id| {
            let Some(stmt) = body.stmt_at(*stmt_id) else {
                return false;
            };
            Self::stmt_contains_uncaught_throw(body, stmt)
        })
    }

    /// Returns whether a HIR statement can throw out of the surrounding body.
    pub(in crate::lowering) fn stmt_contains_uncaught_throw(body: &Body, stmt: &Stmt) -> bool {
        match stmt {
            Stmt::Throw(_) => true,
            Stmt::If {
                then_block,
                else_block,
                ..
            } => {
                Self::block_contains_uncaught_throw(body, *then_block)
                    || else_block
                        .is_some_and(|block| Self::block_contains_uncaught_throw(body, block))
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
            } => Self::block_contains_uncaught_throw(body, *loop_body),
            Stmt::Match { arms, default, .. } => {
                arms.iter()
                    .any(|arm| Self::block_contains_uncaught_throw(body, arm.body))
                    || default.is_some_and(|block| Self::block_contains_uncaught_throw(body, block))
            }
            Stmt::TryCatch {
                body: try_body,
                catch_body,
                finally_body,
                ..
            } => {
                let try_escapes = if catch_body.is_none() {
                    Self::block_contains_uncaught_throw(body, *try_body)
                } else {
                    false
                };
                let catch_escapes = catch_body
                    .is_some_and(|block| Self::block_contains_uncaught_throw(body, block));
                let finally_escapes = finally_body
                    .is_some_and(|block| Self::block_contains_uncaught_throw(body, block));
                try_escapes || catch_escapes || finally_escapes
            }
            // `catch_body` throws on what `body` threw.
            Stmt::Managed {
                body: guarded,
                leave_body,
                ..
            } => [guarded, leave_body]
                .into_iter()
                .any(|block| Self::block_contains_uncaught_throw(body, *block)),
            Stmt::Let { .. }
            | Stmt::Assign { .. }
            | Stmt::Expr(_)
            | Stmt::Return(_)
            | Stmt::Break
            | Stmt::Continue
            | Stmt::LabelStart { .. }
            | Stmt::LabelEnd(_)
            | Stmt::BreakLabel(_)
            | Stmt::ContinueLabel(_) => false,
        }
    }

    /// Instantiate a generic closure's own type parameters (`declared`, scoped
    /// as `own`) at the non-generic function type it is contextually typed
    /// by, as TypeScript instantiates a generic signature in the context of a
    /// non-generic one: `take(n): <T>(items: T[]) => T[]` returning
    /// `<U>(items: U[]) => items.slice(0, n)` checks the arrow at `take`'s
    /// `T`, so `U` is `T` inside it.
    ///
    /// A closure is a Rust value and no value is generic, so a parameter of
    /// its own can only be a type the enclosing declaration names. Each one an
    /// annotated parameter binds against the contextual parameter at its
    /// position to a type of the enclosing scope (a concrete type, or an
    /// enclosing declaration's type parameter) is rebound to it in the
    /// closure's scope; one left open keeps its own `TypeParam`, as before.
    pub(in crate::lowering) fn instantiate_closure_type_params_at(
        &mut self,
        (declared, own): (
            &oxc::ast::ast::TSTypeParameterDeclaration<'_>,
            &[TypeParamDef],
        ),
        params: &oxc::ast::ast::FormalParameters<'_>,
        contextual: &FunctionType,
    ) -> Result<(), SmeltError> {
        if own.len() != declared.params.len() {
            return Ok(());
        }
        let mut found = HashMap::new();
        for (param, expected) in params.items.iter().zip(&contextual.params) {
            let Some(annotation) = param.type_annotation.as_ref() else {
                continue;
            };
            let annotated = self.ts_type_to_hir(&annotation.type_annotation)?;
            self.infer_callee_type_bindings(own, annotated, *expected, &mut found);
        }
        for (spelling, def) in declared.params.iter().zip(own) {
            let Some(bound) = found.get(&def.name).copied() else {
                continue;
            };
            let mut mentioned = Vec::new();
            self.collect_type_params(bound, &mut mentioned);
            let in_enclosing_scope = mentioned.iter().all(|name| {
                let param = self.ctx.krate.types.intern(Type::TypeParam { name: *name });
                self.types.enclosing_scopes_hold(param)
            });
            if !self.type_mentions_unknown(bound) && in_enclosing_scope {
                self.types
                    .rebind_innermost(spelling.name.name.as_str(), bound);
            }
        }
        Ok(())
    }

    /// Lower an arrow function expression as a first-class closure value.
    pub(in crate::lowering) fn arrow_function_expression(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.arrow_function_expression_with_hint(arrow, body, None)
    }

    /// Lower an arrow function expression using an optional contextual function type.
    pub(in crate::lowering) fn arrow_function_expression_with_hint(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let mut own_type_params =
            self.push_closure_type_parameter_scope(arrow.type_parameters.as_deref())?;
        let result = (|| {
            let contextual_function = type_hint.and_then(|hint| {
                let function_hint = self.contextual_function_member_type(hint).unwrap_or(hint);
                if let Some(Type::Function(function)) = self.ctx.krate.types.get(function_hint) {
                    Some(function.clone())
                } else {
                    None
                }
            });
            let declared_type_params = own_type_params.clone();
            let span = self.span(arrow.span.start, arrow.span.end);
            let contextual_function = contextual_function
                .map(|function| self.context_in_body(function, span, &mut own_type_params));
            if let (Some(declared), Some(function)) = (
                arrow.type_parameters.as_deref(),
                contextual_function.as_ref(),
            ) {
                self.instantiate_closure_type_params_at(
                    (declared, &declared_type_params),
                    &arrow.params,
                    function,
                )?;
            }
            let params =
                self.arrow_callback_param_types_with_hint(arrow, contextual_function.as_ref())?;
            let explicit_return_ty = arrow
                .return_type
                .as_ref()
                .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                .transpose()?;
            let contextual_return =
                self.closure_contextual_return(contextual_function.as_ref(), arrow.r#async);
            let no_return_hint = explicit_return_ty.is_none() && contextual_return.is_none();
            // The contextual return an async arrow declined, judged by its
            // awaited value (see `closure_contextual_return`): the fallback
            // when the checker gives no return either. A sync arrow's declined
            // return never was a hint.
            let declined_async_return = contextual_function
                .as_ref()
                .filter(|_| arrow.r#async && no_return_hint)
                .map(|function| self.promise_of(function.return_ty));
            let mut return_ty = explicit_return_ty
                .or(contextual_return)
                // not a new erasure: `unknown` is the "no return hint" sentinel
                // of closure-body lowering (it infers block returns); a return
                // that stays erased is recorded below.
                .unwrap_or_else(|| self.unknown_type(NotNewErasure::NoHint));
            if arrow.r#async {
                return_ty = self.promise_of(return_ty);
            }
            let mark = self.speculation_mark(body);
            let mut closure = self.arrow_closure_body_expr(arrow, &params, return_ty, body)?;
            let slot = contextual_function.as_ref();
            if no_return_hint && self.casts_for_untyped_slot(closure, slot, mark, body) {
                self.roll_back_to(mark, body);
                return self.arrow_closure_body_answering(arrow, &params, (return_ty, true), body);
            }
            if no_return_hint && self.closure_return_erased(closure, body) {
                // With neither an annotation nor any contextual signature (a
                // callback handed to an erased or `any`-typed parameter,
                // `vi.fn(async (n: number) => n % 2 === 0)`), the body's own
                // inference runs first, and only when it leaves the return
                // erased does the checker's inferred return stand in for the
                // annotation the source left out, as for a bound arrow
                // (`checker_function_return_type`). Taking the checker first
                // would retype closures Smelt already types: a generic callee
                // binds its type parameters from the body's lowering
                // (`flatMap(x => [x, x] as const)`), which the checker's
                // tuple answer would change. The body is lowered again at the
                // checker's return; a first lowering that declared an item
                // (a class expression) owns its bodies and is kept instead.
                if let Some(checker_return) = self.closure_checker_return(arrow, mark) {
                    self.roll_back_to(mark, body);
                    closure = self.arrow_closure_body_expr(arrow, &params, checker_return, body)?;
                } else if let Some(declined) = declined_async_return {
                    // No checker answer (no checker, or one naming a type
                    // parameter): the async return `closure_contextual_return`
                    // declined (`Promise<U[]>` of the callee) is still the
                    // best hint there is, and the one this closure had before
                    // async returns were judged by their awaited value. It
                    // types the body at the awaited `List`, not erased.
                    self.roll_back_to(mark, body);
                    closure = self.arrow_closure_body_expr(arrow, &params, declined, body)?;
                } else {
                    self.record_unhinted_closure_return(closure, arrow.span, body);
                }
            }
            Ok(closure)
        })();
        self.pop_type_parameter_scope();
        result.inspect(|closure| self.close_signature(*closure, &own_type_params, body))
    }

    /// Whether `closure`, lowered since `mark`, answers a cast (`() => value as string`)
    /// where `slot` takes any value. The cast does nothing there, so the closure is
    /// lowered again to answer `value` itself.
    pub(in crate::lowering) fn casts_for_untyped_slot(
        &self,
        closure: smelt_hir::ExprId,
        slot: Option<&FunctionType>,
        mark: SpeculationMark,
        body: &Body,
    ) -> bool {
        let takes_any = slot.is_some_and(|function| {
            self.ctx.krate.types.get(function.return_ty) == Some(&Type::Unknown)
        });
        if !takes_any || self.speculation_declared_items(mark) {
            return false;
        }
        let Some(ExprKind::Closure(own)) = body.expr_at(closure).map(|expr| &expr.kind) else {
            return false;
        };
        let answers = smelt_hir::static_calls::produced_values(&self.ctx.krate, own.body);
        let own = usize::try_from(own.body.0)
            .ok()
            .and_then(|index| self.ctx.krate.bodies.get(index));
        own.is_some_and(|own| {
            answers
                .iter()
                .any(|answer| own.written_cast(*answer).is_some())
        })
    }

    /// The checker's inferred return for the unhinted `arrow` (its
    /// `Future` when async), when the lowering since `mark` declared no item
    /// and so can be rolled back and redone at that return; see
    /// [`Self::arrow_function_expression_with_hint`].
    fn closure_checker_return(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        mark: SpeculationMark,
    ) -> Option<smelt_hir::TypeId> {
        if self.speculation_declared_items(mark) {
            return None;
        }
        let records_before = self.ctx.krate.erasures.len();
        let answer = self.checker_function_return_type(arrow.span.start, arrow.span.end);
        let Some(mut return_ty) = answer else {
            self.ctx.krate.erasures.truncate(records_before);
            return None;
        };
        if arrow.r#async {
            return_ty = self.promise_of(return_ty);
        }
        Some(return_ty)
    }

    /// The return type a contextual signature fixes for a closure, if any.
    ///
    /// A return that mentions an unresolved type parameter or erased type is what
    /// the closure's own body is about to answer: `countBy(xs, x => x.name)` is
    /// how `K` gets its `string`, so the signature must not pre-empt the body.
    ///
    /// An `async` body answers the awaited value, so its signature is judged
    /// by that value (`Promise<R>`'s `R`): one naming a parameter no enclosing
    /// declaration declares is the callee's uninstantiated signature
    /// (`mapAsync<T, R>(xs, f: (x: T) => Promise<R>)` handing `async (s) =>
    /// s.length` the return `Promise<R>`), and one that is erased says
    /// nothing; either way the closure takes its own return (the checker's,
    /// see [`Self::arrow_function_expression_with_hint`]), as a sync body
    /// does. A parameter of an enclosing generic (`Promise<T>` inside
    /// `outer<T>`) is in scope and stays.
    pub(in crate::lowering) fn closure_contextual_return(
        &self,
        contextual: Option<&FunctionType>,
        is_async: bool,
    ) -> Option<smelt_hir::TypeId> {
        contextual.map(|function| function.return_ty).filter(|ty| {
            if is_async {
                let awaited = match self.ctx.krate.types.get(*ty) {
                    Some(Type::Future(inner)) => *inner,
                    _ => *ty,
                };
                !self.type_mentions_out_of_scope_type_param(awaited)
                    && !self.type_contains_unknown(awaited)
            } else {
                !self.type_mentions_out_of_scope_type_param(*ty) && !self.type_contains_unknown(*ty)
            }
        })
    }

    /// Return the expression produced by an arrow function body.
    pub(in crate::lowering) fn arrow_return_expression<'a>(
        &self,
        arrow: &'a oxc::ast::ast::ArrowFunctionExpression<'a>,
    ) -> Result<&'a Expression<'a>, SmeltError> {
        // A concise body is the expression itself since oxc 0.147, rather than a
        // block holding one `ExpressionStatement`.
        if let Some(body_expression) = arrow.get_expression() {
            Ok(body_expression)
        } else {
            let [Statement::ReturnStatement(statement)] = arrow_block_statements(arrow) else {
                return Err(SmeltError::unsupported(
                    self.arrow_body_span(arrow),
                    "block-bodied closures currently require a single return statement",
                ));
            };
            statement.argument.as_ref().ok_or_else(|| {
                SmeltError::unsupported(
                    self.span(statement.span.start, statement.span.end),
                    "closure return statements must return a value",
                )
            })
        }
    }

    /// Collect outer identifier names referenced by an arrow body expression.
    pub(in crate::lowering) fn collect_expression_capture_names(
        &self,
        expression: &Expression<'_>,
        param_names: &HashSet<String>,
        captures: &mut Vec<String>,
    ) {
        match expression {
            // `super.label` and `super.run()` run on `this`.
            Expression::ThisExpression(_) | Expression::Super(_) => {
                if !param_names.contains("this") && self.scope.is_bound("this") {
                    captures.push("this".to_owned());
                }
            }
            Expression::Identifier(identifier) => {
                let name = identifier.name.as_str();
                if !param_names.contains(name) && self.scope.is_bound(name) {
                    captures.push(name.to_owned());
                    // A rest tuple's argument count travels with it
                    // (`lowering::tuple_rest`).
                    let length = crate::lowering::tuple_rest::tuple_rest_length_key(name);
                    if self.scope.is_bound(&length) {
                        captures.push(length);
                    }
                }
            }
            Expression::CallExpression(call) => {
                self.collect_expression_capture_names(&call.callee, param_names, captures);
                for arg in &call.arguments {
                    self.collect_argument_capture_names(arg, param_names, captures);
                }
            }
            Expression::NewExpression(new_expr) => {
                self.collect_expression_capture_names(&new_expr.callee, param_names, captures);
                for arg in &new_expr.arguments {
                    self.collect_argument_capture_names(arg, param_names, captures);
                }
            }
            Expression::ParenthesizedExpression(parenthesized) => self
                .collect_expression_capture_names(&parenthesized.expression, param_names, captures),
            Expression::BinaryExpression(binary) => {
                self.collect_expression_capture_names(&binary.left, param_names, captures);
                self.collect_expression_capture_names(&binary.right, param_names, captures);
            }
            Expression::LogicalExpression(logical) => {
                self.collect_expression_capture_names(&logical.left, param_names, captures);
                self.collect_expression_capture_names(&logical.right, param_names, captures);
            }
            Expression::UnaryExpression(unary) => {
                self.collect_expression_capture_names(&unary.argument, param_names, captures);
            }
            Expression::AwaitExpression(await_expr) => {
                self.collect_expression_capture_names(&await_expr.argument, param_names, captures);
            }
            Expression::YieldExpression(yield_expr) => {
                if let Some(argument) = &yield_expr.argument {
                    self.collect_expression_capture_names(argument, param_names, captures);
                }
            }
            Expression::AssignmentExpression(assignment) => {
                self.collect_assignment_target_capture_names(
                    &assignment.left,
                    param_names,
                    captures,
                );
                self.collect_expression_capture_names(&assignment.right, param_names, captures);
            }
            Expression::ConditionalExpression(conditional) => {
                self.collect_expression_capture_names(&conditional.test, param_names, captures);
                self.collect_expression_capture_names(
                    &conditional.consequent,
                    param_names,
                    captures,
                );
                self.collect_expression_capture_names(
                    &conditional.alternate,
                    param_names,
                    captures,
                );
            }
            Expression::TemplateLiteral(template) => {
                for template_expression in &template.expressions {
                    self.collect_expression_capture_names(
                        template_expression,
                        param_names,
                        captures,
                    );
                }
            }
            Expression::StaticMemberExpression(member) => {
                self.collect_expression_capture_names(&member.object, param_names, captures);
            }
            // An ES private field (`this.#status`) is a member expression like
            // any other: the RECEIVER is an ordinary expression that may name a
            // captured binding, and `this` is the only receiver the language
            // allows here. Leaving it out of the walk left `this` uncaptured, so
            // the closure body resolved `this` to whatever the enclosing scope
            // offered — the arrow's first parameter — and the read was typed
            // against that parameter.
            Expression::PrivateFieldExpression(member) => {
                self.collect_private_use_capture_names(member, param_names, captures);
            }
            Expression::ComputedMemberExpression(member) => {
                self.collect_expression_capture_names(&member.object, param_names, captures);
                self.collect_expression_capture_names(&member.expression, param_names, captures);
            }
            Expression::ObjectExpression(object) => {
                for property in &object.properties {
                    match property {
                        ObjectPropertyKind::ObjectProperty(property) => {
                            if property.computed
                                && let Some(key) = property.key.as_expression()
                            {
                                self.collect_expression_capture_names(key, param_names, captures);
                            }
                            self.collect_expression_capture_names(
                                &property.value,
                                param_names,
                                captures,
                            );
                        }
                        ObjectPropertyKind::SpreadProperty(spread) => self
                            .collect_expression_capture_names(
                                &spread.argument,
                                param_names,
                                captures,
                            ),
                    }
                }
            }
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    match element {
                        ArrayExpressionElement::SpreadElement(spread) => self
                            .collect_expression_capture_names(
                                &spread.argument,
                                param_names,
                                captures,
                            ),
                        other => {
                            if let Some(expr) = other.as_expression() {
                                self.collect_expression_capture_names(expr, param_names, captures);
                            }
                        }
                    }
                }
            }
            Expression::ArrowFunctionExpression(arrow) => {
                let mut nested_params = param_names.clone();
                for param in &arrow.params.items {
                    if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                        nested_params.insert(binding.name.as_str().to_owned());
                    }
                }
                // A concise body carries the expression directly (oxc 0.147),
                // so it must be walked too or its captures are missed.
                if let Some(body_expression) = arrow.get_expression() {
                    self.collect_expression_capture_names(
                        body_expression,
                        &nested_params,
                        captures,
                    );
                }
                for statement in arrow_block_statements(arrow) {
                    self.collect_statement_capture_names(statement, &nested_params, captures);
                }
            }
            Expression::FunctionExpression(function) => {
                let mut nested_params = param_names.clone();
                for param in &function.params.items {
                    if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                        nested_params.insert(binding.name.as_str().to_owned());
                    }
                }
                if let Some(rest) = &function.params.rest
                    && let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument
                {
                    nested_params.insert(binding.name.as_str().to_owned());
                }
                if let Some(body) = &function.body {
                    for statement in &body.statements {
                        self.collect_statement_capture_names(statement, &nested_params, captures);
                    }
                }
            }
            Expression::TSAsExpression(as_expr) => {
                self.collect_expression_capture_names(&as_expr.expression, param_names, captures);
            }
            Expression::TSTypeAssertion(assertion) => {
                self.collect_expression_capture_names(&assertion.expression, param_names, captures);
            }
            Expression::TSSatisfiesExpression(satisfies) => {
                self.collect_expression_capture_names(&satisfies.expression, param_names, captures);
            }
            Expression::TSNonNullExpression(non_null) => {
                self.collect_expression_capture_names(&non_null.expression, param_names, captures);
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => {
                    self.collect_expression_capture_names(&call.callee, param_names, captures);
                    for arg in &call.arguments {
                        self.collect_argument_capture_names(arg, param_names, captures);
                    }
                }
                ChainElement::StaticMemberExpression(member) => {
                    self.collect_expression_capture_names(&member.object, param_names, captures);
                }
                ChainElement::ComputedMemberExpression(member) => {
                    self.collect_expression_capture_names(&member.object, param_names, captures);
                    self.collect_expression_capture_names(
                        &member.expression,
                        param_names,
                        captures,
                    );
                }
                ChainElement::TSNonNullExpression(non_null) => {
                    self.collect_expression_capture_names(
                        &non_null.expression,
                        param_names,
                        captures,
                    );
                }
                ChainElement::PrivateFieldExpression(member) => {
                    self.collect_private_use_capture_names(member, param_names, captures);
                }
            },
            Expression::UpdateExpression(update) => {
                self.collect_simple_assignment_target_capture_names(
                    &update.argument,
                    param_names,
                    captures,
                );
            }
            Expression::TaggedTemplateExpression(tagged) => {
                self.collect_expression_capture_names(&tagged.tag, param_names, captures);
                for expression in &tagged.quasi.expressions {
                    self.collect_expression_capture_names(expression, param_names, captures);
                }
            }
            Expression::TSInstantiationExpression(instantiation) => {
                self.collect_expression_capture_names(
                    &instantiation.expression,
                    param_names,
                    captures,
                );
            }
            Expression::ClassExpression(class) => {
                self.collect_class_capture_names(class, param_names, captures);
            }
            Expression::PrivateInExpression(private_in) => {
                self.collect_expression_capture_names(&private_in.right, param_names, captures);
                self.collect_tested_frame(private_in.left.name.as_str(), captures);
            }
            Expression::SequenceExpression(sequence) => {
                for sequence_expr in &sequence.expressions {
                    self.collect_expression_capture_names(sequence_expr, param_names, captures);
                }
            }
            _ => {}
        }
    }

    /// Collect the outer names a class reads: it is evaluated in the function it is
    /// written in.
    fn collect_class_capture_names(
        &self,
        class: &oxc::ast::ast::Class<'_>,
        param_names: &HashSet<String>,
        captures: &mut Vec<String>,
    ) {
        let read = Self::class_free_names(class);
        let mut read = (read.into_iter())
            .filter(|name| !param_names.contains(name) && self.scope.is_bound(name))
            .collect::<Vec<_>>();
        read.sort_unstable();
        captures.extend(read);
    }

    /// Collect captures of a use of a private member (`object.#name`).
    fn collect_private_use_capture_names(
        &self,
        member: &oxc::ast::ast::PrivateFieldExpression<'_>,
        param_names: &HashSet<String>,
        captures: &mut Vec<String>,
    ) {
        self.collect_expression_capture_names(&member.object, param_names, captures);
        if self.is_private_static(member.field.name.as_str()) {
            self.collect_tested_frame(member.field.name.as_str(), captures);
        }
    }

    /// Collect the frame that an object `#name` is looked for on is tested
    /// against ([`Self::tested_frame_name`]).
    fn collect_tested_frame(&self, name: &str, captures: &mut Vec<String>) {
        if let Some(frame) = self.tested_frame_name(name)
            && !captures.contains(&frame)
        {
            captures.push(frame);
        }
    }

    /// Collect captures referenced by a call/new argument, including function literals.
    fn collect_argument_capture_names(
        &self,
        argument: &Argument<'_>,
        param_names: &HashSet<String>,
        captures: &mut Vec<String>,
    ) {
        match argument {
            Argument::SpreadElement(spread) => {
                self.collect_expression_capture_names(&spread.argument, param_names, captures);
            }
            Argument::ArrowFunctionExpression(arrow) => {
                let mut nested_params = param_names.clone();
                for param in &arrow.params.items {
                    if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                        nested_params.insert(binding.name.as_str().to_owned());
                    }
                }
                // A concise body carries the expression directly (oxc 0.147),
                // so it must be walked too or its captures are missed.
                if let Some(body_expression) = arrow.get_expression() {
                    self.collect_expression_capture_names(
                        body_expression,
                        &nested_params,
                        captures,
                    );
                }
                for statement in arrow_block_statements(arrow) {
                    self.collect_statement_capture_names(statement, &nested_params, captures);
                }
            }
            Argument::FunctionExpression(function) => {
                let mut nested_params = param_names.clone();
                for param in &function.params.items {
                    if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                        nested_params.insert(binding.name.as_str().to_owned());
                    }
                }
                if let Some(rest) = &function.params.rest
                    && let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument
                {
                    nested_params.insert(binding.name.as_str().to_owned());
                }
                if let Some(body) = &function.body {
                    for statement in &body.statements {
                        self.collect_statement_capture_names(statement, &nested_params, captures);
                    }
                }
            }
            other => {
                if let Some(expression) = other.as_expression() {
                    self.collect_expression_capture_names(expression, param_names, captures);
                }
            }
        }
    }

    /// Collect captured locals referenced by a simple assignment target
    /// (the target of `x++`, `--y`, or `obj[i]++`).
    ///
    /// `++counter` and `startIndex++` in the curry/bind/after family mutate a
    /// captured enclosing local; without traversing the update target the
    /// mutated local is never recorded as a capture and the closure body fails
    /// with `unresolved identifier`.
    pub(in crate::lowering) fn collect_simple_assignment_target_capture_names(
        &self,
        target: &SimpleAssignmentTarget<'_>,
        param_names: &HashSet<String>,
        captures: &mut Vec<String>,
    ) {
        match target {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                let name = identifier.name.as_str();
                if !param_names.contains(name) && self.scope.is_bound(name) {
                    captures.push(name.to_owned());
                }
            }
            SimpleAssignmentTarget::StaticMemberExpression(member) => {
                self.collect_expression_capture_names(&member.object, param_names, captures);
            }
            // `this.#count++` writes through a private field; see the
            // `Expression::PrivateFieldExpression` arm of
            // [`Self::collect_expression_capture_names`] for why the receiver
            // must be walked.
            SimpleAssignmentTarget::PrivateFieldExpression(member) => {
                self.collect_private_use_capture_names(member, param_names, captures);
            }
            SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                self.collect_expression_capture_names(&member.object, param_names, captures);
                self.collect_expression_capture_names(&member.expression, param_names, captures);
            }
            _ => {}
        }
    }

    /// Collect captured locals referenced by an assignment target.
    pub(in crate::lowering) fn collect_assignment_target_capture_names(
        &self,
        target: &AssignmentTarget<'_>,
        param_names: &HashSet<String>,
        captures: &mut Vec<String>,
    ) {
        match target {
            AssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                let name = identifier.name.as_str();
                if !param_names.contains(name) && self.scope.is_bound(name) {
                    captures.push(name.to_owned());
                }
            }
            AssignmentTarget::ComputedMemberExpression(member) => {
                self.collect_expression_capture_names(&member.object, param_names, captures);
                self.collect_expression_capture_names(&member.expression, param_names, captures);
            }
            AssignmentTarget::StaticMemberExpression(member) => {
                self.collect_expression_capture_names(&member.object, param_names, captures);
            }
            // `this.#status = value` inside a class-field arrow: the write
            // destination's receiver is a capture like any other. Missing it
            // dropped the write entirely -- see the
            // `Expression::PrivateFieldExpression` arm of
            // [`Self::collect_expression_capture_names`].
            AssignmentTarget::PrivateFieldExpression(member) => {
                self.collect_private_use_capture_names(member, param_names, captures);
            }
            _ => {
                if let Some(pattern) = DestructuringPattern::assigned(target) {
                    self.collect_pattern_capture_names(pattern, param_names, captures);
                }
            }
        }
    }

    /// Collect captured locals a destructuring assignment writes, and those its
    /// keys and defaults read.
    fn collect_pattern_capture_names(
        &self,
        pattern: DestructuringPattern<'_, '_>,
        param_names: &HashSet<String>,
        captures: &mut Vec<String>,
    ) {
        match pattern.shape() {
            PatternShape::Name(_) => {}
            PatternShape::Place(place) => {
                self.collect_assignment_target_capture_names(place, param_names, captures);
            }
            PatternShape::Object { properties, rest } => {
                for property in &properties {
                    if property.computed
                        && let Some(key) = property.key.as_expression()
                    {
                        self.collect_expression_capture_names(key, param_names, captures);
                    }
                    self.collect_pattern_capture_names(property.value, param_names, captures);
                }
                if let Some(remaining) = &rest {
                    self.collect_pattern_capture_names(remaining.argument, param_names, captures);
                }
            }
            PatternShape::Array { elements, rest } => {
                for element in elements.into_iter().flatten() {
                    self.collect_pattern_capture_names(element, param_names, captures);
                }
                if let Some(remaining) = &rest {
                    self.collect_pattern_capture_names(remaining.argument, param_names, captures);
                }
            }
            PatternShape::Default { left, right } => {
                self.collect_pattern_capture_names(left, param_names, captures);
                self.collect_expression_capture_names(right, param_names, captures);
            }
        }
    }

    /// Collect outer identifier names referenced by a block-bodied arrow statement.
    pub(in crate::lowering) fn collect_statement_capture_names(
        &self,
        statement: &Statement<'_>,
        param_names: &HashSet<String>,
        captures: &mut Vec<String>,
    ) {
        match statement {
            Statement::VariableDeclaration(decl) => {
                let mut local_names = param_names.clone();
                for declarator in &decl.declarations {
                    if let BindingPattern::BindingIdentifier(binding) = &declarator.id {
                        local_names.insert(binding.name.as_str().to_owned());
                    }
                }
                for declarator in &decl.declarations {
                    if let Some(init) = &declarator.init {
                        self.collect_expression_capture_names(init, &local_names, captures);
                    }
                }
            }
            Statement::ExpressionStatement(statement) => {
                self.collect_expression_capture_names(&statement.expression, param_names, captures);
            }
            Statement::ReturnStatement(statement) => {
                if let Some(argument) = &statement.argument {
                    self.collect_expression_capture_names(argument, param_names, captures);
                }
            }
            Statement::IfStatement(statement) => {
                self.collect_expression_capture_names(&statement.test, param_names, captures);
                self.collect_statement_capture_names(&statement.consequent, param_names, captures);
                if let Some(alternate) = &statement.alternate {
                    self.collect_statement_capture_names(alternate, param_names, captures);
                }
            }
            Statement::BlockStatement(block) => {
                for child in &block.body {
                    self.collect_statement_capture_names(child, param_names, captures);
                }
            }
            Statement::ForOfStatement(statement) => {
                self.collect_expression_capture_names(&statement.right, param_names, captures);
                if let Some(target) = statement.left.as_assignment_target() {
                    self.collect_assignment_target_capture_names(target, param_names, captures);
                }
                let mut local_names = param_names.clone();
                Self::collect_for_left_binding_names(&statement.left, &mut local_names);
                self.collect_statement_capture_names(&statement.body, &local_names, captures);
            }
            Statement::ForInStatement(statement) => {
                self.collect_expression_capture_names(&statement.right, param_names, captures);
                if let Some(target) = statement.left.as_assignment_target() {
                    self.collect_assignment_target_capture_names(target, param_names, captures);
                }
                let mut local_names = param_names.clone();
                Self::collect_for_left_binding_names(&statement.left, &mut local_names);
                self.collect_statement_capture_names(&statement.body, &local_names, captures);
            }
            Statement::WhileStatement(statement) => {
                self.collect_expression_capture_names(&statement.test, param_names, captures);
                self.collect_statement_capture_names(&statement.body, param_names, captures);
            }
            Statement::TryStatement(statement) => {
                for child in &statement.block.body {
                    self.collect_statement_capture_names(child, param_names, captures);
                }
                if let Some(handler) = &statement.handler {
                    let mut local_names = param_names.clone();
                    if let Some(param) = &handler.param {
                        let mut binding_names = Vec::new();
                        Self::binding_pattern_names(&param.pattern, &mut binding_names);
                        local_names.extend(binding_names);
                    }
                    for child in &handler.body.body {
                        self.collect_statement_capture_names(child, &local_names, captures);
                    }
                }
                if let Some(finalizer) = &statement.finalizer {
                    for child in &finalizer.body {
                        self.collect_statement_capture_names(child, param_names, captures);
                    }
                }
            }
            Statement::ThrowStatement(statement) => {
                self.collect_expression_capture_names(&statement.argument, param_names, captures);
            }
            Statement::ForStatement(statement) => {
                // C-style `for (let i = 0; i < n; ++i)` loops appear throughout
                // the curry/bind/partial family's returned closures. The init
                // declaration introduces loop-scoped locals (`i`); the test,
                // update, and body all reference enclosing captures
                // (`partialArgs.length`, `predicates[i]`). Thread the init's
                // declared names so the loop variable is not treated as a
                // capture while the genuinely-enclosing locals still are.
                let mut local_names = param_names.clone();
                if let Some(ForStatementInit::VariableDeclaration(decl)) = &statement.init {
                    for declarator in &decl.declarations {
                        let mut binding_names = Vec::new();
                        Self::binding_pattern_names(&declarator.id, &mut binding_names);
                        local_names.extend(binding_names);
                    }
                }
                match &statement.init {
                    Some(ForStatementInit::VariableDeclaration(decl)) => {
                        for declarator in &decl.declarations {
                            if let Some(init) = &declarator.init {
                                self.collect_expression_capture_names(init, &local_names, captures);
                            }
                        }
                    }
                    Some(init) => {
                        if let Some(expression) = init.as_expression() {
                            self.collect_expression_capture_names(
                                expression,
                                &local_names,
                                captures,
                            );
                        }
                    }
                    None => {}
                }
                if let Some(test) = &statement.test {
                    self.collect_expression_capture_names(test, &local_names, captures);
                }
                if let Some(update) = &statement.update {
                    self.collect_expression_capture_names(update, &local_names, captures);
                }
                self.collect_statement_capture_names(&statement.body, &local_names, captures);
            }
            Statement::DoWhileStatement(statement) => {
                self.collect_statement_capture_names(&statement.body, param_names, captures);
                self.collect_expression_capture_names(&statement.test, param_names, captures);
            }
            Statement::SwitchStatement(statement) => {
                self.collect_expression_capture_names(
                    &statement.discriminant,
                    param_names,
                    captures,
                );
                for case in &statement.cases {
                    if let Some(test) = &case.test {
                        self.collect_expression_capture_names(test, param_names, captures);
                    }
                    for child in &case.consequent {
                        self.collect_statement_capture_names(child, param_names, captures);
                    }
                }
            }
            Statement::LabeledStatement(labeled) => {
                self.collect_statement_capture_names(&labeled.body, param_names, captures);
            }
            Statement::ClassDeclaration(class) => {
                self.collect_class_capture_names(class, param_names, captures);
            }
            Statement::FunctionDeclaration(function) => {
                // A nested `function` declaration is lowered into a closure of
                // this frame, so every enclosing binding ITS body reads is a
                // binding this frame must hold as well. Without this arm a name
                // used only inside the declaration is never captured by the
                // frame that contains it, and the declaration's own capture
                // then resolves in a further-out frame — two different values
                // collide on one source local id. Walked exactly like a
                // function EXPRESSION, plus the declaration's own name, which
                // is bound by this statement rather than captured.
                let mut nested_params = param_names.clone();
                if let Some(id) = &function.id {
                    nested_params.insert(id.name.as_str().to_owned());
                }
                for param in &function.params.items {
                    if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                        nested_params.insert(binding.name.as_str().to_owned());
                    }
                }
                if let Some(rest) = &function.params.rest
                    && let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument
                {
                    nested_params.insert(binding.name.as_str().to_owned());
                }
                if let Some(body) = &function.body {
                    for statement in &body.statements {
                        self.collect_statement_capture_names(statement, &nested_params, captures);
                    }
                }
            }
            _ => {}
        }
    }

    /// Add names declared by a `for...of` or `for...in` left binding to a local name set.
    pub(in crate::lowering) fn collect_for_left_binding_names(
        left: &ForStatementLeft<'_>,
        names: &mut HashSet<String>,
    ) {
        let ForStatementLeft::VariableDeclaration(decl) = left else {
            return;
        };
        for declarator in &decl.declarations {
            let mut binding_names = Vec::new();
            Self::binding_pattern_names(&declarator.id, &mut binding_names);
            names.extend(binding_names);
        }
    }
}
