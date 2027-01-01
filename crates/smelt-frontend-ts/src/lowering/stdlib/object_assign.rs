//! `Object.assign` onto records, classes and callable values.

use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::js_text::{LONE_SURROGATE_NAME, has_lone_surrogate, js_str_text};
use crate::lowering::support::source_spelling;
use crate::lowering::{ModuleBuilder, SmeltError};
use oxc::ast::ast::{Argument, CallExpression, Expression, ObjectPropertyKind, PropertyKey};
use oxc::span::GetSpan;
use smelt_hir::{
    Body, ErasureReason, Expr, ExprKind, Literal, LocalDecl, Pattern, PropertyLookup, RecordMerge,
    Span, Stmt, Type,
};

/// Static properties and runtime-spread record sources produced when lowering
/// the source arguments of an `Object.assign` onto a callable value.
type CallableAssignSources = (
    Vec<(smelt_hir::Symbol, smelt_hir::ExprId)>,
    Vec<smelt_hir::ExprId>,
);

impl ModuleBuilder<'_> {
    /// Lower a call of `Object.assign` whose result the program drops, when its
    /// target is a function. The call is then only for its effect on the
    /// function; where the result is used, a decorated copy stands for both.
    /// `None`, having lowered nothing, for any other call.
    pub(in crate::lowering) fn object_assign_statement(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        match call.arguments.as_slice() {
            [target, sources @ ..] if !sources.is_empty() && self.calls_object_assign(call) => {
                self.object_assign_function_target(target, sources, call, body)
            }
            _ => Ok(None),
        }
    }

    /// Whether `call` calls the global `Object.assign`.
    fn calls_object_assign(&self, call: &CallExpression<'_>) -> bool {
        matches!(
            &call.callee,
            Expression::StaticMemberExpression(member)
                if member.property.name == "assign"
                    && matches!(&member.object, Expression::Identifier(object)
                        if self.names_host(object.name.as_str(), "Object"))
        )
    }

    /// Lower TypeScript `Object.assign(target, ...sources)` for homogeneous record values.
    pub(in crate::lowering) fn object_assign_call(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !self.calls_object_assign(call) {
            return Ok(None);
        }
        let [target_arg, source_args @ ..] = call.arguments.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "Object.assign requires a target record and at least one source record",
            ));
        };
        if source_args.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "Object.assign requires at least one source record",
            ));
        }

        // `Object.assign(globalThis, { .. })` writes INTO the one shared global
        // object (a dynamic boundary, see `ExprKind::GlobalObject`), so there is
        // no typed record to merge into: each source crosses the boundary and
        // is copied onto the global object in place.
        if let Some(target_expression) = target_arg.as_expression()
            && self.expr_is_global_alias(target_expression)
        {
            let target = self.argument(target_arg, body)?;
            let unknown_ty = self.erase_with(ErasureReason::ByName, "globalThis");
            let mut sources = Vec::with_capacity(source_args.len());
            for source_arg in source_args {
                sources.push(self.argument(source_arg, body)?);
            }
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::DictAssign {
                    target,
                    sources,
                    merge: RecordMerge::Assign,
                },
                ty: unknown_ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }
        // `Object.assign(Box, { PI: 5 })` writes onto the CLASS: each own
        // static it names lands in that static's storage, any other key
        // becomes an own property of the class value, all in place. The class
        // value is the erased object those writes go through
        // (`smelt_index_assign` → `smelt_class_static_write`); the record path
        // below would merge into a copy the class never sees.
        if let Some(target_expression) = target_arg.as_expression()
            && self.names_class_value(target_expression.without_parentheses())
        {
            let target = self.expression(target_expression, body)?;
            let unknown_ty = Self::expr_ty(body, target);
            let mut sources = Vec::with_capacity(source_args.len());
            for source_arg in source_args {
                sources.push(self.argument(source_arg, body)?);
            }
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::DictAssign {
                    target,
                    sources,
                    merge: RecordMerge::Assign,
                },
                ty: unknown_ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }
        if let Some(expr) = self.object_assign_class_target(target_arg, source_args, call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.object_assign_erased_target(target_arg, source_args, call, body)? {
            return Ok(Some(expr));
        }
        if self.object_assign_callable_target_candidate(target_arg, body)
            && Self::object_assign_callable_sources_static(source_args)
        {
            let target = self.argument(target_arg, body)?;
            let target_ty = Self::expr_ty(body, target);
            let resolved = self.type_param_constraint_or_self(target_ty);
            if !matches!(
                self.ctx.krate.types.get(resolved),
                Some(Type::Function(_) | Type::Class { .. })
            ) {
                return Err(SmeltError::unsupported(
                    self.span(target_arg.span().start, target_arg.span().end),
                    "Object.assign callable target must lower to a function or class value",
                ));
            }
            let (props, spreads) = self.object_assign_callable_props(source_args, body)?;
            let unknown_ty = self.erase_with(ErasureReason::UnmodeledType, "callable object");
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::CallableObjectAssign {
                    callable: target,
                    props,
                    spreads,
                },
                ty: unknown_ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }

        if let Some(expr) =
            self.object_assign_function_target(target_arg, source_args, call, body)?
        {
            return Ok(Some(expr));
        }

        let mut sources = Vec::with_capacity(source_args.len());
        let mut record_ty = None;
        for source_arg in source_args {
            let mut source = self.argument(source_arg, body)?;
            let mut source_ty = Self::expr_ty(body, source);
            // A function's own members are read through its erased view.
            let resolved = self.type_param_constraint_or_self(source_ty);
            if matches!(self.ctx.krate.types.get(resolved), Some(Type::Function(_))) {
                source_ty = self.erase_with(ErasureReason::UnmodeledType, "callable object");
                source = body.push_expr(Expr {
                    kind: ExprKind::UnknownCast {
                        value: source,
                        target: source_ty,
                    },
                    ty: source_ty,
                    span: self.span(source_arg.span().start, source_arg.span().end),
                });
            }
            if let Some(source_record_ty) = self.object_assign_record_source_type(source_ty) {
                record_ty = Some(record_ty.map_or(source_record_ty, |earlier| {
                    self.merged_dictionary_type(earlier, source_record_ty)
                }));
            } else if self.object_assign_object_like_source(source_ty) {
                if record_ty.is_none() {
                    record_ty = Some(self.object_assign_generic_record_type());
                }
            } else {
                return Err(SmeltError::unsupported(
                    self.span(source_arg.span().start, source_arg.span().end),
                    "Object.assign sources must be record or object-like values",
                ));
            }
            sources.push(source);
        }

        let Some(record_ty) = record_ty else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                "Object.assign requires record-typed arguments",
            ));
        };
        let mut target = self.argument_with_hint(target_arg, body, Some(record_ty))?;
        // A dictionary target of another value type is still the object the
        // call writes into: JavaScript copies each source ONTO it. Casting the
        // target to the sources' record type built a copy, merged into that,
        // and dropped every added key (`const out = {}; Object.assign(out,
        // { a: 1 })` left `out` empty). The sources are what convert: each is
        // read, never kept, so the merge converts each entry as it copies it
        // (`dict_assign_expr` in `smelt-codegen-rust`), with no copy of the
        // whole source at the target's type in between.
        let target_ty = Self::expr_ty(body, target);
        if target_ty != record_ty
            && matches!(self.ctx.krate.types.get(target_ty), Some(Type::Dict(_, _)))
        {
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::DictAssign {
                    target,
                    sources,
                    merge: RecordMerge::Assign,
                },
                ty: target_ty,
                span: self.span(call.span.start, call.span.end),
            })));
        }
        if Self::expr_ty(body, target) != record_ty
            && self.object_assign_castable_target(Self::expr_ty(body, target))
        {
            target = body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: target,
                    target: record_ty,
                },
                ty: record_ty,
                span: self.span(target_arg.span().start, target_arg.span().end),
            });
        }
        if Self::expr_ty(body, target) != record_ty
            && matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, target)),
                Some(Type::Dict(_, _))
            )
        {
            target = body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: target,
                    target: record_ty,
                },
                ty: record_ty,
                span: self.span(target_arg.span().start, target_arg.span().end),
            });
        }
        if Self::expr_ty(body, target) != record_ty {
            target = body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: target,
                    target: record_ty,
                },
                ty: record_ty,
                span: self.span(target_arg.span().start, target_arg.span().end),
            });
        }

        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::DictAssign {
                target,
                sources,
                merge: RecordMerge::Assign,
            },
            ty: record_ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Whether `expression` evaluates to a class itself (the erased class
    /// value, `ExprKind::ClassValue`): a class name no local shadows, or
    /// `this` in a static field initializer.
    fn names_class_value(&self, expression: &Expression<'_>) -> bool {
        match expression {
            Expression::Identifier(name) => {
                matches!(
                    self.resolve_value(name.name.as_str()),
                    crate::lowering::resolve::ValueBinding::Class
                )
            }
            Expression::ThisExpression(_) => self.static_initializer_this().is_some(),
            _ => false,
        }
    }

    /// Lower `Object.assign(instance, ...sources)` onto a class instance or interface record.
    ///
    /// JavaScript copies each source's own enumerable properties ONTO the
    /// target object, so the instance itself changes. The record path below
    /// cannot express that for a class instance: it casts the target to a
    /// `Dict` — a copy — merges into the copy, and the instance never sees the
    /// writes. Hono's `HonoBase` constructor is the shape
    /// (`const { strict, ...rest } = options; Object.assign(this, rest)`): the
    /// `router` it copies never reached `this`, so every `basePath()`/`route()`
    /// clone kept a default router and mounted routes answered 404.
    ///
    /// A class with an index signature keeps any key, so it takes the path of a
    /// record ([`Self::object_assign_open_record`]). The assignable keys of any
    /// other class instance are its declared own fields (a
    /// struct has nowhere to keep any other key), so the merge lowers to one
    /// guarded field write per field and source:
    /// `if (Object.hasOwn(source, 'f')) target.f = source.f`, the value
    /// converted to the field's declared type. Those are ordinary typed field
    /// writes, so reference-class classification and the field's own typed
    /// conversion apply exactly as for a hand-written `this.f = ...`. The
    /// sources are read through their erased view because their keys are only
    /// known at run time (a rest-destructured options bag); the target never
    /// is.
    ///
    /// The target is a program class OR an interface record, both `Type::Class`
    /// with declared own fields. It is re-read for each write (a by-value
    /// record must be written in place, not through a copy), so only a target
    /// re-reading has no side effect for is taken: `this`, an identifier, or a
    /// static member chain over one (`this.data`); see
    /// [`Self::object_assign_rereadable_target`]. Any other target, or a spread
    /// source, keeps the record path, which merges into a copy.
    fn object_assign_class_target(
        &mut self,
        target_arg: &Argument<'_>,
        source_args: &[Argument<'_>],
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(target_expression) = target_arg.as_expression() else {
            return Ok(None);
        };
        if !Self::object_assign_rereadable_target(target_expression)
            || source_args.iter().any(|arg| arg.as_expression().is_none())
        {
            return Ok(None);
        }
        let target = self.expression(target_expression, body)?;
        let target_ty = Self::expr_ty(body, target);
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(target_ty).cloned() else {
            return Ok(None);
        };
        let span = self.span(call.span.start, call.span.end);
        if self.find_interface(name).is_some() || self.open_dictionary(target_ty).is_some() {
            return self.object_assign_open_record(
                target_expression,
                target,
                source_args,
                span,
                body,
            );
        }
        let fields = self.object_assign_class_fields(name, target_ty);
        if fields.is_empty() {
            return Ok(None);
        }
        // Each source is read key by key at run time (`Object.assign` copies
        // whatever own properties the value has), so it is carried erased.
        let unknown_ty = self.erase_with(ErasureReason::ByName, "Object.assign source");
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        for source_arg in source_args {
            let mut source = self.argument(source_arg, body)?;
            if self.ctx.krate.types.get(Self::expr_ty(body, source)) != Some(&Type::Unknown) {
                source = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: source },
                    ty: unknown_ty,
                    span,
                });
            }
            let source_local = body.push_local(LocalDecl {
                name: Some(self.intern_synthesized_name("smelt_assign_source")),
                ty: unknown_ty,
                mutable: false,
                span,
            });
            let source_pat = body.push_pattern(Pattern::Binding(source_local));
            self.push_current_stmt(
                body,
                Stmt::Let {
                    pat: source_pat,
                    ty: unknown_ty,
                    value: Some(source),
                },
            );
            for (field, field_ty) in &fields {
                // The JavaScript key the source probes, not the field's
                // case-folded Rust name (`timestampIsSet`, not
                // `timestamp_is_set`).
                let Some(key) = source_spelling(&self.ctx.krate, *field).map(str::to_owned) else {
                    continue;
                };
                let probe_read = body.push_expr(Expr {
                    kind: ExprKind::Local(source_local),
                    ty: unknown_ty,
                    span,
                });
                let key_expr = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(key)),
                    ty: string_ty,
                    span,
                });
                let has_key = body.push_expr(Expr {
                    kind: ExprKind::DictContainsKey {
                        dict: probe_read,
                        key: key_expr,
                        lookup: PropertyLookup::Own,
                    },
                    ty: bool_ty,
                    span,
                });
                let source_read = body.push_expr(Expr {
                    kind: ExprKind::Local(source_local),
                    ty: unknown_ty,
                    span,
                });
                let mut value = body.push_expr(Expr {
                    kind: ExprKind::Field {
                        receiver: source_read,
                        field: *field,
                    },
                    ty: unknown_ty,
                    span,
                });
                if *field_ty != unknown_ty {
                    value = body.push_expr(Expr {
                        kind: ExprKind::UnknownCast {
                            value,
                            target: *field_ty,
                        },
                        ty: *field_ty,
                        span,
                    });
                }
                let receiver = self.expression(target_expression, body)?;
                let place = body.push_expr(Expr {
                    kind: ExprKind::Field {
                        receiver,
                        field: *field,
                    },
                    ty: *field_ty,
                    span,
                });
                let then_block = body.push_block(span);
                body.push_stmt_to_block(
                    then_block,
                    Stmt::Assign {
                        target: place,
                        value,
                    },
                );
                self.push_current_stmt(
                    body,
                    Stmt::If {
                        cond: has_key,
                        then_block,
                        else_block: None,
                    },
                );
            }
        }
        Ok(Some(self.expression(target_expression, body)?))
    }

    /// Lower `Object.assign(record, ...sources)` onto a record struct (an
    /// interface or an object literal's record type).
    ///
    /// A record is an open object: a key its type does not declare lives in the
    /// record's open shape (`SmeltOpenShape::extras`), which its own printing,
    /// key enumeration, `in` and JSON read. `Object.assign` copies every own
    /// key of each source onto the target, so the copy goes through the
    /// record's erased view, which is the record itself (a live view): a
    /// declared key writes its field, converted to the field's type, and any
    /// other key joins the open shape. Writing only the declared fields, as the
    /// class path does, dropped the rest (`const g = { x: 1 };
    /// Object.assign(g, { a: 1 })` left `g` without `a`). The call's value is
    /// the target, still typed.
    fn object_assign_open_record(
        &mut self,
        target_expression: &Expression<'_>,
        target: smelt_hir::ExprId,
        source_args: &[Argument<'_>],
        span: Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let unknown_ty = self.erase_with(ErasureReason::ByName, "Object.assign target");
        let erased_target = body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: target },
            ty: unknown_ty,
            span,
        });
        let mut sources = Vec::with_capacity(source_args.len());
        for source_arg in source_args {
            sources.push(self.argument(source_arg, body)?);
        }
        let assign = body.push_expr(Expr {
            kind: ExprKind::DictAssign {
                target: erased_target,
                sources,
                merge: RecordMerge::Assign,
            },
            ty: unknown_ty,
            span,
        });
        self.push_current_stmt(body, Stmt::Expr(assign));
        Ok(Some(self.expression(target_expression, body)?))
    }

    /// Whether `target` can be read again for each field write without a side
    /// effect: `this`, an identifier, or a static member chain over one of
    /// those (`this.data`, `h.data.inner`). A by-value record is written in
    /// place only through such a place; any other target (a call, a computed
    /// key) keeps the record path.
    fn object_assign_rereadable_target(target: &Expression<'_>) -> bool {
        match target {
            Expression::ThisExpression(_) | Expression::Identifier(_) => true,
            Expression::StaticMemberExpression(member) => {
                !member.optional && Self::object_assign_rereadable_target(&member.object)
            }
            Expression::ParenthesizedExpression(inner) => {
                Self::object_assign_rereadable_target(&inner.expression)
            }
            _ => false,
        }
    }

    /// The declared own fields `Object.assign` can write on an instance of
    /// type `target_ty` (a `class`), base classes included, each with its type
    /// as seen through `target_ty`'s type arguments.
    ///
    /// The field list comes from the finished class item when there is one and
    /// otherwise from the in-progress class registry, because the commonest
    /// target, `this` in a constructor, is lowered before its class item
    /// exists. Private names (`#x`) and compiler storage slots are not own
    /// string-keyed properties, so `Object.assign` never writes them; a field
    /// redeclared by a subclass is listed once.
    fn object_assign_class_fields(
        &mut self,
        class: smelt_hir::Symbol,
        target_ty: smelt_hir::TypeId,
    ) -> Vec<(smelt_hir::Symbol, smelt_hir::TypeId)> {
        let mut names: Vec<smelt_hir::Symbol> = Vec::new();
        let mut current = Some(class);
        let mut visited = Vec::new();
        while let Some(symbol) = current {
            if visited.contains(&symbol) {
                break;
            }
            visited.push(symbol);
            let source_name = source_spelling(&self.ctx.krate, symbol).map(str::to_owned);
            let (fields, base) = if let Some(item) = self.class_by_symbol(symbol) {
                (item.fields.clone(), item.base)
            } else if let Some(interface) = self.find_interface(symbol) {
                // An interface record's field list already holds the fields
                // it inherits (`Data extends Named, Counted`).
                (interface.fields.clone(), None)
            } else {
                let fields = source_name
                    .as_deref()
                    .and_then(|name| self.classes.fields(name).cloned())
                    .unwrap_or_default();
                let base = self
                    .classes
                    .base_of_symbol(symbol)
                    .map(|(base, _)| *base)
                    .or_else(|| {
                        source_name
                            .as_deref()
                            .and_then(|name| self.classes.base(name))
                            .map(|(base, _)| *base)
                    });
                (fields, base)
            };
            for field in fields {
                if field.visibility.is_own_property() && !names.contains(&field.name) {
                    names.push(field.name);
                }
            }
            current = base;
        }
        names
            .into_iter()
            .filter_map(|field| {
                self.class_field_type(target_ty, field)
                    .ok()
                    .map(|field_ty| (field, field_ty))
            })
            .collect()
    }

    /// Push `stmt` into the statement block the current expression lowers into.
    fn push_current_stmt(&self, body: &mut Body, stmt: Stmt) {
        self.push_stmt_to_sink(body, stmt);
    }

    /// Return the concrete record type represented by an `Object.assign` source.
    fn object_assign_record_source_type(
        &self,
        source_ty: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        match self.ctx.krate.types.get(source_ty) {
            Some(Type::Dict(_, _)) => Some(source_ty),
            Some(Type::Optional(inner, _)) => self.object_assign_record_source_type(*inner),
            _ => None,
        }
    }

    /// The dictionary that holds the entries of both `earlier` and `later`.
    ///
    /// The merge copies each entry and converts it to the result's type, so two
    /// sources of different value types (`Object.assign({}, counts, names)`)
    /// make a dictionary of either.
    fn merged_dictionary_type(
        &mut self,
        earlier: smelt_hir::TypeId,
        later: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        let types = &self.ctx.krate.types;
        let (Some(&Type::Dict(key, value)), Some(&Type::Dict(later_key, later_value))) =
            (types.get(earlier), types.get(later))
        else {
            return earlier;
        };
        let merged_key = self.joined_inferred_type(vec![key, later_key]);
        let merged_value = self.joined_inferred_type(vec![value, later_value]);
        self.ctx
            .krate
            .types
            .intern(Type::Dict(merged_key, merged_value))
    }

    /// Return whether a source is a TypeScript object surface assignable by `Object.assign`.
    fn object_assign_object_like_source(&self, source_ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(source_ty) {
            Some(Type::Class { .. } | Type::TypeParam { .. } | Type::Mapped(_) | Type::Unknown) => {
                true
            }
            Some(Type::Optional(inner, _)) => self.object_assign_object_like_source(*inner),
            Some(Type::Union(items)) => items
                .iter()
                .copied()
                .all(|item| self.object_assign_object_like_source(item)),
            _ => false,
        }
    }

    /// Return whether an `Object.assign` target can be coerced to the merged record type.
    fn object_assign_castable_target(&self, target_ty: smelt_hir::TypeId) -> bool {
        self.object_assign_object_like_source(target_ty)
            || matches!(self.ctx.krate.types.get(target_ty), Some(Type::None(_)))
    }

    /// Build the fallback record type for object-like assign sources without a record source.
    fn object_assign_generic_record_type(&mut self) -> smelt_hir::TypeId {
        let key_ty = self.ctx.krate.types.intern(Type::String);
        let value_ty = self.erase_with(ErasureReason::UntypedBuiltin, "Object.assign");
        self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty))
    }

    /// Lower `Object.assign(target, ...sources)` onto an erased target: a value
    /// of a type parameter whose constraint is not a function
    /// (`pattern: p extends Matcher`), or an error.
    ///
    /// JavaScript writes each source's own properties INTO the target and
    /// returns that same object, so everything else that holds it sees them.
    /// An erased value's storage is that shared object, so the merge is an
    /// in-place `DictAssign` on it, typed as the target. The record path below
    /// casts the target to a `Dict`, a copy the target never sees, and the
    /// callable path wrapped it as the call slot of a new object. ts-pattern's
    /// `chainable(pattern)` (`Object.assign(pattern, { optional, and, or })`)
    /// took the callable path, so its result lost the matcher's own
    /// symbol-keyed method and no pattern built on it matched.
    ///
    /// The target is evaluated once, whatever it is (`Object.assign(make(), ..)`
    /// merges into the object the call returned). A function-typed target
    /// keeps the callable decoration, where the call slot is the point.
    /// `None`, having lowered nothing, for any other target.
    fn object_assign_erased_target(
        &mut self,
        target_arg: &Argument<'_>,
        source_args: &[Argument<'_>],
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(target_expression) = target_arg.as_expression() else {
            return Ok(None);
        };
        let mark = self.speculation_mark(body);
        let assigned = self.expression(target_expression, body)?;
        let mut target = self.assigned_array(assigned, body);
        let target_ty = Self::expr_ty(body, target);
        // An error keeps any property, and is the same object where its type is not known.
        let is_error = self.is_object_handle(target_ty);
        // An `unknown`/`any` target is erased storage too: es-toolkit's
        // `clone` merges into `Object.create(Object.getPrototypeOf(obj))`,
        // whose class prototype has to survive the merge
        // (docs/design/class-prototypes.md).
        let erased = match self.ctx.krate.types.get(target_ty) {
            Some(Type::Unknown) => true,
            Some(Type::TypeParam { .. } | Type::Mapped(_)) => !matches!(
                self.ctx
                    .krate
                    .types
                    .get(self.type_param_constraint_or_self(target_ty)),
                Some(Type::Function(_))
            ),
            _ => false,
        };
        if !erased && !is_error {
            self.roll_back_to(mark, body);
            return Ok(None);
        }
        // not a new erasure: the object an error is keeps its properties erased
        let ty = self.unknown_type(NotNewErasure::ErasedUpstream);
        if is_error {
            target = body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: target,
                    target: ty,
                },
                ty,
                span: self.span(target_arg.span().start, target_arg.span().end),
            });
        }
        let mut sources = Vec::with_capacity(source_args.len());
        for source_arg in source_args {
            sources.push(self.argument(source_arg, body)?);
        }
        // The result is the target with the sources' members added
        // (`p & { optional, .. }`): typed `p`, a caller instantiating `p`
        // would project it back to `p`'s own members and drop the added ones.
        // It is the erased object itself, so it is typed as the carrier.
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::DictAssign {
                target,
                sources,
                merge: RecordMerge::Assign,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// `target` as the object `Object.assign` writes the indices and the properties
    /// of an array to: the erased value that a guard proved an array, else the live
    /// erased view of the typed array. Any other target is answered as it is.
    fn assigned_array(&mut self, target: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let Some(expr) = body.expr_at(target) else {
            return target;
        };
        let (kind, ty, span) = (expr.kind.clone(), expr.ty, expr.span);
        if !matches!(self.ctx.krate.types.get(ty), Some(Type::List(_))) {
            return target;
        }
        if let ExprKind::UnknownCast { value, .. } = kind
            && self.ctx.krate.types.get(Self::expr_ty(body, value)) == Some(&Type::Unknown)
        {
            return value;
        }
        let erased = self.erase_at(
            ErasureReason::RuntimeNarrowing,
            span,
            "Object.assign target array",
        );
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: target },
            ty: erased,
            span,
        })
    }

    /// Lower `Object.assign(f, ..sources)` onto a function `f`.
    ///
    /// JavaScript writes the sources' members onto `f` itself, so a later
    /// `f.member` reads them, whoever holds `f`. A Rust closure has no members:
    /// the runtime keeps a function's properties by its identity, and the
    /// erased view of `f` is what reaches them, so the members are written
    /// through it in place. The record path merged into a copy that nothing
    /// read again. `None`, having lowered nothing, for a target of another type.
    fn object_assign_function_target(
        &mut self,
        target_arg: &Argument<'_>,
        source_args: &[Argument<'_>],
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(target_expression) = target_arg.as_expression() else {
            return Ok(None);
        };
        let mark = self.speculation_mark(body);
        let function = self.expression(target_expression, body)?;
        let function_ty = Self::expr_ty(body, function);
        let resolved = self.type_param_constraint_or_self(function_ty);
        if !matches!(self.ctx.krate.types.get(resolved), Some(Type::Function(_))) {
            self.roll_back_to(mark, body);
            return Ok(None);
        }
        let unknown_ty = self.erase_with(ErasureReason::UnmodeledType, "callable object");
        let target = body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: function,
                target: unknown_ty,
            },
            ty: unknown_ty,
            span: self.span(target_arg.span().start, target_arg.span().end),
        });
        let mut sources = Vec::with_capacity(source_args.len());
        for source_arg in source_args {
            sources.push(self.argument(source_arg, body)?);
        }
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::DictAssign {
                target,
                sources,
                merge: RecordMerge::Assign,
            },
            ty: unknown_ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Return whether an `Object.assign` target should use callable decoration lowering.
    fn object_assign_callable_target_candidate(
        &self,
        target_arg: &Argument<'_>,
        body: &Body,
    ) -> bool {
        match target_arg {
            Argument::ArrowFunctionExpression(_) | Argument::FunctionExpression(_) => true,
            Argument::Identifier(ident) => {
                if let Some(local) = self.scope.lookup(ident.name.as_str()) {
                    let ty = Self::local_ty(body, local);
                    let resolved = self.type_param_constraint_or_self(ty);
                    return matches!(
                        self.ctx.krate.types.get(resolved),
                        Some(Type::Function(_) | Type::Class { .. })
                    );
                }
                false
            }
            _ => false,
        }
    }

    /// Lower the sources used to decorate a callable value.
    ///
    /// Object-literal sources contribute their static data properties directly
    /// (`props`). A record-typed local identifier source (e.g. remeda's
    /// `Object.assign(dataLast, lazyDefinition)`) has no statically-known keys
    /// once its shape is erased to a `Dict`, so it is emitted as a runtime
    /// `spread`: its own enumerable entries are copied onto the callable object
    /// at construction time. Returns `(props, spreads)`.
    fn object_assign_callable_props(
        &mut self,
        source_args: &[Argument<'_>],
        body: &mut Body,
    ) -> Result<CallableAssignSources, SmeltError> {
        let mut props = Vec::new();
        let mut spreads = Vec::new();
        for source_arg in source_args {
            if let Argument::Identifier(ident) = source_arg
                && self.scope.is_bound(ident.name.as_str())
            {
                let source = self.argument(source_arg, body)?;
                spreads.push(source);
                continue;
            }
            let Argument::ObjectExpression(object) = source_arg else {
                return Err(SmeltError::unsupported(
                    self.span(source_arg.span().start, source_arg.span().end),
                    "Object.assign callable sources must be static object literals",
                ));
            };
            for property in &object.properties {
                let ObjectPropertyKind::ObjectProperty(object_property) = property else {
                    return Err(SmeltError::unsupported(
                        self.span(property.span().start, property.span().end),
                        "Object.assign callable sources do not support spread properties yet",
                    ));
                };
                if object_property.computed || object_property.method {
                    return Err(SmeltError::unsupported(
                        self.span(object_property.span.start, object_property.span.end),
                        "Object.assign callable sources require static data properties",
                    ));
                }
                let key_text = match &object_property.key {
                    PropertyKey::StaticIdentifier(ident) => ident.name.as_str().to_owned(),
                    PropertyKey::StringLiteral(lit) if has_lone_surrogate(lit.value) => {
                        return Err(SmeltError::unsupported(
                            self.span(lit.span.start, lit.span.end),
                            LONE_SURROGATE_NAME,
                        ));
                    }
                    PropertyKey::StringLiteral(lit) => js_str_text(lit.value).into_owned(),
                    _ => {
                        return Err(SmeltError::unsupported(
                            self.span(
                                object_property.key.span().start,
                                object_property.key.span().end,
                            ),
                            "Object.assign callable property keys must be static string keys",
                        ));
                    }
                };
                let value = self.expression(&object_property.value, body)?;
                let name = self.intern_source_name(&key_text);
                props.push((name, value));
            }
        }
        Ok((props, spreads))
    }

    /// Return whether `Object.assign` sources are static enough for callable decoration.
    fn object_assign_callable_sources_static(source_args: &[Argument<'_>]) -> bool {
        source_args.iter().all(|source_arg| {
            matches!(
                source_arg,
                Argument::Identifier(_) | Argument::ObjectExpression(_)
            )
        })
    }
}
