//! Indexed access over a type parameter (`T[K]`, `T[keyof T]`), kept unevaluated in a signature's return and evaluated per call.
//!
//! # The rule
//!
//! `function pluck<T, K extends keyof T>(obj: T, key: K): T[K]` promises a
//! type that depends on what a CALL binds `T` and `K` to. At the declaration
//! there is nothing to evaluate, so the annotation lowering erases the access
//! (reason `type-level`), and every call used to inherit that erased result.
//!
//! The return annotation of a function declaration or overload signature is
//! therefore lowered a second time for its CALLERS, with each such access kept
//! as [`Type::IndexedAccess`] ([`ModuleBuilder::deferred_return_type`]). A
//! call binds the signature's type parameters as it always does, and the
//! access is then evaluated against the bound object
//! ([`ModuleBuilder::evaluated_deferred_return`]):
//!
//! | object | key | result |
//! | --- | --- | --- |
//! | declared record (interface, class, object type) | a string literal argument for `K` | that property's read type |
//! | declared record without methods | `keyof T`, or a `K` no literal fixes | the union of its properties' read types |
//! | `Record<string, V>` | any | `V` |
//!
//! Every other combination is not evaluated and the call keeps the erased
//! declared return, exactly as before the rule. So does a call whose
//! evaluation would say nothing (`unknown` among the property types).
//!
//! Where the TypeScript 7 checker resolved the very same call, its answer
//! replaces the evaluation whenever the two are comparable: it is narrower
//! when it knows a key Smelt widened to `string` (a `const` key, an explicit
//! type argument), and wider when Smelt promised more than the source does.
//!
//! # Requirements
//!
//! - Behaviour: unchanged. The declaration is lowered and emitted exactly as
//!   before (the access erased), so the callee runs the same code; a call
//!   whose result is now typed reads that erased result through the checked
//!   conversion every typed call of an erased callee already uses (an
//!   overload promising `number` over an `any` implementation).
//! - Type preservation: the result of a call that binds the object to a
//!   record or a dictionary has the type TypeScript gives it
//!   (`pluck(point, "x")` is `number`), instead of `unknown`. No value that
//!   was typed becomes erased: the rule only ever replaces an erased call
//!   result.
//!
//! # Where the type lives
//!
//! [`Type::IndexedAccess`] exists only in the caller-side return this module
//! produces: [`crate::OverloadSignature::deferred_return`] for an overload,
//! [`crate::HirCtx::deferred_returns`] for a function item. It is never the
//! type of a value. The signature the item is emitted with, its body, and
//! every other reader of an overload (selection, argument hints, an
//! unannotated implementation inheriting the last overload's return) keep
//! the erased lowering.
//!
//! # Erasure records
//!
//! An implementation is emitted with the access erased, so its `type-level`
//! record stays at the declaration. An overload signature emits nothing: the
//! record of an access this module kept is dropped at the signature and made
//! where it does erase something, at each call that selects the overload and
//! cannot evaluate it, and at an unannotated implementation that takes the
//! erased return.
//!
//! # Scope
//!
//! Return positions only. A parameter position (`predicate: (value: T[keyof
//! T]) => boolean`) is typed by the implementation's own parameter, which the
//! emitted function declares erased; typing it per call needs the callee
//! itself generic over the property type (a trait with an associated type).

use std::collections::HashMap;

use oxc::ast::ast::{
    Argument, Expression, TSType, TSTypeAnnotation, TSTypeName, TSTypeOperatorOperator,
    UnaryOperator,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::GetSpan;
use smelt_hir::{Body, ErasureReason, Expr, ExprKind, Symbol, Type, TypeId, TypeParamDef};

use crate::lowering::ModuleBuilder;
use crate::lowering::js_text::{has_lone_surrogate, js_str_text, number_text};

/// What an annotation lowering does with an indexed access over a type
/// parameter (`T[K]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::lowering) enum IndexedAccessMode {
    /// Erase it (reason `type-level`): the lowering of every annotation that
    /// types a value.
    Erase,
    /// Keep it as [`Type::IndexedAccess`]: the lowering of a signature's
    /// return for its callers.
    Defer,
}

/// Whether a type annotation spells an indexed access anywhere.
#[derive(Default)]
struct IndexedAccessFinder {
    /// Set once an indexed access type is seen.
    found: bool,
}

