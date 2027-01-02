//! Static functions of the `Promise`, `Array`, `Reflect`, `Object`, `Symbol`,
//! `Number` and `String` namespaces read as values (`const resolve = Promise.resolve`,
//! `items.map(Array.of)`, `const has = Reflect.has`).
//!
//! JavaScript hands out the builtin function object itself, so a call through
//! the copy answers what the direct call answers. Each value here is a
//! synthesized closure whose body is the operation the direct call lowers to,
//! over the closure's parameters. The builtin is generic (`Promise.resolve<T>`,
//! `Array.from<T>`, `Reflect.has(target: object, ..)`) and a closure value has
//! one Rust signature for every call through it, so each parameter is the
//! tagged value at that runtime-narrowing boundary, as for the `JSON` values
//! (`json_static_function_member`): no static instantiation of the type
//! parameter exists at the read. The result is what the direct call answers
//! for an erased argument.
//!
//! Behavioral requirement: a call through the value answers what the direct
//! call with the same arguments answers, and the value reports Node's `name`
//! and `length` (`name_builtin_static_function_value`, applied by the caller).
//! Type preservation: the closure's parameter and result types are the ones
//! the direct call gives its arguments and result at an erased argument.

use crate::lowering::ModuleBuilder;
use oxc::ast::ast::Expression;
use smelt_hir::{
    AsyncOp, Body, DictProjectionOp, ErasureReason, Expr, ExprKind, FunctionType, IntegrityOp,
    ListWalk, Literal, LocalDecl, Param, Pattern, PrimitiveCastOp, PropertyLookup, RecordMerge,
    Span, Stmt, Type,
};

