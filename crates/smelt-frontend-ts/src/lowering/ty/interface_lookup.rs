//! Property-key, interface-heritage, and HIR lookup helpers.
//!
//! Covers property-key symbol/index lowering, `implements`/`extends` clause
//! resolution, interface satisfaction checks, and small accessors for looking
//! up expression, local, and item types.

use crate::SmeltError;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::js_text::{
    LONE_SURROGATE_NAME, has_lone_surrogate, js_str_literal, js_str_text,
};
use crate::lowering::{ModuleBuilder, field_type_satisfies};
use oxc::ast::ast::{Expression, PropertyKey, TSTypeName};
use oxc::span::GetSpan;
use smelt_hir::{Body, Expr, ExprKind, Interface, Item, Literal, Type};

/// An instance member read as a value: a stored field, or a property a getter
/// answers.
#[derive(Debug, Clone, Copy)]
struct ValueMember {
    /// The member's name.
    name: smelt_hir::Symbol,
    /// The type a read of it has.
    ty: smelt_hir::TypeId,
    /// Where it is declared.
    span: smelt_hir::Span,
}

/// The instance members of a class, its own first, then its base chain's.
#[derive(Debug, Default)]
struct InstanceMembers {
    /// Fields and `get`/`set` properties.
    values: Vec<ValueMember>,
    /// Methods.
    methods: Vec<smelt_hir::ItemId>,
    /// Whether the chain reaches a base whose members are not known here.
    open: bool,
}

