//! Identifier, constant-expression, and source-location lowering helpers.

use crate::context::{IdentitySlotKey, MutableGlobalRef};
use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::resolve::{HostGlobal, ValueBinding};
use crate::lowering::{ConstCollectionItem, ConstCollectionValue, ModuleBuilder, ambient_globals};
use crate::{SmeltError, camel_to_snake};
use oxc::ast::ast::{Expression, Statement};
use oxc::span::GetSpan;
use oxc::syntax::operator::{BinaryOperator, LogicalOperator};
use smelt_hir::{
    AsyncOp, Body, ConstItem, ErasureReason, Expr, ExprKind, FileId, Function, FunctionOwner,
    FunctionType, Item, Literal, LocalDecl, NumericPredicateOp, Param, PrimitiveCastOp, Span, Stmt,
    Type,
};

impl ModuleBuilder<'_> {
    /// Intern a source identifier name and convert from `camelCase` to `snake_case`.
    ///
    /// The symbol's identity is the *exact* source spelling; only its Rust
    /// rendering is case-folded. Interning on the folded spelling would alias
    /// names JavaScript keeps apart (a declaration `Foo` and a property `foo`),
    /// and `OriginalNameTable::record` being last-writer-wins would then let one
    /// of them decide the key string the other is read with.
    ///
    /// A member key in the compiler's symbol-key encoding
    /// ([`smelt_stdlib::symbol_keys`]: the key `[Symbol.iterator]`,
    /// `[Symbol.for('d')]` or a unique `Symbol()` stores under) reaches here as
    /// text, but the program never spelled it: the encoding minted it from a
    /// symbol value. It is interned as synthesized, exactly as the lowering that
    /// looks the key up interns it.
    pub(in crate::lowering) fn intern_source_name(&mut self, name: &str) -> smelt_hir::Symbol {
        if smelt_stdlib::symbol_keys::is_symbol_storage_key(name) {
            return self.intern_symbol_key(name);
        }
        let symbol = self
            .ctx
            .krate
            .symbols
            .intern_shared(name, &camel_to_snake(name));
        self.ctx.krate.names.record(symbol, name);
        symbol
    }

    /// Intern a name this lowering mints itself (`__smelt_spread`,
    /// `smelt_global_init__x__0`), rendered the way a source name is.
    ///
    /// The symbol is [`smelt_hir::SymbolOrigin::Synthesized`]: the code
    /// generator keeps its reserved `smelt` spelling, which it moves a SOURCE
    /// name of the same text out of, so the two never meet.
    pub(in crate::lowering) fn intern_synthesized_name(&mut self, name: &str) -> smelt_hir::Symbol {
        let symbol = self.ctx.krate.symbols.intern_synthesized_rendered(
            &smelt_hir::SynthesizedName::new(name),
            &camel_to_snake(name),
        );
        self.ctx.krate.names.record(symbol, name);
        symbol
    }

    /// Intern an ECMAScript PRIVATE name (`#status`) in its own namespace.
    ///
    /// A private name is not a property name: `class C { #x; get x() {} }`
    /// declares two entirely unrelated members, `obj['#x']` is `undefined`, and
    /// a private name never appears in `Object.keys`/`JSON`. The parser hands
    /// the bare text (`"x"`) for both spellings, so interning the private one
    /// through [`Self::intern_source_name`] ALIASED them: the accessor pair on
    /// Hono's `Context` (`get res()` / `set res()`) collided with its `#res`
    /// slot, which made a read skip the getter, a write skip the setter, and —
    /// once setters lowered — `set res(v) { this.#res = v }` recurse into
    /// itself.
    ///
    /// Keeping the `#` in the symbol's identity is what separates them. The
    /// Rust rendering is the sanitized form (`#res` -> `_res`), so a private
    /// slot and a public property of the same source name are distinct struct
    /// fields, and the `#` spelling is what a reader sees in a diagnostic.
    pub(in crate::lowering) fn intern_private_name(&mut self, name: &str) -> smelt_hir::Symbol {
        self.intern_source_name(&format!("#{name}"))
    }

    /// Intern a generated source name without case-folding it.
    ///
    /// Synthetic object function-table entries need exact key spelling because
    /// JavaScript object keys are case-sensitive (`M` and `m` are distinct
    /// date-fns formatters).
    pub(in crate::lowering) fn intern_exact_source_name(
        &mut self,
        name: &str,
    ) -> smelt_hir::Symbol {
        let symbol = self.ctx.krate.symbols.intern(name);
        self.ctx.krate.names.record(symbol, name);
        symbol
    }

    /// Intern the member key a symbol-keyed member stores under
    /// (`[Symbol.iterator]` -> `__smelt_symbol_iterator`), verbatim: the
    /// compiler's symbol-key encoding minted it from a symbol value, so it is a
    /// [`smelt_hir::SymbolOrigin::Synthesized`] symbol.
    pub(in crate::lowering) fn intern_symbol_key(&mut self, key: &str) -> smelt_hir::Symbol {
        self.intern_synthesized_type_name(&smelt_hir::SynthesizedName::new(key))
    }

    /// Intern a type name this lowering mints itself (an anonymous class or
    /// shape): a [`smelt_hir::SymbolOrigin::Synthesized`] symbol rendered
    /// verbatim, like every type name.
    pub(in crate::lowering) fn intern_synthesized_type_name(
        &mut self,
        name: &smelt_hir::SynthesizedName,
    ) -> smelt_hir::Symbol {
        let symbol = self.ctx.krate.symbols.intern_synthesized(name);
        self.ctx.krate.names.record(symbol, name.as_str());
        symbol
    }

    /// Intern a type name symbol.
    ///
    /// Type names are case-sensitive, so this is
    /// [`Self::intern_exact_source_name`] under the name its callers mean.
    pub(in crate::lowering) fn intern_type_name(&mut self, name: &str) -> smelt_hir::Symbol {
        self.intern_exact_source_name(name)
    }

    /// Lower a bare name nothing in the source binds to the host global it
    /// names (`Infinity`, `NaN`, `undefined`, `arguments`, `Date`, a typed
    /// array constructor, `RegExp`), or `None` for any other name.
    ///
    /// Only reached for a name [`Self::resolve_value`] answered
    /// [`ValueBinding::Host`] for, so a source binding of the same spelling
    /// always wins.
    fn host_global_identifier(
        &mut self,
        host: HostGlobal<'_>,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let name = host.name();
        if name == "Infinity" {
            let ty = self.ctx.krate.types.intern(Type::Float);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Float(f64::INFINITY)),
                ty,
                span: self.span(start, end),
            })));
        }
        if name == "NaN" {
            let ty = self.ctx.krate.types.intern(Type::Float);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Float(f64::NAN)),
                ty,
                span: self.span(start, end),
            })));
        }
        if name == "undefined" {
            let ty = self.ctx.krate.types.intern(Type::UNDEFINED);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Undefined),
                ty,
                span: self.span(start, end),
            })));
        }
        if name == "arguments" {
            return self.arguments_object_expression(start, end, body).map(Some);
        }
        // `Date` and the typed-array constructors read as VALUES are the
        // interned constructor objects (`builtin_namespace_value_expression`),
        // like every host constructor: callable through `new`, `===` to
        // `instance.constructor`, carrying `name` and `prototype`. They were a
        // `null` placeholder typed as the class, which `instanceof` never read
        // (it resolves the source name) and every other use got wrong.
        if matches!(name, "RegExp" | "Temporal") {
            let ty = self.erase_with(ErasureReason::ByName, "RegExp/Temporal value");
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::DictLit(Vec::new()),
                ty,
                span: self.span(start, end),
            })));
        }
        Ok(None)
    }

    /// Create an identifier expression from a local variable.
    pub(in crate::lowering) fn identifier_expression(
        &mut self,
        name: &str,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.is_fast_check_namespace(name) {
            let ty = self.erase_with(ErasureReason::TestHarness, "fast-check namespace");
            return Ok(body.push_expr(Expr {
                kind: ExprKind::FastCheckNamespace,
                ty,
                span: self.span(start, end),
            }));
        }
        // A binding of the function a per-evaluation class was declared in,
        // which lives in that evaluation's frame (`FrameAlias`).
        if let Some(alias) = self.scope.alias(name) {
            return Ok(Self::frame_alias_expr(alias, self.span(start, end), body));
        }
        // `this` in a static method is the class it was called on
        // (`ModuleBuilder::static_method_this`), a class value like any.
        if name == "this"
            && !self.scope.is_bound("this")
            && let Some((class_text, class)) = self.static_method_this.clone()
        {
            let value = self.class_value_expression(&class_text, start, end, body)?;
            let ty = Self::expr_ty(body, value);
            let span = self.span(start, end);
            return Ok(Self::static_dispatch_expr(
                class,
                smelt_hir::StaticMember::ClassValue,
                Vec::new(),
                ty,
                span,
                body,
            ));
        }
        // `this` in a static field initializer is the class being defined.
        if name == "this"
            && let Some(class) = self.static_initializer_this()
        {
            return self.class_value_expression(&class, start, end, body);
        }
        // An import of this module's own export whose declaration has no item
        // yet (a body lowered above an exported `const` whose initializer runs
        // code) is another name for that binding: it reads what the
        // declaration's own name reads there, unless a lexical binding shadows
        // it (`ModuleBuilder::bind_declared_self_imports`).
        if self.scope.lookup(name).is_none()
            && let Some(declared) = self.pending_self_import_target(name)
        {
            return self.identifier_expression(&declared, start, end, body);
        }
        // One resolver decides what the name is, lexical scope first: a local
        // `const Item = xs[0]` beside a module `class Item`, or a local named
        // `Date`, is the local.
        let binding = self.resolve_value(name);
        match binding {
            ValueBinding::Class => return self.class_value_expression(name, start, end, body),
            ValueBinding::Host(host) => {
                if let Some(expr) = self.host_global_identifier(host, start, end, body)? {
                    return Ok(expr);
                }
            }
            ValueBinding::Enum(enum_binding) => {
                if let Some(expr) = self.enum_object_value(&enum_binding, start, end, body) {
                    return Ok(expr);
                }
            }
            ValueBinding::Local(_) | ValueBinding::Module => {}
        }
        let ValueBinding::Local(local) = binding else {
            // A module-level `let`/`var` binding lifted to a mutable global (and
            // not shadowed by a local) reads through `GlobalGet`, never the
            // const-inline path. This also resolves imported mutated bindings,
            // which appear in `items` as the same `MutableGlobal` item.
            if let Some(MutableGlobalRef { item, ty }) = self.mutable_global_ref(name) {
                let span = self.span(start, end);
                return Ok(self.module_binding_value(item, ty, span, body));
            }
            if let Some(regexp) = self.consts.regexp(name).cloned() {
                let span = self.span(start, end);
                return self.regexp_const_read(regexp, span, body);
            }
            if let Some(value) = self.consts.literal(name) {
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(value.literal.clone()),
                    ty: value.ty,
                    span: self.span(start, end),
                }));
            }
            if let Some(value) = self.consts.object(name).cloned() {
                return self.object_const_value_read(name, &value, start, end, body);
            }
            if let Some(item) = self.items.get(name).copied()
                && let Item::Const(const_item) = self.item_ref(item).clone()
            {
                return self.const_item_value_read(name, item, &const_item, start, end, body);
            }
            if let Some(item) = self.items.get(name).copied()
                && matches!(self.item_ref(item), Item::Function(_))
            {
                if let Some(declared) = self.module_globals.get(name).copied()
                    && let Some(value) =
                        self.item_value_at_rest_signature(item, declared, start, end, body)?
                {
                    return Ok(value);
                }
                return self.item_function_closure_expression(item, start, end, body);
            }
            if let Some(expr) = self.object_namespace_value_expression(name, start, end, body)? {
                return Ok(expr);
            }
            // An AMBIENT name resolves through the host first: the declaration
            // is a claim about a binding the host already provides, so the
            // profile's modeled global wins over materializing the declared
            // type's default. Only when the profile models no such global does
            // the declared type decide the read.
            if self.ambient_value_declarations.contains(name)
                && let Some(expr) = self.node_process_value_expression(name, start, end, body)
            {
                return Ok(expr);
            }
            // An ambient name the profile knows nothing about is a member the
            // HOST put on the global object (`declare const __STATIC_CONTENT`),
            // so it is read from the global object rather than fabricated as
            // the declared type's default.
            if self.ambient_value_declarations.contains(name)
                && let Some(expr) = self.ambient_global_member_read(name, start, end, body)
            {
                return Ok(expr);
            }
            // A host-module data export imported by name (`import { sep }`).
            if let Some(resolved) = self.host_module_identifier_export_path(name)
                && let Some(expr) = self.host_module_value_expression(resolved, start, end, body)
            {
                return Ok(expr);
            }
            if let Some(ty) = self.module_globals.get(name).copied() {
                return self.module_global_expression(name, ty, start, end, body);
            }
            if name == "console" {
                let ty = self.erase_with(ErasureReason::ByName, "console");
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::ConsoleValue,
                    ty,
                    span: self.span(start, end),
                }));
            }
            if name == "__dirname" {
                let ty = self.ctx.krate.types.intern(Type::String);
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(String::new())),
                    ty,
                    span: self.span(start, end),
                }));
            }
            if let ValueBinding::Host(host) = binding
                && let Some(expr) = self.builtin_function_value_expression(host, start, end, body)
            {
                return Ok(expr);
            }
            if let ValueBinding::Host(host) = binding
                && let Some(expr) = self.builtin_namespace_value_expression(host, start, end, body)
            {
                return Ok(expr);
            }
            if self.is_ambient_global_alias(name) {
                return Ok(self.global_object_value_expression(start, end, body));
            }
            if smelt_stdlib::is_error_class_name(name) {
                let ty = self.ctx.krate.types.intern(Type::String);
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(name.to_owned())),
                    ty,
                    span: self.span(start, end),
                }));
            }
            // An unbound `this` is a PLAIN function's receiver. It is not a
            // module global: the enclosing class-method and constructor paths
            // bind `this` as a local before lowering a body, so reaching here
            // means the receiver comes from the call rather than from the
            // definition site. It reads the dynamically scoped receiver channel
            // that `ExprKind::BindThis` installs.
            if name == "this" {
                let ty = self.erase_with(ErasureReason::ByName, "this");
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::ThisRead,
                    ty,
                    span: self.span(start, end),
                }));
            }
            if let Some(expr) = self.node_process_value_expression(name, start, end, body) {
                return Ok(expr);
            }
            if matches!(name, "AbortSignal" | "process" | "require") {
                let ty = self.erase_with(ErasureReason::ByName, "ambient global");
                return self.module_global_expression(name, ty, start, end, body);
            }
            // A value import with no modeled runtime surface is a blocker at its
            // first USE, not at its import: the import statement alone is free
            // (an unused or type-position-only binding must not fail), while
            // reading it as a value is the point where Smelt would otherwise
            // fabricate an erased no-op. `missing-stdlib` is the bucket, because
            // the gap is a host surface Smelt should grow.
            // A module namespace used as a value is the struct of its
            // exports (`lowering::namespace_value`).
            if self.names_import_namespace(name)
                && let Some(expr) = self.namespace_value_expression(name, start, end, body)?
            {
                return Ok(expr);
            }
            if let Some(blocker) = self.imports.unresolved_value_import(name) {
                return Err(SmeltError::missing_stdlib(
                    self.span(start, end),
                    blocker.to_owned(),
                ));
            }
            if self.names_import_value(name) {
                let ty = self.erase_with(ErasureReason::UntypedPackage, "imported value");
                return self.module_global_expression(name, ty, start, end, body);
            }
            if self.source_contains_forward_callable(name) {
                let ty = self.erase_with(ErasureReason::ByName, "forward callable");
                return self.module_global_expression(name, ty, start, end, body);
            }
            if self.allows_unknown_index_access() {
                let ty = self.erase_with(ErasureReason::ByName, "unresolved global");
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::UnmodeledImport,
                    ty,
                    span: self.span(start, end),
                }));
            }
            // A name the profile declares ABSENT is not an unresolved
            // identifier: Smelt knows the global and knows the non-DOM host
            // does not have it. JavaScript reading such a name throws
            // `ReferenceError`, and so does calling it, so the faithful
            // lowering is a throw — not a blocker (the program is correct, and
            // Hono's `hono-base.ts` calls `addEventListener` under its own
            // `@ts-ignore` in a position that tolerates the throw) and
            // certainly not an erased no-op (that would silently skip the
            // registration and report nothing).
            if smelt_stdlib::global_is_absent(name) {
                return self.absent_global_throw(name, start, end, body);
            }
            return Err(SmeltError::for_unresolved_name(
                self.span(start, end),
                name,
                format!("unresolved identifier `{}`", self.spelled(start, end, name)),
            ));
        };
        if body.local_at(local).is_none() {
            // A stale local entry from another body must not hide a lifted
            // mutable global: the read still resolves through `GlobalGet`.
            if let Some(MutableGlobalRef { item, ty }) = self.mutable_global_ref(name) {
                let span = self.span(start, end);
                return Ok(self.module_binding_value(item, ty, span, body));
            }
            if let Some(value) = self.consts.object(name).cloned() {
                return self.object_const_value_read(name, &value, start, end, body);
            }
            if let Some(value) = self.consts.literal(name) {
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(value.literal.clone()),
                    ty: value.ty,
                    span: self.span(start, end),
                }));
            }
            let ty = self.erase_with(ErasureReason::ByName, "stale local");
            return Ok(body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::None),
                ty,
                span: self.span(start, end),
            }));
        }
        // A read of a callable local that is still accumulating property writes
        // escapes the partially-built bundle. Consumption at a callable-interface
        // coercion is intercepted before this path (and removes the entry), so
        // reaching here with a live entry means the value flowed out as a bare
        // callable; a later property write onto it is then a documented punt.
        self.scope.mark_callable_local_escaped(local);
        let base_ty = Self::local_ty(body, local);
        // An assertion view (`const p = erased as T`) stands for `T` wherever
        // it is read as a value; the reads that only probe it take the erased
        // value instead (see `lowering::assertion_views`).
        let ty = self
            .narrowed_type(name)
            .or_else(|| self.scope.assertion_view(local, name))
            .unwrap_or(base_ty);
        let local_expr = body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty,
            span: self.span(start, end),
        });
        // A class local narrowed to a subclass (`if (s instanceof Rect)` on an
        // `s: Shape`) is read as the subclass: a typed view the backend
        // converts (a checked downcast of a polymorphic handle), so a read
        // AND a write of a subclass member (`s.h = 7`) address the
        // subclass's field instead of a field the base type does not have.
        if ty != base_ty
            && let (
                Some(Type::Class {
                    name: base_class, ..
                }),
                Some(Type::Class {
                    name: narrowed_class,
                    ..
                }),
            ) = (
                self.ctx.krate.types.get(base_ty),
                self.ctx.krate.types.get(ty),
            )
            && base_class != narrowed_class
        {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: local_expr },
                ty,
                span: self.span(start, end),
            }));
        }
        if ty != base_ty
            && matches!(
                self.ctx.krate.types.get(base_ty),
                Some(Type::Unknown | Type::Union(_))
            )
        {
            // The local itself is still read at the type it is held at.
            if let Some(read) = body.expr_at_mut(local_expr) {
                read.ty = base_ty;
            }
            return Ok(body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: local_expr,
                    target: ty,
                },
                ty,
                span: self.span(start, end),
            }));
        }
        // A record lookup whose value is a union, narrowed to fewer arms that
        // may still be absent (`lowering::record_reads`): the arms are projected
        // out of the present value.
        if ty != base_ty
            && self.holds_record_lookup(body, local)
            && let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(base_ty).cloned()
            && matches!(self.ctx.krate.types.get(inner), Some(Type::Union(_)))
            && ty != inner
        {
            if !matches!(self.ctx.krate.types.get(ty), Some(Type::Optional(..))) {
                return Ok(Self::projected_optional_arm(
                    local,
                    inner,
                    ty,
                    self.span(start, end),
                    body,
                ));
            }
            if let Some(read) = body.expr_at_mut(local_expr) {
                read.ty = base_ty;
            }
            return Ok(body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: local_expr },
                ty,
                span: self.span(start, end),
            }));
        }
        // Narrowing an OPTIONAL UNION local to one CONCRETE arm takes two
        // steps, and only both together are a value the backend can operate on.
        // `string | File | undefined` narrowed to `File`, the shape a `FormData`
        // entry read has after a null check and a `typeof === "string"` check,
        // needs the `Option` unwrapped AND the surviving union arm projected out
        // of the payload. A bare local read at the payload type is the narrowing
        // unwrap the backend renders as `.expect(..)`, and an `UnknownCast` off
        // the payload is the arm projection.
        //
        // Only a NOMINAL CLASS arm takes this path here. A class member is
        // rendered as an INHERENT Rust method call on the raw receiver text
        // (`blob_op_expr` is `format!("{receiver}.file_name()")`), so the value
        // has to already BE the arm. Other arm shapes reach their members
        // through a type-directed coercion (`value_at_type`) that unwraps the
        // payload itself, and their extra temporary would just hold an erased
        // value. A list method also takes its receiver as it
        // stands, and asks for the arm itself ([`Self::narrowed_receiver`]).
        let (inner, _, _) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, base_ty);
        if inner != base_ty
            && ty != inner
            && ty != base_ty
            && matches!(self.ctx.krate.types.get(inner), Some(Type::Union(_)))
            && matches!(self.ctx.krate.types.get(ty), Some(Type::Class { .. }))
        {
            return Ok(Self::projected_optional_arm(
                local,
                inner,
                ty,
                self.span(start, end),
                body,
            ));
        }
        Ok(local_expr)
    }

    /// The place a [`FrameAlias`] names: the frame field, reached from its
    /// base local (through the instance's hidden frame field when the base is
    /// an instance). A read and an assignment target alike.
    pub(in crate::lowering) fn frame_alias_expr(
        alias: crate::lowering::state::local_scope::FrameAlias,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let base_ty = Self::local_ty(body, alias.base);
        let mut receiver = body.push_expr(Expr {
            kind: ExprKind::Local(alias.base),
            ty: base_ty,
            span,
        });
        if let Some((frame_field, frame_ty)) = alias.via {
            receiver = body.push_expr(Expr {
                kind: ExprKind::Field {
                    receiver,
                    field: frame_field,
                },
                ty: frame_ty,
                span,
            });
        }
        body.push_expr(Expr {
            kind: ExprKind::Field {
                receiver,
                field: alias.field,
            },
            ty: alias.ty,
            span,
        })
    }

    /// A read of optional `local` at the surviving arm `ty`: the unwrap at the
    /// payload type `inner`, then the arm projection off it.
    fn projected_optional_arm(
        local: smelt_hir::LocalId,
        inner: smelt_hir::TypeId,
        ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let payload = body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty: inner,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: payload,
                target: ty,
            },
            ty,
            span,
        })
    }

    /// The value a builtin member or method reads as its receiver: `receiver`,
    /// or the arm a narrowing proved when the local itself is still an
    /// optional union.
    ///
    /// A builtin member takes its receiver as it stands, never through a
    /// type-directed coercion: `u.toFixed(1)` after `u = 5` on `number | string
    /// | undefined` formats it directly, and `v.length` after
    /// `Array.isArray(v)` measures it directly, so a read that only carries the
    /// narrowed type would hand either the `Option`. Only an arm of a real
    /// union is projected, whose payload has a concrete Rust type; an erased
    /// payload already has an erased reader for every member, and projecting
    /// it would only add a temporary holding the erased value. A plain read of
    /// the same local is left alone: whatever consumes it unwraps the payload
    /// at its own type.
    pub(in crate::lowering) fn narrowed_receiver(
        &self,
        receiver: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some((local, ty, span)) = body.expr_at(receiver).and_then(|expr| match expr.kind {
            ExprKind::Local(local) => Some((local, expr.ty, expr.span)),
            _ => None,
        }) else {
            return receiver;
        };
        let local_ty = Self::local_ty(body, local);
        let (inner, _, _) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, local_ty);
        if inner != local_ty
            && ty != inner
            && matches!(self.ctx.krate.types.get(inner), Some(Type::Union(arms)) if arms.contains(&ty))
            && self.union_payload_is_concrete(inner)
        {
            return Self::projected_optional_arm(local, inner, ty, span, body);
        }
        receiver
    }

    /// The receiver `object` of a builtin list or string method, without the
    /// absent cases its declared type still has.
    ///
    /// Narrowing follows locals, so a field a test or an assignment proved
    /// present (`if (n.tags) n.tags.join()`, `c.list = [1]; c.list.join()`)
    /// reads at its declared optional type. A method called without `?.` needs
    /// an object: where the proof no longer holds, JavaScript's `TypeError`
    /// is thrown.
    pub(in crate::lowering) fn present_builtin_receiver(
        &mut self,
        object: &Expression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let receiver = self.expression(object, body)?;
        let receiver = self.narrowed_receiver(receiver, body);
        let ty = Self::expr_ty(body, receiver);
        let present_ty = self.optional_receiver_inner_type(ty);
        if present_ty == ty
            || !matches!(
                self.ctx.krate.types.get(present_ty),
                Some(Type::List(_) | Type::Tuple(_) | Type::String)
            )
        {
            return Ok(receiver);
        }
        let span = self.span(object.span().start, object.span().end);
        Ok(match self.object_position(span) {
            Some(object_use) => self.checked_present(receiver, object_use, body),
            None => body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: receiver },
                ty: present_ty,
                span,
            }),
        })
    }

    /// The value a builtin that tells the arms of a union apart at run time
    /// takes as its argument: `operand`, or the present value of an optional
    /// union a narrowing left several arms of.
    ///
    /// `text.split(by)` after `typeof by === "number" || by === undefined` takes
    /// a `RegExp | string` off a `RegExp | number | string | undefined`. Like a
    /// receiver ([`Self::narrowed_receiver`]) it stands as it is, so a read that
    /// only carries the narrowed type would hand over the `Option`.
    pub(in crate::lowering) fn present_union_operand(
        &self,
        operand: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some((local, ty, span)) = body.expr_at(operand).and_then(|expr| match expr.kind {
            ExprKind::Local(local) => Some((local, expr.ty, expr.span)),
            _ => None,
        }) else {
            return operand;
        };
        let types = &self.ctx.krate.types;
        let local_ty = Self::local_ty(body, local);
        let (payload, ..) = smelt_hir::type_normalize::peel_optional(types, local_ty);
        let several_arms = |ty| matches!(types.get(ty), Some(Type::Union(_)));
        if payload == local_ty || !several_arms(payload) || !several_arms(ty) {
            return operand;
        }
        body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty: payload,
            span,
        })
    }

    /// Whether every part of the union payload `ty` has a statically known
    /// shape, so the backend carries the union as its own enum and the
    /// projected arm is a concrete value. This is the structural half of the
    /// backend's `union_member_is_concrete`: a part that is `unknown`, a type
    /// parameter, a mapped or indexed-access type, `never` or nullish answers
    /// `false` here, even where the backend could still lift it to a generic
    /// (the projection is then left out and the read keeps its erased reader).
    fn union_payload_is_concrete(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(
                Type::Unknown
                | Type::TypeParam { .. }
                | Type::Mapped(_)
                | Type::IndexedAccess { .. }
                | Type::Never
                | Type::None(_)
                | Type::Optional(..),
            )
            | None => false,
            Some(other) => other
                .children()
                .all(|child| self.union_payload_is_concrete(child)),
        }
    }

    /// The list an `Array.prototype` method reads: the [`Self::narrowed_receiver`],
    /// or a list cast out of a value a narrowing proved to be one.
    ///
    /// `chars.flatMap(..)` after `Array.isArray(chars)` iterates its receiver
    /// directly, so it needs a list even when the narrowed list is not an arm
    /// of the declared union, or the local is an optional `unknown` or a type
    /// parameter: unlike a member read, the method has no erased form to fall
    /// back on.
    pub(in crate::lowering) fn narrowed_list_receiver(
        &self,
        receiver: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let narrowed = self.narrowed_receiver(receiver, body);
        if narrowed != receiver {
            return narrowed;
        }
        let Some((local, ty, span)) = body.expr_at(receiver).and_then(|expr| match expr.kind {
            ExprKind::Local(local) => Some((local, expr.ty, expr.span)),
            _ => None,
        }) else {
            return receiver;
        };
        if !matches!(
            self.ctx.krate.types.get(ty),
            Some(Type::List(_) | Type::Tuple(_))
        ) {
            return receiver;
        }
        let base_ty = Self::local_ty(body, local);
        if let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(base_ty).cloned()
            && matches!(
                self.ctx.krate.types.get(inner),
                Some(Type::Union(_) | Type::Unknown)
            )
        {
            return Self::projected_optional_arm(local, inner, ty, span, body);
        }
        // A type parameter narrowed to a list: the method takes the list, not `T`.
        if matches!(
            self.ctx.krate.types.get(base_ty),
            Some(Type::TypeParam { .. } | Type::Mapped(_))
        ) {
            return body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: receiver,
                    target: ty,
                },
                ty,
                span,
            });
        }
        receiver
    }

    /// Lower JavaScript `arguments` to the array-like exotic object, carrying the
    /// enclosing function's actual argument *values*.
    ///
    /// The enclosing function's parameters are the arguments: `body.params` holds
    /// the positional parameter locals followed by the rest parameter's local when
    /// one is declared, and the top of the argument-arity stack is the count of
    /// positional parameters. Reading them recovers the call's argument vector, so
    /// `Object.keys(arguments)` enumerates the real index keys — which is what
    /// `isEqual(toArgs([1, 2, 3]), { 0: 1, 1: 2, 2: 3 })` compares.
    ///
    /// When the body being lowered is *not* the function that owns this
    /// `arguments` — an arrow function nested inside it inherits the binding but
    /// has its own parameter list — the parameter shape does not match the arity
    /// on the stack and there is nothing local to read. Those references keep the
    /// length-only record rather than reporting a nested closure's parameters as
    /// the outer call's arguments. (An arrow inherits the enclosing function's
    /// arity through `FnCtx::nested`.)
    pub(in crate::lowering) fn arguments_object_expression(
        &mut self,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(argument_count) = self.fn_ctx.arguments_arity else {
            return Err(SmeltError::unsupported(
                self.span(start, end),
                "`arguments` is only available inside function bodies",
            ));
        };
        let span = self.span(start, end);
        let unknown_ty = self.erase_with(ErasureReason::ByName, "arguments");
        // `body.params` is the positional parameters, optionally followed by the
        // rest parameter, so exactly one of these two lengths belongs to the
        // function that owns this `arguments`.
        if matches!(body.params.len().checked_sub(argument_count), Some(0 | 1)) {
            let has_rest = body.params.len() > argument_count;
            let param_locals = body.params.clone();
            let mut fixed = Vec::with_capacity(argument_count);
            for local in param_locals.iter().take(argument_count) {
                let ty = Self::local_ty(body, *local);
                fixed.push(body.push_expr(Expr {
                    kind: ExprKind::Local(*local),
                    ty,
                    span,
                }));
            }
            let rest = has_rest.then(|| {
                let local = param_locals[argument_count];
                let ty = Self::local_ty(body, local);
                body.push_expr(Expr {
                    kind: ExprKind::Local(local),
                    ty,
                    span,
                })
            });
            return Ok(body.push_expr(Expr {
                kind: ExprKind::ArgumentsObject { fixed, rest },
                ty: unknown_ty,
                span,
            }));
        }
        let argument_count = u32::try_from(argument_count).map_err(|_error| {
            SmeltError::unsupported(
                self.span(start, end),
                "`arguments.length` exceeds the supported numeric range",
            )
        })?;
        let key_ty = self.ctx.krate.types.intern(Type::String);
        let dict_ty = self.ctx.krate.types.intern(Type::Dict(key_ty, unknown_ty));
        let key = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String("length".to_owned())),
            ty: key_ty,
            span,
        });
        let value = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Float(f64::from(argument_count))),
            ty: self.ctx.krate.types.intern(Type::Float),
            span,
        });
        let object = body.push_expr(Expr {
            kind: ExprKind::DictLit(vec![(key, value)]),
            ty: dict_ty,
            span,
        });
        Ok(body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: object,
                target: unknown_ty,
            },
            ty: unknown_ty,
            span,
        }))
    }

    /// Lower a bare reference to a recognized global builtin *function* (used as
    /// a value, not called) into a concrete first-class closure.
    ///
    /// JavaScript utility code frequently passes the global coercion and parse
    /// functions around as values — `['6', '8'].map(unary(parseInt))`,
    /// `values.map(Number)`, `xs.filter(Boolean)`. The direct-call form of each
    /// is lowered by `primitive_cast_call`; this
    /// path gives the *value* form the same concrete behavior by synthesizing a
    /// single-argument closure that runs the builtin's existing IR op, rather
    /// than resolving the name as an unresolved identifier or erasing it to a
    /// dynamic `SmeltUnknown` tag.
    ///
    /// Returns `None` for names that are not builtin function values so the
    /// caller can continue its normal resolution chain.
    ///
    /// The closure reports the builtin's own `name` and `length`
    /// ([`Self::name_builtin_function_value`]).
    pub(in crate::lowering) fn builtin_function_value_expression(
        &mut self,
        host: HostGlobal<'_>,
        start: u32,
        end: u32,
        outer_body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let name = host.name();
        let expr = self.builtin_function_adapter_expression(host, start, end, outer_body)?;
        Some(self.name_builtin_function_value(expr, None, name, outer_body))
    }

    /// The adapter closure of [`Self::builtin_function_value_expression`].
    fn builtin_function_adapter_expression(
        &mut self,
        host: HostGlobal<'_>,
        start: u32,
        end: u32,
        outer_body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let name = host.name();
        let span = self.span(start, end);
        Some(match name {
            // Primitive coercion constructors used as callbacks.
            "String" => self.builtin_cast_closure_expression(
                PrimitiveCastOp::ToString,
                Type::String,
                span,
                outer_body,
            ),
            "Number" => self.builtin_cast_closure_expression(
                PrimitiveCastOp::ToJsNumber,
                Type::Float,
                span,
                outer_body,
            ),
            "Boolean" => self.builtin_cast_closure_expression(
                PrimitiveCastOp::ToBool,
                Type::Bool,
                span,
                outer_body,
            ),
            // String-to-number parse functions used as values. Both expose a
            // single string parameter here (`parseInt` with an absent radix);
            // a callback position that passes the element index as the radix
            // (`arr.map(parseInt)`) builds the two-parameter `parseInt` in
            // `callbacks::dispatch`. The parameter is typed `string` so the
            // parse runs on the real text instead of the erased-operand fallback.
            "parseInt" => self.builtin_parse_int_closure_expression(false, span, outer_body),
            "parseFloat" => self.builtin_string_cast_closure_expression(
                PrimitiveCastOp::ParseFloat,
                span,
                outer_body,
            ),
            // Numeric predicates used as callbacks.
            "isNaN" => self.builtin_numeric_predicate_closure_expression(
                NumericPredicateOp::IsNaN,
                span,
                outer_body,
            ),
            "isFinite" => self.builtin_numeric_predicate_closure_expression(
                NumericPredicateOp::IsFinite,
                span,
                outer_body,
            ),
            // Collection constructors used as first-class constructor values
            // (`memoize.Cache = Map`, `new (memoize.Cache || Map)()`). The
            // synthesized closure constructs the default empty collection and
            // erases it at the dynamic boundary; dynamic `new` lowers to a
            // closure call, so the value composes with the erased-new path.
            // The `Proxy` constructor used as a first-class value (`if (Proxy)`,
            // `isFunction(Proxy)`, a `Proxy` entry in a value table). JavaScript
            // proxies are transparent about their target's identity, and Smelt's
            // construction lowering (`proxy_constructor_expression`) models
            // `new Proxy(target, handler)` as the target itself. The value form
            // mirrors that: an identity closure over the target, so a dynamic
            // `new` through the value (which lowers to a closure call) produces
            // the same transparent result, and `typeof Proxy === 'function'`
            // holds because the value is a real function.
            "Proxy" => self.transparent_proxy_value_closure_expression(span, outer_body),
            // A URI transcoding global used as a VALUE rather than called:
            // `values.map(encodeURI)`, `tryDecode(str, decodeURI)` (Hono's
            // `utils/url.ts`), a native-function table entry. The closure runs
            // the same IR op as the direct-call lowering (`uri_encode_call`),
            // with a concrete `string` parameter so the transcoding runs on the
            // real string instead of an erased value.
            "encodeURI" | "encodeURIComponent" | "decodeURI" | "decodeURIComponent" => {
                let op = Self::uri_transcode_global(name)?;
                let string_ty = self.ctx.krate.types.intern(Type::String);
                // NOTE: the closure is deliberately NOT marked `may_throw`,
                // even though a decoder can throw `URIError`. Marking it makes
                // the value incompatible with the declared callback parameter
                // type it is passed to — TypeScript has no way to spell "this
                // callback throws", so `(value: string) => string` wins and the
                // coercion adapter inserts an unwrap against a non-throwing
                // Rust closure (E0599). A decoder called DIRECTLY inside a
                // `try` is catchable (that is the `Callee::Op`
                // terminator); reached through a callback value it still
                // aborts. Closing that needs `may_throw` inference through
                // callback parameter types — see
                // `hono-fallible-ops.md` (in git history) §8.
                self.builtin_unary_closure_expression(
                    string_ty,
                    string_ty,
                    span,
                    outer_body,
                    |value_expr| ExprKind::UriTranscode {
                        op,
                        operand: value_expr,
                    },
                )
            }
            // A base64 global used as a VALUE rather than called:
            // `values.map(atob)`, a native-function table entry. The closure
            // runs the same IR op the direct-call lowering does, with a
            // concrete `string` parameter.
            //
            // NOTE: like the URI decoders above, the closure is deliberately
            // NOT marked `may_throw` — TypeScript cannot spell "this callback
            // throws", so the declared `(value: string) => string` wins and a
            // `may_throw` closure would fail the coercion into it (E0599). A
            // base64 call made DIRECTLY inside a `try` is catchable (that is
            // the `Callee::Op` terminator); reached through a callback
            // value it still aborts, which is the same standing limitation.
            "btoa" | "atob" => {
                let op = Self::base64_global(name)?;
                let string_ty = self.ctx.krate.types.intern(Type::String);
                self.builtin_unary_closure_expression(
                    string_ty,
                    string_ty,
                    span,
                    outer_body,
                    |value_expr| ExprKind::Base64Transcode {
                        op,
                        operand: value_expr,
                    },
                )
            }
            // `setTimeout` used as a value rather than called directly (e.g.
            // `const original = globalThis.setTimeout;` before mocking). The
            // synthesized `(callback, delayMs) => …` closure runs the same
            // `AsyncOp::SetTimeout` the direct-call lowering emits, so the value
            // form schedules on the shared virtual-time timer queue and returns
            // the timer id.
            "setTimeout" => {
                self.builtin_timer_value_closure_expression(AsyncOp::SetTimeout, span, outer_body)
            }
            // The other timer functions escape the same way (`const every =
            // setInterval`), each as a closure over the op its direct call
            // lowers to.
            "setInterval" => {
                self.builtin_timer_value_closure_expression(AsyncOp::SetInterval, span, outer_body)
            }
            "clearTimeout" => {
                self.builtin_timer_value_closure_expression(AsyncOp::ClearTimeout, span, outer_body)
            }
            "clearInterval" => self.builtin_timer_value_closure_expression(
                AsyncOp::ClearInterval,
                span,
                outer_body,
            ),
            _ => return None,
        })
    }

    /// Build the identity closure used for the bare `Proxy` constructor value.
    ///
    /// The closure is `(target) => target` over the erased ABI: JavaScript
    /// proxies report the identity of their target (`typeof`, plain-object
    /// shape), and Smelt's `new Proxy(target, handler)` lowering already
    /// resolves the construct to the target. Dynamic `new` through a
    /// first-class constructor value lowers to a closure call, so applying
    /// this value reproduces the transparent-construction semantics. Extra
    /// arguments (the handler) are tolerated by dynamic dispatch and ignored,
    /// matching how the direct construction discards the handler.
    fn transparent_proxy_value_closure_expression(
        &mut self,
        span: Span,
        outer_body: &mut Body,
    ) -> smelt_hir::ExprId {
        let unknown_ty = self.erase_with(ErasureReason::ByName, "Proxy constructor value");
        self.builtin_unary_closure_expression(
            unknown_ty,
            unknown_ty,
            span,
            outer_body,
            |value_expr| ExprKind::UnknownCast {
                value: value_expr,
                target: unknown_ty,
            },
        )
    }

    /// Build the closure a timer function escapes as when it is used as a
    /// value: `(callback, delayMs) => setTimeout(callback, delayMs)` for
    /// `setTimeout`/`setInterval`, `(timer) => clearTimeout(timer)` for
    /// `clearTimeout`/`clearInterval`.
    ///
    /// The closure body runs the same `AsyncOp` the direct call lowers to, so
    /// a call through the value registers on (or cancels from) the shared
    /// virtual-time timer queue, and the module schedules its exit drain for
    /// it. The callback and the timer id are `unknown` (the timer emitter
    /// dispatches erased callables and handles), and the delay is a number.
    fn builtin_timer_value_closure_expression(
        &mut self,
        op: AsyncOp,
        span: Span,
        outer_body: &mut Body,
    ) -> smelt_hir::ExprId {
        let unknown_ty = self.erase_with(ErasureReason::ByName, "timer function value");
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
        let arms = matches!(op, AsyncOp::SetTimeout | AsyncOp::SetInterval);
        let declared: Vec<(&str, smelt_hir::TypeId)> = if arms {
            vec![("callback", unknown_ty), ("delayMs", float_ty)]
        } else {
            vec![("timer", unknown_ty)]
        };
        let return_ty = if arms { unknown_ty } else { none_ty };
        let mut closure_body = Body::new(None, span);
        let mut params = Vec::with_capacity(declared.len());
        let mut args = Vec::with_capacity(declared.len());
        for (name, ty) in declared {
            let name = self.intern_source_name(name);
            let local = closure_body.push_local(LocalDecl {
                name: Some(name),
                ty,
                mutable: false,
                span,
            });
            closure_body.params.push(local);
            args.push(closure_body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty,
                span,
            }));
            params.push(Param {
                name,
                local,
                ty,
                span,
            });
        }
        let param_tys = params.iter().map(|param| param.ty).collect();
        let result = closure_body.push_expr(Expr {
            kind: ExprKind::AsyncOp { op, args },
            ty: return_ty,
            span,
        });
        closure_body.push_stmt(Stmt::Return(Some(result)));
        let body_id = self.ctx.krate.push_body(closure_body);
        let closure_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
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
                body: body_id,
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

    /// Lower a bare reference to a recognized global *namespace object*
    /// (`Math`, `JSON`, `Reflect`, `Atomics`, `Intl`, `Promise`, `Array`,
    /// `Function`) used as a value into a concrete marker-bearing host-object
    /// record.
    ///
    /// These intrinsics are normally consumed through recognized member calls
    /// (`Math.max(...)`, `JSON.parse(...)`, `Promise.resolve(...)`); this path
    /// only fires when the bare name is used as a first-class *value*, e.g.
    /// `isPlainObject(JSON)` or `isPlainObject(Math)`. Modeling them as a record
    /// carrying a dedicated `__smelt_builtin_namespace` marker (plus the source
    /// `name`) keeps them honest host objects rather than leaving an unresolved
    /// identifier or erasing them to a shapeless `SmeltUnknown::Object` that a
    /// plain-object check would mistake for `{}`. The marker is a genuine dynamic
    /// boundary value: predicates that inspect it at runtime (`typeof === object`
    /// is true, but it is not a plain object) observe the host identity.
    ///
    /// Returns `None` for names that are not builtin namespace objects so the
    /// caller continues its normal resolution chain.
    pub(in crate::lowering) fn builtin_namespace_value_expression(
        &mut self,
        host: HostGlobal<'_>,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let name = host.name();
        // The namespace objects come from the registry
        // (`smelt_stdlib::GLOBAL_NAMESPACES`) rather than from a list repeated
        // here: a global that IS an object has the same three answers whatever
        // Smelt models of its members (`typeof` is `"object"`, it is truthy,
        // and it is not `undefined`), so every entry belongs to one rule.
        // `crypto` was missing from the local list, which is why Hono's
        // `if (crypto && crypto.subtle)` reported an unresolved identifier for a
        // global whose members Smelt already lowers.
        //
        // `Promise`/`Array`/`Function` stay listed here: they are CONSTRUCTORS,
        // not namespace objects, and keep the value model they had.
        // Every host CONSTRUCTOR is a value too: `Date`, `Map`, `TypeError`,
        // `Blob` read as values are the one interned constructor object per
        // name, callable through `new`, with its `name` and `prototype`, and
        // `===` across reads and to `instance.constructor`
        // (docs/design/class-prototypes.md, gap 5). They used to lower to
        // whatever the name meant elsewhere: `null` for `Date`, the string
        // `"TypeError"`, a closure building a plain object for `Map`.
        let host_constructor = smelt_stdlib::is_global_function_value(name)
            && name.starts_with(|first: char| first.is_ascii_uppercase());
        if smelt_stdlib::global_namespace(name).is_none()
            && !host_constructor
            && !matches!(name, "Promise" | "Array" | "Function" | "Object" | "Symbol")
            && !Self::is_known_defined_global_constructor(host)
        {
            return None;
        }
        let span = self.span(start, end);
        // A host constructor keeps a concrete type, its name
        // (`StdlibClass::HostConstructor`), and becomes the interned object only
        // at an `unknown` boundary. The five with a value model of their own
        // (`Promise`, `Array`, `Function`, `Object`, `Symbol`) and the namespace
        // objects stay the erased record.
        let unknown_ty = if host_constructor
            && !matches!(name, "Promise" | "Array" | "Function" | "Object" | "Symbol")
        {
            let class = self.intern_type_name(smelt_stdlib::HOST_CONSTRUCTOR_CLASS_NAME);
            self.ctx.krate.types.intern(Type::Class {
                name: class,
                args: Vec::new(),
            })
        } else {
            self.erase_with(ErasureReason::ByName, "global namespace")
        };
        // Interned, not a fresh record per reference: JavaScript exposes one object
        // per global name, so `Blob === Blob` and `blob.constructor === Blob` both
        // hold. A record literal mints an identity on construction, which made both
        // comparisons `false`.
        Some(body.push_expr(Expr {
            kind: ExprKind::BuiltinNamespace {
                name: name.to_owned(),
            },
            ty: unknown_ty,
            span,
        }))
    }

    /// Lower a member read of a modeled SUB-NAMESPACE (`crypto.subtle`).
    ///
    /// A namespace object's namespace-valued member is an object like its
    /// parent, so the same three answers hold of it: `typeof crypto.subtle` is
    /// `"object"`, it is truthy, and it is not `undefined`. Hono's `createHash`
    /// is the shape that needs it — `if (crypto && crypto.subtle) { await
    /// crypto.subtle.digest(..) }` — where an `undefined` member read would
    /// take the else branch and skip the digest Smelt does model. The CALL
    /// keeps its own rule; this is only the value.
    ///
    /// `None` for anything else, including a member the registry does not list
    /// as a namespace, so an unmodeled property keeps whatever the ordinary
    /// property paths answer for it.
    pub(in crate::lowering) fn builtin_namespace_member_read(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let namespace = self.builtin_namespace_receiver_name(&member.object)?;
        if !smelt_stdlib::global_namespace_member_is_namespace(
            &namespace,
            member.property.name.as_str(),
        ) {
            return None;
        }
        let unknown_ty = self.erase_with(ErasureReason::ByName, "global sub-namespace");
        let span = self.span(member.span.start, member.span.end);
        Some(body.push_expr(Expr {
            kind: ExprKind::BuiltinNamespace {
                name: format!("{namespace}.{}", member.property.name),
            },
            ty: unknown_ty,
            span,
        }))
    }

    /// The global namespace a member-read receiver names, if it names one.
    ///
    /// Both spellings of the same global: the bare name (`crypto.subtle`) and
    /// the qualified one (`globalThis.crypto.subtle`). A name the module
    /// declares or imports shadows the global and answers `None`, so a local
    /// `const crypto = …` keeps its own meaning.
    fn builtin_namespace_receiver_name(&self, receiver: &Expression<'_>) -> Option<String> {
        match receiver {
            Expression::Identifier(identifier) => {
                let name = identifier.name.as_str();
                if self.scope.lookup(name).is_some()
                    || self.imports.is_imported_binding(name)
                    || self.items.contains_key(name)
                {
                    return None;
                }
                smelt_stdlib::global_namespace(name).map(|namespace| namespace.name.to_owned())
            }
            Expression::StaticMemberExpression(member) => {
                let object = match &member.object {
                    Expression::Identifier(identifier) => identifier.name.as_str(),
                    _ => return None,
                };
                if !self.imports.is_global_object_alias(object) && object != "globalThis" {
                    return None;
                }
                smelt_stdlib::global_namespace(member.property.name.as_str())
                    .map(|namespace| namespace.name.to_owned())
            }
            _ => None,
        }
    }

    /// Lower a bare `process` reference to the modeled Node `process` object.
    ///
    /// The active target profile is the deterministic non-DOM, *Node-compatible*
    /// environment: `smelt_stdlib::global_member_presence("process")` already
    /// answers `Present`, `global` is a present global alias (Node-only) and
    /// `window` is absent. The value side of that commitment was missing — a
    /// bare `process` read fell through to `module_global_expression`, whose
    /// `Type::Unknown` arm fabricates an EMPTY record. Every member read then
    /// silently answered `undefined`, so a Node-detection probe such as
    /// `process?.versions?.node != null` returned the OPPOSITE of the profile
    /// the crate is compiled for.
    ///
    /// The modeled members mirror what the profile already models at the member
    /// level (`process.version.match(…)` folds to `"v20.0.0"` in
    /// `node_process_static_member`), so the value model and the member models
    /// cannot disagree. Like `global_object_value_expression`, this mints a
    /// record per read rather than a shared handle: the profile's `process` is
    /// never compared by identity nor mutated, and a shared runtime handle is
    /// the correct model only once either becomes observable.
    fn node_process_value_expression(
        &mut self,
        name: &str,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        if name != "process" {
            return None;
        }
        let span = self.span(start, end);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let unknown_ty = self.erase_with(ErasureReason::ByName, "process");
        let dict_ty = self
            .ctx
            .krate
            .types
            .intern(Type::Dict(string_ty, unknown_ty));
        let string_entry = |field: &str, value: &str, body: &mut Body| {
            let key = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(field.to_owned())),
                ty: string_ty,
                span,
            });
            let value = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(value.to_owned())),
                ty: string_ty,
                span,
            });
            (key, value)
        };
        let node_entry = string_entry("node", smelt_stdlib::NODE_PROFILE_VERSION, body);
        let versions = body.push_expr(Expr {
            kind: ExprKind::DictLit(vec![node_entry]),
            ty: dict_ty,
            span,
        });
        let versions_key = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String("versions".to_owned())),
            ty: string_ty,
            span,
        });
        let version_entry =
            string_entry("version", smelt_stdlib::NODE_PROFILE_VERSION_STRING, body);
        let mut entries = vec![version_entry, (versions_key, versions)];
        let streams: &[(&str, bool)] = if self.ctx.names_process_streams {
            &[("stdout", false), ("stderr", true)]
        } else {
            &[]
        };
        for &(field, stderr) in streams {
            let key = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(field.to_owned())),
                ty: string_ty,
                span,
            });
            let stream = body.push_expr(Expr {
                kind: ExprKind::ProcessStream { stderr },
                ty: unknown_ty,
                span,
            });
            entries.push((key, stream));
        }
        let object = body.push_expr(Expr {
            kind: ExprKind::DictLit(entries),
            ty: dict_ty,
            span,
        });
        Some(body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: object,
                target: unknown_ty,
            },
            ty: unknown_ty,
            span,
        }))
    }

    /// Fold the global-object detection chain
    /// `(typeof X === 'object' && X) || (typeof Y === 'object' && Y) || ...`
    /// to the global-object value, short-circuiting per JavaScript semantics.
    ///
    /// This is the canonical UMD/`globalThis` shim idiom (es-toolkit's
    /// `_internal/globalThis.ts`): a left-nested `||` chain whose clauses each
    /// guard a global alias with its own `typeof` existence probe. JavaScript
    /// evaluates the clauses left to right and never evaluates the right operand
    /// of a `&&` whose guard is falsy, so a clause for an *absent* alias (e.g.
    /// `window` in the non-DOM profile) must be skipped *without lowering* its
    /// dead `window` reference (which would otherwise be an unresolved
    /// identifier). The first clause for a *present* alias (`globalThis`,
    /// `global`, `self`) is truthy and yields the global object, collapsing the
    /// whole chain to the single global-object value.
    ///
    /// Returns `None` for anything that is not this exact guarded-alias chain
    /// shape, so ordinary `||` lowering keeps handling every other case (and any
    /// honest blocker it would otherwise raise).
    pub(in crate::lowering) fn global_detection_chain_expression(
        &mut self,
        logical: &oxc::ast::ast::LogicalExpression<'_>,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        if logical.operator != LogicalOperator::Or {
            return None;
        }
        // Only fold when the chain actually resolves to a *present* global object;
        // a chain that resolves to none of the modeled aliases is not this idiom
        // and must fall through to ordinary `||` lowering. The outer `||` splits
        // into its left spine and right clause exactly like the recursive walker.
        let resolves = self.or_chain_resolves_to_global(&logical.left)
            || self.clause_is_present_global_guard(&logical.right);
        if !resolves {
            return None;
        }
        Some(self.global_object_value_expression(logical.span.start, logical.span.end, body))
    }

    /// Return whether an expression *folds* to the ambient global object.
    ///
    /// This is the value-level counterpart of
    /// [`Self::expr_is_global_alias`]: it accepts the portable
    /// global-detection chain (`(typeof globalThis === 'object' && globalThis)
    /// || (typeof window === 'object' && window) || …`) that
    /// [`Self::global_detection_chain_expression`] already collapses to the
    /// single global-object value, including the parenthesized spelling. It is
    /// deliberately separate from `expr_is_global_alias`, which answers the
    /// narrower "is this a *name* bound to the global object" question that the
    /// erasure denylists key on.
    pub(in crate::lowering) fn expr_folds_to_global_alias(
        &self,
        expression: &Expression<'_>,
    ) -> bool {
        match peel(expression, Wrappers::Parens) {
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::Or => {
                self.or_chain_resolves_to_global(&logical.left)
                    || self.clause_is_present_global_guard(&logical.right)
            }
            _ => false,
        }
    }

    /// Return whether an `||` chain of `(typeof X === 'object' && X)` clauses
    /// resolves to a present global object under the active profile.
    ///
    /// Walks the left-nested `||` spine. Each clause must be a
    /// `typeof X === 'object' && X` guard whose two `X` spellings agree and name
    /// a global alias. A clause for a *present* alias resolves the whole chain
    /// (`Some(true)`); a clause for an *absent* alias is skipped; a final
    /// non-guard fallback (e.g. the `((function(){return this})())` or a literal)
    /// is allowed only after at least one present alias was found. Any other shape
    /// returns `false`, leaving the expression to ordinary lowering.
    pub(in crate::lowering) fn or_chain_resolves_to_global(
        &self,
        expression: &Expression<'_>,
    ) -> bool {
        match peel(expression, Wrappers::Parens) {
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::Or => {
                // `(left) || (right)`: a present global anywhere in the spine wins.
                self.or_chain_resolves_to_global(&logical.left)
                    || self.clause_is_present_global_guard(&logical.right)
            }
            other => self.clause_is_present_global_guard(other),
        }
    }

    /// Return whether a single `typeof X === 'object' && X` clause guards a
    /// *present* global alias (so the clause is truthy and yields the global).
    ///
    /// An absent-alias clause (e.g. `typeof window === 'object' && window`) is
    /// statically falsy, so it returns `false` here — the chain walker skips it
    /// rather than treating it as the resolving clause, and crucially the dead
    /// `window` operand is never lowered.
    pub(in crate::lowering) fn clause_is_present_global_guard(
        &self,
        expression: &Expression<'_>,
    ) -> bool {
        let Expression::LogicalExpression(clause) = peel(expression, Wrappers::Parens) else {
            return false;
        };
        if clause.operator != LogicalOperator::And {
            return false;
        }
        // Right operand must be a bare alias identifier.
        let Expression::Identifier(value) = peel(&clause.right, Wrappers::Parens) else {
            return false;
        };
        // Left operand must be `typeof <same-alias> === 'object'`.
        let Expression::BinaryExpression(guard) = peel(&clause.left, Wrappers::Parens) else {
            return false;
        };
        if !matches!(
            guard.operator,
            BinaryOperator::StrictEquality | BinaryOperator::Equality
        ) {
            return false;
        }
        let guard_name = ambient_globals::typeof_identifier_name(&guard.left)
            .or_else(|| ambient_globals::typeof_identifier_name(&guard.right));
        let Some(guard_name) = guard_name else {
            return false;
        };
        let compared_object = matches!(&guard.left, Expression::StringLiteral(s) if s.value == "object")
            || matches!(&guard.right, Expression::StringLiteral(s) if s.value == "object");
        if !compared_object || guard_name != value.name.as_str() {
            return false;
        }
        // The clause's two spellings agree and name a global alias; it is a
        // present global only when the alias is present in this profile and is
        // not shadowed by a module-local binding.
        self.is_ambient_global_alias(guard_name)
            && ambient_globals::global_alias_object_presence(guard_name) == Some(true)
    }

    /// Read an ambient `declare`d name as a member of the global object.
    ///
    /// Only for a name the profile has no model of
    /// (`GlobalPresence::Unknown`), that is not itself a global alias or the
    /// modeled `process`: those keep their modeled value. The read is
    /// `globalThis.name` — **a dynamic boundary**: whatever the program or
    /// host stored there is only known at run time, see
    /// [`ExprKind::GlobalObject`] — narrowed to the DECLARED type by a checked
    /// cast at the read, so the rest of the program keeps the declared static
    /// type. A declared `unknown` stays erased.
    pub(in crate::lowering) fn ambient_global_member_read(
        &mut self,
        name: &str,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        if smelt_stdlib::global_member_presence(name) != smelt_stdlib::GlobalPresence::Unknown
            || matches!(name, "structuredClone" | "fetch" | "process")
            || ambient_globals::is_global_alias_name(name)
            || self.imports.is_global_object_alias(name)
        {
            return None;
        }
        let span = self.span(start, end);
        // not a new erasure: read off the erased global object (recorded in global_object_value_expression), then narrowed to the declared type
        let unknown_ty = self.unknown_type(NotNewErasure::ErasedUpstream);
        let receiver = self.global_object_value_expression(start, end, body);
        // A static member read off the erased global object, which the emitter
        // renders as the canonical erased property read.
        let field = self.intern_source_name(name);
        let value = body.push_expr(Expr {
            kind: ExprKind::Field { receiver, field },
            ty: unknown_ty,
            span,
        });
        let declared = self.module_globals.get(name).copied().unwrap_or(unknown_ty);
        if matches!(self.ctx.krate.types.get(declared), Some(Type::Unknown)) {
            return Some(value);
        }
        Some(body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value,
                target: declared,
            },
            ty: declared,
            span,
        }))
    }

    /// Build the value of a bare global-object reference (`globalThis`,
    /// `global`, `self`).
    ///
    /// Every reference is the ONE shared global object
    /// ([`ExprKind::GlobalObject`], a dynamic boundary documented there), not a
    /// fresh marker record per read: a write through one reference
    /// (`Object.assign(global, {..})`) must be visible through every other,
    /// including the ambient `declare const` reads that resolve against it.
    pub(in crate::lowering) fn global_object_value_expression(
        &mut self,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let span = self.span(start, end);
        let unknown_ty = self.erase_with(ErasureReason::ByName, "globalThis");
        body.push_expr(Expr {
            kind: ExprKind::GlobalObject,
            ty: unknown_ty,
            span,
        })
    }

    /// Build a `(value) => <PrimitiveCast op>(value)` closure value.
    ///
    /// The single parameter is typed `unknown` so any argument the closure is
    /// later applied to is accepted; the result type matches the cast's output.
    pub(in crate::lowering) fn builtin_cast_closure_expression(
        &mut self,
        op: PrimitiveCastOp,
        return_type: Type,
        span: Span,
        outer_body: &mut Body,
    ) -> smelt_hir::ExprId {
        // runtime-helper signature: the builtin closure accepts any tagged argument
        let value_ty = self.unknown_type(NotNewErasure::RuntimeHelperSignature);
        let result_ty = self.ctx.krate.types.intern(return_type);
        self.builtin_unary_closure_expression(value_ty, result_ty, span, outer_body, |value_expr| {
            ExprKind::PrimitiveCast {
                op,
                operand: value_expr,
            }
        })
    }

    /// Build a `(value: string) => <PrimitiveCast op>(value)` closure value.
    ///
    /// Used for the string-to-number parse builtins (`parseInt`, `parseFloat`),
    /// whose single argument is a string. A concrete `string` parameter routes
    /// the cast through its real numeric-parse emission rather than the erased
    /// `unknown` fallback (which would yield a constant `0`).
    pub(in crate::lowering) fn builtin_string_cast_closure_expression(
        &mut self,
        op: PrimitiveCastOp,
        span: Span,
        outer_body: &mut Body,
    ) -> smelt_hir::ExprId {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let result_ty = self.ctx.krate.types.intern(Type::Float);
        self.builtin_unary_closure_expression(
            string_ty,
            result_ty,
            span,
            outer_body,
            |value_expr| ExprKind::PrimitiveCast {
                op,
                operand: value_expr,
            },
        )
    }

    /// Build the `parseInt` function value: `(value: string) => parseInt(value)`,
    /// or with `with_radix` the two-parameter `(value: string, radix: number)`
    /// form a callback position needs when its caller passes a second number.
    pub(in crate::lowering) fn builtin_parse_int_closure_expression(
        &mut self,
        with_radix: bool,
        span: Span,
        outer_body: &mut Body,
    ) -> smelt_hir::ExprId {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        let extra: &[(&str, smelt_hir::TypeId)] = if with_radix {
            &[("radix", float_ty)]
        } else {
            &[]
        };
        let int_ty = self.ctx.krate.types.intern(Type::Int);
        self.builtin_closure_expression(
            ("value", string_ty),
            extra,
            float_ty,
            span,
            outer_body,
            false,
            |body, value, extra_reads| {
                let radix = extra_reads.first().copied().unwrap_or_else(|| {
                    body.push_expr(Expr {
                        kind: ExprKind::Literal(Literal::Int(0)),
                        ty: int_ty,
                        span,
                    })
                });
                ExprKind::ParseIntRadix {
                    operand: value,
                    radix,
                }
            },
        )
    }

    /// Build a `(value) => <NumericPredicate op>(value)` closure value.
    pub(in crate::lowering) fn builtin_numeric_predicate_closure_expression(
        &mut self,
        op: NumericPredicateOp,
        span: Span,
        outer_body: &mut Body,
    ) -> smelt_hir::ExprId {
        let value_ty = self.ctx.krate.types.intern(Type::Float);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        self.builtin_unary_closure_expression(value_ty, bool_ty, span, outer_body, |value_expr| {
            ExprKind::NumericPredicate {
                op,
                operand: value_expr,
            }
        })
    }

    /// Synthesize a single-argument closure value whose body returns `make_body`
    /// applied to the parameter read.
    ///
    /// Shared by the builtin coercion/parse/predicate value lowerings so each
    /// only specifies its parameter type, result type, and the IR op to run.
    pub(in crate::lowering) fn builtin_unary_closure_expression(
        &mut self,
        param_ty: smelt_hir::TypeId,
        return_ty: smelt_hir::TypeId,
        span: Span,
        outer_body: &mut Body,
        make_body: impl FnOnce(smelt_hir::ExprId) -> ExprKind,
    ) -> smelt_hir::ExprId {
        self.builtin_unary_closure_expression_with_throw(
            param_ty, return_ty, span, outer_body, false, make_body,
        )
    }

    /// [`Self::builtin_unary_closure_expression`], with the throwing flag.
    ///
    /// A builtin that can throw needs `may_throw: true` on the closure's
    /// function type, or the propagation pass gives the indirect call no unwind
    /// edge and the backend renders the fallible call as a panicking unwrap —
    /// so `tryDecode(str, decodeURIComponent)` would abort where the source
    /// wrote a `catch`. Separate from the plain constructor so that infallible
    /// callers do not have to thread a `false` through the call.
    pub(in crate::lowering) fn builtin_unary_closure_expression_with_throw(
        &mut self,
        param_ty: smelt_hir::TypeId,
        return_ty: smelt_hir::TypeId,
        span: Span,
        outer_body: &mut Body,
        may_throw: bool,
        make_body: impl FnOnce(smelt_hir::ExprId) -> ExprKind,
    ) -> smelt_hir::ExprId {
        self.builtin_closure_expression(
            ("value", param_ty),
            &[],
            return_ty,
            span,
            outer_body,
            may_throw,
            |_, value, _| make_body(value),
        )
    }

    /// Synthesize a closure value with the named, typed parameters `first`
    /// then `extra`, whose body returns `make_body` applied to the closure
    /// body, the read of `first` and the reads of `extra` in order.
    ///
    /// The general form behind the unary builtin closures, for a builtin whose
    /// value form takes more than one argument (`xs.map(parseInt)` passes the
    /// element index as the radix).
    pub(in crate::lowering) fn builtin_closure_expression(
        &mut self,
        first: (&str, smelt_hir::TypeId),
        extra: &[(&str, smelt_hir::TypeId)],
        return_ty: smelt_hir::TypeId,
        span: Span,
        outer_body: &mut Body,
        may_throw: bool,
        make_body: impl FnOnce(&mut Body, smelt_hir::ExprId, &[smelt_hir::ExprId]) -> ExprKind,
    ) -> smelt_hir::ExprId {
        let mut closure_body = Body::new(None, span);
        let mut closure_params = Vec::with_capacity(extra.len() + 1);
        let mut push_param =
            |this: &mut Self,
             param_body: &mut Body,
             (source_name, ty): (&str, smelt_hir::TypeId)| {
                let name = this.intern_source_name(source_name);
                let local = param_body.push_local(LocalDecl {
                    name: Some(name),
                    ty,
                    mutable: false,
                    span,
                });
                param_body.params.push(local);
                closure_params.push(Param {
                    name,
                    local,
                    ty,
                    span,
                });
                param_body.push_expr(Expr {
                    kind: ExprKind::Local(local),
                    ty,
                    span,
                })
            };
        let first_read = push_param(self, &mut closure_body, first);
        let extra_reads: Vec<smelt_hir::ExprId> = extra
            .iter()
            .map(|&param| push_param(self, &mut closure_body, param))
            .collect();
        let kind = make_body(&mut closure_body, first_read, &extra_reads);
        let result = closure_body.push_expr(Expr {
            kind,
            ty: return_ty,
            span,
        });
        closure_body.push_stmt(Stmt::Return(Some(result)));
        let body = self.ctx.krate.push_body(closure_body);
        let closure_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: std::iter::once(first)
                .chain(extra.iter().copied())
                .map(|(_, ty)| ty)
                .collect(),
            rest: None,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty,
            is_async: false,
            may_throw,
        }));
        outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: closure_params,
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
            ty: closure_ty,
            span,
        })
    }

    /// Synthesize a parameterless closure value whose body returns an
    /// expression of `kind` typed `return_ty`: the value form of a nullary
    /// builtin (`const now = Date.now`).
    pub(in crate::lowering) fn builtin_nullary_closure_expression(
        &mut self,
        return_ty: smelt_hir::TypeId,
        span: Span,
        outer_body: &mut Body,
        kind: ExprKind,
    ) -> smelt_hir::ExprId {
        let mut closure_body = Body::new(None, span);
        let result = closure_body.push_expr(Expr {
            kind,
            ty: return_ty,
            span,
        });
        closure_body.push_stmt(Stmt::Return(Some(result)));
        let body = self.ctx.krate.push_body(closure_body);
        let closure_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: Vec::new(),
            rest: None,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty,
            is_async: false,
            may_throw: false,
        }));
        outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: Vec::new(),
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
            ty: closure_ty,
            span,
        })
    }

    /// Read the declared return type of a synthesized closure value expression.
    ///
    /// Callback positions need the callback's return type to type the array
    /// method result; the builtin closures built above carry it in their
    /// interned `Type::Function`. Falls back to `unknown` for non-function
    /// values, which never occurs for the builtin closure helpers.
    pub(in crate::lowering) fn closure_value_return_ty(
        &mut self,
        expr: smelt_hir::ExprId,
        body: &Body,
    ) -> smelt_hir::TypeId {
        let ty = Self::expr_ty(body, expr);
        match self.ctx.krate.types.get(ty) {
            Some(Type::Function(function)) => function.return_ty,
            // An erased value's call result is erased by propagation; any other
            // non-function value has its shape dropped here, which is recorded.
            _ => self.erase_unless_unknown(ty, ErasureReason::ByName),
        }
    }

    /// Read an object namespace (`const fmts = { y(d) {..}, d(d) {..} }`,
    /// modeled as one module function per member, see
    /// `object_namespace_declaration`) as a VALUE: a record of its members'
    /// function values, keyed by member name.
    ///
    /// A member read (`fmts.y(..)`) resolves to the member function and never
    /// gets here; this is every other read: an index by a runtime key
    /// (date-fns' `lightFormatters[firstCharacter as Token]`), an argument, an
    /// assignment. With no value for the name, those reads fell through to an
    /// unmodeled-import placeholder, so every lookup silently missed, in the
    /// declaring module and in every module that imports it.
    ///
    /// The record is typed as precisely as the members allow: when every
    /// member has one function type (a formatter table), it is a
    /// `Dict<string, F>` of that function type, which is what the same object
    /// literal lowers to where it is not a namespace. Members of different
    /// function types cannot share one value type, so the record holds them
    /// erased (`ErasureReason::ErasedUnion`). `None` when `name` is no
    /// namespace here.
    fn object_namespace_value_expression(
        &mut self,
        name: &str,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(members) = self.object_namespaces.get(name).cloned() else {
            return Ok(None);
        };
        let Some(first) = members.values().next().copied() else {
            return Ok(None);
        };
        // One object, however many reads and importers: see `identity_slots`.
        let span = self.span(start, end);
        self.identity_slot_read(
            IdentitySlotKey::Namespace(first),
            name,
            None,
            span,
            body,
            |this, init| this.object_namespace_literal(&members, start, end, init),
        )
        .map(Some)
    }

    /// The dictionary of an object namespace's members, each a function value.
    fn object_namespace_literal(
        &mut self,
        members: &indexmap::IndexMap<String, smelt_hir::ItemId>,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(start, end);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let mut entries = Vec::with_capacity(members.len());
        for (key, item) in members {
            let value = self.item_function_closure_expression(*item, start, end, body)?;
            let key = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(key.clone())),
                ty: string_ty,
                span,
            });
            entries.push((key, value));
        }
        let mut value_tys = entries.iter().map(|(_, value)| Self::expr_ty(body, *value));
        let first = value_tys.next();
        let value_ty = match first {
            Some(first) if value_tys.all(|ty| ty == first) => first,
            _ => {
                let erased = self.erase_with(ErasureReason::ErasedUnion, "object namespace value");
                for (_, value) in &mut entries {
                    *value = Self::erase_to_unknown(*value, erased, span, body);
                }
                erased
            }
        };
        let ty = self.ctx.krate.types.intern(Type::Dict(string_ty, value_ty));
        Ok(body.push_expr(Expr {
            kind: ExprKind::DictLit(entries),
            ty,
            span,
        }))
    }

    /// A value read of the const item `item`, named `name`: its shared slot
    /// when the value is an object (see `identity_slots`), else the
    /// initializer.
    ///
    /// A value whose source annotation is itself erased (`unknown[]`) keeps its
    /// per-read rebuild (see the known gap in `identity_slots`); the item's own
    /// type cannot tell, as a folded literal may lower to an erased record
    /// whatever its annotation (a date-fns `Locale`).
    pub(in crate::lowering) fn const_item_value_read(
        &mut self,
        name: &str,
        item: smelt_hir::ItemId,
        const_item: &ConstItem,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let source_erased =
            crate::lowering::support::source_spelling(&self.ctx.krate, const_item.name)
                .is_some_and(|text| {
                    self.ctx
                        .source_erased_consts
                        .contains(&(const_item.span.file, text.to_owned()))
                });
        if self.has_reference_identity(const_item.ty) && !source_erased {
            let span = self.span(start, end);
            return self.identity_slot_read(
                IdentitySlotKey::Item(item),
                name,
                Some(const_item.ty),
                span,
                body,
                |this, init| this.const_item_expression(const_item, start, end, init),
            );
        }
        self.const_item_expression(const_item, start, end, body)
    }

    /// A value read of the object constant `name`: its shared slot when the
    /// constant is a module-level object (see `identity_slots`), else the
    /// recreated literal.
    pub(in crate::lowering) fn object_const_value_read(
        &mut self,
        name: &str,
        value: &crate::ObjectConst,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        match value.site {
            Some(site) if self.has_reference_identity(value.ty) => {
                let span = self.span(start, end);
                self.identity_slot_read(
                    IdentitySlotKey::Site(site.file, site.start, site.end),
                    name,
                    Some(value.ty),
                    span,
                    body,
                    |this, init| Ok(this.object_const_expression(value, start, end, init)),
                )
            }
            _ => Ok(self.object_const_expression(value, start, end, body)),
        }
    }

    /// Wrap a function item in a first-class closure value for argument positions.
    pub(in crate::lowering) fn item_function_closure_expression(
        &mut self,
        item: smelt_hir::ItemId,
        start: u32,
        end: u32,
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        self.item_function_closure_expression_with_max_params(
            item,
            usize::MAX,
            start,
            end,
            outer_body,
        )
    }

    /// Wrap a function item in a closure value capped at a caller-supplied arity.
    ///
    /// JavaScript callback call sites adapt arity at runtime: a caller that
    /// supplies `max_params` arguments simply leaves any further declared
    /// parameters `undefined`. When the item declares more parameters than the
    /// call site supplies (`xs.map(orderBy)` supplies 3, `orderBy` declares 4),
    /// the wrapper closure therefore only declares the supplied arity and calls
    /// the item with those arguments; the item call pads the remaining
    /// (optional, per the source type checker) parameters with their defaults
    /// downstream, matching the JavaScript `undefined` tail. Items declaring
    /// `max_params` or fewer parameters (including zero) are wrapped at their
    /// own arity, since callback callers only pass what the closure declares.
    pub(in crate::lowering) fn item_function_closure_expression_with_max_params(
        &mut self,
        item: smelt_hir::ItemId,
        max_params: usize,
        start: u32,
        end: u32,
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let Item::Function(function) = self.item_ref(item).clone() else {
            return Err(SmeltError::unsupported(
                self.span(start, end),
                "only function items can be wrapped as closure values",
            ));
        };
        let span = self.span(start, end);
        let wrapped_params_len = function.params.len().min(max_params);
        let truncated = wrapped_params_len < function.params.len();
        let mut closure_body = Body::new(None, span);
        let mut closure_params = Vec::new();
        let mut call_args = Vec::new();
        for param in function.params.iter().take(wrapped_params_len) {
            let local = closure_body.push_local(LocalDecl {
                name: Some(param.name),
                ty: param.ty,
                mutable: false,
                span: param.span,
            });
            closure_body.params.push(local);
            closure_params.push(Param {
                name: param.name,
                local,
                ty: param.ty,
                span: param.span,
            });
            call_args.push(closure_body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty: param.ty,
                span: param.span,
            }));
        }
        let item_ty = self.item_expr_type(item, span)?;
        let type_args = self.value_type_args(item, item_ty, span);
        let callee = closure_body.push_expr(Expr {
            kind: ExprKind::Item(item, type_args),
            ty: item_ty,
            span,
        });
        let call = closure_body.push_expr(Expr {
            kind: ExprKind::Call {
                callee,
                args: call_args,
            },
            ty: function.return_ty,
            span,
        });
        closure_body.push_stmt(Stmt::Return(Some(call)));
        let body_id = self.ctx.krate.push_body(closure_body);
        // A truncated wrapper drops the item's trailing parameters (and any rest
        // parameter that falls beyond the cap), so its declared surface is the
        // capped prefix with every remaining parameter required.
        let rest = function.rest.filter(|index| *index < wrapped_params_len);
        let required_params = if truncated {
            function
                .required_params
                .map(|required| required.min(wrapped_params_len))
        } else {
            function.required_params
        };
        let closure_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: function
                .params
                .iter()
                .take(wrapped_params_len)
                .map(|param| param.ty)
                .collect(),
            rest,
            required_params,
            mutable_params: Vec::new(),
            return_ty: function.return_ty,
            is_async: function.is_async,
            may_throw: false,
        }));
        Ok(outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: closure_params,
                rest,
                required_params,
                return_ty: function.return_ty,
                captures: Vec::new(),
                body: body_id,
                // Tag this wrapper with its source function item so codegen caches
                // one runtime wrapper per item, giving every `func1`-as-value
                // reference the same JavaScript reference identity under `===`.
                // Truncated wrappers stay untagged: the per-item wrapper cache is
                // keyed by item alone, and a capped-arity wrapper must not alias
                // the full-arity wrapper emitted for ordinary value positions.
                name: None,
                // The item's own `Function.length`, truncated wrapper included:
                // capping the Rust arity does not change the JavaScript value.
                length: function.length.map(smelt_hir::FunctionLength::Declared),
                function_item: if truncated { None } else { Some(item) },
                // A function item's value wrapper forwards its call's receiver
                // to the item: it is not a JavaScript function of its own.
                this_binding: smelt_hir::ClosureThis::Forwarded,
                span,
            }),
            ty: closure_ty,
            span,
        }))
    }

    /// The value of a function item whose binding declares a rest signature
    /// that binds some of the item's fixed parameters by position (`const
    /// plain: AnyFn = (a) => a`, `type AnyFn = (...args: number[]) => number`),
    /// or `None` for any other item.
    ///
    /// Rule: such a binding's value IS a function of the declared type, as
    /// TypeScript types it. Every value read of it is this one wrapper
    /// (`function_item`-tagged, so codegen caches one `Rc` per item and type,
    /// `function_item_typed_accessor`), and a slot of the declared type, bare,
    /// optional, a union arm, a record field or a collection element, holds
    /// it as it is: no adapter, so `===` holds. The wrapper takes the declared
    /// parameters and calls the item with them, binding the item's parameters
    /// at and past the declared rest to the rest list's elements by position,
    /// as JavaScript binds them (a missing element reads as the element type's
    /// hole, as the adapter at a bare slot reads it). Direct calls
    /// (`plain(5)`) still call the item.
    ///
    /// Requirement: `slot === plain` wherever `slot` was assigned from
    /// `plain`, a call through any slot answers what the item answers for
    /// those positional arguments, and the value has the declared Rust type
    /// (`Rc<dyn Fn(SmeltList<f64>) -> f64>`).
    fn item_value_at_rest_signature(
        &mut self,
        item: smelt_hir::ItemId,
        declared: smelt_hir::TypeId,
        start: u32,
        end: u32,
        outer_body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Item::Function(function) = self.item_ref(item).clone() else {
            return Ok(None);
        };
        let Some(Type::Function(signature)) = self.ctx.krate.types.get(declared).cloned() else {
            return Ok(None);
        };
        let Some(rest_index) = signature.rest else {
            return Ok(None);
        };
        // An item with a rest of its own, or none of its fixed parameters at
        // the declared rest, already has a shape its own value stands for.
        if function.rest.is_some() || function.params.len() <= rest_index {
            return Ok(None);
        }
        let Some(&rest_ty) = signature.params.get(rest_index) else {
            return Ok(None);
        };
        let Some(Type::List(element_ty)) = self.ctx.krate.types.get(rest_ty).cloned() else {
            return Ok(None);
        };
        let span = self.span(start, end);
        let index_ty = self.ctx.krate.types.intern(Type::Int);
        let mut closure_body = Body::new(None, span);
        let mut closure_params = Vec::new();
        let mut locals = Vec::new();
        for (index, ty) in signature.params.iter().copied().enumerate() {
            let name = self.ctx.krate.symbols.intern(&format!("arg{index}"));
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
            locals.push((local, ty));
        }
        let mut call_args = Vec::new();
        for position in 0..function.params.len() {
            let arg = if position < rest_index {
                let Some(&(local, ty)) = locals.get(position) else {
                    return Ok(None);
                };
                closure_body.push_expr(Expr {
                    kind: ExprKind::Local(local),
                    ty,
                    span,
                })
            } else {
                let Some(&(rest_local, _)) = locals.get(rest_index) else {
                    return Ok(None);
                };
                let receiver = closure_body.push_expr(Expr {
                    kind: ExprKind::Local(rest_local),
                    ty: rest_ty,
                    span,
                });
                let offset = i64::try_from(position - rest_index).unwrap_or(i64::MAX);
                let index = closure_body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Int(offset)),
                    ty: index_ty,
                    span,
                });
                closure_body.push_expr(Expr {
                    kind: ExprKind::Index { receiver, index },
                    ty: element_ty,
                    span,
                })
            };
            call_args.push(arg);
        }
        let item_ty = self.item_expr_type(item, span)?;
        let type_args = self.value_type_args(item, item_ty, span);
        let callee = closure_body.push_expr(Expr {
            kind: ExprKind::Item(item, type_args),
            ty: item_ty,
            span,
        });
        let call = closure_body.push_expr(Expr {
            kind: ExprKind::Call {
                callee,
                args: call_args,
            },
            ty: function.return_ty,
            span,
        });
        closure_body.push_stmt(Stmt::Return(Some(call)));
        let body_id = self.ctx.krate.push_body(closure_body);
        Ok(Some(outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: closure_params,
                rest: signature.rest,
                required_params: signature.required_params,
                return_ty: signature.return_ty,
                captures: Vec::new(),
                body: body_id,
                name: None,
                length: function.length.map(smelt_hir::FunctionLength::Declared),
                function_item: Some(item),
                this_binding: smelt_hir::ClosureThis::Forwarded,
                span,
            }),
            ty: declared,
            span,
        })))
    }

    /// Synthesize a read value for a known module-level variable.
    ///
    /// This is the LAST resort for a module binding with no local, no slot and
    /// no folded value. A binding read from an item context (a function or
    /// class body, a lifted arrow, a replayed const initializer, a slot's own
    /// initializer) is lifted to a module slot or folded before any body is
    /// lowered — see `ModuleBuilder::collect_item_context_reads` and
    /// `collect_class_value_globals` — so a real read does not reach the
    /// default-value arms below. What still arrives is a binding those passes
    /// cannot lift (a destructured or uninitialized binding, an erased binding
    /// the program calls) and an erased host/import name.
    pub(in crate::lowering) fn module_global_expression(
        &mut self,
        name: &str,
        ty: smelt_hir::TypeId,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(collection) = self.consts.collection(name).cloned() {
            let span = self.span(start, end);
            return self.const_collection_read(name, &collection, span, body);
        }
        if let Some(Type::Function(function)) = self.ctx.krate.types.get(ty).cloned() {
            return self.module_global_function_expression(&function, ty, start, end, body);
        }
        // A CLASS INSTANCE has no meaningful default. Fabricating one here —
        // an empty erased record cast to the class — silently discarded the
        // value the module's initializer produced, and emitted the cast at the
        // record type rather than at `SmeltUnknown`, so the generated crate did
        // not even compile (`standards-module-const-host-value.md`, in git history).
        //
        // Such a binding lifts to a module-global slot in
        // `ModuleBuilder::collect_class_value_globals`, and the read resolves
        // through `GlobalGet` before ever reaching here. What still arrives is
        // a binding that pass could not lift, and for those a named blocker is
        // the honest answer.
        //
        // An AMBIENT binding is the exception, and not an arbitrary one: a
        // `declare const x: SomeInterface` has no initializer at all, so there
        // is no value to lose. It is a claim that the HOST provides `x`, and
        // when the profile models no such global the erased record IS the
        // honest representation of an opaque host value — `declare const
        // memoize: Memoize` reaching `new memoize.Cache()` is the shape that
        // depends on it. The defect this blocker replaces was specifically a
        // binding whose OWN initializer ran and was then thrown away.
        // Scoped to a MODELED class — one the stdlib registry knows, whose
        // values have a concrete generated Rust representation. Any other
        // `Type::Class` keeps the erased record: a user class, and also an
        // INTERSECTION ALIAS (`type C = A & B` lowers to a nominal class), for
        // which the empty record is the existing representation and changing it
        // is not what this fixes.
        if let Some(Type::Class {
            name: class_name, ..
        }) = self.ctx.krate.types.get(ty)
            && self.stdlib_class_of_type(ty).is_some()
            && !self.ambient_value_declarations.contains(name)
        {
            let class = self
                .ctx
                .krate
                .symbols
                .get(*class_name)
                .unwrap_or("<unknown>")
                .to_owned();
            return Err(SmeltError::unsupported(
                self.span(start, end),
                format!(
                    "module-level binding `{name}` holds a `{class}` instance that cannot be \
                     read from here; a class-typed module binding is read through a module \
                     slot, which needs an initializer expression and a name the reading \
                     function does not also bind itself"
                ),
            ));
        }
        // Every class-typed binding the blocker above did not claim keeps the
        // erased record: an ambient one (host-provided, no initializer to lose),
        // a user class, an intersection alias.
        let is_record_class = matches!(self.ctx.krate.types.get(ty), Some(Type::Class { .. }));
        if is_record_class
            || matches!(
                self.ctx.krate.types.get(ty),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_) | Type::Union(_))
            )
        {
            return Ok(body.push_expr(Expr {
                kind: ExprKind::UnmodeledImport,
                ty,
                span: self.span(start, end),
            }));
        }
        let kind = match self.ctx.krate.types.get(ty) {
            Some(Type::Dict(_, _) | Type::JsMap(_, _)) => ExprKind::DictLit(Vec::new()),
            Some(Type::None(_) | Type::Optional(..)) => ExprKind::Literal(Literal::None),
            Some(Type::Bool) => ExprKind::Literal(Literal::Bool(false)),
            Some(Type::Int) => ExprKind::Literal(Literal::Int(0)),
            Some(Type::Float) => ExprKind::Literal(Literal::Float(0.0)),
            Some(Type::String) => ExprKind::Literal(Literal::String(String::new())),
            Some(Type::List(_) | Type::Tuple(_)) => ExprKind::ListLit(Vec::new()),
            Some(Type::Set(_)) => ExprKind::SetLit(Vec::new()),
            _ => {
                return Err(SmeltError::unsupported(
                    self.span(start, end),
                    "module-level variable type is not lowered for function reads yet",
                ));
            }
        };
        Ok(body.push_expr(Expr {
            kind,
            ty,
            span: self.span(start, end),
        }))
    }

    /// Recreate one module-level constant collection element in the active body.
    pub(in crate::lowering) fn const_collection_item_expression(
        &mut self,
        item: &ConstCollectionItem,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        match &item.value {
            ConstCollectionValue::Expr(kind) => body.push_expr(Expr {
                kind: kind.clone(),
                ty: item.ty,
                span,
            }),
            ConstCollectionValue::UnknownNull => {
                let none = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::None),
                    ty: self.ctx.krate.types.intern(Type::UNDEFINED),
                    span,
                });
                body.push_expr(Expr {
                    kind: ExprKind::UnknownCast {
                        value: none,
                        target: item.ty,
                    },
                    ty: item.ty,
                    span,
                })
            }
            ConstCollectionValue::UnknownArray => {
                // not a new erasure: the const collection item was erased when it was registered
                let unknown_ty = self.unknown_type(NotNewErasure::ErasedUpstream);
                let list_ty = self.ctx.krate.types.intern(Type::List(unknown_ty));
                let array = body.push_expr(Expr {
                    kind: ExprKind::ListLit(Vec::new()),
                    ty: list_ty,
                    span,
                });
                body.push_expr(Expr {
                    kind: ExprKind::UnknownCast {
                        value: array,
                        target: item.ty,
                    },
                    ty: item.ty,
                    span,
                })
            }
            ConstCollectionValue::UnknownObject => {
                let key_ty = self.ctx.krate.types.intern(Type::String);
                // not a new erasure: the const collection item was erased when it was registered
                let value_ty = self.unknown_type(NotNewErasure::ErasedUpstream);
                let dict_ty = self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty));
                let object = body.push_expr(Expr {
                    kind: ExprKind::DictLit(Vec::new()),
                    ty: dict_ty,
                    span,
                });
                body.push_expr(Expr {
                    kind: ExprKind::UnknownCast {
                        value: object,
                        target: item.ty,
                    },
                    ty: item.ty,
                    span,
                })
            }
            ConstCollectionValue::UnknownFunction => {
                let param_ty = self.ctx.krate.types.intern(Type::List(item.ty));
                let function_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
                    params: vec![param_ty],
                    rest: None,
                    required_params: None,
                    mutable_params: Vec::new(),
                    return_ty: item.ty,
                    is_async: false,
                    may_throw: false,
                }));
                let function = FunctionType {
                    params: vec![param_ty],
                    rest: None,
                    required_params: None,
                    mutable_params: Vec::new(),
                    return_ty: item.ty,
                    is_async: false,
                    may_throw: false,
                };
                match self.module_global_function_expression(
                    &function,
                    function_ty,
                    span.start,
                    span.end,
                    body,
                ) {
                    Ok(function_value) => body.push_expr(Expr {
                        kind: ExprKind::UnknownCast {
                            value: function_value,
                            target: item.ty,
                        },
                        ty: item.ty,
                        span,
                    }),
                    Err(_) => body.push_expr(Expr {
                        kind: ExprKind::Literal(Literal::None),
                        ty: self.ctx.krate.types.intern(Type::UNDEFINED),
                        span,
                    }),
                }
            }
        }
    }

    /// Synthesize a callable value for a known module-level function constant.
    ///
    /// Date-fns stores helper callbacks in non-exported top-level `const`
    /// bindings and then reads those bindings while building exported locale
    /// objects. The module body owns the real closure, while exported constant
    /// lowering only needs a callable value with the same public type.
    pub(in crate::lowering) fn module_global_function_expression(
        &mut self,
        function: &FunctionType,
        ty: smelt_hir::TypeId,
        start: u32,
        end: u32,
        outer_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(start, end);
        let mut body = Body::new(None, span);
        let mut params = Vec::new();
        for (index, param_ty) in function.params.iter().copied().enumerate() {
            let name = self.intern_source_name(&format!("arg_{index}"));
            let local = body.push_local(LocalDecl {
                name: Some(name),
                ty: param_ty,
                mutable: false,
                span,
            });
            body.params.push(local);
            params.push(Param {
                name,
                local,
                ty: param_ty,
                span,
            });
        }
        let value = self.default_module_global_value(function.return_ty, span, &mut body)?;
        body.push_stmt(Stmt::Return(Some(value)));
        let body_id = self.ctx.krate.push_body(body);
        Ok(outer_body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params,
                rest: None,
                required_params: None,
                return_ty: function.return_ty,
                captures: Vec::new(),
                body: body_id,
                name: None,
                length: None,
                function_item: None,
                this_binding: smelt_hir::ClosureThis::Own,
                span,
            }),
            ty,
            span,
        }))
    }

    /// Build a conservative default expression for synthesized module globals.
    pub(in crate::lowering) fn default_module_global_value(
        &mut self,
        ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let kind = match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::None(_)) => ExprKind::Literal(Literal::None),
            Some(Type::Bool) => ExprKind::Literal(Literal::Bool(false)),
            Some(Type::Int) => ExprKind::Literal(Literal::Int(0)),
            Some(Type::Float) => ExprKind::Literal(Literal::Float(0.0)),
            Some(Type::String) => ExprKind::Literal(Literal::String(String::new())),
            Some(Type::List(_)) => ExprKind::ListLit(Vec::new()),
            Some(Type::Dict(_, _) | Type::JsMap(_, _)) => ExprKind::DictLit(Vec::new()),
            Some(Type::Optional(..)) => {
                let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::None),
                    ty: none_ty,
                    span,
                }));
            }
            Some(Type::Future(_)) => {
                let duration = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Float(0.0)),
                    ty: self.ctx.krate.types.intern(Type::Float),
                    span,
                });
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::AsyncOp {
                        op: AsyncOp::Sleep,
                        args: vec![duration],
                    },
                    ty,
                    span,
                }));
            }
            Some(Type::Unknown | Type::Class { .. } | Type::TypeParam { .. } | Type::Mapped(_)) => {
                let key_ty = self.ctx.krate.types.intern(Type::String);
                let value_ty = self.erase_with(ErasureReason::ByName, "module global default");
                let dict_ty = self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty));
                let value = body.push_expr(Expr {
                    kind: ExprKind::DictLit(Vec::new()),
                    ty: dict_ty,
                    span,
                });
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::UnknownCast { value, target: ty },
                    ty,
                    span,
                }));
            }
            // A function declared to return `never` cannot return a value at
            // all, so a stub for it must not try: the honest body is a throw.
            // This is the same shape an absent global lowers to, and it is
            // reached whenever such a closure is forward-referenced.
            Some(Type::Never) => {
                let string_ty = self.ctx.krate.types.intern(Type::String);
                let message = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(
                        "TypeError: a function declared `never` was called".to_owned(),
                    )),
                    ty: string_ty,
                    span,
                });
                body.push_stmt(Stmt::Throw(message));
                // The throw is the body's terminator, but the caller appends a
                // `return`, so an expression of the declared type is still
                // needed as the (unreachable) operand. `None` is the smallest
                // one that type-checks and can never be observed.
                let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
                return Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::None),
                    ty: none_ty,
                    span,
                }));
            }
            // A union's default is the default of the arm that has one. `None`
            // wins when the union admits it (`T | undefined` defaults to
            // `undefined`, which is what JavaScript would answer); otherwise
            // the first arm with a representable default is used, so a
            // `string | number` stub answers `""` rather than blocking.
            Some(Type::Union(arms)) => {
                let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
                if arms.contains(&none_ty) {
                    return Ok(body.push_expr(Expr {
                        kind: ExprKind::Literal(Literal::None),
                        ty: none_ty,
                        span,
                    }));
                }
                for arm in arms {
                    if let Ok(value) = self.default_module_global_value(arm, span, body) {
                        return Ok(value);
                    }
                }
                return Err(SmeltError::unsupported(
                    span,
                    "module-level function returns a union with no representable default value",
                ));
            }
            Some(Type::Set(_)) => ExprKind::SetLit(Vec::new()),
            // Each element gets its own default, recursively.
            Some(Type::Tuple(element_tys)) => {
                let mut elements = Vec::with_capacity(element_tys.len());
                for element_ty in element_tys {
                    elements.push(self.default_module_global_value(element_ty, span, body)?);
                }
                ExprKind::TupleLit(elements)
            }
            // Naming the type is the difference between a blocker someone can
            // act on and one that needs a debugger to reproduce; the round-1
            // `JSON.stringify` diagnostic taught the same lesson.
            other => {
                return Err(SmeltError::unsupported(
                    span,
                    format!(
                        "module-level function return type needs a supported default value \
                         (got {other:?})"
                    ),
                ));
            }
        };
        Ok(body.push_expr(Expr { kind, ty, span }))
    }

    /// Inline an importable HIR const item into the current expression body.
    pub(in crate::lowering) fn const_item_expression(
        &self,
        const_item: &ConstItem,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let source_body = self
            .ctx
            .krate
            .bodies
            .get(usize::try_from(const_item.body.0).unwrap_or(usize::MAX))
            .cloned()
            .ok_or_else(|| {
                SmeltError::unsupported(
                    self.span(start, end),
                    "const item body is not available for inlining",
                )
            })?;
        Self::clone_const_body_expr(&source_body, const_item.value, body)
    }

    /// Clone one expression from a const body, remapping nested expression IDs.
    ///
    /// Cloning is fully structural: every expression kind is rebuilt through
    /// [`ExprKind::try_map_child_exprs`], which remaps direct child expression
    /// IDs into the target body while preserving crate-global references
    /// (items, types, symbols, closure bodies). The only shapes rejected here
    /// are the ones that genuinely point into the source body's local arenas —
    /// `Local` variables and statement `Block`s — because those cannot move to
    /// another body by expression cloning alone.
    pub(in crate::lowering) fn clone_const_body_expr(
        source_body: &Body,
        expr_id: smelt_hir::ExprId,
        target_body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let expr = source_body.expr_at(expr_id).cloned().ok_or_else(|| {
            SmeltError::unsupported(
                source_body
                    .block_at(source_body.root)
                    .map_or(Span::new(FileId(0), 0, 0), |block| block.span),
                "const expression is missing",
            )
        })?;
        if matches!(expr.kind, ExprKind::Local(_) | ExprKind::Block(_)) {
            return Err(SmeltError::unsupported(
                expr.span,
                "const item expression references body-local state that cannot be inlined",
            ));
        }
        // A constant is evaluated once, so every inlined read of it is that one
        // evaluation: a `Symbol(d)` initializer is its first-evaluation symbol,
        // never a fresh one per read (`x === partial.placeholder`).
        if let ExprKind::SymbolUnique { base } = expr.kind {
            return Self::clone_const_body_expr(source_body, base, target_body);
        }
        let kind = expr.kind.try_map_child_exprs(&mut |child| {
            Self::clone_const_body_expr(source_body, child, target_body)
        })?;
        Ok(target_body.push_expr(Expr {
            kind,
            ty: expr.ty,
            span: expr.span,
        }))
    }

    /// Creates a new stub item for the console builtin `symbol`
    /// (`CONSOLE_LOG_SYMBOL` or `CONSOLE_ERROR_SYMBOL`) on each call.
    pub(in crate::lowering) fn ensure_console_item(
        &mut self,
        symbol: &str,
        span: Span,
    ) -> smelt_hir::ItemId {
        let name = self.ctx.krate.symbols.intern(symbol);
        let none = self.ctx.krate.types.intern(Type::UNDEFINED);
        self.ctx.krate.push_item(Item::Function(Function {
            name,
            span,
            // Synthetic reference stub carries no free-function type params.
            type_params: Vec::new(),
            params: Vec::new(),
            rest: None,
            required_params: None,
            length: None,
            return_ty: none,
            is_async: false,
            is_test: false,
            body: None,
            owner: FunctionOwner::Module,
        }))
    }

    /// The source text from `start` to `end`, which a message quotes rather
    /// than `name`, the name it was lowered as: a member of a namespace or a
    /// class expression is lowered by a path no source spells (`L.1.D`).
    pub(in crate::lowering) fn spelled(&self, start: u32, end: u32, name: &str) -> String {
        usize::try_from(start)
            .ok()
            .zip(usize::try_from(end).ok())
            .and_then(|(start, end)| self.source.get(start..end))
            .filter(|text| !text.is_empty())
            .unwrap_or(name)
            .to_owned()
    }

    /// Create a Span from byte offsets.
    pub(in crate::lowering) fn span(&self, start: u32, end: u32) -> Span {
        Span::new(self.file_id, start, end)
    }

    /// Get the span of an arrow function's body.
    ///
    /// Since oxc 0.147 an arrow's body is an `ArrowFunctionBody` enum — either a
    /// block or a concise expression — so the span comes from `GetSpan` rather
    /// than from a `FunctionBody` field.
    pub(in crate::lowering) fn arrow_body_span(
        &self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
    ) -> Span {
        let span = arrow.body.span();
        self.span(span.start, span.end)
    }

    /// Get the span of a statement.
    pub(in crate::lowering) fn statement_span(&self, statement: &Statement<'_>) -> Span {
        let span = statement.span();
        self.span(span.start, span.end)
    }

    /// Get the span of an expression.
    pub(in crate::lowering) fn expression_span(&self, expression: &Expression<'_>) -> Span {
        let span = expression.span();
        self.span(span.start, span.end)
    }

    /// Lower a reference to a global the non-DOM profile declares absent into a
    /// thrown `ReferenceError`.
    ///
    /// JavaScript has one answer for a name that is not defined, and it is the
    /// same whether the name is read or called: `ReferenceError: X is not
    /// defined`. Node throws it for the DOM `EventTarget` surface
    /// (`addEventListener` and friends) exactly as it does for a typo, so this
    /// is not a Smelt gap to report — the *program* is what throws.
    ///
    /// # Why a closure rather than a statement
    ///
    /// A reference appears in expression position (`addEventListener(a, b)`
    /// resolves the callee first; `const f = addEventListener` reads it as a
    /// value), and [`Stmt::Throw`] is a statement. Wrapping the throw in a
    /// nullary closure that is the expression's value gives one lowering that
    /// works in every position, and it is the same shape
    /// `new Function(...)` already uses for unsupported dynamic evaluation.
    /// The closure's type is marked `may_throw`, so the throwing-function
    /// propagation pass gives it an unwind edge and an enclosing `try` can
    /// catch it — the whole point of throwing rather than aborting.
    fn absent_global_throw(
        &mut self,
        name: &str,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(start, end);
        // The body unconditionally throws, so the closure returns `never`, not
        // `unknown`. The distinction is load-bearing: a lifted closure with an
        // `unknown` return type needs a default value to return on the
        // fall-through path, and there is no sensible default — while `never`
        // says correctly that there is no such path. Getting this wrong turned
        // the `addEventListener` blocker into a "module-level function return
        // type needs a supported default value" blocker in the same file.
        let never_ty = self.ctx.krate.types.intern(Type::Never);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let mut closure_body = Body::new(None, span);
        let message = closure_body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(format!(
                "ReferenceError: {name} is not defined"
            ))),
            ty: string_ty,
            span,
        });
        closure_body.push_stmt(Stmt::Throw(message));
        let body_id = self.ctx.krate.push_body(closure_body);
        let closure_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: Vec::new(),
            rest: None,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty: never_ty,
            is_async: false,
            may_throw: true,
        }));
        Ok(body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: Vec::new(),
                rest: None,
                required_params: None,
                return_ty: never_ty,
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
}
