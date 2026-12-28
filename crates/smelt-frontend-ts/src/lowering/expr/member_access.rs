//! Member access: namespace member calls, static and computed member reads, and the
//! well-known `Symbol`, `Number`, `Object` and `process` static surfaces.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::checker_types::MemberRead;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::js_text::js_str_text;
use oxc::ast::ast::{Argument, ChainElement, Expression};
use oxc::span::GetSpan;
use smelt_hir::{
    BinOp, Body, DictProjectionOp, ErasureReason, Expr, ExprKind, FunctionType, Item, Literal,
    LocalDecl, NumericPredicateOp, Param, Span, Stmt, Type, UnknownKind,
};

impl ModuleBuilder<'_> {
    /// Resolve a direct-call argument hint, expanding a rest list slot to its item type.
    fn namespace_call_argument_hint(
        &self,
        params: &[smelt_hir::TypeId],
        rest: Option<usize>,
        index: usize,
    ) -> Option<smelt_hir::TypeId> {
        if let Some(rest_index) = rest
            && index >= rest_index
        {
            return params
                .get(rest_index)
                .map(|ty| match self.ctx.krate.types.get(*ty) {
                    Some(Type::List(item_ty)) => *item_ty,
                    _ => *ty,
                });
        }
        params.get(index).copied()
    }

    /// Lower supported namespace member calls into the matching HIR operation.
    pub(in crate::lowering) fn namespace_member_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let Some((namespace, member_name)) = self.namespace_member_name(member) else {
            return Ok(None);
        };
        let span = self.span(member.span.start, member.span.end);
        let item = self
            .object_namespaces
            .get(&namespace)
            .and_then(|members| members.get(member_name))
            .copied()
            .or_else(|| {
                self.items
                    .get(&format!("{namespace}.{member_name}"))
                    .copied()
            });
        let Some(item) = item else {
            if self.names_import_namespace(&namespace) {
                for arg in &call.arguments {
                    let _ = self.argument(arg, body)?;
                }
                let ty = self.erase_with(ErasureReason::UntypedPackage, member_name);
                return Ok(Some(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::None),
                    ty,
                    span: self.span(call.span.start, call.span.end),
                })));
            }
            return Err(SmeltError::unsupported(
                span,
                format!("namespace import has no exported member `{member_name}`"),
            ));
        };
        let (params, rest, return_ty, is_async) =
            if let Item::Function(function) = self.item_ref(item) {
                (
                    function
                        .params
                        .iter()
                        .map(|param| param.ty)
                        .collect::<Vec<_>>(),
                    function.rest,
                    function.return_ty,
                    function.is_async,
                )
            } else {
                let item_ty = self.item_expr_type(item, span)?;
                if let Some(Type::Function(function)) = self.ctx.krate.types.get(item_ty).cloned() {
                    let Some(callee) = self.namespace_member_expression(member, body)? else {
                        return Err(SmeltError::unsupported(
                            span,
                            format!("namespace member `{member_name}` is not a callable value"),
                        ));
                    };
                    let args = call
                        .arguments
                        .iter()
                        .enumerate()
                        .map(|(index, arg)| {
                            let hint = self.namespace_call_argument_hint(
                                &function.params,
                                function.rest,
                                index,
                            );
                            self.argument_with_hint(arg, body, hint)
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let spread_positions = call
                        .arguments
                        .iter()
                        .map(Argument::is_spread)
                        .collect::<Vec<_>>();
                    let call_span = self.span(call.span.start, call.span.end);
                    let args = self.pack_value_call_arguments(
                        &function,
                        args,
                        &spread_positions,
                        call_span,
                        body,
                    );
                    return Ok(Some(body.push_expr(Expr {
                        kind: ExprKind::ClosureCall { callee, args },
                        ty: function.return_ty,
                        span: self.span(call.span.start, call.span.end),
                    })));
                }
                return Err(SmeltError::unsupported(
                    span,
                    format!("namespace member `{member_name}` is not callable"),
                ));
            };
        let mut args = call
            .arguments
            .iter()
            .enumerate()
            .map(|(index, arg)| {
                let hint = self.namespace_call_argument_hint(&params, rest, index);
                self.argument_with_hint(arg, body, hint)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let call_span = self.span(call.span.start, call.span.end);
        // A rest-parameter callee receives its trailing arguments as ONE list,
        // exactly as a direct identifier call packs them (`_.compose(f, g)` is
        // `compose(f, g)` through a namespace). Without the pack the emitter saw
        // two positional arguments for a one-parameter rest function and bound
        // an empty list. A spread argument is left to the emitter's spread path.
        if let Some(rest_index) = rest
            && let Some(&rest_ty) = params.get(rest_index)
            && matches!(self.ctx.krate.types.get(rest_ty), Some(Type::List(_)))
            && !call
                .arguments
                .iter()
                .any(|arg| matches!(arg, Argument::SpreadElement(_)))
            && args.len() >= rest_index
        {
            let rest_items = args.split_off(rest_index);
            args.push(self.rest_argument_list(rest_items, rest_ty, call_span, body));
        }
        self.settle_list_arguments(&params, &args, call_span, body);
        // `_.iterate(..)` is `iterate(..)`: the same rule instantiates its generics.
        let type_params = match self.item_ref(item) {
            Item::Function(function) => function.type_params.clone(),
            _ => Vec::new(),
        };
        let call_ty =
            self.instantiated_call_return(&type_params, &params, &args, return_ty, call, body)?;
        let callee = body.push_expr(Expr {
            kind: ExprKind::Item(item, self.source_type_args(call.span)),
            ty: self.ctx.krate.types.intern(Type::Function(FunctionType {
                params,
                rest,
                required_params: None,
                mutable_params: Vec::new(),
                return_ty,
                is_async,
                may_throw: false,
            })),
            span,
        });
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Call { callee, args },
            ty: call_ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// The item a crate module's namespace binding exports under the member's
    /// name (`P.map` for `import * as P from './patterns'`, `A.B.get` for a
    /// namespace `B` nested in an imported `A`), when the receiver is such a
    /// binding and not shadowed by a local one.
    pub(in crate::lowering) fn crate_namespace_member_item(
        &self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
    ) -> Option<smelt_hir::ItemId> {
        let namespace = Self::dotted_name(&member.object)?;
        let namespace = namespace.as_str();
        let root = namespace
            .split_once('.')
            .map_or(namespace, |(root, _)| root);
        if self.scope.is_bound(root) {
            return None;
        }
        let name = member.property.name.as_str();
        if self.names_import_namespace(namespace) || self.names_merged_member(namespace, name) {
            return self.items.get(&format!("{namespace}.{name}")).copied();
        }
        self.object_namespaces.get(namespace)?.get(name).copied()
    }

    /// The namespace and member a static member expression reads, when its
    /// object is a module namespace (`ns.f`, or `ns.inner.f` through
    /// `export * as inner`) or an object of functions that no parameter or
    /// variable of the body shadows.
    pub(in crate::lowering) fn namespace_member_name<'a>(
        &self,
        member: &'a oxc::ast::ast::StaticMemberExpression<'_>,
    ) -> Option<(String, &'a str)> {
        let namespace = Self::dotted_name(&member.object)?;
        let root = namespace
            .split_once('.')
            .map_or(namespace.as_str(), |(root, _)| root);
        if self.scope.is_bound(root) {
            return None;
        }
        (self.names_import_namespace(&namespace)
            || self.object_namespaces.contains_key(&namespace)
            || self.names_merged_member(&namespace, member.property.name.as_str()))
        .then_some((namespace, member.property.name.as_str()))
    }

    /// Whether `member` is what a namespace adds to the class, function or enum
    /// of the same name that `owner` imports. In its own module such a member is
    /// an identifier already ([`crate::module_shapes`]).
    fn names_merged_member(&self, owner: &str, member: &str) -> bool {
        let root = owner.split_once('.').map_or(owner, |(root, _)| root);
        !self.scope.is_bound(root)
            && self
                .imported_declaration(&format!("{owner}.{member}"))
                .is_some()
    }

    /// The module binding a receiver spells: a bare name, or the path `ns.C`
    /// (`ns.inner.C`) of a declaration read through a namespace import, which
    /// every table holds under that path (`ModuleBuilder::bind_declaration`).
    /// `None` for any other expression, and when a local binding shadows the
    /// namespace. A bare name is not resolved here: the caller asks
    /// [`Self::resolve_value`] or the class tables.
    pub(in crate::lowering) fn module_binding_path(
        &self,
        expression: &Expression<'_>,
    ) -> Option<String> {
        let path = Self::dotted_name(expression)?;
        let Some((root, _)) = path.split_once('.') else {
            return Some(path);
        };
        (!self.scope.is_bound(root) && self.imported_declaration(&path).is_some()).then_some(path)
    }

    /// The path `ns.C` of a class read through a namespace import, which names
    /// the class as an import of it would. `None` for any other expression.
    pub(in crate::lowering) fn namespace_class_path(
        &self,
        expression: &Expression<'_>,
    ) -> Option<String> {
        if !matches!(expression, Expression::StaticMemberExpression(_)) {
            return None;
        }
        let path = self.module_binding_path(expression)?;
        self.classes.is_known(&path).then_some(path)
    }

    /// The name a chain of static reads off an identifier spells (`a.b.c`).
    fn dotted_name(expression: &Expression<'_>) -> Option<String> {
        match expression {
            Expression::Identifier(object) => Some(object.name.to_string()),
            Expression::StaticMemberExpression(member) if !member.optional => Some(format!(
                "{}.{}",
                Self::dotted_name(&member.object)?,
                member.property.name
            )),
            _ => None,
        }
    }

    /// Compute the HIR expression type used when an item appears as an expression.
    pub(in crate::lowering) fn item_expr_type(
        &mut self,
        item: smelt_hir::ItemId,
        span: Span,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        match self.item_ref(item) {
            Item::Function(function) => {
                Ok(self.ctx.krate.types.intern(Type::Function(FunctionType {
                    params: function.params.iter().map(|param| param.ty).collect(),
                    rest: function.rest,
                    required_params: function.required_params,
                    mutable_params: Vec::new(),
                    return_ty: function.return_ty,
                    is_async: function.is_async,
                    may_throw: false,
                })))
            }
            Item::Class(class) => Ok(self.ctx.krate.types.intern(Type::Class {
                name: class.name,
                args: Vec::new(),
            })),
            Item::Const(const_item) => Ok(const_item.ty),
            Item::MutableGlobal(global) => Ok(global.ty),
            _ => Err(SmeltError::unsupported(
                span,
                "namespace member item is not usable as an expression yet",
            )),
        }
    }

    /// Lower a TypeScript optional chain wrapper by delegating to its chain element.
    pub(in crate::lowering) fn chain_expression(
        &mut self,
        chain: &oxc::ast::ast::ChainExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let element = &chain.expression;
        if let Some(expr) = self.chain_after_optional_call(element, body, &mut |this, arena| {
            this.chain_element(element, arena)
        })? {
            return Ok(expr);
        }
        self.chain_element(element, body)
    }

    /// Lower the last link of an optional chain, and through it the others.
    fn chain_element(
        &mut self,
        element: &ChainElement<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.chain_after_optional_member(element, body, &mut |this, arena| {
            this.chain_links(element, arena)
        })
    }

    /// The receiver `value` of a plain `.member` or `[key]` read, where the
    /// chain it continues, if any, did not end.
    ///
    /// An erased value answers any member, so TypeScript accepts the read on
    /// one that is absent, and JavaScript throws: the read takes the value
    /// itself, not the `Option` around it, whose `None` would answer
    /// `undefined`.
    fn erased_receiver(
        &mut self,
        object: &Expression<'_>,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        let erased = self.optional_receiver_inner_type(ty);
        if erased == ty || !matches!(self.ctx.krate.types.get(erased), Some(Type::Unknown)) {
            return value;
        }
        self.note_erased_chain_receiver(object);
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value },
            ty: erased,
            span: self.span(object.span().start, object.span().end),
        })
    }

    /// Lower the links of an optional chain, the last one first.
    fn chain_links(
        &mut self,
        element: &ChainElement<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        match element {
            ChainElement::CallExpression(call) => self.call_expression(call, body),
            ChainElement::StaticMemberExpression(member) => self.static_member(member, body),
            ChainElement::ComputedMemberExpression(member) => {
                self.computed_member_value(member, None, body)
            }
            ChainElement::TSNonNullExpression(non_null) => self.non_null_assertion_expression(
                &non_null.expression,
                self.span(non_null.span.start, non_null.span.end),
                body,
            ),
            ChainElement::PrivateFieldExpression(private_field) => Err(SmeltError::unsupported(
                self.span(private_field.span.start, private_field.span.end),
                "private field optional chains are not lowered yet",
            )),
        }
    }

    /// Normalize a `<global-alias>.<Member>` read to the bare `<Member>` value.
    ///
    /// Implements the read side of the plan §5 path normalization: a non-optional
    /// static member whose receiver is a recognized global alias (`globalThis` /
    /// `global` / `self`, or a tracked local alias) and whose member is a
    /// recognized JavaScript global is lowered exactly like the bare identifier,
    /// so `globalThis.Object` and `Object` produce the same concrete value. The
    /// rewrite is gated on the member being a recognized builtin: an unmodeled
    /// member such as `globalThis.Buffer` (whose bare form is itself unsupported)
    /// returns `None` and falls through to ordinary member lowering, which keeps
    /// the honest blocker rather than silently degrading to a dynamic read.
    pub(in crate::lowering) fn global_alias_member_read(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if member.optional || !self.expr_is_global_alias(&member.object) {
            return Ok(None);
        }
        let name = member.property.name.as_str();
        // A reassigned modeled host constructor reads through its override slot
        // (`globalThis.File` yields the native handle / stored ctor / undefined),
        // not the folded native identifier value.
        if self.is_written_host_global(name) {
            return Ok(Some(self.host_global_read_expr(
                name,
                member.span.start,
                member.span.end,
                body,
            )));
        }
        if !smelt_stdlib::is_javascript_global_builtin(name) {
            return Ok(None);
        }
        self.identifier_expression(name, member.span.start, member.span.end, body)
            .map(Some)
    }

    /// Lower a computed read off the global object (`globalThis[key]`).
    ///
    /// Two shapes are handled by one general rule:
    ///
    /// * A static string-literal key that names a modeled JavaScript global
    ///   (`globalThis['Object']`) is normalized to the bare identifier value,
    ///   exactly like the static-member spelling `globalThis.Object`, so the
    ///   concrete modeled global keeps its shape.
    /// * Any other key — a runtime variable (`globalThis[type]` in the
    ///   lodash-style typed-array/error spec loops) or a literal that names no
    ///   modeled global — is a genuine dynamic property lookup on the global
    ///   object, and is lowered as exactly that: an erased computed read whose
    ///   receiver is the global-object value. The runtime read resolves a modeled
    ///   global constructor by name off the global-object marker record and
    ///   answers `undefined` for a name this profile does not model, so an
    ///   unmodeled global stays absent.
    pub(in crate::lowering) fn global_alias_computed_read(
        &mut self,
        member: &oxc::ast::ast::ComputedMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Expression::StringLiteral(key) = &member.expression {
            let name = js_str_text(key.value);
            if smelt_stdlib::is_javascript_global_builtin(&name) {
                return self.identifier_expression(&name, member.span.start, member.span.end, body);
            }
        }
        let receiver =
            self.global_object_value_expression(member.span.start, member.span.end, body);
        let index = self.expression(&member.expression, body)?;
        let unknown_ty = self.erase_with(ErasureReason::ByName, "globalThis[..]");
        Ok(body.push_expr(Expr {
            kind: ExprKind::Index { receiver, index },
            ty: unknown_ty,
            span: self.span(member.span.start, member.span.end),
        }))
    }

    /// Return whether a property name is a member every JavaScript function has.
    ///
    /// These come from `Function.prototype` rather than from any expando
    /// property the source assigned, so they are resolvable on *any* function
    /// value and must not be rejected as unmodeled. `length` never reaches the
    /// check (a dedicated arity path returns earlier); `prototype` and
    /// `constructor` resolve to the same dynamic property bag the class receiver
    /// already resolves them to, and `name` to the function's name string.
    pub(in crate::lowering) fn is_universal_function_member(property: &str) -> bool {
        matches!(property, "prototype" | "constructor" | "name" | "length")
    }

    /// Lower a static member access expression.
    pub(in crate::lowering) fn static_member(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(folded) = self.object_const_literal_member(member, body) {
            return Ok(folded);
        }
        // Before the general paths, whose prototype-method fallback below
        // would replace an enum's own diagnostic with one about its name.
        if let Some(expr) = self.enum_member_read(member, body)? {
            return Ok(expr);
        }
        if let Some(read) = self.statics_frame_function_member(member, body)? {
            return Ok(self.checker_narrowed_read(
                member.span,
                Some(MemberRead::of_static(member)),
                read,
                body,
            ));
        }
        match self.static_member_with_absent_fallback(member, body, true, true, false) {
            Ok(read) => {
                let read = self.checker_narrowed_read(
                    member.span,
                    Some(MemberRead::of_static(member)),
                    read,
                    body,
                );
                Ok(self.erase_prototype_method_receiver(read, body))
            }
            Err(error) => self.detached_prototype_method(member, body)?.ok_or(error),
        }
    }

    /// `limits.upper` where `limits` is a module object constant no code can
    /// change (`binding_may_change`) whose `upper` entry is a literal: that
    /// literal. The object is one
    /// shared value read through its slot (`identity_slots`), but a member
    /// that can never change is folded, as a hand port would write the
    /// constant.
    fn object_const_literal_member(
        &self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Expression::Identifier(receiver) = &member.object else {
            return None;
        };
        let name = receiver.name.as_str();
        if matches!(
            self.resolve_value(name),
            crate::lowering::resolve::ValueBinding::Local(_)
        ) || self.binding_may_change(name)
        {
            return None;
        }
        // A constant that took a slot for an object inside it still holds
        // the literals it was declared with beside that object, provided the
        // module graph has seen every use of it.
        let value = if self.mutable_global_ref(name).is_some() {
            self.ctx
                .module_graph
                .binding_named(&self.module_key, name)?;
            self.consts.lifted_object(name)?
        } else {
            self.consts.object(name)?
        };
        let entry = value.entries.iter().find(|entry| {
            entry.key_units.is_none() && entry.key == member.property.name.as_str()
        })?;
        let crate::ObjectConstValue::Literal(literal) = &entry.value else {
            return None;
        };
        let (literal, ty) = (literal.clone(), entry.value_ty);
        if self.mutable_global_ref(name).is_some() && self.type_holds_erasure(ty, 0) {
            return None;
        }
        Some(body.push_expr(Expr {
            kind: ExprKind::Literal(literal),
            ty,
            span: self.span(member.span.start, member.span.end),
        }))
    }

    /// The modeled prototype method `name` names on a typed primitive of `ty`.
    fn primitive_prototype_method(
        &self,
        ty: smelt_hir::TypeId,
        name: &str,
    ) -> Option<&'static str> {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Int | Type::Float) => smelt_stdlib::erased_number_prototype_method(name),
            Some(Type::String) => smelt_stdlib::erased_string_prototype_method(name),
            Some(Type::List(_)) => smelt_stdlib::erased_array_prototype_method(name),
            _ => None,
        }
    }

    /// Repair an erased member read straight off a TYPED primitive
    /// (`copy %s.slice : Unknown`, which a typed string cannot answer) into a
    /// read through the receiver's erased form, so it yields the runtime's
    /// unbound prototype method (see [`Self::detached_prototype_method`]).
    ///
    /// The read's type was already erased, and recorded, where it was decided;
    /// the receiver's crossing reuses that type.
    fn erase_prototype_method_receiver(
        &self,
        read: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some(Expr {
            kind: ExprKind::Field { receiver, field },
            ty,
            span,
        }) = body.expr_at(read).cloned()
        else {
            return read;
        };
        if !matches!(self.ctx.krate.types.get(ty), Some(Type::Unknown)) {
            return read;
        }
        let receiver_ty = Self::expr_ty(body, receiver);
        let name = self
            .ctx
            .krate
            .symbols
            .get(field)
            .unwrap_or_default()
            .to_owned();
        if self
            .primitive_prototype_method(receiver_ty, &name)
            .is_none()
        {
            return read;
        }
        let erased_receiver = body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: receiver,
                target: ty,
            },
            ty,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::Field {
                receiver: erased_receiver,
                field,
            },
            ty,
            span,
        })
    }

    /// Read a `Number`/`String`/`Array` prototype method off a TYPED primitive
    /// receiver as a VALUE (`const f = n.toFixed`), which the typed member
    /// lowering does not model.
    ///
    /// A prototype method value takes its receiver from the CALL, not from the
    /// read: `f(1)` throws JavaScript's `TypeError`, `f.call(n, 1)` formats `n`.
    /// No Rust function type can carry a receiver supplied by whoever calls
    /// it, so the value is the runtime's unbound method
    /// (`smelt_unbound_prototype_method`), read through the receiver's erased
    /// form -- the same value an `any`-typed receiver reads. Only the read
    /// crosses into the erased form; a CALL `n.toFixed(2)` never reaches here,
    /// because the typed call lowerings claim it first. `None` when the
    /// receiver is not a typed primitive or the name is not a modeled method,
    /// so the caller reports its original error.
    fn detached_prototype_method(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let name = member.property.name.as_str();
        let receiver = self.expression(&member.object, body)?;
        if self
            .primitive_prototype_method(Self::expr_ty(body, receiver), name)
            .is_none()
        {
            return Ok(None);
        }
        let span = self.span(member.span.start, member.span.end);
        // Dynamic boundary: JavaScript's `this` binding. The method value's
        // receiver is whatever its caller supplies (a plain call, `.call`,
        // `.bind`), which no static function type expresses.
        let unknown_ty = self.erase_at(ErasureReason::ByName, span, "prototype method value");
        let erased_receiver = body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: receiver,
                target: unknown_ty,
            },
            ty: unknown_ty,
            span,
        });
        let field = self.intern_source_name(name);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Field {
                receiver: erased_receiver,
                field,
            },
            ty: unknown_ty,
            span,
        })))
    }

    /// Lower a static member expression that is an assignment *target*.
    ///
    /// Identical to [`Self::static_member`] except that an unmodeled property on
    /// a function receiver is not rejected. A write is allowed to fall through
    /// to the (discarded) fieldless static-member assignment the callable-object
    /// design documents as its conditional-write punt
    /// (specs/plans/callable-object-construction.md §5); turning that into a hard
    /// error is exactly the regression that punt exists to prevent. The
    /// corresponding *read* still cannot invent a value, so the rejection stays
    /// on the read side where a wrong answer would otherwise be produced.
    pub(in crate::lowering) fn static_member_assignment_target(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.static_member_with_absent_fallback(member, body, true, false, true)
    }

    /// Lower a static member read without the absent-list-field `undefined`
    /// fallback.
    ///
    /// Call dispatch probes member expressions to decide whether a property is
    /// a callable field; there an unmodeled list member (e.g. `iterator.next`)
    /// must stay an error so the later modeled method paths can claim the
    /// call, instead of being folded into an `undefined` "callable".
    pub(in crate::lowering) fn static_member_no_absent_fallback(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.static_member_with_absent_fallback(member, body, false, true, false)
    }

    /// `member` as the length of the function its `receiver` holds
    /// (ECMA-262 `FunctionLength`), or `None` when that is no function.
    ///
    /// A value of a callable interface (`{ (a: string): string; label: string }`)
    /// is read as the function it calls, unless the interface declares a `length`
    /// of its own. `f?.length` on an absent `f` is `undefined`.
    fn function_length_read(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        receiver: smelt_hir::ExprId,
        access_receiver_ty: smelt_hir::TypeId,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let function_ty = match self.ctx.krate.types.get(access_receiver_ty)? {
            Type::Function(_) => access_receiver_ty,
            Type::Class { name, .. } => {
                let declares_length = self.find_interface(*name)?.fields.iter().any(|field| {
                    self.ctx.krate.symbols.get(field.name) == Some(member.property.name.as_str())
                });
                if declares_length || !self.type_is_callable_interface(access_receiver_ty) {
                    return None;
                }
                self.function_member_type(access_receiver_ty)?
            }
            _ => return None,
        };
        let receiver_ty = Self::expr_ty(body, receiver);
        let operand = if receiver_ty == function_ty {
            receiver
        } else {
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: receiver },
                ty: function_ty,
                span: self.span(member.object.span().start, member.object.span().end),
            })
        };
        let ty = self.ctx.krate.types.intern(Type::Float);
        let length = body.push_expr(Expr {
            kind: ExprKind::Len { operand },
            ty,
            span: self.span(member.span.start, member.span.end),
        });
        let may_be_absent = member.optional
            && matches!(
                self.ctx.krate.types.get(receiver_ty),
                Some(Type::Optional(..))
            );
        Some(if may_be_absent {
            self.wrap_optional_receiver_method(receiver, length, member.span, body)
        } else {
            length
        })
    }

    /// Shared static-member lowering; `absent_list_field_is_undefined` gates
    /// the JS absent-property-read-yields-`undefined` rule for list receivers,
    /// `reject_unmodeled_function_field` gates the function-receiver
    /// rejection described on [`Self::static_member_assignment_target`], and
    /// `is_assignment_target` marks the one caller whose result is a write
    /// destination rather than a value (so the `__proto__` accessor read below
    /// must not claim it).
    fn static_member_with_absent_fallback(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
        absent_list_field_is_undefined: bool,
        reject_unmodeled_function_field: bool,
        is_assignment_target: bool,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(member.span.start, member.span.end);
        if let Some(selected) =
            self.conditional_class_select(Some(&member.object), span, body, |this, body| {
                this.static_member_with_absent_fallback(
                    member,
                    body,
                    absent_list_field_is_undefined,
                    reject_unmodeled_function_field,
                    is_assignment_target,
                )
            })?
        {
            return Ok(selected);
        }
        if let Some(expr) = self.super_member_read(
            &member.object,
            member.property.name.as_str(),
            member.span,
            body,
        )? {
            return Ok(expr);
        }
        if let Some(expr) = self.global_alias_member_read(member, body)? {
            return Ok(expr);
        }
        // A host-module data export read through its module (`path.sep`).
        if !is_assignment_target
            && let Some(resolved) = self.host_module_member_export_path(member)
            && let Some(expr) = self.host_module_value_expression(
                resolved,
                member.span.start,
                member.span.end,
                body,
            )
        {
            return Ok(expr);
        }
        // A static property hung off a function declaration
        // (`partial.placeholder`). Checked before the receiver is lowered: the
        // receiver here is a *function*, which no property-read path can type, so
        // without this the read fell through to `undefined`. See
        // `lowering::function_statics`.
        if let Some(expr) = self.function_static_property_read(member, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.enum_member_read(member, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.symbol_static_member(member, body) {
            return Ok(expr);
        }
        if let Some(expr) = self.math_member_expression(member, body) {
            return Ok(self.name_builtin_static_function_value(member, expr, body));
        }
        if let Some(expr) = self.number_static_constant(member, body) {
            return Ok(expr);
        }
        if let Some(expr) = self.number_predicate_member_expression(member, None, body) {
            return Ok(self.name_builtin_static_function_value(member, expr, body));
        }
        if let Some(expr) = self.array_is_array_member_expression(member, body) {
            return Ok(self.name_builtin_static_function_value(member, expr, body));
        }
        if let Some(expr) = self.object_static_function_member(member, body) {
            return Ok(self.name_builtin_static_function_value(member, expr, body));
        }
        if let Some(expr) = self.json_static_function_member(member, body) {
            return Ok(self.name_builtin_static_function_value(member, expr, body));
        }
        if let Some(expr) = self.date_static_function_member(member, body) {
            return Ok(self.name_builtin_static_function_value(member, expr, body));
        }
        if let Some(expr) = self.builtin_static_function_value(member, body) {
            return Ok(self.name_builtin_static_function_value(member, expr, body));
        }
        if let Some(expr) = self.object_static_member(member, body) {
            return Ok(expr);
        }
        // A write to `process.env.X` is one to the dictionary `process.env` is.
        let writes_variable = is_assignment_target && self.is_process_env_member(member);
        if !writes_variable && let Some(expr) = self.node_process_static_member(member, body) {
            return Ok(expr);
        }
        // A modeled SUB-NAMESPACE of a global namespace object (`crypto.subtle`).
        // Placed after the specific modeled reads (`Math.PI`, `process.version`)
        // so those keep their rules, and before the generic property paths,
        // which would answer `undefined` for a member the profile does model.
        if let Some(expr) = self.builtin_namespace_member_read(member, body) {
            return Ok(expr);
        }
        if let Some(expr) = self.namespace_member_expression(member, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.materialized_static_member(member, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.class_static_method_value(member, body)? {
            return Ok(expr);
        }
        // A `URL` component or `searchParams` read, gated on the receiver's
        // lowered type like the `Response` reads below.
        if let Some(expr) = self.url_property_read(member, body)? {
            return Ok(expr);
        }
        // A `Response` data property. Placed with the other modeled-receiver
        // reads and gated on the receiver's lowered type, so `x.status` on
        // anything else falls through to the ordinary field paths.
        if let Some(expr) = self.response_property_read(member, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.request_property_read(member, body)? {
            return Ok(expr);
        }
        // `req.method`/`req.url`/`req.headers` and `res.statusCode`, gated the
        // same way on the receiver's lowered type.
        if let Some(expr) = self.http_property_read(member, body)? {
            return Ok(expr);
        }
        // A read through `(erased as { .. })` is a read off the erased value:
        // the record view would drop every inherited member. See
        // `lowering::asserted_member_read`.
        let asserted = if is_assignment_target {
            self.asserted_erased_member_target(member, body)?
        } else if !absent_list_field_is_undefined {
            // A callee: the method runs with the object as its `this`, which
            // the converted object's bound slot supplies.
            None
        } else {
            self.asserted_erased_member_read(member, body)?
        };
        if let Some(expr) = asserted {
            return Ok(expr);
        }
        if !is_assignment_target && let Some(expr) = self.asserted_host_member_read(member, body)? {
            return Ok(expr);
        }
        // `args.length` on a tuple rest with optional elements counts the
        // arguments given (`lowering::tuple_rest`).
        if !is_assignment_target && let Some(expr) = self.optional_tuple_rest_length(member, body) {
            return Ok(expr);
        }
        // The exemption an assignment target carries follows the whole target
        // chain: in `fn.prop.inner = value` the base `fn.prop` is read only to
        // locate the slot the (discarded) write targets, so rejecting it would
        // reject the write itself — the regression
        // [`Self::static_member_assignment_target`] exists to prevent. A
        // receiver in any other position keeps the rejection.
        let receiver = match &member.object {
            Expression::StaticMemberExpression(object) if !reject_unmodeled_function_field => {
                let held =
                    self.static_member_with_absent_fallback(object, body, true, false, false)?;
                // `kept.item.lives = 8` after `kept.item instanceof Cat` writes the
                // instance, which is the object itself.
                self.checker_instance_read(object.span, held, body)
            }
            object => self.expression(object, body)?,
        };
        // A read of a member takes its receiver as it stands; a write keeps the
        // local itself so the store lands on it, not on a projected copy.
        let receiver = if is_assignment_target {
            receiver
        } else {
            self.narrowed_receiver(receiver, body)
        };
        if !is_assignment_target
            && member.property.name == "__proto__"
            && let Some(expr) = self.proto_accessor_read(member, receiver, body)
        {
            return Ok(expr);
        }
        let receiver = if member.optional || is_assignment_target {
            receiver
        } else {
            self.erased_receiver(&member.object, receiver, body)
        };
        let receiver_ty = Self::expr_ty(body, receiver);
        let optional_access = member.optional
            || matches!(
                self.ctx.krate.types.get(receiver_ty),
                Some(Type::Optional(..))
            );
        let access_receiver_ty = self.optional_receiver_inner_type(receiver_ty);
        let field = self.intern_source_name(member.property.name.as_str());
        // The text-codec and `Blob`/`File` data properties. Placed AFTER the
        // receiver is lowered, and reusing that receiver, because `length`,
        // `size`, `type` and `name` are members of almost every value: a
        // pre-receiver probe would lower the receiver a second time on every
        // miss, which duplicates its side effects.
        //
        // Skipped for an assignment TARGET. Every member both handlers model is
        // read-only in the spec, so a write to one is not a modeled operation
        // and must fall through to the ordinary (discarded) write path — a read
        // expression cannot be assigned to, and claiming one aborted MIR
        // lowering of es-toolkit's `isBlob` spec, whose `class File extends
        // Blob` writes `this.name`.
        if !is_assignment_target {
            if let Some(expr) =
                self.typed_array_member_read(member, receiver, access_receiver_ty, body)?
            {
                return Ok(expr);
            }
            if let Some(expr) =
                self.text_codec_member_read(member, receiver, access_receiver_ty, body)?
            {
                return Ok(expr);
            }
            if let Some(expr) = self.blob_member_read(member, receiver, access_receiver_ty, body)? {
                return Ok(expr);
            }
            if let Some(expr) = self.symbol_member_read(member, receiver, receiver_ty, body) {
                return Ok(expr);
            }
        }
        if self.element_count_member(access_receiver_ty, member.property.name.as_str()) {
            let ty = self.ctx.krate.types.intern(Type::Float);
            if let Some(&ExprKind::Local(local)) = body.expr_at(receiver).map(|expr| &expr.kind)
                && self.scope.is_supplied_tuple(local)
                && let Some(Type::Tuple(elements)) = self.ctx.krate.types.get(access_receiver_ty)
            {
                let count = elements.len();
                return self.usize_float_literal(count, span, body);
            }
            let operand = if optional_access {
                body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: receiver },
                    ty: access_receiver_ty,
                    span: self.span(member.object.span().start, member.object.span().end),
                })
            } else {
                receiver
            };
            if optional_access {
                let len = body.push_expr(Expr {
                    kind: ExprKind::Len { operand },
                    ty,
                    span: self.span(member.span.start, member.span.end),
                });
                // `xs?.length` on an ABSENT `xs` is `undefined`, not a length:
                // the read is `Optional<number>`, evaluated only when present
                // (`!xs?.length` is then the presence-aware truthiness test).
                // A plain `xs.length` is the source asserting presence and
                // keeps its number.
                if member.optional
                    && matches!(
                        self.ctx.krate.types.get(receiver_ty),
                        Some(Type::Optional(..))
                    )
                {
                    return Ok(self.wrap_optional_receiver_method(
                        receiver,
                        len,
                        member.span,
                        body,
                    ));
                }
                return Ok(len);
            }
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Len { operand },
                ty,
                span: self.span(member.span.start, member.span.end),
            }));
        }
        if member.property.name == "length"
            && let Some(length) =
                self.function_length_read(member, receiver, access_receiver_ty, body)
        {
            return Ok(length);
        }
        // `Function.prototype.name`: the name fixed when the function value was
        // created (`ClosureExpr::name`), a string on every function.
        if member.property.name == "name"
            && !optional_access
            && !is_assignment_target
            && matches!(
                self.ctx.krate.types.get(access_receiver_ty),
                Some(Type::Function(_))
            )
        {
            let ty = self.ctx.krate.types.intern(Type::String);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::FunctionName { operand: receiver },
                ty,
                span: self.span(member.span.start, member.span.end),
            }));
        }
        if let Some(read) = self.iterator_result_member(
            receiver,
            receiver_ty,
            member.property.name.as_str(),
            self.span(member.span.start, member.span.end),
            body,
        ) {
            return Ok(read);
        }
        // A function value carries no field storage. JavaScript lets a function
        // own arbitrary static properties, but Smelt only models the ones it
        // recorded: a declared callable-interface member (`callable_fields`) or
        // a module-level function static, both of which resolve well before
        // here. Anything else would lower to `ExprKind::Field` on a receiver
        // with no fields, which MIR prints as a meaningless positional index
        // and codegen renders as a null — a wrong answer that looks like a
        // value. Refuse the read instead of inventing one.
        if reject_unmodeled_function_field
            && matches!(
                self.ctx.krate.types.get(access_receiver_ty),
                Some(Type::Function(_))
            )
            && !Self::is_universal_function_member(member.property.name.as_str())
            && !self
                .types
                .callable_fields(access_receiver_ty)
                .is_some_and(|fields| fields.iter().any(|item| item.name == field))
        {
            return Err(SmeltError::unsupported(
                self.span(member.span.start, member.span.end),
                format!(
                    "`{}` is not a modeled property of a function value; only a declared \
                     callable-interface member or a static property assigned onto a module-level \
                     function declaration resolves",
                    member.property.name
                ),
            ));
        }
        // A tagged-union receiver reads the member off its ARM instead of
        // erasing the union to look the property up at runtime. Asked here,
        // after every modeled-receiver handler has refused, because a union's
        // arms are read through those same rules one arm at a time — and it
        // answers `None` for any union it cannot fully dispatch, which keeps
        // the erased fallback below as the only other outcome. See
        // `lowering::union_member_read`.
        if !is_assignment_target
            && !member.optional
            && let Some(expr) = self.union_member_read(
                receiver,
                access_receiver_ty,
                field,
                self.span(member.span.start, member.span.end),
                body,
            )?
        {
            return Ok(expr);
        }
        let field_ty = match self.class_field_type(access_receiver_ty, field) {
            Ok(field_ty) => field_ty,
            // A JavaScript array is an exotic object: besides its elements it can
            // carry ordinary named properties, and a `RegExp.exec` result is
            // exactly that — an array with `index`, `input` and `groups`. So an
            // unmodeled name on a list receiver is not statically absent; it is a
            // question only the runtime can answer. Erase the receiver and read
            // the property off it: the erasure aliases the array's identity, which
            // is what the named-property table is keyed by, so the typed handle
            // and an erased view of the same array read the same properties.
            // Answering a constant `undefined` here dropped `.index`/`.input`
            // from every clone that narrowed with `Array.isArray` first.
            Err(error) => {
                if absent_list_field_is_undefined
                    && matches!(
                        self.ctx.krate.types.get(access_receiver_ty),
                        Some(Type::List(_))
                    )
                {
                    let ty =
                        self.erase_at(ErasureReason::ByName, span, member.property.name.as_str());
                    let erased = body.push_expr(Expr {
                        kind: ExprKind::UnknownCast {
                            value: receiver,
                            target: ty,
                        },
                        ty,
                        span,
                    });
                    return Ok(body.push_expr(Expr {
                        kind: ExprKind::Field {
                            receiver: erased,
                            field,
                        },
                        ty,
                        span,
                    }));
                }
                return Err(error);
            }
        };
        if optional_access {
            let ty = self.optional_chain_result_type(field_ty);
            let receiver = self.unprojected_receiver(receiver, field, body);
            let read = body.push_expr(Expr {
                kind: ExprKind::OptionalField { receiver, field },
                ty,
                span: self.span(member.span.start, member.span.end),
            });
            return Ok(if is_assignment_target {
                read
            } else {
                self.record_lookup(read, body)
            });
        }
        let ty = field_ty;
        let read = body.push_expr(Expr {
            kind: ExprKind::Field { receiver, field },
            ty,
            span: self.span(member.span.start, member.span.end),
        });
        Ok(if is_assignment_target {
            read
        } else {
            self.record_lookup(read, body)
        })
    }

    /// Read `done` or `value` off an iterator result, the two members of that
    /// protocol; `None` for any other receiver or member.
    ///
    /// A result whose iterator returns nothing carries `undefined` once done,
    /// so its `value` is `T | undefined`.
    pub(in crate::lowering) fn iterator_result_member(
        &mut self,
        receiver: smelt_hir::ExprId,
        receiver_ty: smelt_hir::TypeId,
        member: &str,
        span: Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Some(Type::GeneratorResult {
            yield_ty,
            return_ty,
        }) = self.ctx.krate.types.get(receiver_ty).cloned()
        else {
            return None;
        };
        let (kind, ty) = match member {
            "done" => (
                ExprKind::GeneratorDone { result: receiver },
                self.ctx.krate.types.intern(Type::Bool),
            ),
            "value" => {
                let value_ty = if yield_ty == return_ty {
                    yield_ty
                } else if self
                    .ctx
                    .krate
                    .types
                    .get(return_ty)
                    .is_some_and(Type::is_bare_absent)
                {
                    self.ctx
                        .krate
                        .types
                        .intern(Type::Optional(yield_ty, smelt_hir::Absence::Undefined))
                } else {
                    self.ctx
                        .krate
                        .types
                        .intern(Type::Union(vec![yield_ty, return_ty]))
                };
                (ExprKind::GeneratorValue { result: receiver }, value_ty)
            }
            _ => return None,
        };
        Some(body.push_expr(Expr { kind, ty, span }))
    }

    /// Lower `Array.isArray` in value position to a callable runtime probe.
    ///
    /// The parameter is intentionally `Unknown`: JavaScript defines this
    /// predicate for every runtime value, so inspecting the tagged dynamic
    /// representation is the genuine boundary rather than erased type-level
    /// plumbing. Concrete callers are adapted into that boundary normally.
    pub(in crate::lowering) fn array_is_array_member_expression(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        outer_body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        if !self.names_host(object.name.as_str(), "Array")
            || member.property.name != "isArray"
            || self.builtin_call_identifier_is_shadowed("Array")
        {
            return None;
        }
        let span = self.span(member.span.start, member.span.end);
        let unknown_ty = self.erase_at(ErasureReason::RuntimeNarrowing, span, "Array.isArray");
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let value_name = self.intern_source_name("value");
        let mut closure_body = Body::new(None, span);
        let value_local = closure_body.push_local(LocalDecl {
            name: Some(value_name),
            ty: unknown_ty,
            mutable: false,
            span,
        });
        closure_body.params.push(value_local);
        let value = closure_body.push_expr(Expr {
            kind: ExprKind::Local(value_local),
            ty: unknown_ty,
            span,
        });
        let result = closure_body.push_expr(Expr {
            kind: ExprKind::UnknownIs {
                value,
                kind: UnknownKind::Array,
            },
            ty: bool_ty,
            span,
        });
        closure_body.push_stmt(Stmt::Return(Some(result)));
        let body_id = self.ctx.krate.push_body(closure_body);
        let closure_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: vec![unknown_ty],
            rest: None,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty: bool_ty,
            is_async: false,
            may_throw: false,
        }));
        Some(outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: vec![Param {
                    name: value_name,
                    local: value_local,
                    ty: unknown_ty,
                    span,
                }],
                rest: None,
                required_params: None,
                return_ty: bool_ty,
                captures: Vec::new(),
                body: body_id,
                name: None,
                length: None,
                function_item: None,
                this_binding: smelt_hir::ClosureThis::Own,
                span,
            }),
            ty: closure_ty,
            span,
        }))
    }

    /// Lower an `EnumName.Member` read to the member's const-folded literal.
    ///
    /// TypeScript enums have no distinct Smelt runtime representation; each
    /// member is a compile-time constant collected by `collect_module_enums`.
    /// A read of a known member therefore inlines the same numeric or string
    /// literal a manual `const` would, so ordinary enum usage compiles without a
    /// dedicated enum type. Returns `None` for a non-enum receiver or an
    /// unknown member so the caller continues with the general member paths
    /// (a namespace merged into the enum declares the other names).
    ///
    /// # Errors
    /// A member of an enum declared in this module whose initializer is not a
    /// constant Smelt folds (a TypeScript computed member) is unsupported,
    /// reported as that rather than as an unresolved enum name.
    pub(in crate::lowering) fn enum_member_read(
        &self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if member.optional {
            return Ok(None);
        }
        let Some(facts) = self.enum_named(&member.object) else {
            return Ok(None);
        };
        let property = member.property.name.as_str();
        let Some(value) = facts.members.get(property) else {
            if facts.unfolded.iter().any(|name| name == property) {
                return Err(SmeltError::unsupported(
                    self.span(member.span.start, member.span.end),
                    format!(
                        "enum member `{}.{property}` is computed: its initializer is not a constant expression Smelt can fold",
                        Self::dotted_name(&member.object).unwrap_or_default()
                    ),
                ));
            }
            return Ok(None);
        };
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Literal(value.literal.clone()),
            ty: value.ty,
            span: self.span(member.span.start, member.span.end),
        })))
    }

    /// Lower supported well-known `Symbol.<name>` member reads.
    ///
    /// `Symbol.iterator` in VALUE position is a symbol, exactly like
    /// `Symbol('d')` or `Symbol.for('d')`: `typeof Symbol.iterator` is
    /// `'symbol'`, it can be stored in a variable, handed to a predicate, and
    /// compared for identity. So it lowers to `Literal::Symbol` carrying the
    /// shared value spelling, not to the property-key string it indexes —
    /// lowering it as the key made every non-key use answer "string".
    ///
    /// The key half is a separate question, and one shared table
    /// ([`smelt_stdlib::well_known_symbols`]) relates the two: a static computed
    /// key (`[Symbol.asyncIterator]`) folds to the storage key through
    /// [`crate::lowering::ty::computed_key_symbols::well_known_symbol_key`], and
    /// a *runtime* symbol value used as a key resolves to the same storage key
    /// in the generated prelude's property-key coercion. Because both sides read
    /// one table, `obj[Symbol.asyncIterator]` still indexes the field declared
    /// by `[Symbol.asyncIterator]()`.
    pub(in crate::lowering) fn symbol_static_member(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        if !self.names_host(object.name.as_str(), "Symbol") {
            return None;
        }
        let spelling = crate::lowering::ty::computed_key_symbols::well_known_symbol_value_spelling(
            member.property.name.as_str(),
        )?;
        // The same `symbol` type the `Symbol()` / `Symbol.for()` calls have.
        let ty = self.ctx.krate.types.intern(Type::Symbol);
        Some(body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Symbol(spelling)),
            ty,
            span: self.span(member.span.start, member.span.end),
        }))
    }

    /// Lower supported `Object.<fn>` member references to first-class callables.
    ///
    /// Remeda commonly passes static object helpers into `purry`, e.g.
    /// `purry(Object.fromEntries, args)`. Direct-call lowering handles
    /// `Object.fromEntries(value)`, while this path gives bare member
    /// references a callable shape and the correct `.length` arity.
    pub(in crate::lowering) fn object_static_function_member(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        outer_body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        // `Reflect.ownKeys` is the own-key projection `Object.keys` is, with
        // symbol keys included, so its value form is the same adapter; its
        // `(string | symbol)[]` answer keeps erased elements, as the call's does.
        if self.names_host(object.name.as_str(), "Reflect") && member.property.name == "ownKeys" {
            let own_key_ty = self.erase_with(ErasureReason::UnmodeledType, "Reflect.ownKeys key");
            let own_keys_list_ty = self.ctx.krate.types.intern(Type::List(own_key_ty));
            return Some(self.object_static_closure(member, 1, own_keys_list_ty, outer_body));
        }
        if !self.names_host(object.name.as_str(), "Object") {
            return None;
        }
        let (arity, return_ty) = match member.property.name.as_str() {
            name @ ("keys" | "values" | "entries" | "fromEntries") => {
                (1, self.erase_with(ErasureReason::UntypedBuiltin, name))
            }
            "is" | "hasOwn" => (2, self.ctx.krate.types.intern(Type::Bool)),
            _ => return None,
        };
        Some(self.object_static_closure(member, arity, return_ty, outer_body))
    }

    /// Build an opaque closure for a supported static `Object` member reference.
    pub(in crate::lowering) fn object_static_closure(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        arity: usize,
        return_ty: smelt_hir::TypeId,
        outer_body: &mut Body,
    ) -> smelt_hir::ExprId {
        let span = self.span(member.span.start, member.span.end);
        // not a new erasure: names the parameter type of a synthesized runtime
        // helper closure (any JS value is accepted); the result's erasure is
        // recorded by the caller.
        let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
        let mut closure_body = Body::new(None, span);
        let mut params = Vec::new();
        let mut param_tys = Vec::new();
        for index in 0..arity {
            let name = self.intern_source_name(&format!("arg{index}"));
            let local = closure_body.push_local(LocalDecl {
                name: Some(name),
                ty: unknown,
                mutable: false,
                span,
            });
            closure_body.params.push(local);
            params.push(Param {
                name,
                local,
                ty: unknown,
                span,
            });
            param_tys.push(unknown);
        }
        let projection = match member.property.name.as_str() {
            "fromEntries" if arity == 1 => Some(DictProjectionOp::FromEntries),
            "keys" if arity == 1 => Some(DictProjectionOp::Keys),
            "values" if arity == 1 => Some(DictProjectionOp::Values),
            "entries" if arity == 1 => Some(DictProjectionOp::Entries),
            "ownKeys" if arity == 1 => Some(DictProjectionOp::OwnKeys),
            _ => None,
        };
        // `Object.is` and `Object.hasOwn` run their direct calls' ops over
        // the parameters: `SameValue` equality, the own-key check.
        let same_value_or_own_key = match (member.property.name.as_str(), params.as_slice()) {
            ("is" | "hasOwn", [first, second]) => {
                let read = |reads_into: &mut Body, param: &Param| {
                    reads_into.push_expr(Expr {
                        kind: ExprKind::Local(param.local),
                        ty: param.ty,
                        span,
                    })
                };
                let lhs = read(&mut closure_body, first);
                let rhs = read(&mut closure_body, second);
                if member.property.name == "is" {
                    Some(closure_body.push_expr(Expr {
                        kind: ExprKind::BinOp {
                            op: BinOp::StrictEq,
                            lhs,
                            rhs,
                        },
                        ty: return_ty,
                        span,
                    }))
                } else {
                    self.object_has_own_expr(member.span, &mut closure_body, lhs, rhs)
                        .ok()
                        .flatten()
                }
            }
            _ => None,
        };
        let result = if let Some(result) = same_value_or_own_key {
            result
        } else if let Some(op) = projection {
            let string_ty = self.ctx.krate.types.intern(Type::String);
            let dict_ty = self.ctx.krate.types.intern(Type::Dict(string_ty, unknown));
            let argument_local = params.first().map_or_else(
                || {
                    closure_body.push_local(LocalDecl {
                        name: Some(self.intern_source_name("arg0")),
                        ty: unknown,
                        mutable: false,
                        span,
                    })
                },
                |param| param.local,
            );
            let argument = closure_body.push_expr(Expr {
                kind: ExprKind::Local(argument_local),
                ty: unknown,
                span,
            });
            // `Reflect.ownKeys` reads the erased receiver itself, as its call
            // does: a record view of it could not ask a proxy's `ownKeys` trap.
            let dict = if matches!(
                op,
                DictProjectionOp::FromEntries | DictProjectionOp::OwnKeys
            ) {
                argument
            } else {
                closure_body.push_expr(Expr {
                    kind: ExprKind::UnknownCast {
                        value: argument,
                        target: dict_ty,
                    },
                    ty: dict_ty,
                    span,
                })
            };
            let ty = match op {
                DictProjectionOp::FromEntries => dict_ty,
                DictProjectionOp::Keys | DictProjectionOp::ForInKeys => {
                    self.ctx.krate.types.intern(Type::List(string_ty))
                }
                // `Reflect.ownKeys` answers `(string | symbol)[]`, so its
                // element type is the erased carrier -- see
                // `object_projection_call`.
                DictProjectionOp::OwnKeys => self.ctx.krate.types.intern(Type::List(unknown)),
                // Symbol keys come back as erased symbol VALUES, not descriptions,
                // so re-indexing the receiver with one still resolves to the
                // internal `__smelt_symbol:` key. See `object_projection_call`.
                DictProjectionOp::Symbols => self.ctx.krate.types.intern(Type::List(unknown)),
                DictProjectionOp::Values => self.ctx.krate.types.intern(Type::List(unknown)),
                DictProjectionOp::Entries => {
                    let entry_ty = self
                        .ctx
                        .krate
                        .types
                        .intern(Type::Tuple(vec![string_ty, unknown]));
                    self.ctx.krate.types.intern(Type::List(entry_ty))
                }
            };
            closure_body.push_expr(Expr {
                kind: ExprKind::DictProjection { op, dict },
                ty,
                span,
            })
        } else {
            closure_body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::None),
                ty: return_ty,
                span,
            })
        };
        closure_body.push_stmt(Stmt::Return(Some(result)));
        let body = self.ctx.krate.push_body(closure_body);
        let ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: param_tys,
            rest: None,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty,
            is_async: false,
            may_throw: false,
        }));
        outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params,
                rest: None,
                required_params: None,
                return_ty,
                captures: Vec::new(),
                body,
                name: None,
                length: None,
                function_item: None,
                this_binding: smelt_hir::ClosureThis::Own,
                span,
            }),
            ty,
            span,
        })
    }

    /// Lower a `receiver.__proto__` *read* to the prototype accessor.
    ///
    /// `__proto__` is not an ordinary property: it is an accessor inherited from
    /// `Object.prototype` whose getter is `Object.getPrototypeOf(Object(this))`.
    /// Lowering it as a field read answered an own slot (usually absent, so
    /// `undefined`) instead of the prototype. It shares HIR with
    /// `Object.getPrototypeOf`, differing only in `own_slot_shadows`: a value
    /// with a `null` prototype does not inherit the accessor at all, so a
    /// `__proto__` write there really does create an own property that the read
    /// must answer first.
    ///
    /// Writes are excluded by the caller — `obj.__proto__ = v` keeps its existing
    /// store lowering, which is what makes the null-prototype own slot exist.
    fn proto_accessor_read(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        receiver: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let span = self.span(member.span.start, member.span.end);
        let unknown_ty = self.erase_at(ErasureReason::ByName, span, "__proto__");
        let value = if Self::expr_ty(body, receiver) == unknown_ty {
            receiver
        } else {
            body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: receiver,
                    target: unknown_ty,
                },
                ty: unknown_ty,
                span,
            })
        };
        Some(body.push_expr(Expr {
            kind: ExprKind::PrototypeSentinel {
                value,
                own_slot_shadows: true,
            },
            ty: unknown_ty,
            span,
        }))
    }

    /// Lower `X.prototype` for a host global constructor `X` (`Date`, `Map`,
    /// `TypeError`, `Blob`, ...) as the global value at that path.
    ///
    /// The runtime answers one prototype object per host class there, the same
    /// object `Object.getPrototypeOf` reflects for an instance, so
    /// `Object.getPrototypeOf(new Date()) === Date.prototype` holds. Reading it
    /// through the value `X` lowers to instead went wrong for every host whose
    /// name is also a type: `Date` lowers to a default `SmeltDate`, which has no
    /// `prototype` field (docs/design/class-prototypes.md, section 7). A name the
    /// module declares shadows the global and answers `None`, as do the
    /// namespace objects (`Math`, `JSON`), which have no prototype.
    fn host_prototype_read(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let host = self.host_global(&member.object)?;
        let name = host.name();
        if !smelt_stdlib::is_global_function_value(name)
            || !name.starts_with(|first: char| first.is_ascii_uppercase())
        {
            return None;
        }
        // The global path names the value, as `crypto.subtle` names a
        // sub-namespace: the runtime answers it from the one prototype table.
        let ty = self.erase_with(ErasureReason::ByName, "host prototype");
        Some(body.push_expr(Expr {
            kind: ExprKind::BuiltinNamespace {
                name: format!("{name}.prototype"),
            },
            ty,
            span: self.span(member.span.start, member.span.end),
        }))
    }

    /// Lower opaque static Object metadata reads such as `Object.prototype`.
    pub(in crate::lowering) fn object_static_member(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        if member.property.name != "prototype" {
            return None;
        }
        if !self.names_host(object.name.as_str(), "Object") {
            return self.host_prototype_read(member, body);
        }
        let ty = self.erase_with(ErasureReason::ByName, "Object.prototype");
        // `Object.prototype` is a sentinel string so prototype comparisons
        // (`proto === Object.prototype`) survive type erasure and distinguish
        // plain objects from arrays/null. Pairs with `object_get_prototype_of_call`.
        Some(body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String("__smelt_proto:object".to_owned())),
            ty,
            span: self.span(member.span.start, member.span.end),
        }))
    }

    /// Lower supported TypeScript `Number.<constant>` reads.
    ///
    /// Test tables commonly use these global numeric constants as literal
    /// values, so they can be represented directly in HIR without resolving
    /// `Number` as a user-defined namespace.
    pub(in crate::lowering) fn number_static_constant(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        if !self.names_host(object.name.as_str(), "Number") {
            return None;
        }
        let value = smelt_stdlib::number_constant(member.property.name.as_str())?;
        let ty = self.ctx.krate.types.intern(Type::Float);
        Some(body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Float(value)),
            ty,
            span: self.span(member.span.start, member.span.end),
        }))
    }

    /// [`Self::number_predicate_member_expression`] where a value of
    /// `type_hint` is expected: a function type (or a callable read of one)
    /// gives the predicate its first parameter's type. `None` when there is no
    /// function hint or `member` names no `Number.*` predicate.
    pub(in crate::lowering) fn number_predicate_member_with_hint(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        outer_body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let hint = type_hint?;
        // Only a `Number.*` predicate reads the hint: resolving a callable
        // hint for any other member could record an erasure it never uses.
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        if !self.names_host(object.name.as_str(), "Number")
            || !matches!(
                member.property.name.as_str(),
                "isFinite" | "isInteger" | "isSafeInteger" | "isNaN"
            )
        {
            return None;
        }
        let function_ty = self.function_member_type(hint).unwrap_or(hint);
        let Some(Type::Function(function)) = self.ctx.krate.types.get(function_ty) else {
            return None;
        };
        let param_hint = function.params.first().copied()?;
        self.number_predicate_member_expression(member, Some(param_hint), outer_body)
    }

    /// Lower a `Number.isNaN` / `Number.isFinite` / `Number.isInteger` member
    /// reference (used as a value, not called) to a first-class predicate closure.
    ///
    /// Utility libraries pass these predicates as callbacks (e.g. Remeda's
    /// `when(Number.isNaN, …)`). The direct-call form `Number.isNaN(x)` is
    /// handled by `number_predicate_call`; a bare member reference must become a
    /// callable `(value) => <NumericPredicate>(value)` value instead of resolving
    /// `Number` as an ordinary (unresolved) identifier and reading a field on it.
    ///
    /// `param_hint` is the parameter type the context expects the predicate to
    /// take (the element type of `xs.map(Number.isNaN)`, the parameter of a
    /// callback slot). The `Number.*` predicates never coerce, so the closure
    /// takes that type as it is and tests the value at it, as the direct call
    /// does: over `unknown[]`, `"NaN"` and `undefined` answer `false`. A
    /// `number` parameter made the call site convert each element first and
    /// answer for the converted value. With no usable hint the parameter stays
    /// `number` (`Number.isSafeInteger`: the erased value it tests at run time).
    pub(in crate::lowering) fn number_predicate_member_expression(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        param_hint: Option<smelt_hir::TypeId>,
        outer_body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        if !self.names_host(object.name.as_str(), "Number") {
            return None;
        }
        let op = match member.property.name.as_str() {
            "isFinite" => NumericPredicateOp::IsFinite,
            "isInteger" => NumericPredicateOp::IsInteger,
            "isSafeInteger" => NumericPredicateOp::IsSafeInteger,
            "isNaN" => NumericPredicateOp::IsNaN,
            _ => return None,
        };
        let span = self.span(member.span.start, member.span.end);
        // `Number.isSafeInteger` performs no ToNumber step, so its callable form
        // must accept an ERASED value and test the runtime tag. Typing the
        // parameter `number` would coerce at the call site and make
        // `['1'].every(Number.isSafeInteger)` answer `true`, the same defect the
        // direct-call path avoids.
        // A type parameter or `never` is no value type the predicate can test.
        let param_hint = param_hint.filter(|hint| {
            !matches!(
                self.ctx.krate.types.get(*hint),
                Some(Type::TypeParam { .. } | Type::Mapped(_) | Type::Never)
            )
        });
        let number_ty = if let Some(hint) = param_hint {
            hint
        } else if matches!(op, NumericPredicateOp::IsSafeInteger) {
            self.erase_at(
                ErasureReason::RuntimeNarrowing,
                span,
                "Number.isSafeInteger",
            )
        } else {
            self.ctx.krate.types.intern(Type::Float)
        };
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let value_name = self.intern_source_name("value");
        let mut closure_body = Body::new(None, span);
        let value_local = closure_body.push_local(LocalDecl {
            name: Some(value_name),
            ty: number_ty,
            mutable: false,
            span,
        });
        closure_body.params.push(value_local);
        let value_expr = closure_body.push_expr(Expr {
            kind: ExprKind::Local(value_local),
            ty: number_ty,
            span,
        });
        let result = closure_body.push_expr(Expr {
            kind: ExprKind::NumericPredicate {
                op,
                operand: value_expr,
            },
            ty: bool_ty,
            span,
        });
        closure_body.push_stmt(Stmt::Return(Some(result)));
        let body_id = self.ctx.krate.push_body(closure_body);
        let closure_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: vec![number_ty],
            rest: None,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty: bool_ty,
            is_async: false,
            may_throw: false,
        }));
        Some(outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: vec![Param {
                    name: value_name,
                    local: value_local,
                    ty: number_ty,
                    span,
                }],
                rest: None,
                required_params: None,
                return_ty: bool_ty,
                captures: Vec::new(),
                body: body_id,
                name: None,
                length: None,
                function_item: None,
                this_binding: smelt_hir::ClosureThis::Own,
                span,
            }),
            ty: closure_ty,
            span,
        }))
    }

    /// Lower the small Node `process` surface used by checked package probes.
    pub(in crate::lowering) fn node_process_static_member(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        if self.is_process_version_member(&member.object) {
            let ty = self.ctx.krate.types.intern(Type::String);
            return Some(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(
                    smelt_stdlib::NODE_PROFILE_VERSION_STRING.to_owned(),
                )),
                ty,
                span: self.span(member.span.start, member.span.end),
            }));
        }
        if member.property.name == "argv"
            && matches!(&member.object, Expression::Identifier(identifier) if self.names_host(identifier.name.as_str(), "process"))
            && !self.scope.is_bound("process")
        {
            // `process.argv` is `string[]` (`@types/node`): the run's real
            // arguments, never the profile record's missing field, which read
            // as `undefined` and made `process.argv.slice(2)` throw.
            return Some(
                self.process_argv_value(self.span(member.span.start, member.span.end), body),
            );
        }
        if self.is_process_env(member) {
            return Some(
                self.process_env_value(self.span(member.span.start, member.span.end), body),
            );
        }
        if let Some(stderr) = self.process_stream_member(member) {
            let ty = self.erase_with(ErasureReason::ByName, "process stream");
            return Some(body.push_expr(Expr {
                kind: ExprKind::ProcessStream { stderr },
                ty,
                span: self.span(member.span.start, member.span.end),
            }));
        }
        if self.is_process_env_member(member) {
            // `process.env.X` is `string | undefined` in TypeScript, typed here
            // as `Optional(String)` so `process.env.PORT ?? 3000` keeps both
            // arms. A variable is read from the real environment: a program
            // that serves has to see its `PORT`. The timezone is the exception: the
            // profile fixes it, because the date runtime computes in that zone
            // whatever the host's `TZ` says, and a program must read the zone
            // its dates are actually in.
            let string_ty = self.ctx.krate.types.intern(Type::String);
            let span = self.span(member.span.start, member.span.end);
            let optional_ty =
                smelt_hir::type_normalize::optional_of(&mut self.ctx.krate.types, string_ty);
            // Environment names are case-sensitive: only `TZ` is the zone.
            let kind = if self.is_process_env_field(member, "TZ") {
                ExprKind::Literal(Literal::String(
                    smelt_stdlib::NODE_PROFILE_TIMEZONE.to_owned(),
                ))
            } else {
                ExprKind::ProcessEnvRead {
                    name: member.property.name.as_str().to_owned(),
                }
            };
            return Some(body.push_expr(Expr {
                kind,
                ty: optional_ty,
                span,
            }));
        }
        None
    }

    /// Return true for the specific `process.version` member expression.
    pub(in crate::lowering) fn is_process_version_member(&self, object: &Expression<'_>) -> bool {
        let Expression::StaticMemberExpression(member) = object else {
            return false;
        };
        matches!(&member.object, Expression::Identifier(identifier) if self.names_host(identifier.name.as_str(), "process"))
            && member.property.name == "version"
    }

    /// Whether `member` is `process.stdout` (`Some(false)`) or
    /// `process.stderr` (`Some(true)`).
    pub(in crate::lowering) fn process_stream_member(
        &self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
    ) -> Option<bool> {
        let stderr = match member.property.name.as_str() {
            "stdout" => false,
            "stderr" => true,
            _ => return None,
        };
        matches!(&member.object, Expression::Identifier(identifier) if self.names_host(identifier.name.as_str(), "process"))
            .then_some(stderr)
    }

    /// Whether `member` is `process.env`.
    fn is_process_env(&self, member: &oxc::ast::ast::StaticMemberExpression<'_>) -> bool {
        member.property.name == "env"
            && matches!(&member.object, Expression::Identifier(identifier) if self.names_host(identifier.name.as_str(), "process"))
    }

    /// `process.argv`, a `string[]`.
    pub(in crate::lowering) fn process_argv_value(
        &mut self,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let ty = self.ctx.krate.types.intern(Type::List(string_ty));
        body.push_expr(Expr {
            kind: ExprKind::ProcessArgv,
            ty,
            span,
        })
    }

    /// `process.env` as a value: `string | undefined` by name, as `@types/node` declares it.
    pub(in crate::lowering) fn process_env_value(
        &mut self,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let types = &mut self.ctx.krate.types;
        let string_ty = types.intern(Type::String);
        let value_ty = smelt_hir::type_normalize::optional_of(types, string_ty);
        let ty = types.intern(Type::Dict(string_ty, value_ty));
        body.push_expr(Expr {
            kind: ExprKind::ProcessEnv,
            ty,
            span,
        })
    }

    /// Return true for any static `process.env.<field>` member expression.
    pub(in crate::lowering) fn is_process_env_member(
        &self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
    ) -> bool {
        let Expression::StaticMemberExpression(env_member) = &member.object else {
            return false;
        };
        self.is_process_env(env_member)
    }

    /// Return true for a specific static `process.env.<field>` member expression.
    pub(in crate::lowering) fn is_process_env_field(
        &self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        field: &str,
    ) -> bool {
        member.property.name == field && self.is_process_env_member(member)
    }

    /// The value `receiver[key]` reads, at the type the tests and assignments
    /// around it leave.
    pub(in crate::lowering) fn computed_member_value(
        &mut self,
        member: &oxc::ast::ast::ComputedMemberExpression<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let read = self.computed_member(member, body)?;
        let read = self.keyed_read_into_optional_slot(read, type_hint, body);
        let own = MemberRead::of_computed(member);
        Ok(self.checker_narrowed_read(member.span, Some(own), read, body))
    }

    /// The value `object.#name` reads, at the type the tests and assignments
    /// around it leave.
    pub(in crate::lowering) fn private_member_value(
        &mut self,
        member: &oxc::ast::ast::PrivateFieldExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let read = self.private_field_member(
            &member.object,
            member.field.name.as_str(),
            member.span,
            body,
        )?;
        let own = MemberRead::of_private(member.object.span());
        Ok(self.checker_narrowed_read(member.span, Some(own), read, body))
    }

    /// Lower a computed member access expression to the place it names, at its
    /// declared type.
    pub(in crate::lowering) fn computed_member(
        &mut self,
        member: &oxc::ast::ast::ComputedMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some((name, false)) = self.resolve_static_computed_key_name_expr(&member.expression)
            && let Some(expr) = self.super_member_read(&member.object, &name, member.span, body)?
        {
            return Ok(expr);
        }
        if let Some(expr) = self.dynamic_math_member_expression(member, body) {
            return Ok(expr);
        }
        // A computed read off the global object (`globalThis[key]`). A statically
        // known string-literal key that names a modeled JavaScript global is
        // normalized to the concrete builtin value; any other key is a genuine
        // dynamic global-object lookup handled by `global_alias_computed_read`.
        if self.expr_is_global_alias(&member.object) {
            return self.global_alias_computed_read(member, body);
        }
        if let Some(expr) = self.enum_reverse_mapping_read(member, body)? {
            return Ok(expr);
        }
        // An absent `o` ends `o?.[key()]` and `o?.a[key()]` before the key runs.
        if !Self::is_effect_free_operand(&member.expression)
            && let Some(tested) = self.value_tested_before_key(member)
            && let Some(expr) =
                self.where_link_present(tested, member.span, body, |this, arena| {
                    this.computed_member(member, arena)
                })?
        {
            return Ok(expr);
        }
        // A bracket read probing an assertion view reads the erased value
        // (see `lowering::assertion_views`).
        let receiver = match self.assertion_view_read(&member.object, body) {
            Some(view) => view,
            None => self.expression(&member.object, body)?,
        };
        let receiver = self.narrowed_receiver(receiver, body);
        let receiver = if member.optional {
            receiver
        } else {
            self.erased_receiver(&member.object, receiver, body)
        };
        // A computed key that resolves to a STATIC member name is an ordinary
        // member read written with brackets, so it lowers to the same `Field` a
        // dot access would. This is what makes a symbol-keyed member usable:
        // `class C { get [KEY]() { .. } }` declares a member whose name is the
        // symbol's synthetic key, and `c[KEY]` has to find it. Without this the
        // declaration lowered and the read did not, so the program answered
        // `undefined` for a member that exists.
        //
        // Placed after the receiver and BEFORE the index so a decline costs no
        // stray lowered expression: the receiver is lowered once either way, and
        // the key expression is only lowered on the path that uses it.
        if let Some(expr) = self.static_computed_member_read(member, receiver, body)? {
            return Ok(expr);
        }
        let index = self.expression(&member.expression, body)?;
        let receiver_ty = Self::expr_ty(body, receiver);
        let optional_access = member.optional
            || matches!(
                self.ctx.krate.types.get(receiver_ty),
                Some(Type::Optional(..))
            );
        let access_receiver_ty = self.optional_receiver_inner_type(receiver_ty);
        // A statically-negative bracket index on an array, string, or tuple is a
        // JavaScript property lookup that never names an element, so the read is
        // `undefined` regardless of whether the receiver is optional. Lower it to
        // an honest optional `None` instead of rejecting or wrapping like `.at`.
        // (Write targets are intercepted earlier as property-store no-ops.)
        if self.is_negative_sequence_bracket_index(access_receiver_ty, index, body) {
            return self.lower_negative_sequence_bracket_read(
                access_receiver_ty,
                member.span,
                body,
            );
        }
        // A TUPLE read through an `Optional` receiver. Its element is picked
        // statically, so the read is the ordinary tuple projection on the
        // present value: `x?.[i]` yields it when present and `undefined`
        // otherwise, while a plain `x[i]` is the source asserting presence
        // (`tsc` accepted it only because it believed `x` present; Smelt knows
        // more, e.g. `(m[a] || m[b]) as Tuple`), so it narrows and projects.
        let receiver = if optional_access
            && matches!(
                self.ctx.krate.types.get(receiver_ty),
                Some(Type::Optional(..))
            )
            && matches!(
                self.ctx.krate.types.get(access_receiver_ty),
                Some(Type::Tuple(_))
            ) {
            let present = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: receiver },
                ty: access_receiver_ty,
                span: self.span(member.object.span().start, member.object.span().end),
            });
            if member.optional
                && let Some(Type::Tuple(items)) =
                    self.ctx.krate.types.get(access_receiver_ty).cloned()
            {
                let tuple_index = self.static_tuple_index(index, body, items.len(), member.span)?;
                let ty = items.get(tuple_index).copied().ok_or_else(|| {
                    SmeltError::unsupported(
                        self.span(member.span.start, member.span.end),
                        "tuple index is out of range",
                    )
                })?;
                let read = body.push_expr(Expr {
                    kind: ExprKind::TupleIndex {
                        tuple: present,
                        index: tuple_index,
                    },
                    ty,
                    span: self.span(member.span.start, member.span.end),
                });
                return Ok(self.wrap_optional_receiver_method(receiver, read, member.span, body));
            }
            present
        } else {
            receiver
        };
        let optional_access = optional_access && Self::expr_ty(body, receiver) == receiver_ty;
        // `o?.[key]` of a declared record is the read of the present record,
        // and `undefined` without one.
        if optional_access
            && access_receiver_ty != receiver_ty
            && let Some(ty) =
                self.keyof_record_read_type(access_receiver_ty, Self::expr_ty(body, index))
        {
            let present = body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: receiver },
                ty: access_receiver_ty,
                span: self.span(member.object.span().start, member.object.span().end),
            });
            let read = body.push_expr(Expr {
                kind: ExprKind::Index {
                    receiver: present,
                    index,
                },
                ty,
                span: self.span(member.span.start, member.span.end),
            });
            return Ok(self.wrap_optional_receiver_method(receiver, read, member.span, body));
        }
        if optional_access {
            let value_ty = self.index_type(access_receiver_ty)?;
            let ty = self.optional_chain_result_type(value_ty);
            return Ok(body.push_expr(Expr {
                kind: ExprKind::OptionalIndex {
                    receiver,
                    index,
                    from_end: false,
                },
                ty,
                span: self.span(member.span.start, member.span.end),
            }));
        }
        if let Some(Type::Tuple(items)) = self.ctx.krate.types.get(access_receiver_ty).cloned() {
            let tuple_len = if self.allows_unknown_index_access() {
                usize::MAX
            } else {
                items.len()
            };
            let tuple_index = self.static_tuple_index(index, body, tuple_len, member.span)?;
            let Some(ty) = items.get(tuple_index).copied() else {
                if self.allows_unknown_index_access() {
                    let ty = self.erase_with(ErasureReason::DynamicOperator, "tuple index");
                    return Ok(body.push_expr(Expr {
                        kind: ExprKind::Index { receiver, index },
                        ty,
                        span: self.span(member.span.start, member.span.end),
                    }));
                }
                return Err(SmeltError::unsupported(
                    self.span(member.span.start, member.span.end),
                    "tuple index is out of bounds",
                ));
            };
            return Ok(body.push_expr(Expr {
                kind: ExprKind::TupleIndex {
                    tuple: receiver,
                    index: tuple_index,
                },
                ty,
                span: self.span(member.span.start, member.span.end),
            }));
        }
        if let Some(Type::Union(items)) = self.ctx.krate.types.get(access_receiver_ty).cloned()
            && let Some(max_tuple_len) = items
                .iter()
                .filter_map(|item| match self.ctx.krate.types.get(*item) {
                    Some(Type::Tuple(tuple_items)) => Some(tuple_items.len()),
                    _ => None,
                })
                .max()
        {
            let tuple_len = if self.allows_unknown_index_access() {
                usize::MAX
            } else {
                max_tuple_len
            };
            let tuple_index = self.static_tuple_index(index, body, tuple_len, member.span)?;
            let mut indexed_tys = Vec::new();
            // A tuple arm too short for the index reads `undefined` in
            // JavaScript (`[[h], stash] | [[h]]` read at `[1]` on the second
            // arm). Dropping that arm typed the read as the other arms' element
            // alone (`string[]`, never undefined), so `result[1] ? a : b` folded
            // to `a` and the one-element arm took the stash branch. The read is
            // that type OR `undefined`, which is `Optional`.
            let mut absent_in_an_arm = false;
            for item in items {
                if let Some(Type::Tuple(tuple_items)) = self.ctx.krate.types.get(item) {
                    match tuple_items.get(tuple_index).copied() {
                        Some(ty) if !indexed_tys.contains(&ty) => indexed_tys.push(ty),
                        Some(_) => {}
                        None => absent_in_an_arm = true,
                    }
                }
            }
            if !indexed_tys.is_empty() {
                let ty = match indexed_tys.as_slice() {
                    [single] => *single,
                    _ => self.ctx.krate.types.intern(Type::Union(indexed_tys)),
                };
                let ty = if absent_in_an_arm {
                    smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, ty)
                } else {
                    ty
                };
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Index { receiver, index },
                    ty,
                    span: self.span(member.span.start, member.span.end),
                }));
            }
        }
        if self.can_lower_acknowledged_unknown_index(access_receiver_ty, member.span.start) {
            let ty = self.callback_erase_unless_unknown(
                access_receiver_ty,
                ErasureReason::DynamicOperator,
                "computed index",
            );
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Index { receiver, index },
                ty,
                span: self.span(member.span.start, member.span.end),
            }));
        }
        let index_ty = Self::expr_ty(body, index);
        if let Some(ty) = self.keyof_record_read_type(access_receiver_ty, index_ty) {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Index { receiver, index },
                ty,
                span: self.span(member.span.start, member.span.end),
            }));
        }
        let ty = self.index_type(access_receiver_ty)?;
        let read = body.push_expr(Expr {
            kind: ExprKind::Index { receiver, index },
            ty,
            span: self.span(member.span.start, member.span.end),
        });
        let read = self.record_lookup(read, body);
        Ok(self.checker_tuple_element_read(member.span, member.object.span(), read, body))
    }

    /// Lower `receiver[KEY]` as a member read when `KEY` names a static member.
    ///
    /// `KEY` is resolved by the same folding the class-member DECLARATION side
    /// uses (`resolve_static_computed_key_name_expr`), so a const-bound unique
    /// symbol, a well-known `Symbol.<name>` and a `Symbol.for(..)` registry
    /// symbol all name the member they declared. Answering `None` leaves the
    /// ordinary index lowering in charge, which is what every other key gets.
    ///
    /// The member must actually exist on the receiver's type: a folded key that
    /// names nothing is not a member read, and turning it into one would replace
    /// a runtime lookup with a static error.
    fn static_computed_member_read(
        &mut self,
        member: &oxc::ast::ast::ComputedMemberExpression<'_>,
        receiver: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // A type-only assertion is erased at run time: `(c.req as unknown)[KEY]`
        // reads `KEY` off the request itself. When the asserted value's class
        // declares the symbol member, the read is that member on the typed
        // value; the `unknown` was only there to get past the checker (Hono's
        // `matchedRoutes` behind a `@ts-expect-error`). Any other assertion
        // keeps the erased read.
        let receiver = self
            .asserted_class_value(receiver, body)
            .unwrap_or(receiver);
        let receiver_ty = Self::expr_ty(body, receiver);
        if !matches!(
            self.ctx
                .krate
                .types
                .get(self.optional_receiver_inner_type(receiver_ty)),
            Some(Type::Class { .. })
        ) {
            return Ok(None);
        }
        // SYMBOL keys only. A string or numeric key resolves through the
        // ordinary index lowering, and it has to: a class with an index
        // signature (`[key: string]: T`) answers `class_field_type` for every
        // name, so folding `bag["a"]` into a named field read would take a
        // keyed-store read and turn it into a member that does not exist. A
        // symbol is never an index-signature key, so it is unambiguous -- and it
        // is the case that had no other path.
        let Some((name, true)) = self.resolve_static_computed_key_name_expr(&member.expression)
        else {
            return Ok(None);
        };
        let field = self.intern_symbol_key(&name);
        let access_receiver_ty = self.optional_receiver_inner_type(receiver_ty);
        let Ok(field_ty) = self.class_field_type(access_receiver_ty, field) else {
            return Ok(None);
        };
        let span = self.span(member.span.start, member.span.end);
        let optional_access = member.optional
            || matches!(
                self.ctx.krate.types.get(receiver_ty),
                Some(Type::Optional(..))
            );
        if optional_access {
            let ty = self.optional_chain_result_type(field_ty);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::OptionalField { receiver, field },
                ty,
                span,
            })));
        }
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Field { receiver, field },
            ty: field_ty,
            span,
        })))
    }

    /// The class-typed value under a type assertion to an erased type, or
    /// `None` when `expr` is not such an assertion.
    fn asserted_class_value(
        &self,
        expr: smelt_hir::ExprId,
        body: &Body,
    ) -> Option<smelt_hir::ExprId> {
        let node = body.expr_at(expr)?;
        let (ExprKind::TypeAssert { value } | ExprKind::UnknownCast { value, .. }) = node.kind
        else {
            return None;
        };
        if !matches!(self.ctx.krate.types.get(node.ty), Some(Type::Unknown)) {
            return None;
        }
        matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, value)),
            Some(Type::Class { .. })
        )
        .then_some(value)
    }

    /// Lower explicitly acknowledged `unknown[key]` reads in unknown contexts.
    ///
    /// Runtime indexing into `unknown` is intentionally rejected by the normal
    /// index path. This fallback only covers a read TypeScript's own rejection
    /// of was suppressed (`@ts-expect-error`/`@ts-ignore` on the comment lines
    /// directly above, `tsc`'s rule), which Remeda uses for dynamic accumulator
    /// reads that TypeScript itself cannot prove.
    pub(in crate::lowering) fn unknown_computed_member_with_hint(
        &mut self,
        member: &oxc::ast::ast::ComputedMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !self.has_ts_error_suppression_before(member.span.start) {
            return Ok(None);
        }
        let receiver = self.expression(&member.object, body)?;
        let receiver_ty = Self::expr_ty(body, receiver);
        if !matches!(
            self.ctx.krate.types.get(receiver_ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_) | Type::Class { .. })
        ) {
            return Ok(None);
        }
        let index = self.expression(&member.expression, body)?;
        let ty = self.callback_erase_unless_unknown(
            receiver_ty,
            ErasureReason::DynamicOperator,
            "computed index",
        );
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Index { receiver, index },
            ty,
            span: self.span(member.span.start, member.span.end),
        })))
    }

    /// Return whether source explicitly acknowledges a dynamic unknown index read.
    pub(in crate::lowering) fn can_lower_acknowledged_unknown_index(
        &self,
        receiver_ty: smelt_hir::TypeId,
        start: u32,
    ) -> bool {
        matches!(
            self.ctx.krate.types.get(receiver_ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_) | Type::Class { .. })
        ) && self.has_ts_error_suppression_before(start)
    }

    /// Return whether a TypeScript error-suppression pragma covers this position.
    ///
    /// `tsc` suppresses every diagnostic on the line that follows a
    /// `// @ts-expect-error` or `// @ts-ignore` comment, so a call marked this
    /// way is *intentionally* invalid source: the author is probing runtime
    /// behavior that the static signature rejects (for example calling an
    /// overloaded function with too few arguments). Lowering uses this to
    /// distinguish such deliberate probes from genuine signature mismatches.
    /// Only the contiguous comment-only lines directly above the line
    /// containing `start` are inspected, so a pragma cannot leak past the
    /// statement it annotates onto later code.
    pub(in crate::lowering) fn has_ts_error_suppression_before(&self, start: u32) -> bool {
        let Ok(start) = usize::try_from(start) else {
            return false;
        };
        let Some(prefix) = self.source.get(..start) else {
            return false;
        };
        let mut lines = prefix.lines().rev();
        // Drop the (partial) line that contains `start` itself; the pragma
        // must sit on a preceding line to apply to this one.
        let _current_line = lines.next();
        for line in lines {
            let trimmed = line.trim_start();
            let is_comment_line =
                trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*');
            if !is_comment_line {
                return false;
            }
            if trimmed.contains("@ts-expect-error") || trimmed.contains("@ts-ignore") {
                return true;
            }
        }
        false
    }
}
