//! Variadic lowering for functions that read their own `arguments` object.
//!
//! # Why a function that reads `arguments` must be variadic
//!
//! A JavaScript `arguments` object is the *actual* argument list of the call, not
//! the function's declared parameter list. The two differ constantly:
//!
//! ```js
//! function fn(_a, _b, _c) { return Array.from(arguments); }
//! ary(fn, 2)('a', 'b', 'c', 'd');   // fn('a', 'b')       -> ['a', 'b']
//! rest(fn)(1, 2, 3, 4);             // fn(1, 2, [3, 4])   -> [1, 2, [3, 4]]
//! ```
//!
//! Emitting such a function at its *declared* arity would let the erased-call
//! boundary pad a short call up to that arity:
//!
//! ```ignore
//! Rc::new(move |smelt_args: Vec<SmeltUnknown>| callback(
//!     smelt_args.get(0).cloned().unwrap_or(SmeltUnknown::Null),
//!     smelt_args.get(1).cloned().unwrap_or(SmeltUnknown::Null),
//!     smelt_args.get(2).cloned().unwrap_or(SmeltUnknown::Null),
//! ))
//! ```
//!
//! The count is gone by the time the body runs, and the padding is
//! indistinguishable from a real trailing `undefined` — which some specs
//! deliberately pass (`partial`'s placeholder specs expect
//! `[undefined, 'b', undefined]`). So `arguments` was built from the parameters
//! and answered `['a', 'b', null]` where JavaScript answers `['a', 'b']`.
//!
//! # The lowering
//!
//! A non-arrow function whose body reads `arguments` is genuinely variadic, so it
//! is lowered that way: its parameter list becomes a **single rest parameter**
//! holding the whole argument list, and each declared name is re-bound from that
//! list at function entry.
//!
//! ```ignore
//! // source                          lowered as
//! function fn(a, b, c) {             function fn(...__smelt_arguments) {
//!   … arguments …                      const a = __smelt_arguments[0];
//! }                                    const b = __smelt_arguments[1];
//!                                      const c = __smelt_arguments[2];
//!                                      … __smelt_arguments …
//!                                    }
//! ```
//!
//! This reuses the rest-parameter path end to end rather than inventing a side
//! channel: callers already pack their arguments into the rest list, the
//! erased-call boundary already forwards its whole `Vec<SmeltUnknown>` into it,
//! and `arguments` is then that list — exact count, no padding. A thread-local
//! "current call arguments" slot was the alternative and was rejected: nothing
//! identifies which callee a pushed frame belongs to, so a function reading
//! `arguments` through a *direct* call nested inside an erased call would read the
//! outer frame.
//!
//! A declared parameter reads its element at the type the function gives it,
//! so an omitted one is `undefined`, and its default or pattern then applies as
//! in every other function (`lowering::param_prelude`). A declared rest
//! parameter is the list from its position on.
//!
//! In the body the name `arguments` is bound to the list, so an arrow captures
//! it like any other binding. A function whose only parameter is a rest list
//! already receives its exact arguments, typed, and keeps its signature.
//!
//! Functions that never mention `arguments` are untouched and keep their declared
//! arity, so this costs nothing for the overwhelming majority of code.

use oxc::ast::ast::{BindingPattern, Expression, FormalParameter, FormalParameters, Function};

use crate::SmeltError;
use crate::lowering::param_prelude::BoundParam;
use crate::lowering::{ModuleBuilder, RestParam};
use smelt_hir::{
    Body, ErasureReason, Expr, ExprKind, Literal, LocalDecl, LocalId, Param, Pattern, Span, Stmt,
    Type, TypeId,
};

/// The synthetic rest-parameter name holding a variadic function's argument list.
///
/// Spelled with the `__smelt_` prefix so it cannot collide with a source
/// identifier.
pub(in crate::lowering) const ARGUMENTS_LIST_NAME: &str = "__smelt_arguments";

/// The source name the list is bound to in the function's body. No parameter or
/// variable can have it: a module is strict code.
pub(in crate::lowering) const ARGUMENTS_NAME: &str = "arguments";

/// Detects whether a function reads its own `arguments` object.
///
/// Descends into arrow functions, which have no `arguments` of their own and
/// therefore read the enclosing function's. Stops at every non-arrow `function`
/// boundary, because such a function introduces its own `arguments` and its
/// reads belong to it, not to the function being scanned.
struct ArgumentsReferenceScanner {
    /// Set once a bare `arguments` reference is seen in the scanned scope.
    found: bool,
}

impl<'a> oxc::ast_visit::Visit<'a> for ArgumentsReferenceScanner {
    /// Marks the scan as found when an identifier reference named `arguments` appears.
    fn visit_identifier_reference(&mut self, identifier: &oxc::ast::ast::IdentifierReference<'a>) {
        if identifier.name == ARGUMENTS_NAME {
            self.found = true;
        }
    }

