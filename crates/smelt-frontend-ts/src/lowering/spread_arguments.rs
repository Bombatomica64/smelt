//! The single place a spread argument is interpreted for a fixed-arity call.
//!
//! Each path that collects a call's arguments interprets a spread through this
//! module, so the shape has one definition: independent interpretations would
//! produce a call with every argument defaulted that still compiles cleanly.

use crate::SmeltError;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::expr::array_literals::SpreadPiece;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::{ModuleBuilder, RestParam};
use oxc::ast::StaticPropertyName;
use oxc::ast::ast::{Argument, Expression, ObjectPropertyKind};
use oxc::span::GetSpan;
use smelt_hir::{
    BinOp, Body, Expr, ExprKind, FunctionType, Literal, ParameterList, Span, Stmt, Type,
};
use smelt_ts_model::OverloadCall;

/// One argument of a call, after spreads have been interpreted.
///
/// A spread of a tuple contributes SEVERAL arguments, so an argument list
/// cannot be walked as one AST node per parameter. Every fixed-arity call
/// path therefore walks this instead: entries that are still source keep their
/// contextual hint and their deferred-callback handling, and entries a spread
/// produced are already lowered.
#[derive(Clone, Copy)]
pub(in crate::lowering) enum CallArg<'a> {
    /// An argument still in source form, to be lowered with its hint.
    Source(&'a Argument<'a>),
    /// One element of an expanded tuple spread, already lowered.
    Lowered(smelt_hir::ExprId),
    /// A spread whose width is not statically known, left for the caller's own
    /// variadic handling.
    ///
    /// A spread of a LIST cannot be distributed positionally -- its length is a
    /// runtime value -- but it is not an error either: a rest-parameter list
    /// spread into a callee that absorbs it was lowering, and passing at
    /// runtime, long before this module existed (es-toolkit's `isEqualWith`
    /// spreads a customizer's `...args` into a function-typed parameter, and
    /// its suite was green on that shape). Turning it into a blocker broke a
    /// working corpus. So the shape is handed back UNEXPANDED and the caller
    /// lowers it exactly as it did before, which is the behaviour that was
    /// already correct.
    UnexpandedSpread(&'a oxc::ast::ast::SpreadElement<'a>),
}

