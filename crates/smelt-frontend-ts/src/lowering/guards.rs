//! Runtime tests as expressions: `instanceof`, `typeof`, nullish comparisons and
//! type assertions.

use super::new_expr::HostConstructor;
use super::{ModuleBuilder, ambient_globals, unknown_kind_from_typeof};
use crate::SmeltError;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::js_text::js_str_text;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::resolve::HostGlobal;
use oxc::ast::ast::{Expression, TSType, TSTypeName};
use oxc::span::GetSpan;
use oxc::syntax::operator::{BinaryOperator, UnaryOperator};
use smelt_hir::{Absence, BinOp, Body, Expr, ExprKind, Literal, Stmt, Type, UnaryOp, UnknownKind};

impl ModuleBuilder<'_> {
    /// Return whether a source constructor name resolves to a modeled TypeScript stdlib class.
    pub(super) fn is_ts_stdlib_class_name(name: &str, class: smelt_stdlib::StdlibClass) -> bool {
        smelt_stdlib::typescript_stdlib_class(name) == Some(class)
    }

    /// Lower a TypeScript `instanceof` binary expression into a HIR predicate.
    pub(super) fn instanceof_expression(
        &mut self,
        binary: &oxc::ast::ast::BinaryExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(binary.span.start, binary.span.end);
        if let Some(selected) =
            self.conditional_class_select(Some(&binary.right), span, body, |this, body| {
                this.instanceof_expression(binary, body)
            })?
        {
            return Ok(selected);
        }
        let value = self.expression(&binary.left, body)?;
        self.instanceof_test(value, &binary.right, binary.span, body)
    }

    /// Build the `instanceof` predicate of an already lowered `value`.
    ///
    /// Shared by the source operator and `expect(value).toBeInstanceOf(Ctor)`.
    /// `span` locates the whole test.
    pub(in crate::lowering) fn instanceof_test(
        &mut self,
        value: smelt_hir::ExprId,
        target: &Expression<'_>,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.inspected_value(body, value);
        // `Base` is the class that this declaration makes, whichever evaluation of it.
        if let Expression::Identifier(name) = target
            && let Some(made) = self.ctx.class_copies.told(name.name.as_str()).cloned()
        {
            let (class, _) = self.made_frame(&made, "made");
            let ty = self.ctx.krate.types.intern(Type::Bool);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::InstanceOf {
                    value,
                    class,
                    rebound: false,
                },
                ty,
                span: self.span(span.start, span.end),
            }));
        }
        let value_ty = Self::expr_ty(body, value);
        if let Some(path) = self.namespace_class_path(target) {
            let class = self.resolve_type_reference_symbol(&path);
            let ty = self.ctx.krate.types.intern(Type::Bool);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::InstanceOf {
                    value,
                    class,
                    rebound: false,
                },
                ty,
                span: self.span(span.start, span.end),
            }));
        }
        if let Expression::StaticMemberExpression(member) = target
            && (self
                .namespace_member_name(member)
                .is_some_and(|(namespace, _)| self.names_import_namespace(&namespace))
                || matches!(
                    &member.object,
                    Expression::Identifier(object) if self.names_import_value(object.name.as_str())
                ))
        {
            return Ok(self.settled_test(value, false, span, body));
        }
        // A constructor read from a value (`pair.errorClass`) is only known at
        // run time, so the prototype-chain walk runs there too. So is a class
        // with per-evaluation statics: which evaluation's class an instance
        // belongs to is a run-time fact, answered by frame identity.
        if let Some((target, _)) = self.statics_frame_value(target, body)? {
            let ty = self.ctx.krate.types.intern(Type::Bool);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::InstanceOfValue { value, target },
                ty,
                span: self.span(span.start, span.end),
            }));
        }
        let Expression::Identifier(class_ident) = target else {
            let target = self.expression(target, body)?;
            let ty = self.ctx.krate.types.intern(Type::Bool);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::InstanceOfValue { value, target },
                ty,
                span: self.span(span.start, span.end),
            }));
        };
        let class_text = class_ident.name.as_str();
        // Every object and function has `Object` at the root of its prototype
        // chain, every function `Function` too: the value's kind answers, for a
        // value of any type.
        if self.names_host(class_text, "Object") || self.names_host(class_text, "Function") {
            let class = self.resolve_type_reference_symbol(class_text);
            let ty = self.ctx.krate.types.intern(Type::Bool);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::InstanceOf {
                    value,
                    class,
                    rebound: false,
                },
                ty,
                span: self.span(span.start, span.end),
            }));
        }
        // `x instanceof Uint8Array` (any typed-array view) resolves through the
        // view's registry marker, like every other byte-backed host object, so
        // this needs no fold of its own and falls through to the `InstanceOf`
        // path below.
        // `x instanceof Array`. Smelt backs a JavaScript array with a plain list,
        // so this asks exactly the question `Array.isArray(x)` asks (see
        // `array_is_array_call`) and shares its single rule, `static_array_match`:
        // fold only when the operand's static type settles the answer, otherwise
        // resolve it through the runtime array probe `UnknownIs { Array }`. A
        // user-declared `class Array` owns the name and falls through to the
        // ordinary class path below.
        if class_text == "Array" && !self.classes.contains("Array") {
            let ty = self.ctx.krate.types.intern(Type::Bool);
            let Some(result) = self.static_array_match(value_ty) else {
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::UnknownIs {
                        value,
                        kind: UnknownKind::Array,
                    },
                    ty,
                    span: self.span(span.start, span.end),
                }));
            };
            let question = smelt_hir::ValueQuestion::Is(UnknownKind::Array);
            return Ok(self.settled_by_type(value, question, result, span, body));
        }
        // An optional value can be absent, and `undefined instanceof Date` is `false`,
        // so only a value that is always present folds.
        if Self::is_ts_stdlib_class_name(class_text, smelt_stdlib::StdlibClass::Date)
            && !matches!(self.ctx.krate.types.get(value_ty), Some(Type::Optional(..)))
            && self.expression_is_known_date_value(value, body)
        {
            let class = self.resolve_type_reference_symbol(class_text);
            let question = smelt_hir::ValueQuestion::IsInstance(class);
            return Ok(self.settled_by_type(value, question, true, span, body));
        }
        // `Date` and `RegExp` are typed classes, and an erased one keeps a marker,
        // so `instance_of_expr` answers for any operand that may hold one. An
        // operand that cannot (a `number`, a list) settles the answer here.
        let may_hold_class_value = matches!(
            self.ctx.krate.types.get(value_ty),
            Some(
                Type::Unknown
                    | Type::TypeParam { .. }
                    | Type::Mapped(_)
                    | Type::Union(_)
                    | Type::Optional(..)
            )
        );
        if Self::instanceof_fold_false_builtin_target(class_text)
            && !may_hold_class_value
            && !self.instanceof_concrete_class(value_ty)
        {
            let class = self.resolve_type_reference_symbol(class_text);
            let question = smelt_hir::ValueQuestion::IsInstance(class);
            return Ok(self.settled_by_type(value, question, false, span, body));
        }
        let builtin_target = Self::instanceof_builtin_target(class_text);
        if !builtin_target
            // Module class names are collected before any class body is
            // lowered. A class currently under construction is therefore a
            // valid nominal target even though its final HIR item is inserted
            // only after all of its methods have been emitted.
            && !self.classes.is_known(class_text)
            && !self.names_import_value(class_text)
            // A class named from inside its own members (`input instanceof
            // Some` in a method of a block-local `Some`) is the class being
            // lowered, nominal before its item is inserted; a block-local class
            // shadowing another of its name is bound under its scoped name.
            && self.current_class.as_deref() != Some(class_text)
            && self.classes.scoped_type_name(class_text).is_none()
        {
            // `x instanceof f` against a *function* value (the JS
            // constructor-function idiom, as in lodash-compat `bind`/`curry`
            // and es-toolkit `partial`). Every non-arrow JavaScript function is
            // a constructor, so this is `OrdinaryHasInstance`: walk `x`'s
            // prototype chain looking for the object `f.prototype`. It cannot be
            // answered at compile time — which function value the binding holds,
            // and what its `prototype` is, are both runtime facts — so it
            // lowers to the runtime predicate rather than folding.
            //
            // Classes are not first-class values in Smelt, so a target that
            // resolves to a local binding or function item can only be a
            // function value, never a nominal class; the nominal path below
            // keeps its compile-time marker probe.
            // A module-scope value binding (`const A = make()`) holds whatever
            // constructor it was given at run time, a class value included.
            let target_is_function_value = self.scope.is_bound(class_text)
                || self.items.get(class_text).is_some_and(|&item| {
                    matches!(self.item_ref(item), smelt_hir::Item::Function(_))
                })
                || matches!(
                    self.resolve_value(class_text),
                    super::resolve::ValueBinding::Module
                );
            // The one shape that cannot be lowered: `this instanceof wrapper`
            // read from INSIDE `wrapper`'s own body (the JS new-detection idiom
            // in lodash-compat `curry`/`curryRight`). The constructor value is
            // the closure being defined, so the body has no binding for it --
            // a self-capturing closure is a capability Smelt does not have yet
            // -- and naming it would emit an unresolved local. Such a target
            // keeps the previous `false` answer; every namable target walks the
            // chain. Recorded here rather than silently: JavaScript answers
            // `true` for a `new`-invocation, so this stays wrong until a
            // closure can capture itself.
            let target_is_namable = !self
                .defining_local_functions
                .iter()
                .any(|defining| defining == class_text);
            if target_is_function_value && !target_is_namable {
                let ty = self.ctx.krate.types.intern(Type::Bool);
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Bool(false)),
                    ty,
                    span: self.span(span.start, span.end),
                }));
            }
            if target_is_function_value {
                let target = self.identifier_expression(
                    class_text,
                    class_ident.span.start,
                    class_ident.span.end,
                    body,
                )?;
                let ty = self.ctx.krate.types.intern(Type::Bool);
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::InstanceOfValue { value, target },
                    ty,
                    span: self.span(span.start, span.end),
                }));
            }
            if smelt_stdlib::is_global_class_without_instances(class_text) {
                return Ok(self.settled_test(value, false, span, body));
            }
            return Err(SmeltError::for_unresolved_name(
                self.span(class_ident.span.start, class_ident.span.end),
                class_text,
                format!("TypeScript instanceof target `{class_text}` is not a lowered class"),
            ));
        }
        let class = if let Some(scoped) = self.classes.scoped_type_name(class_text) {
            scoped
        } else {
            let aliased = self.classes.alias_target(class_text).to_owned();
            self.resolve_type_reference_symbol(&aliased)
        };
        let ty = self.ctx.krate.types.intern(Type::Bool);
        Ok(body.push_expr(Expr {
            kind: ExprKind::InstanceOf {
                value,
                class,
                rebound: false,
            },
            ty,
            span: self.span(span.start, span.end),
        }))
    }

    /// The answer of a test of `value` that its type settles. JavaScript still
    /// evaluates `value`: `next() instanceof Array` calls `next`.
    pub(in crate::lowering) fn settled_test(
        &mut self,
        value: smelt_hir::ExprId,
        answer: bool,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = self.ctx.krate.types.intern(Type::Bool);
        let at = self.span(span.start, span.end);
        let literal = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Bool(answer)),
            ty,
            span: at,
        });
        if Self::only_reads(value, body) {
            return literal;
        }
        self.evaluated_in_place(body, at, [Stmt::Expr(value)], literal)
    }

    /// [`Self::settled_test`] of a `question` that another value than one of its
    /// type would answer otherwise.
    pub(in crate::lowering) fn settled_by_type(
        &mut self,
        value: smelt_hir::ExprId,
        question: smelt_hir::ValueQuestion,
        answer: bool,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let settled = self.settled_test(value, answer, span, body);
        body.note_typed_answer(settled, smelt_hir::TypedAnswer::new(value, question));
        settled
    }

    /// Whether `value` is a plain read of a variable, narrowed or not, or of
    /// fields from one.
    fn only_reads(value: smelt_hir::ExprId, body: &Body) -> bool {
        match body.expr_at(value).map(|expr| &expr.kind) {
            Some(ExprKind::Local(_) | ExprKind::Literal(_) | ExprKind::GlobalGet { .. }) => true,
            Some(
                ExprKind::Field { receiver: base, .. }
                | ExprKind::TypeAssert { value: base }
                | ExprKind::UnknownCast { value: base, .. },
            ) => Self::only_reads(*base, body),
            _ => false,
        }
    }

    /// Return true when an expression is a built-in constructor target.
    ///
    /// Any class with a host-object registry marker is a valid target: the marker
    /// exists so `instanceof` can be answered, whether or not the class has a
    /// modeled surface. The same holds for a modeled stdlib class and an
    /// ECMAScript error class; `Promise` answers through its runtime tag.
    pub(super) fn instanceof_builtin_target(target: &str) -> bool {
        target == "Promise"
            || smelt_stdlib::host_object_marker(target).is_some()
            || smelt_stdlib::typescript_stdlib_class(target).is_some()
            || smelt_stdlib::is_error_class_name(target)
    }

    /// Return true for host global constructors that Smelt always models as
    /// present, so `typeof X === 'undefined'` environment-support guards fold to
    /// a constant instead of failing to resolve the bare `X` identifier.
    ///
    /// The set must stay in lock-step with what codegen actually models: each
    /// name here has a concrete constructor lowering and a working `instanceof`
    /// path (the marker-only host builtins, the byte-backed host objects, and
    /// `Blob`/`File`). Folding a presence guard `true` for a name whose positive
    /// branch the runtime cannot satisfy would reintroduce the erased-vs-runtime
    /// disagreement the globals plan warns against, so unmodeled host globals are
    /// deliberately excluded.
    ///
    /// Takes a [`HostGlobal`]: only a name that resolved to the host is one
    /// (a parameter named `Blob` is the parameter).
    pub(super) fn is_known_defined_global_constructor(host: HostGlobal<'_>) -> bool {
        let name = host.name();
        HostConstructor::of(name)
            .and_then(|kind| kind.overridable(name))
            .is_some()
    }

    /// Answer a `typeof x === '…'` / `!==` comparison from its equality-form
    /// `check`: the check itself for `===` and `==`, its negation for `!==` and
    /// `!=`.
    fn typeof_comparison_result(
        &mut self,
        operator: BinaryOperator,
        check: smelt_hir::ExprId,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        if matches!(
            operator,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality
        ) {
            self.unary_bool_expr(UnaryOp::Not, check, span, body)
        } else {
            check
        }
    }

    /// Notes that `answer` is what the type of the property `value` says to the
    /// comparison `binary` of its `typeof` with a literal.
    fn note_typeof_comparison(
        answer: smelt_hir::ExprId,
        value: smelt_hir::ExprId,
        binary: &oxc::ast::ast::BinaryExpression<'_>,
        body: &mut Body,
    ) {
        let Expression::StringLiteral(literal) = &binary.right else {
            return;
        };
        let question = smelt_hir::ValueQuestion::TypeofIs(js_str_text(literal.value).into_owned());
        let asked = smelt_hir::TypedAnswer::new(value, question).negated_if(matches!(
            binary.operator,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality
        ));
        body.note_typed_answer(answer, asked);
    }

    /// Return true for builtin targets represented by non-class HIR values today.
    ///
    /// `Map` and `Set` are intentionally absent: each source value erases to a
    /// marker object (`{ __smelt_map: [...] }` / `{ __smelt_set: [...] }`), so
    /// `value instanceof Map`/`instanceof Set` resolves through that marker in
    /// `instance_of_expr` rather than folding to a constant `false`. For `Date`
    /// and `RegExp` the `false` fold applies only to an operand that can hold no
    /// class value (see `may_hold_class_value` in the `instanceof` lowering).
    pub(super) fn instanceof_fold_false_builtin_target(target: &str) -> bool {
        matches!(
            smelt_stdlib::typescript_stdlib_class(target),
            Some(smelt_stdlib::StdlibClass::Date | smelt_stdlib::StdlibClass::RegExp)
        )
    }

    /// Return true when `instanceof` can be emitted as a concrete HIR class check.
    pub(super) fn instanceof_concrete_class(&self, ty: smelt_hir::TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Class { .. }))
    }

    /// Lower `typeof value === "kind"` checks using known HIR types when possible.
    pub(super) fn unknown_typeof_comparison(
        &mut self,
        binary: &oxc::ast::ast::BinaryExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !matches!(
            binary.operator,
            BinaryOperator::StrictEquality
                | BinaryOperator::StrictInequality
                | BinaryOperator::Equality
                | BinaryOperator::Inequality
        ) {
            return Ok(None);
        }
        if let Some(expr) = self.global_typeof_probe(binary, body) {
            return Ok(Some(expr));
        }
        let Expression::UnaryExpression(unary) = &binary.left else {
            return Ok(None);
        };
        if unary.operator != UnaryOperator::Typeof {
            return Ok(None);
        }
        let Expression::StringLiteral(kind_lit) = &binary.right else {
            return Ok(None);
        };
        // Ambient globals that the default deterministic non-DOM, non-Node
        // profile models as *absent* (e.g. `Buffer`, accessed bare or through a
        // global alias as `globalThis.Buffer`). Their `typeof` existence guards
        // fold to the absent answer: `=== 'undefined'` is `true`, `!==` is
        // `false`. es-toolkit's `isBuffer` (`typeof globalThis.Buffer !==
        // 'undefined' && globalThis.Buffer.isBuffer(x)`) then short-circuits to a
        // constant `false`, which is the correct result in a non-Node runtime,
        // instead of resolving `globalThis.Buffer` to a bogus empty object.
        if kind_lit.value == "undefined" && self.typeof_operand_is_absent_global(&unary.argument) {
            let bool_ty = self.ctx.krate.types.intern(Type::Bool);
            let result = !matches!(
                binary.operator,
                BinaryOperator::StrictInequality | BinaryOperator::Inequality
            );
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Bool(result)),
                ty: bool_ty,
                span: self.span(binary.span.start, binary.span.end),
            })));
        }
        // A modeled host constructor the crate *reassigns* somewhere
        // (`globalThis.Blob = undefined`) cannot fold its presence guard
        // to a constant: `typeof Blob === 'undefined'` becomes a dynamic slot
        // probe so `isBlob`/`isFile` observe the override at runtime. Handles the
        // bare identifier spelling (`typeof Blob`) and the global-alias member
        // spelling (`typeof globalThis.Blob`).
        if kind_lit.value == "undefined"
            && let Some(name) = self.typeof_operand_written_host_global(&unary.argument)
        {
            let name = name.to_owned();
            let negated = !matches!(
                binary.operator,
                BinaryOperator::StrictInequality | BinaryOperator::Inequality
            );
            return Ok(Some(self.host_global_present_expr(
                &name,
                negated,
                binary.span,
                body,
            )));
        }
        // Modeled host constructors (e.g. `Blob`) are always present, so the
        // `typeof Blob === 'undefined'` support guards used by `isBlob` and the
        // `cloneDeepWith` clone paths fold to a constant: `=== 'undefined'` is
        // `false`, `!== 'undefined'` is `true`. Without this, the bare `Blob`
        // identifier would fail to resolve as a value.
        if kind_lit.value == "undefined"
            && let Some(host) = self.host_global(&unary.argument)
            && Self::is_known_defined_global_constructor(host)
        {
            let bool_ty = self.ctx.krate.types.intern(Type::Bool);
            let result = matches!(
                binary.operator,
                BinaryOperator::StrictInequality | BinaryOperator::Inequality
            );
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Bool(result)),
                ty: bool_ty,
                span: self.span(binary.span.start, binary.span.end),
            })));
        }
        // An operand whose absent case is `null` (`lowering::null_absent`):
        // `typeof null` is `"object"`, never `"undefined"`.
        let argument_span = unary.argument.span();
        if kind_lit.value == "undefined" {
            let value = self.expression(&unary.argument, body)?;
            let value = body.unnarrowed(value);
            self.keyed_read_as_lookup(value, body);
            self.unset_read_as_optional(value, body);
            let value = self.inspected_value(body, value);
            let value_ty = Self::expr_ty(body, value);
            let bool_ty = self.ctx.krate.types.intern(Type::Bool);
            if matches!(
                self.ctx.krate.types.get(value_ty),
                Some(Type::Optional(..) | Type::None(_))
            ) && self.checker_absent_is_null(body, value, argument_span.start, argument_span.end)
            {
                let check = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Bool(false)),
                    ty: bool_ty,
                    span: self.span(binary.span.start, binary.span.end),
                });
                return Ok(Some(self.typeof_comparison_result(
                    binary.operator,
                    check,
                    binary.span,
                    body,
                )));
            }
            if matches!(self.ctx.krate.types.get(value_ty), Some(Type::Optional(..))) {
                let check = body.push_expr(Expr {
                    kind: ExprKind::UnknownIs {
                        value,
                        kind: UnknownKind::Undefined,
                    },
                    ty: bool_ty,
                    span: self.span(binary.span.start, binary.span.end),
                });
                return Ok(Some(self.typeof_comparison_result(
                    binary.operator,
                    check,
                    binary.span,
                    body,
                )));
            }
            // A statically *erased* operand has no known `typeof` answer, so the
            // presence question has to survive to runtime. `type_matches_typeof`
            // has no `Unknown` arm and answers `false` for it, which would fold
            // `typeof <erased> !== 'undefined'` to the constant `true` — the
            // exact "only fold when the type pins a single spelling" rule that
            // `typeof_expression` already documents. Emit the runtime tag test
            // instead for every type whose runtime tag is not pinned: `unknown`,
            // a union (whose arms disagree unless *all* of them match, which the
            // static answer below already handles), and an unconstrained type
            // parameter.
            if self.typeof_answer_is_dynamic(value_ty) {
                let check = body.push_expr(Expr {
                    kind: ExprKind::UnknownIs {
                        value,
                        kind: UnknownKind::Undefined,
                    },
                    ty: bool_ty,
                    span: self.span(binary.span.start, binary.span.end),
                });
                return Ok(Some(self.typeof_comparison_result(
                    binary.operator,
                    check,
                    binary.span,
                    body,
                )));
            }
            let matches_kind = self.type_matches_typeof(value_ty, "undefined");
            let result = if matches!(
                binary.operator,
                BinaryOperator::StrictInequality | BinaryOperator::Inequality
            ) {
                !matches_kind
            } else {
                matches_kind
            };
            let answer = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Bool(result)),
                ty: bool_ty,
                span: self.span(binary.span.start, binary.span.end),
            });
            let folded = Self::after_named_operand(value, &unary.argument, answer, body);
            Self::note_typeof_comparison(folded, value, binary, body);
            return Ok(Some(folded));
        }
        let expected = js_str_text(kind_lit.value);
        let Some(kind) = unknown_kind_from_typeof(&expected) else {
            return Err(SmeltError::unsupported(
                self.span(kind_lit.span.start, kind_lit.span.end),
                format!("typeof narrowing kind `{expected}` is not supported yet"),
            ));
        };
        let value = self.expression(&unary.argument, body)?;
        // The test asks what the place holds now, whatever one before it found.
        let value = body.unnarrowed(value);
        self.keyed_read_as_lookup(value, body);
        self.unset_read_as_optional(value, body);
        let value = self.inspected_value(body, value);
        let value_ty = Self::expr_ty(body, value);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        // A `null` (or a `T | null` holding it) is an `"object"`: the absent
        // case matches exactly that kind.
        if expected == "object"
            && self.checker_absent_is_null(body, value, argument_span.start, argument_span.end)
        {
            let span = self.span(binary.span.start, binary.span.end);
            let check = match self.ctx.krate.types.get(value_ty).cloned() {
                Some(Type::None(_)) => Some(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Bool(true)),
                    ty: bool_ty,
                    span,
                })),
                Some(Type::Optional(inner, _)) => {
                    let absent = body.push_expr(Expr {
                        kind: ExprKind::UnknownIs {
                            value,
                            kind: UnknownKind::Null,
                        },
                        ty: bool_ty,
                        span,
                    });
                    Some(match self.static_typeof_match(inner, &expected) {
                        Some(true) => body.push_expr(Expr {
                            kind: ExprKind::Literal(Literal::Bool(true)),
                            ty: bool_ty,
                            span,
                        }),
                        Some(false) => absent,
                        None => {
                            let present = body.push_expr(Expr {
                                kind: ExprKind::UnknownIs { value, kind },
                                ty: bool_ty,
                                span,
                            });
                            body.push_expr(Expr {
                                kind: ExprKind::BinOp {
                                    op: BinOp::Or,
                                    lhs: absent,
                                    rhs: present,
                                },
                                ty: bool_ty,
                                span,
                            })
                        }
                    })
                }
                _ => None,
            };
            if let Some(check) = check {
                return Ok(Some(self.typeof_comparison_result(
                    binary.operator,
                    check,
                    binary.span,
                    body,
                )));
            }
        }
        if let Some(matches_kind) = self.static_typeof_match(value_ty, &expected) {
            let result = if matches!(
                binary.operator,
                BinaryOperator::StrictInequality | BinaryOperator::Inequality
            ) {
                !matches_kind
            } else {
                matches_kind
            };
            let answer = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Bool(result)),
                ty: bool_ty,
                span: self.span(binary.span.start, binary.span.end),
            });
            let folded = Self::after_named_operand(value, &unary.argument, answer, body);
            Self::note_typeof_comparison(folded, value, binary, body);
            return Ok(Some(folded));
        }
        let check = body.push_expr(Expr {
            kind: ExprKind::UnknownIs { value, kind },
            ty: bool_ty,
            span: self.span(binary.span.start, binary.span.end),
        });
        Ok(Some(self.typeof_comparison_result(
            binary.operator,
            check,
            binary.span,
            body,
        )))
    }

    /// Fold a `typeof <global-alias> ===/!== "<kind>"` feature probe to a literal.
    ///
    /// In the non-DOM Node-compatible profile every recognized global alias
    /// (`globalThis`, `global`, `self`) is a present object, so existence probes
    /// such as `typeof globalThis !== "undefined"` and `typeof globalThis ===
    /// "object"` have a known answer and never observe the global object's
    /// identity. The probe is matched in either operand order. Anything that is
    /// not a recognized existence probe returns `None` so it falls through to the
    /// ordinary `typeof` comparison handling (which keeps honest blockers for
    /// real dynamic global usage).
    pub(super) fn global_typeof_probe(
        &mut self,
        binary: &oxc::ast::ast::BinaryExpression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let is_equality = !matches!(
            binary.operator,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality
        );
        // Accept `typeof g <op> "kind"` and the mirrored `"kind" <op> typeof g`.
        let (typeof_side, literal_side) = (&binary.left, &binary.right);
        let probe = ambient_globals::typeof_identifier_name(typeof_side)
            .map(|name| (name, literal_side))
            .or_else(|| {
                ambient_globals::typeof_identifier_name(&binary.right)
                    .map(|name| (name, &binary.left))
            });
        let (operand_name, literal) = probe?;
        let Expression::StringLiteral(kind_lit) = literal else {
            return None;
        };
        let operand_is_global_alias = self.is_ambient_global_alias(operand_name);
        let value = ambient_globals::global_typeof_probe_value(
            operand_is_global_alias,
            &js_str_text(kind_lit.value),
            is_equality,
        )?;
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        Some(body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Bool(value)),
            ty: bool_ty,
            span: self.span(binary.span.start, binary.span.end),
        }))
    }

    /// Return whether the `typeof` answer for a type is decided only at runtime.
    ///
    /// A type pins its runtime tag when every value it can hold answers the same
    /// `typeof`. `unknown` pins nothing; an unconstrained type parameter pins
    /// nothing; a union pins its answer only when its arms agree. Anything else
    /// (a concrete primitive, list, class, `Optional`) has a static answer, so
    /// the caller may keep folding the comparison to a literal.
    ///
    /// Used by [`Self::unknown_typeof_comparison`] so an erased operand emits a
    /// runtime tag test instead of a fabricated constant.
    pub(super) fn typeof_answer_is_dynamic(&self, ty: smelt_hir::TypeId) -> bool {
        let resolved = self.type_param_constraint_or_self(ty);
        match self.ctx.krate.types.get(resolved) {
            // An unconstrained type parameter resolves to itself here.
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_)) => true,
            Some(Type::Optional(..)) => self.static_typeof_match(resolved, "undefined").is_none(),
            Some(Type::Union(items)) => {
                let items = items.clone();
                let mut agrees = None;
                for item in items {
                    if self.typeof_answer_is_dynamic(item) {
                        return true;
                    }
                    let matches_kind = self.type_matches_typeof(item, "undefined");
                    if *agrees.get_or_insert(matches_kind) != matches_kind {
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// Return whether a name resolves to the ambient global object in this module.
    ///
    /// A base alias spelling (`globalThis` / `global` / `self`) only counts when it
    /// is *not* shadowed by a module-local binding — an import, declared item,
    /// module global, or local variable. es-toolkit, for example, imports its own
    /// `globalThis` shim (`import { globalThis } from "../_internal/globalThis"`);
    /// that imported binding is an ordinary value, not the ambient global, so it
    /// must not be normalized or erased. A name explicitly recorded as a
    /// `const g = globalThis;` alias always counts.
    pub(super) fn is_ambient_global_alias(&self, name: &str) -> bool {
        if self.imports.is_global_object_alias(name) {
            return true;
        }
        if !ambient_globals::is_global_alias_name(name) {
            return false;
        }
        // Shadowed by a local binding/import/item -> not the ambient global.
        !(self.scope.is_bound(name)
            || self.imports.is_imported_binding(name)
            || self.items.contains_key(name)
            || self.module_globals.contains_key(name)
            || self.consts.has_literal(name)
            || self.consts.has_object(name))
    }

    /// Return whether an expression refers to the ambient global object.
    ///
    /// This is true for a non-shadowed base global alias and for a local
    /// identifier recorded as a global-object alias by `const g = globalThis;`.
    /// Any other expression — including a member access or computed access on the
    /// global object — is rejected, so callers never mistake a deeper path for the
    /// global object itself.
    pub(super) fn expr_is_global_alias(&self, expression: &Expression<'_>) -> bool {
        match expression {
            Expression::Identifier(identifier) => {
                self.is_ambient_global_alias(identifier.name.as_str())
            }
            _ => false,
        }
    }

    /// Return true when a `typeof <operand>` operand names an ambient global the
    /// default profile models as absent.
    ///
    /// Recognizes both the bare spelling (`typeof Buffer`) and the global-alias
    /// member spelling (`typeof globalThis.Buffer`, `typeof global.Buffer`),
    /// since es-toolkit reaches `Buffer` through `globalThis`. Only a static,
    /// non-optional member off a recognized global alias counts; any other shape
    /// falls through to ordinary lowering.
    pub(super) fn typeof_operand_is_absent_global(&self, operand: &Expression<'_>) -> bool {
        match operand {
            Expression::Identifier(identifier) => self
                .host_global_named(identifier.name.as_str())
                .is_some_and(|host| Self::is_absent_ambient_global(host.name())),
            Expression::StaticMemberExpression(member) if !member.optional => {
                self.expr_is_global_alias(&member.object)
                    && Self::is_absent_ambient_global(member.property.name.as_str())
            }
            _ => false,
        }
    }

    /// Return true for ambient globals the default deterministic profile treats
    /// as absent (no runtime support, no modeled value).
    ///
    /// No ambient global is modeled as absent today (`Buffer` is a modeled host
    /// object, reported *present* through `is_known_defined_global_constructor`).
    /// The empty set is a deliberate seam: a genuinely unsupported ambient global
    /// can be added here to fold its `typeof` existence guards to the absent answer.
    pub(super) fn is_absent_ambient_global(name: &str) -> bool {
        // Derived from the profile registry rather than a hand-kept list here, so
        // "which globals are absent" cannot drift between the `"X" in globalThis`
        // answer and the `typeof X` answer. The global-object ALIASES are
        // excluded: `self` is absent as a *member* of the global object in this
        // profile but is still a usable alias spelling for the global object
        // itself, and `global_typeof_probe` answers those first.
        !ambient_globals::is_global_alias_name(name)
            && smelt_stdlib::global_member_presence(name) == smelt_stdlib::GlobalPresence::Absent
    }

    /// Constant truth value of a guard expression, computed WITHOUT lowering it.
    ///
    /// Recognizes `typeof <absent-global> ===/!== "undefined"`, the one guard
    /// shape whose fold is what makes the *other* operand of a `&&` unlowerable:
    /// the profile deliberately provides no `window` binding, so
    /// `typeof window !== 'undefined' && window?.document != null` can only be
    /// lowered if the dead right operand is never visited. Answering purely from
    /// the AST is what lets [`Self::logical_expression`] short-circuit before any
    /// of the value-shape helpers lower the right operand.
    pub(super) fn static_guard_value(&self, expression: &Expression<'_>) -> Option<bool> {
        let Expression::BinaryExpression(binary) = peel(expression, Wrappers::Parens) else {
            return None;
        };
        if !matches!(
            binary.operator,
            BinaryOperator::StrictEquality
                | BinaryOperator::StrictInequality
                | BinaryOperator::Equality
                | BinaryOperator::Inequality
        ) {
            return None;
        }
        let Expression::UnaryExpression(unary) = &binary.left else {
            return None;
        };
        if unary.operator != UnaryOperator::Typeof {
            return None;
        }
        let Expression::StringLiteral(kind_lit) = &binary.right else {
            return None;
        };
        if kind_lit.value != "undefined" || !self.typeof_operand_is_absent_global(&unary.argument) {
            return None;
        }
        // The operand is absent, so `typeof X === "undefined"` is `true` and
        // `!==` is `false`.
        Some(!matches!(
            binary.operator,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality
        ))
    }

    /// Return a static array-identity answer when the operand's type settles it.
    ///
    /// `Array.isArray(x)` and `x instanceof Array` ask the SAME question, so both
    /// route through this one rule: fold only when the static type genuinely
    /// settles the answer, and otherwise emit the runtime probe
    /// (`UnknownIs { Array }`), which the emitter renders against a
    /// `SmeltUnknown` tag, a concrete `SmeltUnion` variant, or an `Option`
    /// payload as appropriate.
    ///
    /// - A list/tuple *is* an array — `Some(true)`.
    /// - A fully erased operand (`unknown`, an unconstrained type parameter)
    ///   carries the answer only at runtime — `None`.
    /// - A union settles the question only when every arm agrees; a union with an
    ///   array arm (e.g. `string | string[]`) is exactly the case where the test
    ///   is a real runtime question.
    /// - An optional adds `undefined`, which is never an array, so it can only
    ///   settle the question in the negative; `T[] | undefined` still needs the
    ///   probe. This is the case that folded `isArray(value?: any)` — the
    ///   `Option<SmeltUnknown>` parameter of es-toolkit's `isArray` — to a
    ///   constant `false`, killing the array branch of `toCamelCaseKeys` and
    ///   `toSnakeCaseKeys`.
    /// - Any other concrete type carries no array identity — `Some(false)`.
    pub(super) fn static_array_match(&self, ty: smelt_hir::TypeId) -> Option<bool> {
        let resolved_ty = self.type_param_constraint_or_self(ty);
        match self.ctx.krate.types.get(resolved_ty).cloned() {
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_)) => None,
            Some(Type::List(_) | Type::Tuple(_)) => Some(true),
            Some(Type::Union(items)) => {
                let mut matches = items
                    .into_iter()
                    .map(|item| self.static_array_match(item))
                    .collect::<Option<Vec<_>>>()?
                    .into_iter();
                let first = matches.next()?;
                matches.all(|item| item == first).then_some(first)
            }
            Some(Type::Optional(inner, _)) => match self.static_array_match(inner) {
                Some(false) => Some(false),
                _ => None,
            },
            Some(_) => Some(false),
            None => None,
        }
    }

    /// Return a static `typeof` comparison result when all runtime variants agree.
    pub(super) fn static_typeof_match(
        &self,
        ty: smelt_hir::TypeId,
        expected: &str,
    ) -> Option<bool> {
        let resolved_ty = self.type_param_constraint_or_self(ty);
        match self.ctx.krate.types.get(resolved_ty).cloned() {
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_) | Type::Future(_)) => {
                None
            }
            Some(Type::Union(items)) => {
                let mut matches = items
                    .into_iter()
                    .map(|item| self.static_typeof_match(item, expected))
                    .collect::<Option<Vec<_>>>()?
                    .into_iter();
                let first = matches.next()?;
                matches.all(|item| item == first).then_some(first)
            }
            // `typeof null` is `"object"`.
            Some(Type::Optional(inner, absence)) => {
                let present = self.static_typeof_match(inner, expected)?;
                let absent = expected == absence.typeof_name();
                (present == absent).then_some(present)
            }
            // The absent value itself: callers decide an absent case the
            // checker types as `null` first (`lowering::null_absent`), so here
            // it is `undefined`, as in the `Optional` arm above.
            // `type_matches_typeof` answers "may be" (`object` or `undefined`),
            // which is not a fold.
            Some(Type::None(_)) => Some(expected == "undefined"),
            Some(_) if self.type_is_global_function(resolved_ty) => Some(expected == "function"),
            // An object or a class, which is a function: the value says which.
            Some(_)
                if matches!(expected, "object" | "function")
                    && self.may_be_a_class(resolved_ty) =>
            {
                None
            }
            Some(_) => Some(self.type_matches_typeof(resolved_ty, expected)),
            None => None,
        }
    }

    /// Return the JavaScript `typeof` string represented by a lowered type.
    ///
    /// Concrete types answer through the shared map, [`Type::runtime_kind`].
    /// `None` is `"undefined"`. An optional is not folded: absent it is
    /// `"undefined"`, present it is its value's. A future is not folded either
    /// (`static_typeof_match` declines it too), nor an interface a class can be seen
    /// through. All stay a runtime `typeof`.
    pub(super) fn typeof_type_name(&self, ty: smelt_hir::TypeId) -> Option<&'static str> {
        // A statics frame is the class value of a per-evaluation class
        // (`decls::evaluation_statics`), and a class is a function.
        if self.statics_frame_owner(ty).is_some() {
            return Some("function");
        }
        // A host constructor held as a value (`Int8Array` in an array of
        // constructors) is a function too, not an instance of a class.
        if let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty)
            && self.ctx.krate.symbols.get(*name) == Some(smelt_stdlib::HOST_CONSTRUCTOR_CLASS_NAME)
        {
            return Some("function");
        }
        if self.type_is_global_function(ty) {
            return Some("function");
        }
        if self.may_be_a_class(ty) {
            return None;
        }
        match self.ctx.krate.types.get(ty) {
            Some(Type::None(_)) => Some("undefined"),
            Some(Type::Optional(..) | Type::Future(_)) | None => None,
            Some(concrete) => concrete.runtime_kind().map(UnknownKind::typeof_name),
        }
    }

    /// Lower `value === null` checks for TypeScript `unknown` values.
    pub(super) fn unknown_null_comparison(
        &mut self,
        binary: &oxc::ast::ast::BinaryExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !matches!(
            binary.operator,
            BinaryOperator::StrictEquality
                | BinaryOperator::StrictInequality
                | BinaryOperator::Equality
                | BinaryOperator::Inequality
        ) {
            return Ok(None);
        }
        let Some((value_expr, nullish_expr)) =
            Self::nullish_comparison_parts(&binary.left, &binary.right)
        else {
            return Ok(None);
        };
        let is_undefined_comparison = Self::is_undefined_expression(nullish_expr);
        let is_strict = matches!(
            binary.operator,
            BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
        );
        let compared = self.expression(value_expr, body)?;
        // The test asks what the place holds now, whatever a test found there.
        let value = body.unnarrowed(compared);
        let Some(value_expression) = body.expr_at(value) else {
            return Ok(None);
        };
        let value = match &value_expression.kind {
            ExprKind::UnknownCast { value: erased, .. }
                if body.expr_at(*erased)
                    .is_some_and(|erased_expr| matches!(erased_expr.kind, ExprKind::Local(local)
                        if self.ctx.krate.types.get(Self::local_ty(body, local)) == Some(&Type::Unknown))) =>
            {
                *erased
            }
            _ => self.inspected_value(body, value),
        };
        let asked = smelt_hir::TypedAnswer::new(
            value,
            match (is_strict, is_undefined_comparison) {
                (false, _) => smelt_hir::ValueQuestion::IsNullish,
                (true, true) => smelt_hir::ValueQuestion::Is(UnknownKind::Undefined),
                (true, false) => smelt_hir::ValueQuestion::Is(UnknownKind::Null),
            },
        )
        .negated_if(matches!(
            binary.operator,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality
        ));
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        // An optional whose type admits only `null` is never `undefined`, so a
        // strict test against `undefined` is decided by the type, as it is in
        // JavaScript; the storage cannot tell the two apart
        // (`lowering::null_absent`).
        if is_strict
            && is_undefined_comparison
            && matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, value)),
                Some(Type::Optional(..))
            )
            && self.checker_absent_is_null(
                body,
                value,
                value_expr.span().start,
                value_expr.span().end,
            )
        {
            let answer = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Bool(
                    binary.operator == BinaryOperator::StrictInequality,
                )),
                ty: bool_ty,
                span: self.span(binary.span.start, binary.span.end),
            });
            body.note_typed_answer(answer, asked);
            return Ok(Some(answer));
        }
        // A missing entry of a record whose values are never `null` is
        // `undefined`, which is never `=== null`, and so is a member an
        // asserted literal left out; the storage's one absent case cannot tell
        // the two apart. (A `T | null` value has two, and a value of a type
        // parameter or an erased one can itself be `null`.)
        let (present, undefined, null) = smelt_hir::type_normalize::peel_optional(
            &self.ctx.krate.types,
            Self::expr_ty(body, value),
        );
        if is_strict
            && !is_undefined_comparison
            && undefined
            && !null
            && !self.may_hold_null(present)
            && (self.record_read_may_miss(body, value)
                || self.lacks_a_declared_property(body, value))
        {
            let answer = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Bool(
                    binary.operator == BinaryOperator::StrictInequality,
                )),
                ty: bool_ty,
                span: self.span(binary.span.start, binary.span.end),
            });
            body.note_typed_answer(answer, asked);
            return Ok(Some(answer));
        }
        if self.ctx.krate.types.get(Self::expr_ty(body, value)) != Some(&Type::Unknown) {
            let none = body.push_expr(Expr {
                kind: ExprKind::Literal(if is_undefined_comparison {
                    Literal::Undefined
                } else {
                    Literal::None
                }),
                ty: self.ctx.krate.types.intern(Type::UNDEFINED),
                span: self.span(binary.span.start, binary.span.end),
            });
            let op = match binary.operator {
                BinaryOperator::StrictEquality => BinOp::JsStrictEq,
                BinaryOperator::StrictInequality => BinOp::JsStrictNotEq,
                BinaryOperator::Equality => BinOp::Eq,
                BinaryOperator::Inequality => BinOp::NotEq,
                _ => {
                    return Err(SmeltError::unsupported(
                        self.span(binary.span.start, binary.span.end),
                        "nullish comparison operator is not supported",
                    ));
                }
            };
            let answer = self.absence_test(op, value, none, binary.span, body);
            body.note_typed_answer(answer, asked);
            return Ok(Some(answer));
        }
        let check = if is_strict {
            body.push_expr(Expr {
                kind: ExprKind::UnknownIs {
                    value,
                    kind: if is_undefined_comparison {
                        UnknownKind::Undefined
                    } else {
                        UnknownKind::Null
                    },
                },
                ty: bool_ty,
                span: self.span(binary.span.start, binary.span.end),
            })
        } else {
            let null_check = body.push_expr(Expr {
                kind: ExprKind::UnknownIs {
                    value,
                    kind: UnknownKind::Null,
                },
                ty: bool_ty,
                span: self.span(binary.span.start, binary.span.end),
            });
            let undefined_check = body.push_expr(Expr {
                kind: ExprKind::UnknownIs {
                    value,
                    kind: UnknownKind::Undefined,
                },
                ty: bool_ty,
                span: self.span(binary.span.start, binary.span.end),
            });
            body.push_expr(Expr {
                kind: ExprKind::BinOp {
                    op: BinOp::Or,
                    lhs: null_check,
                    rhs: undefined_check,
                },
                ty: bool_ty,
                span: self.span(binary.span.start, binary.span.end),
            })
        };
        let negated = matches!(
            binary.operator,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality
        );
        if negated {
            return Ok(Some(self.unary_bool_expr(
                UnaryOp::Not,
                check,
                binary.span,
                body,
            )));
        }
        Ok(Some(check))
    }

    /// `value op absent`, where `absent` is the literal `null` or `undefined`.
    ///
    /// The literal keeps its own type: converted to the type of `value`, as an
    /// assertion converts what it expects ([`Self::comparison_expr`]), it would
    /// be a value to compare with, and `null == undefined` would be `false`.
    pub(in crate::lowering) fn absence_test(
        &mut self,
        op: BinOp,
        value: smelt_hir::ExprId,
        absent: smelt_hir::ExprId,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = self.ctx.krate.types.intern(Type::Bool);
        body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op,
                lhs: value,
                rhs: absent,
            },
            ty,
            span: self.span(span.start, span.end),
        })
    }

    /// Return the compared value and singleton for `value == null/undefined`.
    pub(super) fn nullish_comparison_parts<'a>(
        left: &'a Expression<'a>,
        right: &'a Expression<'a>,
    ) -> Option<(&'a Expression<'a>, &'a Expression<'a>)> {
        if Self::is_nullish_expression(left) {
            Some((right, left))
        } else if Self::is_nullish_expression(right) {
            Some((left, right))
        } else {
            None
        }
    }

    /// Return whether an expression is JavaScript `null` or `undefined`.
    pub(super) fn is_nullish_expression(expression: &Expression<'_>) -> bool {
        matches!(expression, Expression::NullLiteral(_))
            || Self::is_undefined_expression(expression)
    }

    /// Return whether an expression is the JavaScript `undefined` identifier.
    pub(super) fn is_undefined_expression(expression: &Expression<'_>) -> bool {
        matches!(expression, Expression::Identifier(identifier) if identifier.name == "undefined")
    }

    /// The absent value an assertion's operand is, under any further assertions:
    /// the literal `null` or `undefined`.
    pub(super) fn asserted_absence(expression: &Expression<'_>) -> Option<Absence> {
        match expression.without_parentheses() {
            Expression::TSAsExpression(inner) => Self::asserted_absence(&inner.expression),
            Expression::TSTypeAssertion(inner) => Self::asserted_absence(&inner.expression),
            Expression::NullLiteral(_) => Some(Absence::Null),
            Expression::Identifier(identifier) if identifier.name == "undefined" => {
                Some(Absence::Undefined)
            }
            _ => None,
        }
    }

    /// Whether `annotation` spells `(keyof X)[]`.
    fn is_keyof_array_annotation(annotation: &TSType<'_>) -> bool {
        let TSType::TSArrayType(array) = annotation else {
            return false;
        };
        let mut element = &array.element_type;
        while let TSType::TSParenthesizedType(inner) = element {
            element = &inner.type_annotation;
        }
        matches!(element, TSType::TSTypeOperatorType(operator)
            if operator.operator == oxc::ast::ast::TSTypeOperatorOperator::Keyof)
    }

    /// What a package function returns at `span` as a list it may not be
    /// (`crate::untyped_places`): the list it is, and a throw for anything else.
    fn unproved_list(
        &mut self,
        returned: &Expression<'_>,
        declared: smelt_hir::TypeId,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let is_unproved = (self.ctx.rewrites(&self.path).untyped)
            .is_some_and(|places| places.contains(&(span.start, span.end)));
        if !is_unproved || !matches!(self.ctx.krate.types.get(declared), Some(Type::List(_))) {
            return Ok(None);
        }
        let value = self.expression(returned, body)?;
        if self.ctx.krate.types.get(Self::expr_ty(body, value)) != Some(&Type::Unknown) {
            return Ok(Some(value));
        }
        let span = self.span(span.start, span.end);
        let value = body.push_expr(Expr {
            kind: ExprKind::RequireList { value },
            ty: Self::expr_ty(body, value),
            span,
        });
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value,
                target: declared,
            },
            ty: declared,
            span,
        })))
    }

    /// Lower TypeScript type assertions against `unknown` as checked extractions.
    ///
    /// `slot` is the type of the place the value fills. An assertion changes no
    /// value, so where the slot is the asserted type with room for an absent
    /// value, the assertion takes the slot's type and an absent value gets
    /// there (`part(json as Part)` with a `null` in `json`).
    pub(super) fn type_assertion_expression(
        &mut self,
        expression: &Expression<'_>,
        annotation: &TSType<'_>,
        span: oxc::span::Span,
        slot: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.fn_ctx.preserve_receiver && matches!(expression, Expression::ThisExpression(_)) {
            return self.expression(expression, body);
        }
        if Self::is_const_type_assertion(annotation) {
            return self.expression_with_hint(expression, body, slot);
        }
        if self.is_bun_int32_annotation(annotation) {
            let value = self.expression(expression, body)?;
            return Ok(self.int32_assertion_expression(value, span, body));
        }
        // `Reflect.ownKeys(o) as (keyof T)[]`: the keys may be symbols, and an
        // assertion cannot make them strings at run time. `keyof T` lowers to
        // `string`, so the list keeps the element type the projection gave it.
        if Self::is_keyof_array_annotation(annotation) {
            let mark = self.speculation_mark(body);
            let value = self.expression(expression, body)?;
            if let Some(Type::List(element)) = self.ctx.krate.types.get(Self::expr_ty(body, value))
                && matches!(self.ctx.krate.types.get(*element), Some(Type::Unknown))
            {
                return Ok(value);
            }
            self.roll_back_to(mark, body);
        }
        let asserted = self.ts_type_to_hir(annotation)?;
        if self.concrete_type_requires_never_value(asserted) {
            // TypeScript assertions are erased at runtime. An assertion such
            // as `null as unknown as never` does not construct an impossible
            // value; it evaluates the original `null`. Keep the operand's real
            // shape instead of forcing an uninhabited Rust destination. Actual
            // declarations/containers whose storage type requires `never`
            // remain rejected by their declaration and literal checks.
            return self.expression(expression, body);
        }
        // A literal without a property the type requires is no such record yet
        // (`lowering::assertion_views`): it stays the object it is, and the
        // slot it fills decides whether it needs the missing property.
        if self.is_incomplete_literal(expression, asserted) {
            return self.expression(peel(expression, Wrappers::Casts), body);
        }
        let asserted = slot
            .filter(|slot| {
                smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, *slot).0 == asserted
            })
            .unwrap_or(asserted);
        // `null as unknown as Options` is still `null` at runtime, and a record
        // struct cannot hold it: the value keeps its absence as `Option`, and a
        // use of it as an object throws.
        if let Some(absence) = Self::asserted_absence(expression)
            && matches!(
                self.ctx.krate.types.get(asserted),
                Some(Type::Class { .. } | Type::Dict(..))
            )
        {
            let ty = self
                .ctx
                .krate
                .types
                .intern(Type::Optional(asserted, absence));
            let absent = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::None),
                ty,
                span: self.span(span.start, span.end),
            });
            self.note_asserted_present(absent, body);
            return Ok(absent);
        }
        let target = asserted;
        if let Some(list) = self.unproved_list(expression, target, span, body)? {
            return Ok(list);
        }
        if let Some(parsed) = self.json_parse_call_with_target(expression, target, span, body)? {
            return Ok(parsed);
        }
        // `[error, undefined] as R extends Promise<any> ? Promise<..> : ..`: in
        // the body of an instance the type is one of the two, and an array is
        // no promise. What the function returns keeps both
        // (`decls/overload_bodies.rs`).
        if self.lowered == crate::lowering::decls::overload_bodies::LoweredBody::Instance
            && let Expression::ArrayExpression(_) = peel(expression, Wrappers::Parens)
            && matches!(self.ctx.krate.types.get(target), Some(Type::Future(_)))
            && let Some(awaited) = self.awaited_tuple(target)
        {
            return self.expression_with_hint(expression, body, Some(awaited));
        }
        // A call asserted to `target` instantiates its callee's unbound type
        // parameters from it (see `bind_from_asserted_return`).
        let operand = peel(expression, Wrappers::Parens);
        let previous = std::mem::replace(
            &mut self.asserted_call_return,
            match operand {
                Expression::CallExpression(call) => Some((call.span, target)),
                _ => None,
            },
        );
        let value = self.expression_with_hint(expression, body, Some(target));
        self.asserted_call_return = previous;
        let value = value?;
        self.note_asserted_read(value, body);
        if Self::expr_ty(body, value) == target {
            return Ok(value);
        }
        let value = self.value_behind_unknown(value, target, body);
        if Self::expr_ty(body, value) == target {
            return Ok(value);
        }
        if self.ctx.krate.types.get(Self::expr_ty(body, value)) == Some(&Type::Unknown)
            && target != Self::expr_ty(body, value)
        {
            let at = self.span(span.start, span.end);
            // A `T` holds the value as it is: there is no conversion to leave out.
            if matches!(
                self.ctx.krate.types.get(target),
                Some(Type::TypeParam { .. })
            ) {
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::UnknownCast { value, target },
                    ty: target,
                    span: at,
                }));
            }
            return Ok(body.push_written_cast(value, target, at));
        }
        // An assertion cannot turn a symbol into another kind of value:
        // `Symbol.isConcatSpreadable as keyof object` is still the symbol at
        // runtime (TypeScript lets `keyof` stand for `string | number |
        // symbol`, which Smelt lowers to `string`). A target that has no
        // place for a symbol keeps the symbol; every consumer converts it to
        // the slot it fills (a key through `ToPropertyKey`).
        if matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, value)),
            Some(Type::Symbol)
        ) && matches!(
            self.ctx.krate.types.get(target),
            Some(Type::String | Type::Float | Type::Int | Type::Bool | Type::BigInt)
        ) {
            return Ok(value);
        }
        // A TypeScript tuple assertion applied to a list-typed value
        // (`xs.filter(...) as [T]`) is type-level only: at runtime the value is
        // still a JS array. Smelt lowers tuples to Rust tuples and lists to the
        // identity-bearing `SmeltList`, which are incompatible representations,
        // so materializing the tuple would repackage the whole list into a
        // 1-tuple that does not satisfy a `SmeltList` callee. Preserve the list
        // value and its type; the tuple spelling is erased.
        if matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, value)),
            Some(Type::List(_))
        ) && (matches!(self.ctx.krate.types.get(target), Some(Type::Tuple(_)))
            || self.annotates_tuple(annotation.span()))
        {
            return Ok(value);
        }
        // The mirror: a tuple asserted to a list type (a tuple rest parameter
        // spread through `args as Parameters<F>`, see `lowering::tuple_rest`)
        // is still the same fixed-width array, and keeping the tuple keeps
        // every element's own type.
        if matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, value)),
            Some(Type::Tuple(_))
        ) && matches!(self.ctx.krate.types.get(target), Some(Type::List(_)))
        {
            return Ok(value);
        }
        // An assertion is erased at runtime, so it cannot make an ABSENT value
        // present: `(record[k] || record.fallback) as Entry` still evaluates to
        // `undefined` when neither key exists, and the source then tests it
        // (`if (entry)`). When the operand is statically `Optional<U>` and the
        // asserted type admits no nullish value, the result keeps the
        // optionality (`Optional<target>`). Dropping it would make the
        // follow-up truthiness test provably true and fold it away. Scoped to
        // OBJECT targets — the only ones whose truthiness folds — over a
        // payload that is not itself erased: `key as string` on an
        // `unknown | undefined` is the checked extraction of the erased value,
        // not a presence-preserving assertion.
        // The optionality kept is the operand's own: the absences its
        // optional layers admit (`T | null | undefined` stays both).
        let value_ty = Self::expr_ty(body, value);
        let tested = self.keeps_tested_absence(self.span(span.start, span.end), target);
        let drops_absence = matches!(
            self.ctx.krate.types.get(value_ty),
            Some(Type::Optional(inner, _)) if !self.type_contains_unknown(*inner)
        ) && !self.is_nullishable_type(target);
        let target = if matches!(
            self.ctx.krate.types.get(value_ty),
            Some(Type::Optional(inner, _)) if !self.type_contains_unknown(*inner)
        ) && !self.is_nullishable_type(target)
            && (self.type_is_always_truthy_object_surface(target)
                || self.record_read_may_miss(body, value)
                || tested)
        {
            let (_, undefined, null) =
                smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, value_ty);
            smelt_hir::type_normalize::rebuild_optional(
                &mut self.ctx.krate.types,
                target,
                undefined,
                null,
            )
        } else {
            target
        };
        let assertion = if value_ty == target {
            value
        } else {
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value },
                ty: target,
                span: self.span(span.start, span.end),
            })
        };
        if drops_absence {
            self.note_asserted_present(assertion, body);
            self.require_asserted(assertion, body);
        }
        Ok(assertion)
    }

    /// What `value` asserts to `unknown`, where it is asserted on to a type that holds it:
    /// its own (`text as unknown as Pattern<V>`, where that is `string`), or, for a
    /// function, a callable object (`((x) => x) as unknown as Tagged`); `value` itself
    /// otherwise.
    ///
    /// Neither assertion exists at run time, so the value stays what it is, and the function
    /// becomes the object as it does under a single one: its members are assigned later.
    fn value_behind_unknown(
        &mut self,
        value: smelt_hir::ExprId,
        target: smelt_hir::TypeId,
        body: &Body,
    ) -> smelt_hir::ExprId {
        let Some(&ExprKind::TypeAssert { value: held }) =
            body.expr_at(value).map(|expr| &expr.kind)
        else {
            return value;
        };
        if self.ctx.krate.types.get(Self::expr_ty(body, value)) != Some(&Type::Unknown) {
            return value;
        }
        let held_ty = Self::expr_ty(body, held);
        let is_function = matches!(self.ctx.krate.types.get(held_ty), Some(Type::Function(_)));
        let is_object = matches!(self.ctx.krate.types.get(target), Some(Type::Class { .. }));
        if held_ty == target
            || is_function && is_object && self.function_type_of_callable(target).is_some()
        {
            held
        } else {
            value
        }
    }

    /// Return whether a TypeScript assertion is the runtime-erased `as const` form.
    pub(in crate::lowering) fn is_const_type_assertion(annotation: &TSType<'_>) -> bool {
        matches!(
            annotation,
            TSType::TSTypeReference(reference)
                if matches!(
                    &reference.type_name,
                    TSTypeName::IdentifierReference(name) if name.name == "const"
                )
        )
    }
}