    /// Stops descending into nested functions, whose `arguments` references belong to them.
    fn visit_function(&mut self, _function: &Function<'a>, _flags: oxc::semantic::ScopeFlags) {
        // A nested non-arrow function owns its own `arguments`; do not descend.
    }
}

/// The rewritten parameter list of a variadic `arguments`-reading function.
///
/// The caller owns scope bookkeeping (each lowering site saves and restores
/// bindings its own way), so the bound names are handed back rather than left
/// bound here.
pub(in crate::lowering) struct ArgumentsForwarding<'src> {
    /// The single synthesized rest parameter, ready to append to a signature.
    pub(in crate::lowering) param: Param,
    /// Element type of the rest list, for a `RestParam` record.
    pub(in crate::lowering) item_ty: TypeId,
    /// The names bound on entry, each with its local: `arguments`, then the
    /// parameters whose received value is the binding.
    pub(in crate::lowering) bound: Vec<(String, LocalId)>,
    /// The parameters the body still has to default or destructure.
    pub(in crate::lowering) preludes: Vec<BoundParam<'src>>,
}

impl ArgumentsForwarding<'_> {
    /// The rest parameter's record when the list is the parameter `index`.
    pub(in crate::lowering) const fn rest_at(&self, index: usize) -> RestParam {
        RestParam {
            index,
            item_ty: self.item_ty,
        }
    }
}

/// The type a parameter arrives at and the default its body applies.
pub(in crate::lowering) type ParameterAbi<'src> = (TypeId, Option<&'src Expression<'src>>);