impl ModuleBuilder<'_> {
    /// THE choke point for spread arguments in a fixed-arity call.
    ///
    /// Every fixed-arity argument collection goes through here, and nothing else
    /// interprets an `Argument::SpreadElement` for such a call. Before this
    /// existed the five paths that collect call arguments each had their own
    /// idea of what a spread was -- one returned an EMPTY argument list, two
    /// treated the spread as a single argument in parameter 0, and the emitter
    /// then padded whatever was missing with `default_value(..)`. So
    /// `sink(...triple)` became `sink(String::new(), String::new(), 0.0)`: every
    /// argument a default, the tuple never read, and it COMPILED. One entry
    /// point is what makes that unrepresentable rather than merely fixed in the
    /// paths someone remembered.
    ///
    /// `lower_call_arg` carries a debug assertion that it never sees a spread, so a
    /// future path that forgets to come through here trips in test builds
    /// instead of silently padding.
    pub(in crate::lowering) fn expanded_call_arguments<'a>(
        &mut self,
        arguments: &'a [Argument<'a>],
        body: &mut Body,
    ) -> Result<Vec<CallArg<'a>>, SmeltError> {
        let mut expanded = Vec::with_capacity(arguments.len());
        for argument in arguments {
            match argument {
                Argument::SpreadElement(spread) => {
                    match self.spread_argument_elements(spread, body)? {
                        Some(elements) => {
                            for element in elements {
                                expanded.push(CallArg::Lowered(element));
                            }
                        }
                        None => expanded.push(CallArg::UnexpandedSpread(spread)),
                    }
                }
                _ => expanded.push(CallArg::Source(argument)),
            }
        }
        Ok(expanded)
    }

    /// Distribute a LIST spread over the fixed parameters it covers.
    ///
    /// `f(...xs)` into a callee with fixed parameters and no rest parameter
    /// binds parameter `i` to `xs[i]` in JavaScript (`undefined` past the
    /// end), so the spread lowers to the element reads `xs[0]`, `xs[1]`, ...
    /// for the parameters it covers: the same `Index` read a source `xs[i]`
    /// produces, at the list's element type. An operand that is not already a
    /// local is bound to one first, so it is evaluated once. Hono's `get
    /// render()` returns `(...args) => this.#renderer(...args)` into a
    /// one-parameter renderer.
    ///
    /// The first spread is distributed, wherever it is written. The arguments
    /// after it, other spreads among them, land at positions only the list's run-time length decides
    /// (`three(...[1], 4, 5)` binds `4` to the second parameter, `three(...nums,
    /// 4)` with three numbers drops it), so every parameter from the spread on
    /// reads the list `[...xs, after..]` the call builds. Erased parameters (`any`) are covered too: every
    /// caller of this function emits a fixed-arity call, so a spread left
    /// unexpanded binds the whole list to one parameter (`three(...nums)` for
    /// `(a: any, b: any, c: any)` printed `1,2,3NaN` where Node prints `7`).
    /// A spread past the last parameter is returned unchanged, for the caller to
    /// drop; an operand that turns out not to
    /// be a list is returned as the single already-lowered argument it was
    /// before.
    pub(in crate::lowering) fn distribute_trailing_list_spread<'a>(
        &mut self,
        mut arguments: Vec<CallArg<'a>>,
        params: &[smelt_hir::TypeId],
        body: &mut Body,
    ) -> Result<Vec<CallArg<'a>>, SmeltError> {
        let Some((position, spread)) =
            arguments
                .iter()
                .enumerate()
                .find_map(|(position, argument)| match argument {
                    CallArg::UnexpandedSpread(spread) => Some((position, *spread)),
                    _ => None,
                })
        else {
            return Ok(arguments);
        };
        let covered_params = params.get(position..).unwrap_or_default();
        let covered = covered_params.len();
        if covered == 0 {
            return Ok(arguments);
        }
        let mut after = arguments.split_off(position.saturating_add(1));
        arguments.pop();
        let span = self.span(spread.span.start, spread.span.end);
        let operand = self.spread_argument_value(spread, body)?;
        let operand = Self::peel_assertion_of_list(operand, body, &self.ctx.krate.types);
        let operand = self.shared_tuple_elements(operand, spread.argument.span(), body);
        let operand_ty = Self::expr_ty(body, operand);
        let resolved = self.type_param_constraint_or_self(operand_ty);
        let Some(Type::List(element_ty)) = self.ctx.krate.types.get(resolved).cloned() else {
            arguments.push(CallArg::Lowered(operand));
            arguments.extend(after);
            return Ok(arguments);
        };
        let (operand, operand_ty, element_ty) = if after.is_empty() {
            (operand, operand_ty, element_ty)
        } else {
            let mut pieces = vec![SpreadPiece::Spread(operand, spread.span)];
            // The arguments after the spread are the list's tail now.
            for argument in std::mem::take(&mut after) {
                pieces.push(match argument {
                    CallArg::UnexpandedSpread(next) => {
                        SpreadPiece::Spread(self.spread_argument_value(next, body)?, next.span)
                    }
                    _ => SpreadPiece::Item(self.lower_call_arg(argument, None, body)?),
                });
            }
            let list = self.list_from_spread_pieces(&pieces, None, spread.span, body)?;
            let list_ty = Self::expr_ty(body, list);
            let Some(Type::List(list_element_ty)) = self.ctx.krate.types.get(list_ty).cloned()
            else {
                return Err(SmeltError::unsupported(
                    span,
                    "a spread call's argument list did not lower to a list",
                ));
            };
            (list, list_ty, list_element_ty)
        };
        // An argument list (`(...args: A) => R`, Rule A of
        // `docs/design/variadic-callable-generics.md`) takes the REST of the
        // spread list as one value, not its next element: the fixed
        // parameters before it read their elements, and the list from there
        // on is converted to the argument tuple at the call. A spread that
        // covers only the list IS that list, passed as written.
        let argument_list_at = covered_params
            .last()
            .filter(|last| self.is_argument_list_param(**last))
            .map(|_| covered - 1);
        if argument_list_at == Some(0) {
            arguments.push(CallArg::Lowered(operand));
            arguments.extend(after);
            return Ok(arguments);
        }
        let first = arguments.len();
        let (operand_local, held) = self.held_spread_list(operand, span, body);
        for offset in 0..covered {
            if argument_list_at == Some(offset) {
                let list = body.push_expr(Expr {
                    kind: ExprKind::Local(operand_local),
                    ty: operand_ty,
                    span,
                });
                let start = self.usize_float_literal(offset, span, body)?;
                let rest = body.push_expr(Expr {
                    kind: ExprKind::ListSlice {
                        list,
                        start: Some(start),
                        end: None,
                    },
                    ty: operand_ty,
                    span,
                });
                arguments.push(CallArg::Lowered(rest));
                continue;
            }
            arguments.push(CallArg::Lowered(self.list_element(
                (operand_local, operand_ty, element_ty),
                offset,
                span,
                body,
            )));
        }
        if let Some(CallArg::Lowered(read)) = arguments.get_mut(first) {
            *read = Self::block_value(held, *read, span, body);
        }
        arguments.extend(after);
        Ok(arguments)
    }

    /// The element at `offset` of the list a local holds, given with the types
    /// of the list and of its items: the argument a list of arguments has for
    /// one parameter, absent past the end.
    pub(in crate::lowering) fn list_element(
        &mut self,
        (list, list_ty, item_ty): (smelt_hir::LocalId, smelt_hir::TypeId, smelt_hir::TypeId),
        offset: usize,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let receiver = body.push_expr(Expr {
            kind: ExprKind::Local(list),
            ty: list_ty,
            span,
        });
        let index_ty = self.ctx.krate.types.intern(Type::Int);
        let index = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Int(i64::try_from(offset).unwrap_or(i64::MAX))),
            ty: index_ty,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::Index { receiver, index },
            ty: item_ty,
            span,
        })
    }

    /// The local that holds the spread list `list`, and the block that binds
    /// it.
    ///
    /// The list is read once per parameter and evaluated once, after the
    /// arguments written before the spread: the caller puts the block where the
    /// first read stands ([`Self::block_value`]). A list a local already holds
    /// needs no binding, and leaves the block empty.
    fn held_spread_list(
        &mut self,
        list: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> (smelt_hir::LocalId, smelt_hir::BlockId) {
        let held = body.push_block(span);
        if let Some(&ExprKind::Local(local)) = body.expr_at(list).map(|expr| &expr.kind) {
            return (local, held);
        }
        let name = self.intern_synthesized_name("__smelt_spread");
        let ty = Self::expr_ty(body, list);
        let local = self.with_stmt_block(held, |this| {
            this.capture_bind_value(list, ty, name, span, body)
        });
        (local, held)
    }

    /// The list or tuple under a type assertion, or `expr` itself.
    ///
    /// An assertion is erased at run time, so `...(args as Parameters<F>)`
    /// spreads `args`, every element of it: the asserted type decides neither
    /// the width nor the values. When the asserted type erased (an
    /// unevaluated `Parameters<..>`), the assertion node is all that hides
    /// the list from the distribution above; when it is a NARROWER tuple, it
    /// would cut a tuple rest parameter's elements off.
    fn peel_assertion_of_list(
        expr: smelt_hir::ExprId,
        body: &Body,
        types: &smelt_hir::TypeInterner,
    ) -> smelt_hir::ExprId {
        let Some(node) = body.exprs.get(expr.0 as usize) else {
            return expr;
        };
        let (ExprKind::TypeAssert { value } | ExprKind::UnknownCast { value, .. }) = node.kind
        else {
            return expr;
        };
        if matches!(
            types.get(Self::expr_ty(body, value)),
            Some(Type::List(_) | Type::Tuple(_))
        ) {
            value
        } else {
            expr
        }
    }

    /// Evaluate the arguments a call drops, after the ones it keeps.
    ///
    /// JavaScript evaluates every argument of a call, left to right, and a
    /// callee without a rest parameter then ignores the ones past its
    /// parameters: `first(4, sideEffect())` still runs `sideEffect()`. A call
    /// path that binds only its parameters' arguments threads the others
    /// through `carrier`, the last value the call evaluates before them (its
    /// last kept argument, or the callee when it keeps none). The result is
    /// `{ let t = carrier; dropped..; t }`, evaluated in place, so the dropped
    /// arguments run after every kept one and before the call. A dropped
    /// argument that cannot have an effect is not evaluated, and with none
    /// left `carrier` is returned unchanged.
    pub(in crate::lowering) fn evaluate_dropped_arguments<'a>(
        &mut self,
        carrier: smelt_hir::ExprId,
        dropped: impl IntoIterator<Item = CallArg<'a>>,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let dropped = self.effectful_arguments(dropped, body)?;
        if dropped.is_empty() {
            return Ok(carrier);
        }
        let ty = Self::expr_ty(body, carrier);
        self.lower_in_place(body, span, |this, body| {
            let name = this.intern_synthesized_name("__smelt_kept");
            let kept = this.capture_bind_value(carrier, ty, name, span, body);
            this.push_dropped_arguments(dropped, body)?;
            Ok(body.push_expr(Expr {
                kind: ExprKind::Local(kept),
                ty,
                span,
            }))
        })
    }

    /// [`Self::evaluate_dropped_arguments`] for a call through a function
    /// value: the dropped arguments follow the last kept one, or the callee
    /// when the call keeps none.
    pub(in crate::lowering) fn thread_dropped_arguments<'a>(
        &mut self,
        callee: &mut smelt_hir::ExprId,
        kept: &mut [smelt_hir::ExprId],
        dropped: impl IntoIterator<Item = CallArg<'a>>,
        span: Span,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let carrier = kept.last_mut().unwrap_or(callee);
        *carrier = self.evaluate_dropped_arguments(*carrier, dropped, span, body)?;
        Ok(())
    }

    /// `call`, preceded in place by the arguments it drops: the form for a
    /// call that keeps no argument and whose callee is no value to thread them
    /// through (a function item), where nothing is evaluated before them.
    pub(in crate::lowering) fn call_after_dropped_arguments<'a>(
        &mut self,
        call: smelt_hir::ExprId,
        dropped: impl IntoIterator<Item = CallArg<'a>>,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let dropped = self.effectful_arguments(dropped, body)?;
        if dropped.is_empty() {
            return Ok(call);
        }
        self.lower_in_place(body, span, |this, body| {
            this.push_dropped_arguments(dropped, body)?;
            Ok(call)
        })
    }

    /// Evaluate, in the statement sink, arguments that reach no parameter.
    pub(in crate::lowering) fn evaluate_unpassed_arguments<'a>(
        &mut self,
        dropped: impl IntoIterator<Item = CallArg<'a>>,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let effectful = self.effectful_arguments(dropped, body)?;
        self.push_dropped_arguments(effectful, body)
    }

    /// The dropped arguments that could have an effect when evaluated.
    ///
    /// A literal, a name, a function literal, and an element read a spread
    /// already bound to a local evaluate to a value and nothing else, so
    /// discarding them unevaluated is the same program. So does a spread of a
    /// name holding a builtin collection (`...values` for a list, tuple,
    /// string, `Set` or `Map`), whose iteration runs no code; a spread of any
    /// other iterable may run its iterator, and is evaluated.
    fn effectful_arguments<'a>(
        &mut self,
        dropped: impl IntoIterator<Item = CallArg<'a>>,
        body: &mut Body,
    ) -> Result<Vec<CallArg<'a>>, SmeltError> {
        let mut effectful = Vec::new();
        for argument in dropped {
            let has_effect = match argument {
                CallArg::Source(source) => !matches!(
                    source,
                    Argument::Identifier(_)
                        | Argument::NumericLiteral(_)
                        | Argument::StringLiteral(_)
                        | Argument::BooleanLiteral(_)
                        | Argument::NullLiteral(_)
                        | Argument::BigIntLiteral(_)
                        | Argument::ArrowFunctionExpression(_)
                        | Argument::FunctionExpression(_)
                ),
                CallArg::Lowered(expr) => !Self::reads_a_bound_value(body, expr),
                CallArg::UnexpandedSpread(spread) => {
                    !matches!(spread.argument, Expression::Identifier(_))
                        || !self.spreads_a_builtin_collection(&spread.argument, body)?
                }
            };
            if has_effect {
                effectful.push(argument);
            }
        }
        Ok(effectful)
    }

    /// Whether `operand`, a name, holds a collection whose iteration runs no
    /// source code. Reading a name has no effect, so lowering it to ask its
    /// type adds nothing to the program.
    fn spreads_a_builtin_collection(
        &mut self,
        operand: &Expression<'_>,
        body: &mut Body,
    ) -> Result<bool, SmeltError> {
        let value = self.expression(operand, body)?;
        let ty = self.type_param_constraint_or_self(Self::expr_ty(body, value));
        Ok(matches!(
            self.ctx.krate.types.get(ty),
            Some(Type::List(_) | Type::Tuple(_) | Type::String | Type::Set(_) | Type::JsMap(..))
        ))
    }

    /// Whether `expr` is a literal, a local, or an index of a local by a
    /// literal: the reads a lowered spread element is made of.
    pub(in crate::lowering) fn reads_a_bound_value(body: &Body, expr: smelt_hir::ExprId) -> bool {
        match body.expr_at(expr).map(|expr| &expr.kind) {
            Some(ExprKind::Literal(_) | ExprKind::Local(_)) => true,
            Some(&ExprKind::Index { receiver, index }) => {
                Self::reads_a_bound_value(body, receiver) && Self::reads_a_bound_value(body, index)
            }
            _ => false,
        }
    }

    /// Lower each dropped argument as an expression statement of the current
    /// statement sink, in order.
    fn push_dropped_arguments(
        &mut self,
        dropped: Vec<CallArg<'_>>,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        for argument in dropped {
            let value = match argument {
                // A spread runs its operand's iterator: the list `[...it]`
                // builds is what evaluating it means.
                CallArg::UnexpandedSpread(spread) => {
                    let operand = self.expression(&spread.argument, body)?;
                    let pieces = [SpreadPiece::Spread(operand, spread.span)];
                    self.list_from_spread_pieces(&pieces, None, spread.span, body)?
                }
                _ => self.lower_call_arg(argument, None, body)?,
            };
            self.push_stmt_to_sink(body, Stmt::Expr(value));
        }
        Ok(())
    }

    /// Lower one [`CallArg`], applying a contextual hint only where there is
    /// still source to apply it to.
    pub(in crate::lowering) fn lower_call_arg(
        &mut self,
        argument: CallArg<'_>,
        hint: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        match argument {
            CallArg::Source(argument) => {
                // The invariant this module exists to hold: a fixed-arity call
                // never lowers a spread as one argument. `expanded_call_arguments`
                // turns every spread into `Lowered` entries, so a `Source` spread
                // here means a path built its `CallArg`s some other way and is
                // about to bind a whole tuple to one parameter, with the emitter
                // defaulting the rest -- silently, and it would compile. Assert
                // in test builds rather than wait for a corpus to notice.
                debug_assert!(
                    !matches!(argument, Argument::SpreadElement(_)),
                    "a fixed-arity call reached `lower_call_arg` with an uninterpreted spread; \
                     collect its arguments through `expanded_call_arguments`"
                );
                // An erased parameter (`unknown`, `unknown[]`) is no shape to
                // lower the argument INTO; see `hint_preserves_argument_shape`.
                let shape = hint.filter(|hint| self.hint_preserves_argument_shape(*hint));
                let value = self.argument_with_hint(argument, body, shape)?;
                Ok(self.value_at_slot(value, hint, body))
            }
            CallArg::Lowered(expr) => Ok(expr),
            // Lower the operand as ONE argument and let the caller's variadic handling
            // take it from there. This is deliberately not the `Source` arm, so the
            // assertion above still catches a path that never came through
            // `expanded_call_arguments`.
            CallArg::UnexpandedSpread(spread) => self.spread_argument_value(spread, body),
        }
    }

    /// The type the argument at `index` of a call is passed at, its parameter's
    /// in `params` or that of an item of the rest list, when the argument is
    /// lowered at it.
    ///
    /// An assertion changes no value, so it takes the parameter's type where
    /// that has room for an absent value (`type_assertion_expression`):
    /// `box.read(json as Part)` hands a `null` over whatever kind of callee
    /// `box.read` is. An object or list literal has no type of its own: it is
    /// built as what the parameter declares, `heap.push({ at, worker })` as the
    /// `Due` of `push(event: Due)`. A parameter that names a type parameter of the
    /// callee says nothing at the call, and the literal's own shape binds it. A
    /// literal that spreads an object with a key the parameter does not declare
    /// stays an untyped object, which holds that key. Any other argument has its
    /// type, and the call converts it.
    pub(in crate::lowering) fn argument_slot(
        &mut self,
        argument: &CallArg<'_>,
        params: ParameterList<'_>,
        index: usize,
    ) -> Option<smelt_hir::TypeId> {
        let slot = params.argument(index, &self.ctx.krate.types)?;
        self.takes_its_slot(argument, slot).then_some(slot)
    }

    /// [`Self::argument_slot`] of a call the checker resolved to one overload of a
    /// method: its parameter there, and nothing where this module cannot name it.
    pub(in crate::lowering) fn picked_argument_slot(
        &mut self,
        argument: &CallArg<'_>,
        call: &OverloadCall,
        index: usize,
    ) -> Option<smelt_hir::TypeId> {
        let parameter = self.checker_parameter_at(call, index)?;
        let slot = self.checker_type_spelled(parameter)?;
        self.takes_its_slot(argument, slot).then_some(slot)
    }

    /// Whether `argument` is lowered at the type `slot` of its parameter.
    fn takes_its_slot(&mut self, argument: &CallArg<'_>, slot: smelt_hir::TypeId) -> bool {
        let CallArg::Source(source) = argument else {
            return false;
        };
        match source {
            Argument::TSAsExpression(_) | Argument::TSTypeAssertion(_) => true,
            _ => source.as_expression().is_some_and(|literal| {
                is_built_in_place(literal)
                    && !self.type_mentions_out_of_scope_type_param(slot)
                    && !self.spreads_an_undeclared_key(literal, slot)
            }),
        }
    }

    /// Whether `literal`, built as `slot`, would lose a key: a record built from a
    /// spread ([`Self::typed_record_spread`]) takes the fields it declares, and the
    /// object spread there declares another.
    fn spreads_an_undeclared_key(
        &mut self,
        literal: &Expression<'_>,
        slot: smelt_hir::TypeId,
    ) -> bool {
        match peel(literal, Wrappers::Parens) {
            Expression::ObjectExpression(object) => {
                let Ok(Some(declared)) = self.plain_record_fields(slot) else {
                    return false;
                };
                object.properties.iter().any(|property| match property {
                    ObjectPropertyKind::SpreadProperty(spread) => {
                        let span = spread.argument.span();
                        self.ts_facts
                            .and_then(|facts| facts.type_id_at(&self.path, span.start, span.end))
                            .and_then(|source| self.checker_type_spelled(source))
                            .and_then(|source| self.plain_record_fields(source).ok().flatten())
                            .is_some_and(|given| {
                                given
                                    .iter()
                                    .any(|key| declared.iter().all(|field| field.name != key.name))
                            })
                    }
                    ObjectPropertyKind::ObjectProperty(property) => {
                        let name = property
                            .key
                            .static_name()
                            .and_then(StaticPropertyName::into_cow_str)
                            .map(|name| self.intern_source_name(&name));
                        declared
                            .iter()
                            .find(|field| Some(field.name) == name)
                            .is_some_and(|field| {
                                self.spreads_an_undeclared_key(&property.value, field.ty)
                            })
                    }
                })
            }
            Expression::ArrayExpression(list) => {
                let Some(&Type::List(item)) = self.ctx.krate.types.get(slot) else {
                    return false;
                };
                list.elements.iter().any(|element| {
                    element
                        .as_expression()
                        .is_some_and(|element| self.spreads_an_undeclared_key(element, item))
                })
            }
            Expression::ConditionalExpression(conditional) => {
                self.spreads_an_undeclared_key(&conditional.consequent, slot)
                    || self.spreads_an_undeclared_key(&conditional.alternate, slot)
            }
            Expression::LogicalExpression(logical) => {
                self.spreads_an_undeclared_key(&logical.right, slot)
            }
            _ => false,
        }
    }

    /// Expand one spread argument into the arguments it contributes.
    ///
    /// A tuple has a statically known width, so it distributes positionally:
    /// element `i` becomes one argument, at the element's own type. The operand
    /// is bound to a local FIRST and indexed from there, because an expression
    /// reused in HIR is re-materialized per use -- indexing it directly made
    /// `f(...g())` call `g()` once per tuple element.
    ///
    /// An OPTIONAL tuple unwraps through a throw. Spreading `undefined` or
    /// `null` is a `TypeError` in JavaScript ("is not iterable"), so the absent
    /// arm throws a branded `TypeError` through the ordinary throw route and is
    /// catchable exactly like a source `throw`. Per-element defaults would be
    /// the same silent-wrong-answer failure this whole family is about.
    ///
    /// Optional tuples are expanded, with an absent operand throwing as above;
    /// Hono reaches that case with `router.add(...routes[i])`, where the element
    /// read of an optional private field is an optional tuple (see
    /// `hono-h46-spread-arguments.md`, in git history). Anything else -- a list or an erased
    /// value -- has no statically known width here, so it is handed back
    /// unexpanded (`Ok(None)`, see `CallArg::UnexpandedSpread`) rather than
    /// rejected. A list's home is
    /// the packed-vector call path (`ClosureCallSpread`), which an erased callee
    /// already takes; a fixed-arity callee has nowhere to put a runtime-length
    /// argument list.
    fn spread_argument_elements(
        &mut self,
        spread: &oxc::ast::ast::SpreadElement<'_>,
        body: &mut Body,
    ) -> Result<Option<Vec<smelt_hir::ExprId>>, SmeltError> {
        let span = self.span(spread.span.start, spread.span.end);
        let operand = self.spread_argument_value(spread, body)?;
        let operand = Self::peel_assertion_of_list(operand, body, &self.ctx.krate.types);
        let operand = self.shared_tuple_elements(operand, spread.argument.span(), body);
        Ok(self.tuple_value_elements(operand, span, body))
    }

    /// The elements of `operand`, one expression each, where its type says how
    /// many it has: a tuple, or an optional tuple whose absence throws. `None`
    /// for anything else.
    pub(in crate::lowering) fn tuple_value_elements(
        &mut self,
        operand: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Option<Vec<smelt_hir::ExprId>> {
        let operand_ty = Self::expr_ty(body, operand);
        let resolved = self.type_param_constraint_or_self(operand_ty);
        let (tuple_ty, optional) = match self.ctx.krate.types.get(resolved).cloned() {
            Some(Type::Tuple(_)) => (resolved, false),
            // An OPTIONAL tuple still has a statically known width, so it
            // expands -- it just has to be unwrapped first. Hono reaches this
            // with `router.add(...routes[i])`, where the element read of an
            // optional private field is `Option<(String, String, T)>`.
            Some(Type::Optional(inner, _))
                if matches!(self.ctx.krate.types.get(inner), Some(Type::Tuple(_))) =>
            {
                (inner, true)
            }
            // Not statically widthed: hand it back unexpanded rather than
            // rejecting it. See `CallArg::UnexpandedSpread`.
            _ => return None,
        };
        let Some(Type::Tuple(items)) = self.ctx.krate.types.get(tuple_ty).cloned() else {
            return None;
        };

        let spread_name = self.intern_synthesized_name("__smelt_spread");
        // The operand is evaluated where its first element stands, after the
        // arguments before it. An empty tuple has no such place.
        let held = if items.is_empty() {
            self.stmt_sink_block(body)
        } else {
            body.push_block(span)
        };
        let operand_local = self.with_stmt_block(held, |this| {
            let local = this.capture_bind_value(operand, operand_ty, spread_name, span, body);
            if optional {
                this.throw_when_spread_operand_is_absent(local, operand_ty, span, body);
            }
            local
        });
        let receiver_ty = if optional { tuple_ty } else { operand_ty };

        let index_ty = self.ctx.krate.types.intern(Type::Int);
        let mut expanded = Vec::with_capacity(items.len());
        for (offset, item_ty) in items.iter().enumerate() {
            let receiver = body.push_expr(Expr {
                kind: ExprKind::Local(operand_local),
                ty: receiver_ty,
                span,
            });
            // A tuple index must reach codegen as a constant INTEGER: the
            // emitter renders it as a Rust field access (`.0`, `.1`), which has
            // no runtime index to compute, and rejects anything it cannot read
            // as a constant.
            let index = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Int(i64::try_from(offset).unwrap_or(i64::MAX))),
                ty: index_ty,
                span,
            });
            expanded.push(body.push_expr(Expr {
                kind: ExprKind::Index { receiver, index },
                ty: *item_ty,
                span,
            }));
        }
        if let Some(first) = expanded.first_mut() {
            *first = Self::block_value(held, *first, span, body);
        }
        Some(expanded)
    }

    /// Emit `if (spread == null) throw new TypeError(..)` before an optional
    /// tuple spread is indexed.
    ///
    /// Spreading `undefined` or `null` is a `TypeError` in JavaScript, so the
    /// absent arm throws through the ordinary throw route and is catchable
    /// exactly like a source `throw`. Per-element defaults would be the silent
    /// wrong answer this whole family is about.
    ///
    /// `error_object_from_message` builds it with the `TypeError` class name, so
    /// `error.name` answers `TypeError` and `instanceof TypeError` holds --
    /// the same record a source `throw new TypeError(..)` produces.
    fn throw_when_spread_operand_is_absent(
        &mut self,
        operand_local: smelt_hir::LocalId,
        operand_ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let operand = body.push_expr(Expr {
            kind: ExprKind::Local(operand_local),
            ty: operand_ty,
            span,
        });
        let none = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::None),
            ty: operand_ty,
            span,
        });
        // `== null` is the one comparison true for BOTH `undefined` and `null`,
        // which is exactly the pair that cannot be spread. `StrictEq` would miss
        // an arm.
        let absent = body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: BinOp::Eq,
                lhs: operand,
                rhs: none,
            },
            ty: bool_ty,
            span,
        });
        let message = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(
                "spread of an absent value is not iterable".to_owned(),
            )),
            ty: string_ty,
            span,
        });
        let error = self.error_object_from_message(Some(message), "TypeError", span, body);
        let throw_block = body.push_block(span);
        body.push_stmt_to_block(throw_block, Stmt::Throw(error));
        let stmt = Stmt::If {
            cond: absent,
            then_block: throw_block,
            else_block: None,
        };
        self.push_stmt_to_sink(body, stmt);
    }

    /// The arguments of a call with a spread, for a callee with a rest
    /// parameter: one value for each fixed parameter, then the rest list.
    ///
    /// Up to the first list, an argument stands at a position the source fixes
    /// (a tuple's elements included). From there on the list's run-time length
    /// decides: the fixed parameters still open read the list `[...xs, after..]`,
    /// each `undefined` past its end, and the rest is what follows them.
    pub(in crate::lowering) fn spread_closure_call_arguments(
        &mut self,
        function: &FunctionType,
        rest: Option<RestParam>,
        (arguments, source_span): (&[Argument<'_>], oxc::span::Span),
        body: &mut Body,
    ) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        let rest = rest.ok_or_else(|| {
            SmeltError::unsupported(
                self.span(source_span.start, source_span.end),
                "spread closure calls require a rest-like list parameter",
            )
        })?;
        // The list has the type the call resolves: `last(...items)` on the
        // caller's `T[]` is that list, not one of the callee's own parameter.
        let call_span = self.span(source_span.start, source_span.end);
        let item_ty = self
            .resolved_at_call(rest.item_ty, call_span)
            .unwrap_or(rest.item_ty);
        let rest_ty = self.ctx.krate.types.intern(Type::List(item_ty));
        let mut args = Vec::with_capacity(rest.index.saturating_add(1));
        let mut pieces = Vec::new();
        for argument in arguments {
            let Argument::SpreadElement(spread) = argument else {
                let value = self.argument(argument, body)?;
                if pieces.is_empty() && args.len() < rest.index {
                    args.push(value);
                } else {
                    pieces.push(SpreadPiece::Item(value));
                }
                continue;
            };
            let operand = self.spread_argument_value(spread, body)?;
            let span = self.span(spread.span.start, spread.span.end);
            let Some(elements) = self.tuple_value_elements(operand, span, body) else {
                pieces.push(SpreadPiece::Spread(operand, spread.span));
                continue;
            };
            for element in elements {
                if pieces.is_empty() && args.len() < rest.index {
                    args.push(element);
                } else {
                    pieces.push(SpreadPiece::Item(element));
                }
            }
        }
        let open = rest.index.saturating_sub(args.len());
        if open == 0 || pieces.is_empty() {
            Self::fill_omitted_arguments(
                &mut args,
                function.params.get(..rest.index),
                call_span,
                body,
            );
            args.push(self.rest_list_from_pieces(pieces, rest_ty, call_span, body));
            return Ok(args);
        }
        // The fixed parameters read the list as written: only what lands in the
        // rest takes the rest's element type, and `predicate` of `f(...args)` is
        // not an element of `(n, predicate, ...rest: number[])`.
        let list = match pieces.as_slice() {
            [SpreadPiece::Spread(only, span)] => {
                if self.list_item_type(Self::expr_ty(body, *only)).is_some() {
                    *only
                } else {
                    self.rest_spread_list_value(*only, rest_ty, *span, body)
                }
            }
            _ => self.list_from_spread_pieces(&pieces, None, source_span, body)?,
        };
        let list_ty = Self::expr_ty(body, list);
        let element_ty = self.list_item_type(list_ty).unwrap_or(item_ty);
        let (local, held) = self.held_spread_list(list, call_span, body);
        let first = args.len();
        for offset in 0..open {
            let receiver = body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty: list_ty,
                span: call_span,
            });
            let index = self.usize_float_literal(offset, call_span, body)?;
            let admits_absence = function
                .params
                .get(args.len())
                .is_some_and(|param| self.is_optional_or_erased(*param));
            // The list's own element, or `undefined` past its end, which the
            // call converts to the parameter.
            let (kind, ty) = if admits_absence {
                (
                    ExprKind::OptionalIndex {
                        receiver,
                        index,
                        from_end: false,
                    },
                    smelt_hir::type_normalize::admit_undefined(
                        &mut self.ctx.krate.types,
                        element_ty,
                    ),
                )
            } else {
                (ExprKind::Index { receiver, index }, element_ty)
            };
            args.push(body.push_expr(Expr {
                kind,
                ty,
                span: call_span,
            }));
        }
        if let Some(read) = args.get_mut(first) {
            *read = Self::block_value(held, *read, call_span, body);
        }
        let receiver = body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty: list_ty,
            span: call_span,
        });
        let start = self.usize_float_literal(open, call_span, body)?;
        let tail = body.push_expr(Expr {
            kind: ExprKind::ListSlice {
                list: receiver,
                start: Some(start),
                end: None,
            },
            ty: list_ty,
            span: call_span,
        });
        args.push(self.rest_spread_value_at_span(tail, rest_ty, call_span, body));
        Ok(args)
    }

    /// The element type of the list type `ty`.
    fn list_item_type(&self, ty: smelt_hir::TypeId) -> Option<smelt_hir::TypeId> {
        match self.ctx.krate.types.get(ty) {
            Some(Type::List(item)) => Some(*item),
            _ => None,
        }
    }

    /// Whether a value of type `ty` can be `undefined`.
    fn is_optional_or_erased(&self, ty: smelt_hir::TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Optional(..))) || self.holds_undefined(ty)
    }

    /// The rest list a call's `pieces` make, each at the rest's own type.
    fn rest_list_from_pieces(
        &self,
        pieces: Vec<SpreadPiece>,
        rest_ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let mut items = Vec::new();
        let mut list = None;
        for piece in pieces {
            match piece {
                SpreadPiece::Item(item) => items.push(item),
                SpreadPiece::Spread(value, spread_span) => {
                    Self::flush_rest_items(&mut items, &mut list, rest_ty, body, span);
                    let right = self.rest_spread_list_value(value, rest_ty, spread_span, body);
                    list = Some(list.map_or(right, |left| {
                        body.push_expr(Expr {
                            kind: ExprKind::ListConcat { left, right },
                            ty: rest_ty,
                            span,
                        })
                    }));
                }
            }
        }
        Self::flush_rest_items(&mut items, &mut list, rest_ty, body, span);
        list.unwrap_or_else(|| {
            body.push_expr(Expr {
                kind: ExprKind::ListLit(Vec::new()),
                ty: rest_ty,
                span,
            })
        })
    }

    /// Convert an array spread argument to the statically required rest-list type.
    ///
    /// Generic array parameters are represented as erased runtime values even
    /// when their source constraint is an array. A rest call still needs their
    /// array payload for concatenation, so extract that payload before building
    /// the packed argument vector.
    fn rest_spread_list_value(
        &self,
        value: smelt_hir::ExprId,
        rest_ty: smelt_hir::TypeId,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        self.rest_spread_value_at_span(value, rest_ty, self.span(span.start, span.end), body)
    }

    /// [`Self::rest_spread_list_value`] at an already resolved `span`.
    pub(in crate::lowering) fn rest_spread_value_at_span(
        &self,
        value: smelt_hir::ExprId,
        rest_ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let value_ty = Self::expr_ty(body, value);
        if value_ty == rest_ty {
            return value;
        }
        if self.type_contains_unknown(value_ty)
            || matches!(
                self.ctx.krate.types.get(value_ty),
                Some(Type::TypeParam { .. } | Type::Mapped(_) | Type::Union(_))
            )
        {
            return body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value,
                    target: rest_ty,
                },
                ty: rest_ty,
                span,
            });
        }
        // A concrete list converts element by element: `g(...numbers)` into
        // `(...args: any[])` is a `List<Float>` for a `List<Unknown>` slot, and
        // the emitter reads a lone operand of another type as one element of the
        // rest, not all of it.
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value },
            ty: rest_ty,
            span,
        })
    }

    /// Lower a small positional index as the numeric literal used by JS indexing.
    pub(in crate::lowering) fn usize_float_literal(
        &mut self,
        value: usize,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = value.to_string().parse::<f64>().map_err(|err| {
            SmeltError::unsupported(span, format!("spread index cannot be represented: {err}"))
        })?;
        let ty = self.ctx.krate.types.intern(Type::Float);
        Ok(body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Float(value)),
            ty,
            span,
        }))
    }

    /// Append queued rest items to the accumulated rest list expression.
    pub(in crate::lowering) fn flush_rest_items(
        rest_items: &mut Vec<smelt_hir::ExprId>,
        rest_list: &mut Option<smelt_hir::ExprId>,
        rest_ty: smelt_hir::TypeId,
        body: &mut Body,
        span: Span,
    ) {
        if rest_items.is_empty() {
            return;
        }
        let right = body.push_expr(Expr {
            kind: ExprKind::ListLit(std::mem::take(rest_items)),
            ty: rest_ty,
            span,
        });
        *rest_list = Some(rest_list.map_or(right, |left| {
            body.push_expr(Expr {
                kind: ExprKind::ListConcat { left, right },
                ty: rest_ty,
                span,
            })
        }));
    }

    /// The list of the `items` written between two spreads, if there are any.
    fn written_items(
        items: &mut Vec<smelt_hir::ExprId>,
        list_ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        (!items.is_empty()).then(|| {
            body.push_expr(Expr {
                kind: ExprKind::ListLit(std::mem::take(items)),
                ty: list_ty,
                span,
            })
        })
    }

    /// Pack JavaScript spread call arguments into one variadic list argument.
    pub(in crate::lowering) fn packed_spread_call_arguments(
        &mut self,
        item_ty: smelt_hir::TypeId,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.span.start, call.span.end);
        self.packed_spread_arguments(item_ty, &call.arguments, span, body)
    }

    /// Pack an argument slice (call or `new` expression) into one variadic list.
    pub(in crate::lowering) fn packed_spread_arguments(
        &mut self,
        item_ty: smelt_hir::TypeId,
        arguments: &[Argument<'_>],
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
        let mut items = Vec::new();
        let mut pieces = Vec::new();
        for argument in arguments {
            let Argument::SpreadElement(spread) = argument else {
                items.push(self.argument(argument, body)?);
                continue;
            };
            pieces.extend(Self::written_items(&mut items, list_ty, span, body));
            pieces.push(self.spread_argument_value(spread, body)?);
        }
        pieces.extend(Self::written_items(&mut items, list_ty, span, body));
        // A list on its own is passed as it is; joined to others, it holds what
        // the whole list holds (`f(...numbers, "x")` through an `any`).
        if let [only] = pieces.as_slice() {
            return Ok(*only);
        }
        pieces
            .into_iter()
            .map(|piece| self.rest_spread_value_at_span(piece, list_ty, span, body))
            .collect::<Vec<_>>()
            .into_iter()
            .reduce(|left, right| {
                body.push_expr(Expr {
                    kind: ExprKind::ListConcat { left, right },
                    ty: list_ty,
                    span,
                })
            })
            .ok_or_else(|| {
                SmeltError::unsupported(span, "spread call requires at least one argument")
            })
    }

    /// Return whether a call uses JavaScript spread arguments.
    pub(in crate::lowering) fn call_has_spread_arguments(
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> bool {
        call.arguments
            .iter()
            .any(|argument| matches!(argument, Argument::SpreadElement(_)))
    }
}

/// Whether evaluating `expression` can make a new object or list written there, which
/// takes its type from where it goes.
pub(in crate::lowering) fn is_built_in_place(expression: &Expression<'_>) -> bool {
    match peel(expression, Wrappers::Parens) {
        Expression::ObjectExpression(_) | Expression::ArrayExpression(_) => true,
        Expression::ConditionalExpression(conditional) => {
            is_built_in_place(&conditional.consequent) || is_built_in_place(&conditional.alternate)
        }
        Expression::LogicalExpression(logical) => is_built_in_place(&logical.right),
        _ => false,
    }
}