impl<'a> Visit<'a> for IndexedAccessFinder {
    fn visit_ts_indexed_access_type(&mut self, it: &oxc::ast::ast::TSIndexedAccessType<'a>) {
        self.found = true;
        walk::walk_ts_indexed_access_type(self, it);
    }
}

/// The keys a call's literal arguments fix, by the type parameter each
/// argument's declared type names.
pub(in crate::lowering) type LiteralKeys = HashMap<Symbol, String>;

impl ModuleBuilder<'_> {
    /// The return annotation `annotation` as its callers see it: lowered with
    /// every indexed access over a type parameter kept unevaluated. `None`
    /// when the annotation holds no such access, which is every annotation
    /// the ordinary lowering already says everything about.
    ///
    /// Must run inside the declaration's type-parameter scope. Leaves no
    /// erasure record: the caller decides which lowering's records describe
    /// the declaration (see the module docs).
    pub(in crate::lowering) fn deferred_return_type(
        &mut self,
        annotation: &TSTypeAnnotation<'_>,
    ) -> Option<TypeId> {
        let mut finder = IndexedAccessFinder::default();
        finder.visit_ts_type_annotation(annotation);
        if !finder.found {
            return None;
        }
        let records_before = self.ctx.krate.erasures.len();
        let outer = std::mem::replace(&mut self.indexed_access_mode, IndexedAccessMode::Defer);
        let lowered = self.ts_type_to_hir(&annotation.type_annotation);
        self.indexed_access_mode = outer;
        self.ctx.krate.erasures.truncate(records_before);
        lowered.ok().filter(|ty| self.mentions_indexed_access(*ty))
    }

    /// [`Self::deferred_return_type`] for an overload signature, keeping the
    /// erasure records that describe the signature.
    ///
    /// Returns the erased lowering (what every reader but a call's result
    /// uses) and the deferred one. With a deferred return, the records left
    /// are the deferred lowering's: everything the annotation erases except
    /// the accesses a call evaluates.
    pub(in crate::lowering) fn overload_return_types(
        &mut self,
        annotation: &TSTypeAnnotation<'_>,
    ) -> Result<(TypeId, Option<TypeId>), crate::SmeltError> {
        let mut finder = IndexedAccessFinder::default();
        finder.visit_ts_type_annotation(annotation);
        if !finder.found {
            return Ok((self.ts_type_to_hir(&annotation.type_annotation)?, None));
        }
        let records_before = self.ctx.krate.erasures.len();
        let outer = std::mem::replace(&mut self.indexed_access_mode, IndexedAccessMode::Defer);
        let deferred = self.ts_type_to_hir(&annotation.type_annotation);
        self.indexed_access_mode = outer;
        let deferred = deferred.ok().filter(|ty| self.mentions_indexed_access(*ty));
        let deferred_records = self.ctx.krate.erasures.split_off(records_before);
        let erased = self.ts_type_to_hir(&annotation.type_annotation)?;
        if deferred.is_some() {
            self.ctx.krate.erasures.truncate(records_before);
            self.ctx.krate.erasures.extend(deferred_records);
        }
        Ok((erased, deferred))
    }

    /// The unevaluated access `object[index]`, when deferral is on and the
    /// access is one a call can evaluate: `object` is a type parameter (or an
    /// access already deferred, `T[A][B]`) and `index` is `keyof` that same
    /// object, or a name that lowers to a type parameter or a string-like
    /// type. `None` leaves the access to the ordinary lowering. (`T[number]`
    /// over an array-constrained parameter never reaches here: the parameter
    /// is carried as its element, `ty/element_params.rs`.)
    pub(in crate::lowering) fn deferred_indexed_access(
        &mut self,
        object: TypeId,
        index: &TSType<'_>,
    ) -> Result<Option<TypeId>, crate::SmeltError> {
        if self.indexed_access_mode == IndexedAccessMode::Erase
            || !matches!(
                self.ctx.krate.types.get(object),
                Some(Type::TypeParam { .. } | Type::Mapped(_) | Type::IndexedAccess { .. })
            )
        {
            return Ok(None);
        }
        let index = match index {
            TSType::TSTypeOperatorType(operator)
                if operator.operator == TSTypeOperatorOperator::Keyof =>
            {
                if self.ts_type_to_hir(&operator.type_annotation)? != object {
                    return Ok(None);
                }
                self.ctx.krate.types.intern(Type::String)
            }
            TSType::TSTypeReference(reference)
                if reference.type_arguments.is_none()
                    && matches!(reference.type_name, TSTypeName::IdentifierReference(_)) =>
            {
                let lowered = self.ts_type_to_hir(index)?;
                if !matches!(
                    self.ctx.krate.types.get(lowered),
                    Some(Type::TypeParam { .. } | Type::Mapped(_) | Type::String | Type::PropKey)
                ) {
                    return Ok(None);
                }
                lowered
            }
            _ => return Ok(None),
        };
        Ok(Some(
            self.ctx
                .krate
                .types
                .intern(Type::IndexedAccess { object, index }),
        ))
    }

    /// Whether `ty` holds an unevaluated indexed access anywhere.
    pub(in crate::lowering) fn mentions_indexed_access(&self, ty: TypeId) -> bool {
        self.ctx
            .krate
            .types
            .holds(ty, |kind| matches!(kind, Type::IndexedAccess { .. }))
    }

    /// The property keys the literal arguments of a call fix: for each
    /// declared parameter whose type is a bare type parameter, the string (or
    /// number, as its property-key spelling) literal passed for it.
    ///
    /// Only the arguments before the first spread are read: a spread supplies
    /// an unknown number of parameters, so a literal after it is not at the
    /// position it is written at.
    pub(in crate::lowering) fn literal_key_arguments_of(
        &self,
        params: &[TypeId],
        arguments: &[Argument<'_>],
    ) -> LiteralKeys {
        let mut keys = LiteralKeys::new();
        let positional = arguments
            .iter()
            .take_while(|argument| !argument.is_spread());
        for (param, argument) in params.iter().zip(positional) {
            let Some(Type::TypeParam { name }) = self.ctx.krate.types.get(*param) else {
                continue;
            };
            let key = match argument {
                Argument::StringLiteral(literal) if !has_lone_surrogate(literal.value) => {
                    Some(js_str_text(literal.value).into_owned())
                }
                Argument::NumericLiteral(literal) => Some(number_text(literal.value)),
                Argument::UnaryExpression(unary)
                    if unary.operator == UnaryOperator::UnaryNegation =>
                {
                    match &unary.argument {
                        Expression::NumericLiteral(literal) => Some(number_text(-literal.value)),
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some(key) = key {
                keys.insert(*name, key);
            }
        }
        keys
    }

    /// The deferred return `deferred` evaluated for one call: its type
    /// parameters replaced by `substitutions`, every indexed access evaluated
    /// (see the module table), then reconciled with the checker's type for
    /// the call at `span`.
    ///
    /// `None` when an access cannot be evaluated or a parameter of
    /// `type_params` is still unbound: the call keeps the erased declared
    /// return. Leaves no erasure record.
    pub(in crate::lowering) fn evaluated_deferred_return(
        &mut self,
        deferred: TypeId,
        type_params: &[TypeParamDef],
        substitutions: &HashMap<Symbol, TypeId>,
        keys: &LiteralKeys,
        span: oxc::span::Span,
    ) -> Option<TypeId> {
        let records_before = self.ctx.krate.erasures.len();
        let evaluated = self
            .evaluate_deferred(deferred, substitutions, keys, 0)
            .filter(|ty| !self.mentions_type_params(*ty, type_params));
        let result = evaluated.map(|evaluated| {
            let resolved = self
                .checker_call_type(span.start, span.end)
                .filter(|resolved| self.says_something(*resolved));
            match resolved {
                Some(resolved)
                    if self.type_accepts_all_of(evaluated, resolved)
                        || self.type_accepts_all_of(resolved, evaluated) =>
                {
                    resolved
                }
                _ => evaluated,
            }
        });
        self.ctx.krate.erasures.truncate(records_before);
        result
    }

    /// `ty` with `substitutions` applied and every indexed access evaluated;
    /// `None` when one cannot be.
    ///
    /// A subtree holding no access is substituted exactly as every other
    /// instantiation substitutes it. Around an access, optionals and unions
    /// are re-joined from their evaluated members, because the access may
    /// evaluate to an optional or a union itself.
    fn evaluate_deferred(
        &mut self,
        ty: TypeId,
        substitutions: &HashMap<Symbol, TypeId>,
        keys: &LiteralKeys,
        depth: usize,
    ) -> Option<TypeId> {
        if depth > MAX_DEPTH {
            return None;
        }
        if !self.mentions_indexed_access(ty) {
            return Some(self.substitute_type_params(ty, substitutions));
        }
        match self.ctx.krate.types.get(ty).cloned()? {
            Type::IndexedAccess { object, index } => {
                let object = self.evaluate_deferred(object, substitutions, keys, depth + 1)?;
                let literal = match self.ctx.krate.types.get(index) {
                    Some(Type::TypeParam { name }) => keys.get(name).cloned(),
                    _ => None,
                };
                let index = self.substitute_type_params(index, substitutions);
                self.indexed_access_of(object, index, literal.as_deref())
            }
            Type::Optional(inner, absence) => {
                // The layer keeps its own absent value.
                let inner = self.evaluate_deferred(inner, substitutions, keys, depth + 1)?;
                Some(smelt_hir::type_normalize::optional_with(
                    &mut self.ctx.krate.types,
                    inner,
                    absence,
                ))
            }
            Type::Union(members) => {
                let members = members
                    .into_iter()
                    .map(|member| self.evaluate_deferred(member, substitutions, keys, depth + 1))
                    .collect::<Option<Vec<_>>>()?;
                Some(self.union_of_member_types(&members))
            }
            other => {
                let rebuilt = other.try_map_children(|child| {
                    self.evaluate_deferred(child, substitutions, keys, depth + 1)
                })?;
                Some(self.ctx.krate.types.intern(rebuilt))
            }
        }
    }

    /// The type of `object[index]` for a bound `object`, per the module table;
    /// `None` for every combination the table does not list.
    ///
    /// `literal` is the property a call's literal argument names, when the
    /// index was a type parameter one fixed.
    fn indexed_access_of(
        &mut self,
        object: TypeId,
        index: TypeId,
        literal: Option<&str>,
    ) -> Option<TypeId> {
        let any_key = matches!(
            self.ctx.krate.types.get(index),
            Some(Type::String | Type::PropKey)
        );
        let evaluated = match self.ctx.krate.types.get(object).cloned()? {
            Type::Dict(key, value)
                if (any_key || literal.is_some())
                    && matches!(
                        self.ctx.krate.types.get(key),
                        Some(Type::String | Type::PropKey)
                    ) =>
            {
                value
            }
            Type::Class { name, .. } if any_key || literal.is_some() => {
                let span = self.erasure_anchor;
                let source = self.record_source(object, span).ok()??;
                match literal {
                    Some(key) => {
                        let field = source
                            .fields
                            .iter()
                            .find(|field| self.ctx.krate.symbols.get(field.name) == Some(key))?;
                        self.field_read_type(field)
                    }
                    None if self.record_declares_methods(name) => return None,
                    None => {
                        // A `#private` field is not a key `keyof` names.
                        let mut members: Vec<TypeId> = Vec::new();
                        for field in &source.fields {
                            if self
                                .ctx
                                .krate
                                .symbols
                                .get(field.name)
                                .is_some_and(|spelling| spelling.starts_with('#'))
                            {
                                continue;
                            }
                            members.push(self.field_read_type(field));
                        }
                        if members.is_empty() {
                            return None;
                        }
                        self.union_of_member_types(&members)
                    }
                }
            }
            _ => return None,
        };
        self.says_something(evaluated).then_some(evaluated)
    }

    /// The type of `object[key]` for a declared record `object` read with a
    /// key typed `keyof object`: a parameter `k: keyof S` (lowered to
    /// `string`) or a type parameter `K extends keyof S` (whose constraint is
    /// that `string`). `None` for every other receiver or key.
    ///
    /// Requirements. Behaviour: the read yields the named property's value,
    /// as JavaScript does (the backend dispatches on the key over the
    /// record's fields, `codegen-rust/src/emitter/class_keyed_read.rs`).
    /// Type preservation: the read is typed as TypeScript's base constraint
    /// of `S[K]`, `S[keyof S]`, the union of the record's property read
    /// types, instead of the erased `unknown` the generic index read gives.
    ///
    /// A record that declares a method is left alone (`keyof` then names a
    /// member the property table does not list), and so is one with an index
    /// signature, which keeps its own keyed store, and one with an erased or
    /// generic property, whose join says nothing (its read stays the erased
    /// one). Without an index signature
    /// TypeScript accepts a computed read of a record only with a key typed
    /// as its keys, so a `string` key here is a `keyof` key.
    ///
    /// Nor is a record that may own more than it declares (`HirCtx::closed_records`)
    /// read so: its keys name those properties too ([`Self::open_record_read`]).
    pub(in crate::lowering) fn keyof_record_read_type(
        &mut self,
        object: TypeId,
        key: TypeId,
    ) -> Option<TypeId> {
        if self.is_open_record(object) {
            return None;
        }
        self.named_record_read_type(object, key)
    }

    /// [`Self::keyof_record_read_type`] where `key` is known to name a property that the
    /// type declares, whatever others the object owns ([`Self::is_by_key_parameter`]).
    pub(in crate::lowering) fn named_record_read_type(
        &mut self,
        object: TypeId,
        key: TypeId,
    ) -> Option<TypeId> {
        let read = self.declared_properties_type(object, key)?;
        if self.is_open_record(object)
            && let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(object)
        {
            let (known, name) = (&mut self.ctx.krate.open_keyed_records, *name);
            if !known.contains(&name) {
                known.push(name);
            }
        }
        let entry = (object, read);
        if !self.ctx.krate.keyed_record_reads.contains(&entry) {
            self.ctx.krate.keyed_record_reads.push(entry);
        }
        Some(read)
    }

    /// Whether an object of the record type `object` may own properties that the type
    /// does not declare.
    pub(in crate::lowering) fn is_open_record(&self, object: TypeId) -> bool {
        let krate = &self.ctx.krate;
        let (Some(closed), Some(Type::Class { name, .. })) =
            (&self.ctx.closed_records, krate.types.get(object))
        else {
            return false;
        };
        krate
            .symbols
            .get(*name)
            .is_some_and(|own| !closed.contains(own))
    }

    /// Whether `object` is a class or an interface of the program.
    pub(in crate::lowering) fn is_declared_record(&self, object: TypeId) -> bool {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(object) else {
            return false;
        };
        self.class_by_symbol(name).is_some() || self.find_interface(name).is_some()
    }

    /// `read`, the erased read of a record of type `object` at a key of type `key`, as
    /// a claim that it is one of the declared properties, where an object of that type
    /// may own others (`claimed_results`):
    ///
    /// ```ts
    /// const point: Point = { x: 1, y: 2, label: "t" } as Labelled;
    /// for (const key of Object.keys(point) as (keyof Point)[]) point[key];
    /// ```
    ///
    /// The last read is the text `"t"`, which TypeScript calls a `number`.
    pub(in crate::lowering) fn open_record_read(
        &mut self,
        read: smelt_hir::ExprId,
        (object, key): (TypeId, TypeId),
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        if !self.is_open_record(object) {
            return read;
        }
        let Some(declared) = self.declared_properties_type(object, key) else {
            return read;
        };
        if !self.is_claim(Self::expr_ty(body, read), declared) {
            return read;
        }
        let span = Self::body_expr_span(body, read);
        let claimed = self
            .checker_primitive_call_type(span.start, span.end)
            .filter(|named| self.type_accepts_all_of(declared, *named))
            .unwrap_or(declared);
        self.claim(read, claimed, span, body)
    }

    /// The join of the types of the properties a record `object` declares, where a key
    /// of type `key` names one of them; see [`Self::keyof_record_read_type`].
    fn declared_properties_type(&mut self, object: TypeId, key: TypeId) -> Option<TypeId> {
        let key = self.type_param_constraint_or_self(key);
        if !matches!(
            self.ctx.krate.types.get(key),
            Some(Type::String | Type::PropKey)
        ) {
            return None;
        }
        if !self.names_its_properties(object) {
            return None;
        }
        let records_before = self.ctx.krate.erasures.len();
        let read = self.indexed_access_of(object, key, None).filter(|read| {
            // An arm that is a type parameter has no generated union.
            !self.flatten_union_member_types(*read).iter().any(|arm| {
                matches!(
                    self.ctx.krate.types.get(*arm),
                    Some(Type::TypeParam { .. } | Type::Mapped(_))
                )
            })
        });
        self.ctx.krate.erasures.truncate(records_before);
        read
    }

    /// Whether the record type `object` declares the property `name`, itself or by what it
    /// extends.
    pub(in crate::lowering) fn declares_property(&mut self, object: TypeId, name: &str) -> bool {
        let source = self.record_source(object, self.erasure_anchor);
        source.ok().flatten().is_some_and(|own| {
            let mut names = own.fields.iter().map(|field| field.name);
            names.any(|field| self.ctx.krate.symbols.get(field) == Some(name))
        })
    }

    /// Whether `object` is a class or a record of the program, and its type names every
    /// property: it has no index signature.
    pub(in crate::lowering) fn names_its_properties(&self, object: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(object), Some(&Type::Class { name, .. })
            if !self.classes.has_index_value(name)
                && self.match_stdlib_class(name).is_none()
                && !self.is_bigint_view_type(object))
    }

    /// `lowered`, the value of `expression`, at the type of the properties its
    /// key names, where it is typed as the join of all of the record's.
    ///
    /// `S[K]` lowers to that join (`keyof_record_read_type`), in a read
    /// `s[key]` and in the result of a function that returns one. TypeScript
    /// knows more where the key is known better: `read("size")` is a `number`
    /// for `read<K extends keyof S>(key: K): S[K]`, and so is `s[key]` for a
    /// `key: "size" | "count"`. The value is read as that arm of the join.
    pub(in crate::lowering) fn keyed_read_at_named_property(
        &mut self,
        expression: &Expression<'_>,
        lowered: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let joined = Self::expr_ty(body, lowered);
        if !matches!(
            expression,
            Expression::CallExpression(_) | Expression::ComputedMemberExpression(_)
        ) || !self
            .ctx
            .krate
            .keyed_record_reads
            .iter()
            .any(|(_, read)| *read == joined)
        {
            return lowered;
        }
        let span = expression.span();
        let records_before = self.ctx.krate.erasures.len();
        let named = self
            .checker_call_type(span.start, span.end)
            .filter(|named| {
                *named != joined
                    && self.says_something(*named)
                    && self.type_accepts_all_of(joined, *named)
            });
        self.ctx.krate.erasures.truncate(records_before);
        named.map_or(lowered, |ty| {
            body.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: lowered },
                ty,
                span: self.span(span.start, span.end),
            })
        })
    }

    /// The type a read of `field` produces: optional when the property may be
    /// absent.
    fn field_read_type(&mut self, field: &smelt_hir::Field) -> TypeId {
        if field.optional {
            smelt_hir::type_normalize::optional_of(&mut self.ctx.krate.types, field.ty)
        } else {
            field.ty
        }
    }

    /// Whether the class or interface `name`, or one it extends, declares a
    /// method: a member `keyof` names whose type the property table of
    /// [`Self::record_source`] may not list.
    fn record_declares_methods(&self, name: Symbol) -> bool {
        if let Some(interface) = self.find_interface(name) {
            return !interface.methods.is_empty()
                || interface
                    .extends
                    .iter()
                    .any(|parent| self.record_declares_methods(parent.parent));
        }
        let mut next = Some(name);
        while let Some(current) = next {
            let Some(class) = self.class_by_symbol(current) else {
                break;
            };
            if !class.methods.is_empty() {
                return true;
            }
            next = class.base;
        }
        false
    }

    /// Whether `ty` states a type: it is not `unknown`, and not a union with
    /// an `unknown` arm (which admits every value, so says no more).
    fn says_something(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Unknown) | None => false,
            Some(Type::Union(members)) => members
                .iter()
                .all(|member| !matches!(self.ctx.krate.types.get(*member), Some(Type::Unknown))),
            Some(Type::Optional(inner, _)) => {
                !matches!(self.ctx.krate.types.get(*inner), Some(Type::Unknown))
            }
            Some(_) => true,
        }
    }

    /// Record that a call selecting an overload could not evaluate its
    /// deferred return and keeps the erased one (see the module docs,
    /// "Erasure records").
    pub(in crate::lowering) fn note_unevaluated_deferred_return(&mut self, span: oxc::span::Span) {
        let span = self.span(span.start, span.end);
        let _erased = self.erase_at(
            ErasureReason::TypeLevel,
            span,
            "indexed access not evaluable at this call",
        );
    }
}

/// Nesting depth beyond which an evaluation gives up.
const MAX_DEPTH: usize = 16;