impl ModuleBuilder<'_> {
    /// Return whether a non-arrow function reads its own `arguments`, in its
    /// body or in a parameter's default.
    pub(in crate::lowering) fn function_reads_arguments(function: &Function<'_>) -> bool {
        use oxc::ast_visit::Visit;
        let Some(body) = &function.body else {
            return false;
        };
        let mut scanner = ArgumentsReferenceScanner { found: false };
        scanner.visit_formal_parameters(&function.params);
        for statement in &body.statements {
            scanner.visit_statement(statement);
        }
        scanner.found
    }

    /// The list type a function takes in place of its parameters, or `None` for
    /// one that keeps them: it does not read `arguments`, or its only parameter
    /// is a rest list, which holds exactly the arguments passed.
    ///
    /// Every place that states the signature of a function asks this, so a call
    /// lowered before the function is packs its arguments as the function
    /// takes them.
    pub(in crate::lowering) fn arguments_list_type(
        &mut self,
        function: &Function<'_>,
    ) -> Option<TypeId> {
        if !Self::function_reads_arguments(function) {
            return None;
        }
        if function.params.items.is_empty() && function.params.rest.is_some() {
            let declared = self.rest_annotation_type(&function.params).ok().flatten();
            if declared.is_none_or(|ty| self.fixed_tuple_rest_elements(ty).is_none()) {
                return None;
            }
        }
        let unknown_ty = self.erase_with(ErasureReason::ByName, ARGUMENTS_NAME);
        Some(self.ctx.krate.types.intern(Type::List(unknown_ty)))
    }

    /// The annotated type of the rest parameter, if any.
    fn rest_annotation_type(
        &mut self,
        params: &FormalParameters<'_>,
    ) -> Result<Option<TypeId>, SmeltError> {
        params
            .rest
            .as_ref()
            .and_then(|rest| rest.type_annotation.as_ref())
            .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
            .transpose()
    }

    /// Rewrite an `arguments`-reading function's parameters into one rest list.
    ///
    /// Pushes the list parameter and one read of it per declared parameter into
    /// `body`, so they precede every source statement the caller lowers next.
    /// `abi` answers a parameter's type and default as the caller's own
    /// parameter path would. `None` leaves the caller on that path
    /// ([`Self::arguments_list_type`]).
    pub(in crate::lowering) fn arguments_forwarding_params<'src>(
        &mut self,
        function: &'src Function<'src>,
        body: &mut Body,
        abi: &mut dyn FnMut(
            &mut Self,
            usize,
            &'src FormalParameter<'src>,
        ) -> Result<ParameterAbi<'src>, SmeltError>,
    ) -> Result<Option<ArgumentsForwarding<'src>>, SmeltError> {
        let Some(list_ty) = self.arguments_list_type(function) else {
            return Ok(None);
        };
        let Some(&Type::List(item_ty)) = self.ctx.krate.types.get(list_ty) else {
            return Ok(None);
        };
        let span = self.span(function.span.start, function.span.end);
        let name = self.intern_synthesized_name(ARGUMENTS_LIST_NAME);
        let list = body.push_local(LocalDecl {
            name: Some(name),
            ty: list_ty,
            mutable: false,
            span,
        });
        body.params.push(list);
        let mut bound = vec![(ARGUMENTS_NAME.to_owned(), list)];
        let mut preludes = Vec::new();
        for (index, param) in function.params.items.iter().enumerate() {
            let (ty, default) = abi(self, index, param)?;
            let (param_name, param_span) = self.received_param_name(param, index);
            let at = self.argument_position(index, param_span, body);
            let receiver = body.push_expr(Expr {
                kind: ExprKind::Local(list),
                ty: list_ty,
                span: param_span,
            });
            let read = ExprKind::Index {
                receiver,
                index: at,
            };
            let local = self.receive_argument(read, item_ty, (param_name, ty), param_span, body);
            if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                bound.push((binding.name.to_string(), local));
            }
            preludes.extend(BoundParam::new(
                param,
                default,
                (local, ty),
                (param_name, param_span),
            ));
        }
        if let Some(rest) = &function.params.rest {
            let declared = self.rest_annotation_type(&function.params)?;
            let ty = declared.unwrap_or(list_ty);
            let ty = if self.fixed_tuple_rest_elements(ty).is_some() {
                ty
            } else {
                self.rest_param_array_type(ty)?.0
            };
            let index = function.params.items.len();
            let rest_span = self.span(rest.span.start, rest.span.end);
            let start = self.argument_position(index, rest_span, body);
            let source = body.push_expr(Expr {
                kind: ExprKind::Local(list),
                ty: list_ty,
                span: rest_span,
            });
            let read = ExprKind::ListSlice {
                list: source,
                start: Some(start),
                end: None,
            };
            let rest_name = match &rest.rest.argument {
                BindingPattern::BindingIdentifier(binding) => {
                    self.intern_source_name(binding.name.as_str())
                }
                _ => self.synthetic_param_symbol(index),
            };
            let local = self.receive_argument(read, list_ty, (rest_name, ty), rest_span, body);
            match &rest.rest.argument {
                BindingPattern::BindingIdentifier(binding) => {
                    bound.push((binding.name.to_string(), local));
                }
                pattern => preludes.push(BoundParam::pattern(pattern, (local, ty), (name, span))),
            }
        }
        Ok(Some(ArgumentsForwarding {
            param: Param {
                name,
                local: list,
                ty: list_ty,
                span,
            },
            item_ty,
            bound,
            preludes,
        }))
    }

    /// Bind `arguments` in a function that keeps its parameters: its rest list,
    /// when that is its only one. Returns what the name was bound to before.
    pub(in crate::lowering) fn bind_arguments_to_rest(
        &mut self,
        params: &FormalParameters<'_>,
    ) -> Option<LocalId> {
        let previous = self.scope.lookup(ARGUMENTS_NAME);
        if params.items.is_empty()
            && let Some(rest) = &params.rest
            && let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument
            && let Some(local) = self.scope.lookup(binding.name.as_str())
        {
            self.scope.bind(ARGUMENTS_NAME.to_owned(), local);
        }
        previous
    }

    /// Bind `arguments` in a function its caller passes nothing.
    pub(in crate::lowering) fn bind_empty_arguments(
        &mut self,
        function: &Function<'_>,
        body: &mut Body,
    ) {
        let Some(list_ty) = self.arguments_list_type(function) else {
            return;
        };
        let span = self.span(function.span.start, function.span.end);
        let name = self.intern_synthesized_name(ARGUMENTS_LIST_NAME);
        let read = ExprKind::ListLit(Vec::new());
        let list = self.receive_argument(read, list_ty, (name, list_ty), span, body);
        self.scope.bind(ARGUMENTS_NAME.to_owned(), list);
    }

    /// The literal `index`.
    fn argument_position(
        &mut self,
        index: usize,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Float(f64::from(
                u32::try_from(index).unwrap_or(u32::MAX),
            ))),
            ty: self.ctx.krate.types.intern(Type::Float),
            span,
        })
    }

    /// `let name: ty = read`, checked from `read`'s own type `read_ty`.
    fn receive_argument(
        &mut self,
        read: ExprKind,
        read_ty: TypeId,
        (name, ty): (smelt_hir::Symbol, TypeId),
        span: Span,
        body: &mut Body,
    ) -> LocalId {
        let mut value = body.push_expr(Expr {
            kind: read,
            ty: read_ty,
            span,
        });
        if ty != read_ty {
            value = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value },
                ty,
                span,
            });
        }
        let local = body.push_local(LocalDecl {
            name: Some(name),
            ty,
            mutable: false,
            span,
        });
        if self.type_is_known_date_value(ty) {
            self.scope.mark_date_value(local);
        }
        let pat = body.push_pattern(Pattern::Binding(local));
        let root = body.root;
        body.push_stmt_to_block(
            root,
            Stmt::Let {
                pat,
                ty,
                value: Some(value),
            },
        );
        local
    }
}
