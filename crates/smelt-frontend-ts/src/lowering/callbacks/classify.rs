//! Callback-surface classification: arrow/function callback recognizers,
//! factory predicates, and opaque (local/member) callback values, plus
//! building callbacks from param lists. What a name stands for is decided
//! here; the closure it becomes is built by [`super::forwarding`].

use super::forwarding::{ForwardTarget, ForwardingCallback};
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::js_text::js_str_text;
use crate::lowering::{
    Argument, Body, Expression, FunctionType, HashMap, Item, ModuleBuilder, SmeltError, Type,
};
use oxc::span::GetSpan;
use smelt_hir::ErasureReason;
impl ModuleBuilder<'_> {
    /// Lower a supported arrow callback to a typed expression tree.
    pub(in crate::lowering) fn forwarding_callback(
        &mut self,
        argument: &Argument<'_>,
        expected_param_tys: &[smelt_hir::TypeId],
        body: &mut Body,
    ) -> Result<ForwardingCallback, SmeltError> {
        // A callback produced by a call (`xs.filter(negate(isEven))`) is not
        // modeled here: it is evaluated once, in the enclosing body, and then
        // called. See the callable surface branch of `Self::callback_argument`.
        let name = match argument {
            Argument::Identifier(identifier) => Some((
                identifier.name.as_str(),
                identifier.span.start,
                identifier.span.end,
            )),
            _ => Self::callback_argument_asserted_identifier(argument),
        };
        if let Some((name, start, end)) = name
            && let Some(callback) =
                self.named_callback_reference(name, start, end, expected_param_tys, body)?
        {
            return Ok(callback);
        }
        if let Argument::ArrayExpression(array) = argument
            && let Some(callback) = self.matches_property_iteratee_callback(array, body)?
        {
            return Ok(callback);
        }
        // A local whose type is no function is a callable surface the caller
        // looks at (`Self::callback_identifier_argument`), and so is the result
        // of a call.
        if name.is_none() && !matches!(argument, Argument::CallExpression(_)) {
            return self.selected_callback(argument, expected_param_tys, body);
        }
        Err(SmeltError::unsupported(
            self.span(argument.span().start, argument.span().end),
            "array callback methods currently require arrow function callbacks",
        ))
    }

    /// Resolve a bare identifier callback (`xs.map(fn)`) to a typed callback
    /// expression tree, if the name statically names a callable value.
    ///
    /// Handles, in resolution order:
    /// - a module-level function item, called by name;
    /// - a local/parameter binding whose static type is a `Type::Function`,
    ///   called through a capture;
    /// - an opaque callable value — an import or forward-declared function whose
    ///   body is not visible here — modeled as an [`Self::opaque_member_callback`].
    ///
    /// Returns `Ok(None)` when the name is not a resolvable callable so the
    /// caller can fall through to its remaining forms (or raise its own error).
    /// Typed function signatures and receiver element arguments are preserved so
    /// the generated call keeps its concrete parameter/return types.
    pub(in crate::lowering) fn named_callback_reference(
        &mut self,
        name: &str,
        start: u32,
        end: u32,
        expected_param_tys: &[smelt_hir::TypeId],
        body: &Body,
    ) -> Result<Option<ForwardingCallback>, SmeltError> {
        if let Some(item) = self.items.get(name).copied() {
            let span = self.span(start, end);
            let Item::Function(function) = self.item_ref(item) else {
                return Err(SmeltError::unsupported(
                    span,
                    "array callback function references must resolve to functions",
                ));
            };
            let function_name = function.name;
            let function_params_len = function.params.len();
            let function_return_ty = function.return_ty;
            let function_ty = self.item_expr_type(item, span)?;
            // JavaScript ignores callback arguments beyond the declared
            // parameters, so a reference declaring fewer parameters than the
            // receiver supplies, down to zero (`values.filter(stubTrue)`), is
            // called with just its declared prefix.
            return Ok(Some(ForwardingCallback {
                target: ForwardTarget::Item {
                    function: function_name,
                    ty: function_ty,
                },
                arity: function_params_len.min(expected_param_tys.len()),
                ty: function_return_ty,
            }));
        }
        if let Some(local) = self.scope.lookup(name) {
            let local_ty = Self::local_ty(body, local);
            if let Some(Type::Function(function)) = self.ctx.krate.types.get(local_ty).cloned() {
                return Ok(Some(ForwardingCallback {
                    target: ForwardTarget::Local {
                        local,
                        ty: local_ty,
                    },
                    arity: function.params.len().min(expected_param_tys.len()),
                    ty: function.return_ty,
                }));
            }
        }
        if self.is_opaque_callback_value(name) {
            self.reject_unresolved_callback_import(name, start, end)?;
            return Ok(Some(self.opaque_member_callback(expected_param_tys)));
        }
        Ok(None)
    }

    /// Report a callback that names an import no source file or host module
    /// provides, instead of standing a null callee in for it.
    pub(in crate::lowering) fn reject_unresolved_callback_import(
        &self,
        name: &str,
        span_start: u32,
        span_end: u32,
    ) -> Result<(), SmeltError> {
        self.imports
            .unresolved_value_import(name)
            .map_or(Ok(()), |blocker| {
                Err(SmeltError::missing_stdlib(
                    self.span(span_start, span_end),
                    blocker.to_owned(),
                ))
            })
    }

    /// Lower the lodash array iteratee shorthand `[path, srcValue]` passed as a
    /// callback (`_.find(list, ['key', key])`).
    ///
    /// Lodash-style collection functions accept a two-element array in callback
    /// position as a `matchesProperty(path, srcValue)` predicate: it returns
    /// whether `element[path] === srcValue`. A callable is required in the same
    /// position for native array methods, so an array literal reaching callback
    /// classification can only be this iteratee form. Only a string-literal
    /// path is modeled; other shapes return `Ok(None)` so the caller keeps its
    /// unsupported-callback diagnostic.
    fn matches_property_iteratee_callback(
        &mut self,
        array: &oxc::ast::ast::ArrayExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ForwardingCallback>, SmeltError> {
        let [first, second] = array.elements.as_slice() else {
            return Ok(None);
        };
        let oxc::ast::ast::ArrayExpressionElement::StringLiteral(path) = first else {
            return Ok(None);
        };
        let Some(value_expression) = second.as_expression() else {
            return Ok(None);
        };
        // JavaScript builds the iteratee array once, at the call.
        let source_value = self.expression(value_expression, body)?;
        let value_ty = Self::expr_ty(body, source_value);
        let span = self.span(array.span.start, array.span.end);
        let symbol = self.ctx.krate.symbols.intern("__iteratee_value");
        let local = self.capture_bind_value(source_value, value_ty, symbol, span, body);
        let field = self.intern_source_name(&js_str_text(path.value));
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let field_ty = self.erase_with(ErasureReason::ByName, &js_str_text(path.value));
        Ok(Some(ForwardingCallback {
            target: ForwardTarget::MatchesProperty {
                field,
                field_ty,
                value: local,
                value_ty,
            },
            arity: 1,
            ty: bool_ty,
        }))
    }

    /// The callback an expression selects: a member (`xs.map(o.format)`), a
    /// choice (`xs.map(cond ? f : g)`, `xs.map(f ?? g)`), either under a type
    /// assertion.
    ///
    /// The expression is evaluated once, in the enclosing body, like any
    /// argument: the selection happens before the iteration starts.
    fn selected_callback(
        &mut self,
        argument: &Argument<'_>,
        expected_param_tys: &[smelt_hir::TypeId],
        body: &mut Body,
    ) -> Result<ForwardingCallback, SmeltError> {
        let mark = self.speculation_mark(body);
        let selected = match self.argument(argument, body) {
            Ok(selected) => selected,
            // A member of a package only declared here has no lowered form.
            Err(error)
                if Self::is_member_callback(argument)
                    && error.category != smelt_stdlib::DiagnosticCategory::MissingStdlib =>
            {
                self.roll_back_to(mark, body);
                return Ok(self.opaque_member_callback(expected_param_tys));
            }
            Err(error) => return Err(error),
        };
        let span = self.span(argument.span().start, argument.span().end);
        let (selected, function) = self.present_function_value(selected, span, body);
        let selected_ty = Self::expr_ty(body, selected);
        let symbol = self.ctx.krate.symbols.intern("__selected_callback");
        let local = self.capture_bind_value(selected, selected_ty, symbol, span, body);
        Ok(match function {
            Some(function) => ForwardingCallback {
                target: ForwardTarget::Local {
                    local,
                    ty: selected_ty,
                },
                arity: Self::forwarded_arity(&function, expected_param_tys),
                ty: function.return_ty,
            },
            None => self.opaque_local_callback(local, selected_ty, expected_param_tys),
        })
    }

    /// Whether `argument` reads a member, seen through type assertions.
    fn is_member_callback(argument: &Argument<'_>) -> bool {
        argument.as_expression().is_some_and(|expression| {
            matches!(
                expression.get_inner_expression(),
                Expression::StaticMemberExpression(_)
            )
        })
    }

    /// How many of the receiver's arguments a call of `function` passes on:
    /// JavaScript ignores those beyond the declared parameters.
    fn forwarded_arity(function: &FunctionType, expected_param_tys: &[smelt_hir::TypeId]) -> usize {
        if function.rest.is_some() {
            expected_param_tys.len()
        } else {
            function.params.len().min(expected_param_tys.len())
        }
    }

    /// `value` read as the function it holds, with that function's type.
    ///
    /// TypeScript accepts a `(f | undefined)` value as a callback only where it
    /// proved the function present (`o.format ? xs.map(o.format) : ..`), and
    /// the array method throws a `TypeError` for an absent one, so an optional
    /// function is read as [`smelt_hir::ExprKind::PresentValue`]. A callable
    /// object is read as the function its call signature declares. A value of any
    /// other type is returned as it is.
    pub(in crate::lowering) fn present_function_value(
        &mut self,
        value: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> (smelt_hir::ExprId, Option<FunctionType>) {
        let ty = Self::expr_ty(body, value);
        let (present, undefined, _) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        let Some(function_ty) = self.function_type_of_callable(present) else {
            return (value, None);
        };
        let Some(Type::Function(function)) = self.ctx.krate.types.get(function_ty).cloned() else {
            return (value, None);
        };
        let mut callable = if present == ty {
            value
        } else {
            let absent = if undefined { "undefined" } else { "null" };
            body.push_expr(smelt_hir::Expr {
                kind: smelt_hir::ExprKind::PresentValue {
                    value,
                    message: format!("{absent} is not a function").into(),
                },
                ty: present,
                span,
            })
        };
        if function_ty != present {
            callable = body.push_expr(smelt_hir::Expr {
                kind: smelt_hir::ExprKind::TypeAssert { value: callable },
                ty: function_ty,
                span,
            });
        }
        (callable, Some(function))
    }

    /// The function type a value of type `ty` is called at: a function type
    /// itself, the one call signature of a callable object. `None` for overloads,
    /// which only the arguments of a call can tell apart.
    pub(in crate::lowering) fn function_type_of_callable(
        &mut self,
        ty: smelt_hir::TypeId,
    ) -> Option<smelt_hir::TypeId> {
        match self.ctx.krate.types.get(ty).cloned()? {
            Type::Function(_) => Some(ty),
            Type::Class { name, args } if self.interfaces.call_signatures(name)?.len() == 1 => {
                self.interface_call_signature_type_for_args(name, &args, None, &[])
            }
            _ => None,
        }
    }

    /// Return whether a local's type can hold a callable value handed to an
    /// array method as a named callback.
    ///
    /// `Type::Function` locals are lowered directly elsewhere; this covers the
    /// erased/generic surfaces — `unknown`/`any`, type parameters, and unions
    /// that include a function or erased branch — where the value is genuinely
    /// callable at runtime but lacks a clean static function type.
    pub(in crate::lowering) fn callback_local_value_is_callable_surface(
        &mut self,
        ty: smelt_hir::TypeId,
    ) -> bool {
        self.callback_local_value_is_callable_surface_depth(ty, 0)
    }

    /// Depth-guarded worker for [`Self::callback_local_value_is_callable_surface`].
    ///
    /// The depth bound stops runaway recursion when a type alias resolves to a
    /// type that references itself.
    fn callback_local_value_is_callable_surface_depth(
        &mut self,
        ty: smelt_hir::TypeId,
        depth: u32,
    ) -> bool {
        if depth > 8 {
            return false;
        }
        match self
            .ctx
            .krate
            .types
            .get(self.type_param_constraint_or_self(ty))
            .cloned()
        {
            Some(Type::Function(_) | Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_)) => {
                true
            }
            // An optional callable (`compareKeys?: (a, b) => number` used as
            // `keys.sort(compareKeys)`) is a callable surface too; the wrapper
            // closure observes the nullish payload at runtime.
            Some(Type::Optional(inner, _)) => {
                self.callback_local_value_is_callable_surface_depth(inner, depth + 1)
            }
            Some(Type::Union(items)) => items.iter().copied().any(|item| {
                matches!(
                    self.ctx.krate.types.get(item),
                    Some(Type::Function(_) | Type::Unknown)
                )
            }),
            // A named type reference (`ListIterateeCustom<T, boolean>`).
            //
            // When the alias definition is visible in this lowering unit, resolve
            // it and inspect the underlying type: a union alias like
            // `((v, i, c) => R) | PropertyKey | ...` still exposes a callable
            // (function) arm, so a local of that type is a callable surface.
            //
            // When the reference is *unresolved* — the alias is imported from
            // another module and its definition is not present in this lowering
            // unit (single-file lowering, e.g. `smelt probe`) — it is an erased
            // type boundary: its concrete shape is unknown here. A concrete
            // nominal type (a real `class`/`interface` declared in scope) is not
            // a callable surface, so keep rejecting those. But an opaque imported
            // reference is treated like `unknown` — a callable surface whose
            // wrapper closure observes the real value at runtime — matching how
            // the whole-crate build (where the alias resolves to its union) lowers
            // the same call.
            Some(Type::Class { name, args }) => {
                if self.types.is_callable_object_alias(name) {
                    return true;
                }
                if let Some(underlying) = self.resolve_type_alias_underlying(name, &args)
                    && underlying != ty
                {
                    return self
                        .callback_local_value_is_callable_surface_depth(underlying, depth + 1);
                }
                !self.symbol_names_concrete_nominal_type(name)
            }
            _ => false,
        }
    }

    /// Resolve a `Type::Class` alias reference to its underlying definition with
    /// the reference's type arguments substituted for the alias parameters.
    ///
    /// Returns `None` when the symbol does not name a type alias (e.g. a real
    /// class or interface), so callers can fall back to their opaque handling.
    fn resolve_type_alias_underlying(
        &mut self,
        name: smelt_hir::Symbol,
        args: &[smelt_hir::TypeId],
    ) -> Option<smelt_hir::TypeId> {
        let alias = self.find_type_alias(name).cloned()?;
        let mut substitutions = HashMap::new();
        for (index, param) in alias.type_params.iter().enumerate() {
            let actual = args
                .get(index)
                .copied()
                .or(param.default)
                .unwrap_or_else(|| {
                    self.ctx
                        .krate
                        .types
                        .intern(Type::TypeParam { name: param.name })
                });
            substitutions.insert(param.name, actual);
        }
        Some(self.substitute_type_params(alias.ty, &substitutions))
    }

    /// Return whether `name` refers to a concrete nominal type — a `class` or
    /// `interface` declared in this lowering unit — as opposed to an unresolved
    /// (imported, definition-not-present) type reference.
    pub(in crate::lowering) fn symbol_names_concrete_nominal_type(
        &self,
        name: smelt_hir::Symbol,
    ) -> bool {
        if self.find_interface(name).is_some() {
            return true;
        }
        self.ctx
            .krate
            .items
            .iter()
            .any(|item| matches!(item, Item::Class(class) if class.name == name))
    }

    /// Build an opaque callback that calls a captured outer local value.
    ///
    /// Mirrors [`Self::opaque_member_callback`], but the callee is the named
    /// local itself (captured by id) instead of a `None` placeholder resolved by
    /// name. This lowers `xs.map(fn)` where `fn` is a local holding a callable
    /// value whose static type is erased (`any`/`unknown`), a type parameter, or
    /// a union that includes a function — cases where the local is genuinely
    /// callable but does not have a clean `Type::Function`, so the direct
    /// local-value branch above does not fire. The wrapper closure forwards the
    /// receiver's element arguments, matching how a direct `fn(...)` call lowers.
    pub(in crate::lowering) fn opaque_local_callback(
        &mut self,
        local: smelt_hir::LocalId,
        local_ty: smelt_hir::TypeId,
        expected_param_tys: &[smelt_hir::TypeId],
    ) -> ForwardingCallback {
        let unknown_ty = if self.ctx.krate.types.get(local_ty) == Some(&Type::Unknown) {
            // not a new erasure: the callee local is already erased
            self.unknown_type(NotNewErasure::ErasedUpstream)
        } else {
            // A type-parameter or function-union callee has no single return type.
            self.erase_with(ErasureReason::TypeLevel, "opaque local callback")
        };
        ForwardingCallback {
            target: ForwardTarget::Local {
                local,
                ty: local_ty,
            },
            arity: expected_param_tys.len(),
            ty: unknown_ty,
        }
    }

    /// Build an opaque callback expression for imported predicate/function members.
    pub(in crate::lowering) fn opaque_member_callback(
        &mut self,
        expected_param_tys: &[smelt_hir::TypeId],
    ) -> ForwardingCallback {
        let unknown_ty = self.erase_with(ErasureReason::UntypedPackage, "opaque member callback");
        let function_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: expected_param_tys.to_vec(),
            rest: None,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty: unknown_ty,
            is_async: false,
            may_throw: false,
        }));
        ForwardingCallback {
            target: ForwardTarget::Opaque { ty: function_ty },
            arity: expected_param_tys.len(),
            ty: unknown_ty,
        }
    }

    /// Return whether a bare identifier names a callable value whose body is
    /// opaque to this module — an imported function value or a module-level
    /// function/const callable declared elsewhere in the source.
    ///
    /// Such names resolve like a direct call would (see `call_expression` in
    /// `stdlib/call_dispatch.rs`), so when one
    /// is handed to an array method as a named-local callback we can lower it to
    /// an opaque closure that calls the value, rather than rejecting it for not
    /// being an inline arrow. The name must not shadow a local binding, because a
    /// local with the same name is lexically nearer and handled separately.
    pub(in crate::lowering) fn is_opaque_callback_value(&self, name: &str) -> bool {
        !self.scope.is_bound(name)
            && !self.items.contains_key(name)
            && (self.imports.is_value(name) || self.source_contains_forward_callable(name))
    }

    /// Return whether an expression is an imported utility namespace/object.
    pub(in crate::lowering) fn imported_utility_object(&self, expression: &Expression<'_>) -> bool {
        matches!(
            expression,
            Expression::Identifier(object)
                if self.names_import_namespace(object.name.as_str())
                    || self.object_namespaces.contains_key(object.name.as_str())
        )
    }

    /// Return whether a name-matched global builtin call is shadowed by a real
    /// binding in scope, so the global interceptor must not fire.
    ///
    /// The builtin call interceptors (`isNaN(...)`, `parseInt(...)`, ...) are
    /// dispatched by identifier name *before* the callee is resolved against the
    /// module's bindings. That is only correct when the name still refers to the
    /// JavaScript global. A value import, module item, or local binding of the
    /// same name lexically shadows the global — for example es-toolkit's
    /// `import { isNaN } from './isNaN'` makes `isNaN(true)` a call to the
    /// imported function, not the numeric global predicate. In that case the
    /// interceptor bails and the ordinary call path lowers the real binding
    /// (mirroring how [`Self::imported_utility_object`] defers namespace member
    /// calls). A file that genuinely calls the global has no such binding, so the
    /// interceptor keeps firing unchanged.
    pub(in crate::lowering) fn builtin_call_identifier_is_shadowed(&self, name: &str) -> bool {
        self.host_global_named(name).is_none()
    }
}