impl ModuleBuilder<'_> {
    /// Convert a TypeScript property key into the interned HIR symbol it names.
    pub(in crate::lowering) fn property_key_symbol(
        &mut self,
        key: &PropertyKey<'_>,
    ) -> Result<smelt_hir::Symbol, SmeltError> {
        match key {
            PropertyKey::StaticIdentifier(ident) => {
                Ok(self.intern_source_name(ident.name.as_str()))
            }
            // An ES private name lives in its own namespace; see
            // `intern_private_name` for what aliasing it with the property of
            // the same source spelling broke.
            PropertyKey::PrivateIdentifier(ident) => {
                Ok(self.intern_private_name(ident.name.as_str()))
            }
            PropertyKey::StringLiteral(lit) if has_lone_surrogate(lit.value) => {
                Err(SmeltError::unsupported(
                    self.span(lit.span.start, lit.span.end),
                    LONE_SURROGATE_NAME,
                ))
            }
            PropertyKey::StringLiteral(lit) => Ok(self.intern_source_name(&js_str_text(lit.value))),
            PropertyKey::NumericLiteral(lit) => {
                // JavaScript coerces numeric property keys to their string form
                // (`{ 0: x }` names the member `"0"`). Prefer the raw spelling
                // when available so canonical integer keys round-trip cleanly.
                let name = lit.raw.as_ref().map_or_else(
                    || Self::numeric_property_key_name(lit.value),
                    ToString::to_string,
                );
                Ok(self.intern_source_name(&name))
            }
            // A computed key such as `[SOME_CONST]`, `[MyEnum.Member]`, or a
            // well-known `[Symbol.iterator]` names a *static* member once the
            // constant/enum/symbol is resolved. Fold it to that member name so
            // it lowers exactly like the equivalent spelled-out key instead of
            // being rejected. Genuinely dynamic keys still fail below and stay
            // on the explicit runtime-keyed path.
            _ => {
                if let Some((name, is_symbol)) = self.resolve_static_computed_key_name(key) {
                    // Well-known symbol keys use a stable synthetic spelling
                    // (`__smelt_symbol_iterator`) that member access already
                    // reads, so intern it verbatim; folded string/numeric keys
                    // follow the ordinary source-name interning path.
                    return Ok(if is_symbol {
                        self.intern_symbol_key(&name)
                    } else {
                        self.intern_source_name(&name)
                    });
                }
                Err(SmeltError::unsupported(
                    self.span(key.span().start, key.span().end),
                    "property names must be static identifiers or string literals",
                ))
            }
        }
    }

    /// Resolve a computed property key to its static string member name.
    ///
    /// Returns `Some((name, is_symbol_backed))` when the key is a
    /// statically-resolvable computed key:
    /// * a const reference whose value folds to a string/number literal
    ///   (`const K = "id"; { [K]: v }`),
    /// * an enum member (`enum E { A = "a" }; { [E.A]: v }`) or a foldable
    ///   `Number`/`Math` numeric constant,
    /// * a well-known symbol member (`[Symbol.iterator]`,
    ///   `[Symbol.asyncIterator]`, …), which maps to a stable synthetic member
    ///   spelling that member access already understands, or
    /// * a `Symbol.for(<description>)` registry symbol — spelled inline
    ///   (`[Symbol.for("k")]`), aliased to a `const` (`[matcher]`), or read
    ///   through a namespace import (`[symbols.override]`) — which folds to a
    ///   stable synthetic spelling derived from the registry description because
    ///   registry symbols are globally interned.
    ///
    /// The boolean is `true` when the resolved name is a synthetic symbol key
    /// (interned verbatim) rather than an ordinary source-name-folded key.
    ///
    /// Returns `None` for genuinely dynamic keys (arbitrary expressions, unique
    /// `Symbol(...)` brands, boolean/null constants), leaving them on the
    /// explicit runtime-keyed path.
    pub(in crate::lowering) fn resolve_static_computed_key_name(
        &mut self,
        key: &PropertyKey<'_>,
    ) -> Option<(String, bool)> {
        match key {
            // A well-known / registry `Symbol.<name>` or `Symbol.for(...)` member
            // key names a stable synthetic member; otherwise a foldable const
            // member (enum member, Number/Math constant) resolves normally.
            PropertyKey::StaticMemberExpression(member) => {
                if let Some(symbol_key) = self.symbol_member_key(member) {
                    return Some((symbol_key, true));
                }
                let literal = self.member_literal_const_expression(member).ok()?;
                literal.computed_member_name().map(|name| (name, false))
            }
            // An inline `[Symbol.for("k")]` call key folds to its registry key.
            PropertyKey::CallExpression(call) => self
                .symbol_for_call_key(call)
                .map(|symbol_key| (symbol_key, true)),
            // A bare identifier reference folds to its const value when known;
            // a `Symbol.for(...)`-aliased const yields a synthetic symbol key.
            PropertyKey::Identifier(identifier) => {
                self.identifier_computed_key_name(identifier.name.as_str())
            }
            // Erased type-level wrappers around any of the above still name the
            // inner static key (`[K as const]`, `[(K)]`, `[K!]`).
            PropertyKey::ParenthesizedExpression(inner) => {
                self.resolve_static_computed_key_name_expr(&inner.expression)
            }
            PropertyKey::TSAsExpression(inner) => {
                self.resolve_static_computed_key_name_expr(&inner.expression)
            }
            PropertyKey::TSSatisfiesExpression(inner) => {
                self.resolve_static_computed_key_name_expr(&inner.expression)
            }
            PropertyKey::TSNonNullExpression(inner) => {
                self.resolve_static_computed_key_name_expr(&inner.expression)
            }
            _ => None,
        }
    }

    /// Resolve a computed-key expression (after unwrapping erased assertions) to
    /// its static string member name, mirroring
    /// [`Self::resolve_static_computed_key_name`] for bare `Expression`s.
    pub(in crate::lowering) fn resolve_static_computed_key_name_expr(
        &mut self,
        expression: &Expression<'_>,
    ) -> Option<(String, bool)> {
        match expression {
            Expression::StaticMemberExpression(member) => {
                if let Some(symbol_key) = self.symbol_member_key(member) {
                    return Some((symbol_key, true));
                }
                let literal = self.member_literal_const_expression(member).ok()?;
                literal.computed_member_name().map(|name| (name, false))
            }
            Expression::CallExpression(call) => self
                .symbol_for_call_key(call)
                .map(|symbol_key| (symbol_key, true)),
            Expression::Identifier(identifier) => {
                self.identifier_computed_key_name(identifier.name.as_str())
            }
            Expression::StringLiteral(literal) => {
                Some((js_str_text(literal.value).into_owned(), false))
            }
            Expression::ParenthesizedExpression(inner) => {
                self.resolve_static_computed_key_name_expr(&inner.expression)
            }
            Expression::TSAsExpression(inner) => {
                self.resolve_static_computed_key_name_expr(&inner.expression)
            }
            Expression::TSSatisfiesExpression(inner) => {
                self.resolve_static_computed_key_name_expr(&inner.expression)
            }
            Expression::TSNonNullExpression(inner) => {
                self.resolve_static_computed_key_name_expr(&inner.expression)
            }
            _ => None,
        }
    }

    /// Resolve a member expression that names a symbol into its stable synthetic
    /// member key.
    ///
    /// Handles two shapes:
    /// * a well-known symbol access (`Symbol.iterator`, `Symbol.asyncIterator`, …)
    ///   folds to the per-name synthetic key (see
    ///   [`crate::lowering::ty::computed_key_symbols::well_known_symbol_key`]),
    ///   and
    /// * a namespace-member alias of a `Symbol.for(...)` registry const
    ///   (`import * as s from "..."; [s.override]`) folds to the registry key by
    ///   resolving the const behind the qualified name.
    ///
    /// Returns `None` when the member is not a modeled symbol key, leaving the
    /// caller to try const/enum folding or reject the key as dynamic.
    fn symbol_member_key(
        &self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
    ) -> Option<String> {
        if let Expression::Identifier(object) = &member.object
            && self.names_host(object.name.as_str(), "Symbol")
        {
            return crate::lowering::ty::computed_key_symbols::well_known_symbol_key(
                member.property.name.as_str(),
            );
        }
        // `namespace.member` alias of an imported `Symbol.for(...)` const: resolve
        // the const behind the qualified name and fold its registry description.
        if let Expression::Identifier(object) = &member.object {
            let qualified = format!("{}.{}", object.name, member.property.name);
            if let Some(name) = self
                .resolve_const_literal_by_name(&qualified)
                .and_then(|literal| literal.symbol_registry_name())
            {
                return Some(name);
            }
        }
        None
    }

    /// Resolve an inline `Symbol.for(<string literal>)` call key to its registry
    /// member key.
    ///
    /// Reuses [`Self::symbol_for_call_description`] so the inline-key path and the
    /// const-folding path agree on what a foldable registry call looks like. Only
    /// the registry form with a string-literal description folds; a unique
    /// `Symbol(...)` call or a non-literal description has no stable static
    /// spelling and returns `None`.
    fn symbol_for_call_key(&self, call: &oxc::ast::ast::CallExpression<'_>) -> Option<String> {
        self.symbol_for_call_description(call).map(|description| {
            crate::lowering::ty::computed_key_symbols::registry_symbol_key(&description)
        })
    }

    /// Return whether a computed property key resolves to a static member name.
    ///
    /// Combines the plain static-key check (`is_static_property_key`) with the
    /// const/enum/symbol folding of [`Self::resolve_static_computed_key_name`],
    /// so class/interface member gates route resolvable computed keys through the
    /// named-member path instead of rejecting them as dynamic.
    pub(in crate::lowering) fn is_resolvable_property_key(
        &mut self,
        key: &PropertyKey<'_>,
    ) -> bool {
        crate::lowering::support::is_static_property_key(key)
            || self.resolve_static_computed_key_name(key).is_some()
    }

    /// The member key a computed key spelled as the bare identifier `name`
    /// names, when it is static.
    ///
    /// A const with a known folded value answers from it. Failing that, a
    /// module-level unique symbol the crate-wide pre-pass recorded answers
    /// with its symbol key: that is the case of an import cycle lowering this
    /// module before the symbol's declaring module (see
    /// `crate::lowering::symbol_consts`).
    fn identifier_computed_key_name(&self, name: &str) -> Option<(String, bool)> {
        if let Some(literal) = self.resolve_const_literal_by_name(name) {
            return Self::const_computed_key_name(&literal);
        }
        let spelling = self.predeclared_unique_symbol(name)?;
        crate::lowering::ty::computed_key_symbols::unique_symbol_key(&spelling)
            .map(|key| (key, true))
    }

    /// Resolve a const binding's folded literal to the member key it names.
    ///
    /// Shared by the two identifier arms of
    /// [`Self::resolve_static_computed_key_name`] and its expression twin so a
    /// const used as a class-member key and the same const used as a computed
    /// READ (`c[KEY]`) always answer the same name.
    ///
    /// The unique-symbol fallback lives here rather than in
    /// `computed_member_name` because it is only sound for a binding that is
    /// evaluated once: `resolve_const_literal_by_name` answers from the module
    /// const tables, so reaching this point already means the initializer ran
    /// once. A `Symbol()` evaluated per call keeps the runtime-keyed path.
    fn const_computed_key_name(literal: &crate::lowering::ConstLiteral) -> Option<(String, bool)> {
        if let Some(name) = literal.symbol_registry_name() {
            return Some((name, true));
        }
        if let Some(name) = literal.unique_symbol_member_name() {
            return Some((name, true));
        }
        literal.computed_member_name().map(|name| (name, false))
    }

    /// Render a numeric property-key value as the string member name JavaScript
    /// would use when no raw source spelling is available (e.g. `0` -> "0").
    pub(in crate::lowering) fn numeric_property_key_name(value: f64) -> String {
        if value.fract() == 0.0 && value.is_finite() {
            // Whole, finite key: render without a fractional part (`0` -> "0",
            // `5` -> "5") via precision formatting, avoiding a lossy f64->int cast.
            format!("{value:.0}")
        } else {
            format!("{value}")
        }
    }

    /// Lower a computed property key to a HIR index expression.
    pub(in crate::lowering) fn property_key_index_expression(
        &mut self,
        key: &PropertyKey<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        match key {
            PropertyKey::Identifier(identifier) => self.identifier_expression(
                identifier.name.as_str(),
                identifier.span.start,
                identifier.span.end,
                body,
            ),
            PropertyKey::StaticIdentifier(identifier) => self.identifier_expression(
                identifier.name.as_str(),
                identifier.span.start,
                identifier.span.end,
                body,
            ),
            PropertyKey::StringLiteral(literal) => {
                let ty = self.ctx.krate.types.intern(Type::String);
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(js_str_literal(literal.value)),
                    ty,
                    span: self.span(literal.span.start, literal.span.end),
                }))
            }
            PropertyKey::NumericLiteral(literal) => {
                let ty = self.ctx.krate.types.intern(Type::Float);
                Ok(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Float(literal.value)),
                    ty,
                    span: self.span(literal.span.start, literal.span.end),
                }))
            }
            PropertyKey::StaticMemberExpression(member) => self.static_member(member, body),
            PropertyKey::ComputedMemberExpression(member) => {
                self.computed_member_value(member, None, body)
            }
            PropertyKey::CallExpression(call) => self.call_expression(call, body),
            PropertyKey::LogicalExpression(logical) => self.logical_expression(logical, body),
            PropertyKey::BinaryExpression(binary) => self.binary_expression(binary, body),
            PropertyKey::ConditionalExpression(conditional) => {
                self.conditional_expression(conditional, body, None)
            }
            PropertyKey::TSAsExpression(assertion) => self.expression(&assertion.expression, body),
            PropertyKey::TSSatisfiesExpression(assertion) => {
                self.expression(&assertion.expression, body)
            }
            PropertyKey::TSTypeAssertion(assertion) => self.expression(&assertion.expression, body),
            PropertyKey::TSNonNullExpression(assertion) => {
                self.expression(&assertion.expression, body)
            }
            _ => Err(SmeltError::unsupported(
                self.span(key.span().start, key.span().end),
                "computed property keys must be identifier, member, string, or numeric expressions",
            )),
        }
    }

    /// Resolve a class `implements` clause entry to a local interface reference.
    ///
    /// Qualified external interface references are opaque to Smelt's local
    /// interface validator, as are direct imported or ambient interfaces that
    /// have no locally lowered structural definition. Local references retain
    /// their type arguments so validation can instantiate generic requirements.
    pub(in crate::lowering) fn implements_reference(
        &mut self,
        item: &oxc::ast::ast::TSClassImplements<'_>,
    ) -> Result<Option<smelt_hir::InterfaceHeritage>, SmeltError> {
        let TSTypeName::IdentifierReference(name) = &item.expression else {
            return Ok(None);
        };
        let local_name = name.name.as_str();
        let qualified_name = self.types.qualify(local_name);
        let parent = self.declared_type_name_symbol(local_name, &qualified_name);
        if !self.interfaces.resolves_locally(local_name, parent) {
            return Ok(None);
        }
        let args = item
            .type_arguments
            .as_ref()
            .map(|arguments| {
                arguments
                    .params
                    .iter()
                    .map(|argument| self.ts_type_to_hir(argument))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?
            .unwrap_or_default();
        Ok(Some(smelt_hir::InterfaceHeritage { parent, args }))
    }

    /// Convert an interface heritage clause to the referenced interface symbol and arguments.
    pub(in crate::lowering) fn interface_heritage(
        &mut self,
        item: &oxc::ast::ast::TSInterfaceHeritage<'_>,
    ) -> Result<(smelt_hir::Symbol, Vec<smelt_hir::TypeId>), SmeltError> {
        // Since oxc 0.147 an interface's heritage carries a `TSTypeName` rather
        // than an `Expression`, so `A.B` is a `QualifiedName` instead of a
        // static member expression.
        let name_text = match &item.type_name {
            TSTypeName::IdentifierReference(name) => name.name.to_string(),
            TSTypeName::QualifiedName(qualified) => {
                let TSTypeName::IdentifierReference(object) = &qualified.left else {
                    return Err(SmeltError::unsupported(
                        self.span(item.span.start, item.span.end),
                        "qualified interface inheritance is not lowered yet",
                    ));
                };
                format!("{}.{}", object.name, qualified.right.name)
            }
            TSTypeName::ThisExpression(_) => {
                return Err(SmeltError::unsupported(
                    self.span(item.span.start, item.span.end),
                    "qualified interface inheritance is not lowered yet",
                ));
            }
        };
        let args = item
            .type_arguments
            .as_ref()
            .map(|args| {
                args.params
                    .iter()
                    .map(|arg| self.ts_type_to_hir(arg))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?
            .unwrap_or_default();
        // The name means here what it means in any other type.
        Ok((self.resolve_type_reference_symbol(&name_text), args))
    }

    /// Find the latest previously lowered interface by symbol.
    ///
    /// Manifests may include generated `.d.ts` files before their source `.ts`
    /// counterparts. Looking from the end keeps source declarations from being
    /// shadowed by earlier, weaker declarations while preserving ordinary
    /// dependency-first lookup.
    pub(in crate::lowering) fn find_interface(
        &self,
        name: smelt_hir::Symbol,
    ) -> Option<&Interface> {
        self.ctx.latest_interface(name)
    }

    /// Whether the latest type declaration named `name` is a type alias visible
    /// here rather than an interface: block-local declarations of one name
    /// (`type Input = { value: 'a' }` in one test, `type Input = Map<..>` in the
    /// next) are lowered in source order, and the one lowered last is the one in
    /// scope, whichever kind each is.
    pub(in crate::lowering) fn alias_shadows_interface(
        &self,
        name: smelt_hir::Symbol,
        source_name: &str,
    ) -> bool {
        let latest_is_alias = self.ctx.latest_declaration_is_alias(name);
        latest_is_alias == Some(true) && self.visible_type_alias(name, source_name).is_some()
    }

    /// Find the latest previously lowered type alias by symbol.
    ///
    /// This mirrors interface lookup so `.ts` aliases can refine generated
    /// declaration-file aliases when both appear in one manifest.
    pub(in crate::lowering) fn find_type_alias(
        &self,
        name: smelt_hir::Symbol,
    ) -> Option<&smelt_hir::TypeAlias> {
        self.ctx.latest_type_alias(name)
    }

    /// [`Self::find_type_alias`] for a reference spelled `source_name` in this
    /// module: an alias declared by another module is in scope only where it is
    /// imported, under a name of its own or through a namespace (`ns.Alias`). Without the check a module's `type Iterator<n, it>` captured
    /// every other module's reference to the global `Iterator<T, R, N>`.
    pub(in crate::lowering) fn visible_type_alias(
        &self,
        name: smelt_hir::Symbol,
        source_name: &str,
    ) -> Option<&smelt_hir::TypeAlias> {
        let alias = self.find_type_alias(name)?;
        if alias.span.file == self.file_id {
            return Some(alias);
        }
        // Imports are recorded with their source before any type is
        // predeclared (`predeclare_import_provenance`), so this holds in the
        // predeclaration pass as well as the body pass.
        (self.imports.import_source(source_name).is_some()
            || self.imports.is_imported_binding(source_name)
            || self.imported_declaration(source_name).is_some())
        .then_some(alias)
    }

    /// Find the latest previously lowered class declaration by symbol.
    ///
    /// Mirrors [`ModuleBuilder::find_interface`]: a `.ts` class may refine a
    /// generated declaration-file class of the same name, so the LAST matching
    /// item wins. Used by type-reference lowering to read a generic class's
    /// declared type parameters — in particular their DEFAULTS — when a
    /// reference omits trailing type arguments.
    pub(in crate::lowering) fn find_class(
        &self,
        name: smelt_hir::Symbol,
    ) -> Option<&smelt_hir::Class> {
        self.ctx.latest_class(name)
    }

    /// Whether the type named by `name` is a class or interface the program
    /// declares, in whichever module: one already lowered, one being lowered (a
    /// body reads its own class), or one this module declares further down.
    pub(in crate::lowering) fn names_source_class_or_interface(
        &self,
        name: smelt_hir::Symbol,
    ) -> bool {
        self.find_class(name).is_some()
            || self.find_interface(name).is_some()
            || self.ctx.class_type_params.contains_key(&name)
            || self.ctx.krate.symbols.get(name).is_some_and(|text| {
                self.classes.contains(text)
                    || self.classes.declared_in_module(text)
                    || self.current_class.as_deref() == Some(text)
                    || self.interfaces.contains(text)
                    || self.interfaces.resolves_locally(text, name)
            })
    }

    /// Whether `ty` names a non-generic record this crate declares: an
    /// interface or class item already lowered into the HIR, so its Rust
    /// storage is a generated struct rather than a host type or an erasure.
    pub(in crate::lowering) fn is_declared_record_type(&self, ty: smelt_hir::TypeId) -> bool {
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        args.is_empty()
            && (self
                .find_interface(*name)
                .is_some_and(|interface| interface.type_params.is_empty())
                || self
                    .find_class(*name)
                    .is_some_and(|class| class.type_params.is_empty()))
    }

    /// Validate that a lowered class satisfies all declared interfaces.
    pub(in crate::lowering) fn validate_implements(
        &mut self,
        class_item: smelt_hir::ItemId,
    ) -> Result<(), SmeltError> {
        let Item::Class(class) = self.item_ref(class_item).clone() else {
            return Ok(());
        };
        let members = self.instance_members(&class);
        for implemented in &class.implements {
            if !self.interfaces.is_lowered_locally(implemented.parent) {
                continue;
            }
            let Some(interface) = self.find_interface(implemented.parent).cloned() else {
                continue;
            };
            let substitutions = self.type_argument_substitution(
                &interface.type_params,
                &implemented.args,
                class.span,
            )?;
            let required_fields = self.substituted_fields(&interface.fields, &substitutions);
            let required_methods = self.substituted_methods(&interface.methods, &substitutions);
            for required in &required_fields {
                // Method signatures are also recorded as function-typed fields
                // so interface-typed values expose callable members. A class
                // satisfies such a requirement with a real method, which the
                // method loop below validates, so skip the field check here to
                // avoid demanding a matching data field the class never stores.
                if required_methods
                    .iter()
                    .any(|method| method.name == required.name)
                {
                    continue;
                }
                let Some(actual) = members
                    .values
                    .iter()
                    .find(|member| member.name == required.name)
                else {
                    // A property of function type is answered by a method too
                    // (`ask: (by: number) => number` by `ask(by) { .. }`).
                    let method = self.method_named(&members, required.name);
                    if let Some(method) = method
                        && let Some(Type::Function(function)) =
                            self.ctx.krate.types.get(required.ty)
                        && self.method_answers(method, &function.params, function.return_ty)
                    {
                        continue;
                    }
                    if required.optional || members.open {
                        continue;
                    }
                    let name = self
                        .ctx
                        .krate
                        .symbols
                        .get(required.name)
                        .unwrap_or("<unknown>");
                    return Err(SmeltError::unsupported(
                        required.span,
                        format!("class is missing implemented interface field `{name}`"),
                    ));
                };
                if !field_type_satisfies(&self.ctx.krate, actual.ty, required) {
                    // Bun's `int32` on one side only is its own diagnostic.
                    if let Some(error) = self.int32_member_mismatch(
                        class.name,
                        interface.name,
                        required.name,
                        actual.ty,
                        required.ty,
                        actual.span,
                    ) {
                        return Err(error);
                    }
                    let name = self
                        .ctx
                        .krate
                        .symbols
                        .get(required.name)
                        .unwrap_or("<unknown>");
                    return Err(SmeltError::unsupported(
                        actual.span,
                        format!("implemented interface field `{name}` has a mismatched type"),
                    ));
                }
            }
            for required in &required_methods {
                // TypeScript checks members structurally: a method signature is
                // also satisfied by a FIELD holding a function
                // (`match: typeof match = match`, or a method the class body
                // reassigns and therefore stores as a callable field), or by a
                // getter answering one. The
                // function type must accept the method's parameters
                // and return an assignable value, the same check the method
                // path below makes.
                if let Some(member) = members
                    .values
                    .iter()
                    .find(|member| member.name == required.name)
                    && let Some(Type::Function(function)) =
                        self.ctx.krate.types.get(member.ty).cloned()
                {
                    let parameters_match = function.params.len() == required.params.len()
                        && function.params.iter().zip(&required.params).all(
                            |(actual, required)| self.type_assignable_to(required.ty, *actual),
                        );
                    if parameters_match
                        && self.type_assignable_to(function.return_ty, required.return_ty)
                    {
                        continue;
                    }
                }
                let Some(actual) = self.method_named(&members, required.name) else {
                    if members.open {
                        continue;
                    }
                    let name = self
                        .ctx
                        .krate
                        .symbols
                        .get(required.name)
                        .unwrap_or("<unknown>");
                    return Err(SmeltError::unsupported(
                        required.span,
                        format!("class is missing implemented interface method `{name}`"),
                    ));
                };
                let required_params = required
                    .params
                    .iter()
                    .map(|param| param.ty)
                    .collect::<Vec<_>>();
                if !self.method_answers(actual, &required_params, required.return_ty) {
                    let name = self
                        .ctx
                        .krate
                        .symbols
                        .get(required.name)
                        .unwrap_or("<unknown>");
                    return Err(SmeltError::unsupported(
                        actual.span,
                        format!("implemented interface method `{name}` has a mismatched signature"),
                    ));
                }
            }
        }
        Ok(())
    }

    /// The method `name` among `members`, nearest declaration first.
    fn method_named(
        &self,
        members: &InstanceMembers,
        name: smelt_hir::Symbol,
    ) -> Option<&smelt_hir::Function> {
        members
            .methods
            .iter()
            .find_map(|method| match self.item_ref(*method) {
                Item::Function(function) if function.name == name => Some(function),
                _ => None,
            })
    }

    /// Whether the method `actual` answers a member called with
    /// `required_params` for a `required_return`.
    ///
    /// A method may declare fewer parameters than the signature it implements:
    /// TypeScript accepts `visit() { .. }` for `visit(n: number): number`, and
    /// the caller's extra arguments are simply not bound. Each declared
    /// parameter must accept what the signature passes in its position.
    fn method_answers(
        &self,
        actual: &smelt_hir::Function,
        required_params: &[smelt_hir::TypeId],
        required_return: smelt_hir::TypeId,
    ) -> bool {
        let actual_params = actual
            .params
            .iter()
            .filter(|param| self.ctx.krate.symbols.get(param.name) != Some("this"))
            .map(|param| param.ty)
            .collect::<Vec<_>>();
        actual_params.len() <= required_params.len()
            && actual_params
                .iter()
                .zip(required_params)
                .all(|(actual_param, required_param)| {
                    self.type_assignable_to(*required_param, *actual_param)
                })
            && self.type_assignable_to(actual.return_ty, required_return)
    }

    /// The instance members of `class`, for checking `implements`: its own,
    /// then what it inherits, nearest base first.
    ///
    /// A generic base's member types need its arguments applied, and a base with
    /// no lowered class here (a host class, one declared later) has unknown
    /// members: both end the walk as `open`, leaving what they supply to `tsc`.
    fn instance_members(&self, class: &smelt_hir::Class) -> InstanceMembers {
        let mut members = InstanceMembers::default();
        let mut level = class;
        loop {
            members
                .values
                .extend(level.fields.iter().map(|field| ValueMember {
                    name: field.name,
                    ty: field.ty,
                    span: field.span,
                }));
            members.values.extend(
                level
                    .descriptors
                    .iter()
                    .filter(|descriptor| !descriptor.is_static)
                    .map(|descriptor| ValueMember {
                        name: descriptor.name,
                        ty: descriptor.read_ty,
                        span: level.span,
                    }),
            );
            members.methods.extend(level.methods.iter().copied());
            let Some(base) = level.base else {
                break;
            };
            let found = self.ctx.first_class(base);
            let Some(found) = found.filter(|found| found.type_params.is_empty()) else {
                members.open = true;
                break;
            };
            level = found;
        }
        members
    }

    /// Look up the type of an existing expression.
    pub(in crate::lowering) fn expr_ty(body: &Body, expr: smelt_hir::ExprId) -> smelt_hir::TypeId {
        body.expr_at(expr)
            .expect("expr id should point to an existing expression")
            .ty
    }

    /// Look up the type of an existing local.
    pub(in crate::lowering) fn local_ty(
        body: &Body,
        local: smelt_hir::LocalId,
    ) -> smelt_hir::TypeId {
        body.local_at(local)
            .expect("local id should point to an existing local")
            .ty
    }

    /// Look up the type of a local that may not exist in this `body`.
    ///
    /// The lexical `locals` name map can outlive the body that actually owns a
    /// binding — for example when a default-parameter initializer registers a
    /// name that the enclosing function body never materializes as a local. In
    /// those cases the recorded [`LocalId`] points past `body.locals`, so a
    /// plain [`Self::local_ty`] would panic. Callers performing best-effort type
    /// narrowing use this checked variant and treat a missing local as "no
    /// narrowing information available".
    pub(in crate::lowering) fn local_ty_checked(
        body: &Body,
        local: smelt_hir::LocalId,
    ) -> Option<smelt_hir::TypeId> {
        body.local_at(local).map(|decl| decl.ty)
    }

    /// Look up a lowered item by id.
    pub(in crate::lowering) fn item_ref(&self, item: smelt_hir::ItemId) -> &Item {
        let index = usize::try_from(item.0).expect("item id should fit into usize");
        self.ctx
            .krate
            .items
            .get(index)
            .expect("item id should point to an existing item")
    }
}