impl ModuleBuilder<'_> {
    /// The value of a static function of one of these namespaces read as a function
    /// (see the module docs), or `None` for any other member or a shadowed namespace.
    pub(in crate::lowering) fn builtin_static_function_value(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        outer_body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        let owner = [
            "Promise", "Array", "Reflect", "Object", "Symbol", "Number", "String",
        ]
        .into_iter()
        .find(|owner| self.names_host(object.name.as_str(), owner))?;
        let span = self.span(member.span.start, member.span.end);
        let erased = |this: &mut Self, detail: &str| {
            this.erase_at(ErasureReason::RuntimeNarrowing, span, detail)
        };
        match (owner, member.property.name.as_str()) {
            // `Promise.resolve(value?)`: a future settled with the value
            // after the microtask deferral the direct call's `Resolve` keeps.
            ("Promise", "resolve") => {
                let value_ty = erased(self, "Promise.resolve value");
                let future_ty = self.ctx.krate.types.intern(Type::Future(value_ty));
                Some(self.builtin_value_closure(
                    [("value", value_ty)],
                    (None, 0),
                    future_ty,
                    span,
                    outer_body,
                    |this, body, [first]| {
                        this.require_promise_receiver("PromiseResolve", span, body);
                        let duration = this.zero_duration(span, body);
                        body.push_expr(Expr {
                            kind: ExprKind::AsyncOp {
                                op: AsyncOp::Resolve,
                                args: vec![duration, first],
                            },
                            ty: future_ty,
                            span,
                        })
                    },
                ))
            }
            // `Promise.reject(reason?)`: a future rejected with the reason.
            ("Promise", "reject") => {
                let reason_ty = erased(self, "Promise.reject reason");
                let future_ty = self.ctx.krate.types.intern(Type::Future(reason_ty));
                Some(self.builtin_value_closure(
                    [("reason", reason_ty)],
                    (None, 0),
                    future_ty,
                    span,
                    outer_body,
                    |this, body, [first]| {
                        this.require_promise_receiver("PromiseReject", span, body);
                        let duration = this.zero_duration(span, body);
                        body.push_expr(Expr {
                            kind: ExprKind::AsyncOp {
                                op: AsyncOp::Reject,
                                args: vec![duration, first],
                            },
                            ty: future_ty,
                            span,
                        })
                    },
                ))
            }
            ("Promise", name @ ("all" | "allSettled" | "any" | "race")) => {
                Some(self.promise_combinator_value(name, span, outer_body))
            }
            // `Array.from(items)`: the items' elements copied into a new array,
            // read through their iterator as the direct call reads them.
            ("Array", "from") => {
                let items_ty = erased(self, "Array.from items");
                let item_ty = erased(self, "Array.from item");
                let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                Some(self.builtin_value_closure(
                    [("items", items_ty)],
                    (None, 1),
                    list_ty,
                    span,
                    outer_body,
                    |this, body, [first]| {
                        let source = this.iterated_value(first, span, body).unwrap_or(first);
                        let source_ty = Self::expr_ty(body, source);
                        if this.iterates_by_type(source_ty) {
                            this.array_from_elements(source, source_ty, false, span, body)
                        } else {
                            this.array_like_items(source, span, body)
                        }
                    },
                ))
            }
            // `Array.of(...items)`: the arguments themselves, as a new array.
            ("Array", "of") => {
                let item_ty = erased(self, "Array.of item");
                let list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
                Some(self.builtin_value_closure(
                    [("items", list_ty)],
                    (Some(0), 0),
                    list_ty,
                    span,
                    outer_body,
                    |_, _, [first]| first,
                ))
            }
            // `Reflect.has(target, key)`: the `in` operator, `key in target`,
            // along the prototype chain.
            ("Reflect", "has") => {
                let target_ty = erased(self, "Reflect.has target");
                let key_ty = erased(self, "Reflect.has key");
                let bool_ty = self.ctx.krate.types.intern(Type::Bool);
                Some(self.builtin_value_closure(
                    [("target", target_ty), ("propertyKey", key_ty)],
                    (None, 2),
                    bool_ty,
                    span,
                    outer_body,
                    |_, body, [target, key]| {
                        body.push_expr(Expr {
                            kind: ExprKind::DictContainsKey {
                                dict: target,
                                key,
                                lookup: PropertyLookup::PrototypeChain,
                            },
                            ty: bool_ty,
                            span,
                        })
                    },
                ))
            }
            // `Reflect.get(target, key)`: `target[key]`.
            ("Reflect", "get") => {
                let ty = erased(self, "Reflect.get operand");
                Some(self.builtin_value_closure(
                    [("target", ty), ("propertyKey", ty)],
                    (None, 2),
                    ty,
                    span,
                    outer_body,
                    |this, body, [target, key]| this.reflect_get((target, key, None), span, body),
                ))
            }
            // `Reflect.set(target, key, value)`: `target[key] = value`.
            ("Reflect", "set") => {
                let ty = erased(self, "Reflect.set operand");
                let bool_ty = self.ctx.krate.types.intern(Type::Bool);
                Some(self.builtin_value_closure(
                    [("target", ty), ("propertyKey", ty), ("value", ty)],
                    (None, 3),
                    bool_ty,
                    span,
                    outer_body,
                    |this, body, [target, key, value]| {
                        this.reflect_set((target, key, value, None), span, body)
                    },
                ))
            }
            // `Reflect.deleteProperty(target, key)`: `delete target[key]`.
            ("Reflect", "deleteProperty") => {
                let target_ty = erased(self, "Reflect.deleteProperty target");
                let key_ty = erased(self, "Reflect.deleteProperty key");
                let bool_ty = self.ctx.krate.types.intern(Type::Bool);
                Some(self.builtin_value_closure(
                    [("target", target_ty), ("propertyKey", key_ty)],
                    (None, 2),
                    bool_ty,
                    span,
                    outer_body,
                    |this, body, [target, key]| {
                        this.reflect_delete_property(target, key, span, body)
                    },
                ))
            }
            ("Reflect", "defineProperty") => {
                let target_ty = erased(self, "Reflect function value");
                let bool_ty = self.ctx.krate.types.intern(Type::Bool);
                Some(self.builtin_value_closure(
                    [
                        ("target", target_ty),
                        ("propertyKey", target_ty),
                        ("attributes", target_ty),
                    ],
                    (None, 3),
                    bool_ty,
                    span,
                    outer_body,
                    |this, body, defined| this.reflect_define(defined, span, body),
                ))
            }
            ("Reflect" | "Object", "getOwnPropertyDescriptor") => {
                let target_ty = erased(self, "Reflect function value");
                Some(self.builtin_value_closure(
                    [("target", target_ty), ("propertyKey", target_ty)],
                    (None, 2),
                    target_ty,
                    span,
                    outer_body,
                    |this, body, property| {
                        let found = this.property_descriptor(property, span, body);
                        Self::erase_to_unknown(found, target_ty, span, body)
                    },
                ))
            }
            ("Object", "getOwnPropertyDescriptors") => {
                let target_ty = erased(self, "Object function value");
                Some(self.builtin_value_closure(
                    [("o", target_ty)],
                    (None, 1),
                    target_ty,
                    span,
                    outer_body,
                    |this, body, [target]| this.property_descriptors(target, span, body),
                ))
            }
            ("Reflect", "ownKeys") => {
                Some(self.own_keys_function_value(DictProjectionOp::OwnKeys, span, outer_body))
            }
            ("Object", "getOwnPropertyNames") => {
                Some(self.own_keys_function_value(DictProjectionOp::OwnNames, span, outer_body))
            }
            ("Object", "getOwnPropertySymbols") => {
                Some(self.own_keys_function_value(DictProjectionOp::Symbols, span, outer_body))
            }
            ("Object", "defineProperties") => Some(self.define_properties_value(span, outer_body)),
            ("Object", "defineProperty") => Some(self.define_property_value(span, outer_body)),
            ("Object", "assign" | "create" | "getPrototypeOf" | "setPrototypeOf")
            | ("Reflect", "getPrototypeOf") => {
                self.object_link_function_value(member.property.name.as_str(), span, outer_body)
            }
            // `Object.freeze(o)` and the like: the level is set, or asked for,
            // as the direct call does (`object_integrity_call`).
            ("Object", name) => {
                let op = IntegrityOp::of_object_function(name)?;
                let value_ty = erased(self, "Object integrity function value");
                let bool_ty = self.ctx.krate.types.intern(Type::Bool);
                let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
                Some(self.builtin_value_closure(
                    [("o", value_ty)],
                    (None, 1),
                    if op.is_test() { bool_ty } else { value_ty },
                    span,
                    outer_body,
                    |_, body, [value]| {
                        let (kind, ty) = if op.is_test() {
                            (ExprKind::ObjectIntegrityTest { object: value, op }, bool_ty)
                        } else {
                            (ExprKind::ObjectIntegritySet { object: value, op }, none_ty)
                        };
                        let done = body.push_expr(Expr { kind, ty, span });
                        if op.is_test() {
                            return done;
                        }
                        body.push_stmt(Stmt::Expr(done));
                        value
                    },
                ))
            }
            // `Symbol.for(key)`: the registry symbol for the key, as the
            // direct call with a run-time key answers it. Both parameter and
            // result are typed: the builtin is not generic.
            ("Symbol", "for") => {
                let string_ty = self.ctx.krate.types.intern(Type::String);
                let symbol_ty = self.ctx.krate.types.intern(Type::Symbol);
                Some(self.builtin_value_closure(
                    [("key", string_ty)],
                    (None, 1),
                    symbol_ty,
                    span,
                    outer_body,
                    |_, body, [key]| {
                        body.push_expr(Expr {
                            kind: ExprKind::SymbolFor { key },
                            ty: symbol_ty,
                            span,
                        })
                    },
                ))
            }
            // `Symbol.keyFor(sym)`: the registry key, or `undefined`.
            ("Symbol", "keyFor") => {
                let symbol_ty = self.ctx.krate.types.intern(Type::Symbol);
                let string_ty = self.ctx.krate.types.intern(Type::String);
                let result_ty = self
                    .ctx
                    .krate
                    .types
                    .intern(Type::Optional(string_ty, smelt_hir::Absence::Undefined));
                Some(self.builtin_value_closure(
                    [("sym", symbol_ty)],
                    (None, 1),
                    result_ty,
                    span,
                    outer_body,
                    |this, body, [sym]| this.symbol_key_for_expr(sym, span, body),
                ))
            }
            // `Number.parseFloat` and `Number.parseInt` are the globals of the same name.
            ("Number", "parseFloat") => Some(self.builtin_string_cast_closure_expression(
                PrimitiveCastOp::ParseFloat,
                span,
                outer_body,
            )),
            ("Number", "parseInt") => Some(self.parse_int_value(span, outer_body)),
            // `String.fromCharCode(...codes)`, over the list its rest parameter collects.
            ("String", name) => {
                let op = match name {
                    "fromCharCode" => PrimitiveCastOp::FromCharCodes,
                    "fromCodePoint" => PrimitiveCastOp::FromCodePoints,
                    _ => return None,
                };
                let float_ty = self.ctx.krate.types.intern(Type::Float);
                let codes_ty = self.ctx.krate.types.intern(Type::List(float_ty));
                let string_ty = self.ctx.krate.types.intern(Type::String);
                Some(self.builtin_value_closure(
                    [("codes", codes_ty)],
                    (Some(0), 0),
                    string_ty,
                    span,
                    outer_body,
                    |_, body, [operand]| {
                        body.push_expr(Expr {
                            kind: ExprKind::PrimitiveCast { op, operand },
                            ty: string_ty,
                            span,
                        })
                    },
                ))
            }
            _ => None,
        }
    }

    /// `Promise.all(values)` and the like: the values read as a list of futures (a
    /// plain value is an already-settled one), combined as the direct call combines them.
    fn promise_combinator_value(
        &mut self,
        name: &str,
        span: Span,
        outer_body: &mut Body,
    ) -> smelt_hir::ExprId {
        let (op, answers_one) = match name {
            "race" => (AsyncOp::Race, true),
            "any" => (AsyncOp::Any, true),
            "allSettled" => (AsyncOp::AllSettled, false),
            _ => (AsyncOp::All, false),
        };
        // The builtin is generic in its items, and a function value has one type.
        let item_ty = self.erase_at(
            ErasureReason::RuntimeNarrowing,
            span,
            "Promise combinator value",
        );
        let types = &mut self.ctx.krate.types;
        let future_item_ty = types.intern(Type::Future(item_ty));
        let pending_list_ty = types.intern(Type::List(future_item_ty));
        let results_ty = if answers_one {
            item_ty
        } else {
            types.intern(Type::List(item_ty))
        };
        let future_ty = types.intern(Type::Future(results_ty));
        self.builtin_value_closure(
            [("values", item_ty)],
            (None, 1),
            future_ty,
            span,
            outer_body,
            |this, body, [first]| {
                this.require_promise_receiver(&format!("Promise.{name}"), span, body);
                let futures = body.push_expr(Expr {
                    kind: ExprKind::UnknownCast {
                        value: first,
                        target: pending_list_ty,
                    },
                    ty: pending_list_ty,
                    span,
                });
                body.push_expr(Expr {
                    kind: ExprKind::AsyncOp {
                        op,
                        args: vec![futures],
                    },
                    ty: future_ty,
                    span,
                })
            },
        )
    }

    /// `Reflect.ownKeys` and the functions of `Object` that answer some of the same keys.
    fn own_keys_function_value(
        &mut self,
        op: DictProjectionOp,
        span: Span,
        outer_body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = self.erase_at(ErasureReason::RuntimeNarrowing, span, "own keys target");
        let return_ty = self.own_property_keys_type(op);
        self.builtin_value_closure(
            [("target", ty)],
            (None, 1),
            return_ty,
            span,
            outer_body,
            |this, body, [target]| this.own_property_keys(op, target, span, body),
        )
    }

    /// `Object.defineProperties(o, descriptors)`, as its direct call defines them.
    fn define_properties_value(&mut self, span: Span, outer_body: &mut Body) -> smelt_hir::ExprId {
        let ty = self.erase_at(ErasureReason::RuntimeNarrowing, span, "defineProperties");
        self.builtin_value_closure(
            [("o", ty), ("properties", ty)],
            (None, 2),
            ty,
            span,
            outer_body,
            |_, body, [target, descriptors]| {
                body.push_expr(Expr {
                    kind: ExprKind::DefineProperties {
                        target,
                        descriptors,
                    },
                    ty,
                    span,
                })
            },
        )
    }

    /// `Object.defineProperty(o, key, descriptor)`: a table of one descriptor.
    fn define_property_value(&mut self, span: Span, outer_body: &mut Body) -> smelt_hir::ExprId {
        let ty = self.erase_at(ErasureReason::RuntimeNarrowing, span, "defineProperty");
        let key_ty = self.ctx.krate.types.intern(Type::PropKey);
        let table_ty = self.ctx.krate.types.intern(Type::Dict(key_ty, ty));
        self.builtin_value_closure(
            [("o", ty), ("p", key_ty), ("attributes", ty)],
            (None, 3),
            ty,
            span,
            outer_body,
            |_, body, [target, key, descriptor]| {
                let descriptors = body.push_expr(Expr {
                    kind: ExprKind::DictLit(Vec::from([(key, descriptor)])),
                    ty: table_ty,
                    span,
                });
                body.push_expr(Expr {
                    kind: ExprKind::DefineProperties {
                        target,
                        descriptors,
                    },
                    ty,
                    span,
                })
            },
        )
    }

    /// The value of a function of `Object` that copies properties or links prototypes,
    /// over the operation its direct call lowers to for untyped arguments.
    fn object_link_function_value(
        &mut self,
        name: &str,
        span: Span,
        outer_body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let ty = self.erase_at(
            ErasureReason::RuntimeNarrowing,
            span,
            "Object function value",
        );
        if name == "assign" {
            let sources_ty = self.ctx.krate.types.intern(Type::List(ty));
            return Some(self.builtin_value_closure(
                [("target", ty), ("sources", sources_ty)],
                (Some(1), 1),
                ty,
                span,
                outer_body,
                |this, body, [target, sources]| {
                    this.assign_each_source(target, sources, ty, span, body)
                },
            ));
        }
        if name == "setPrototypeOf" {
            return Some(self.builtin_value_closure(
                [("o", ty), ("proto", ty)],
                (None, 2),
                ty,
                span,
                outer_body,
                |_, body, [target, prototype]| {
                    body.push_expr(Expr {
                        kind: ExprKind::SetPrototypeOf { target, prototype },
                        ty,
                        span,
                    })
                },
            ));
        }
        let creates = name == "create";
        Some(self.builtin_value_closure(
            [("o", ty)],
            (None, 1),
            ty,
            span,
            outer_body,
            |_, body, [value]| {
                let kind = if creates {
                    ExprKind::ObjectFromPrototype { prototype: value }
                } else {
                    ExprKind::PrototypeSentinel {
                        value,
                        own_slot_shadows: false,
                    }
                };
                body.push_expr(Expr { kind, ty, span })
            },
        ))
    }

    /// Copy the properties of each item of the list `sources` to `target`, which it answers.
    fn assign_each_source(
        &mut self,
        target: smelt_hir::ExprId,
        sources: smelt_hir::ExprId,
        ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let item = body.push_local(LocalDecl {
            name: Some(self.intern_source_name("source")),
            ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(item));
        let each_block = body.push_block(span);
        let source = body.push_expr(Expr {
            kind: ExprKind::Local(item),
            ty,
            span,
        });
        let copied = body.push_expr(Expr {
            kind: ExprKind::DictAssign {
                target,
                sources: vec![source],
                merge: RecordMerge::Assign,
            },
            ty,
            span,
        });
        body.push_stmt_to_block(each_block, Stmt::Expr(copied));
        body.push_stmt(Stmt::For {
            pat,
            iter: sources,
            body: each_block,
            walk: ListWalk::Iterator,
        });
        target
    }

    /// The function value `parseInt`. Without a radix, or with `0`, the text says the base.
    pub(in crate::lowering) fn parse_int_value(
        &mut self,
        span: Span,
        outer_body: &mut Body,
    ) -> smelt_hir::ExprId {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        let radix_ty = self
            .ctx
            .krate
            .types
            .intern(Type::Optional(float_ty, smelt_hir::Absence::Undefined));
        self.builtin_value_closure(
            [("string", string_ty), ("radix", radix_ty)],
            (None, 1),
            float_ty,
            span,
            outer_body,
            |_, body, [operand, optional]| {
                let fallback = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Float(0.0)),
                    ty: float_ty,
                    span,
                });
                let radix = body.push_expr(Expr {
                    kind: ExprKind::OptionalCoalesce { optional, fallback },
                    ty: float_ty,
                    span,
                });
                body.push_expr(Expr {
                    kind: ExprKind::ParseIntRadix { operand, radix },
                    ty: float_ty,
                    span,
                })
            },
        )
    }

    /// Check the receiver at invocation time. All receiver-binding forms
    /// invoke this same closure, including a detached call with no receiver.
    fn require_promise_receiver(&mut self, builtin: &str, span: Span, body: &mut Body) {
        let none = self.ctx.krate.types.intern(Type::UNDEFINED);
        let check = body.push_expr(Expr {
            kind: ExprKind::RequirePromiseReceiver {
                builtin: builtin.to_owned(),
            },
            ty: none,
            span,
        });
        body.push_stmt(Stmt::Expr(check));
    }

    /// The `0` delay operand the `Resolve`/`Reject` async ops carry for their
    /// microtask deferral.
    fn zero_duration(&mut self, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Float(0.0)),
            ty: float_ty,
            span,
        })
    }

    /// Synthesize a closure value over `params` (named and typed) whose body
    /// returns what `make_body` builds from the parameter reads.
    ///
    /// `(rest, required)`: the index of a rest parameter, and how many leading
    /// parameters a call must supply; the trailing ones read `undefined` when
    /// omitted, as a JavaScript builtin's optional parameters do.
    pub(in crate::lowering) fn builtin_value_closure<const N: usize>(
        &mut self,
        params: [(&str, smelt_hir::TypeId); N],
        (rest, required): (Option<usize>, usize),
        return_ty: smelt_hir::TypeId,
        span: Span,
        outer_body: &mut Body,
        make_body: impl FnOnce(&mut Self, &mut Body, [smelt_hir::ExprId; N]) -> smelt_hir::ExprId,
    ) -> smelt_hir::ExprId {
        let mut closure_body = Body::new(None, span);
        let mut closure_params = Vec::with_capacity(N);
        let reads = params.map(|(source_name, ty)| {
            let name = self.intern_source_name(source_name);
            let local = closure_body.push_local(LocalDecl {
                name: Some(name),
                ty,
                mutable: false,
                span,
            });
            closure_body.params.push(local);
            closure_params.push(Param {
                name,
                local,
                ty,
                span,
            });
            closure_body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty,
                span,
            })
        });
        let result = make_body(self, &mut closure_body, reads);
        closure_body.push_stmt(Stmt::Return(Some(result)));
        let body = self.ctx.krate.push_body(closure_body);
        let required_params = (required < N).then_some(required);
        let closure_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            rest,
            required_params,
            ..FunctionType::new(params.iter().map(|&(_, ty)| ty).collect(), return_ty)
        }));
        outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: closure_params,
                rest,
                required_params,
                return_ty,
                captures: Vec::new(),
                body,
                name: None,
                length: None,
                function_item: None,
                this_binding: smelt_hir::ClosureThis::Own,
                span,
            }),
            ty: closure_ty,
            span,
        })
    }
}
