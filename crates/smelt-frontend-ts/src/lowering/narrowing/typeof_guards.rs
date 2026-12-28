//! Flow narrowing from `typeof`: reading a `typeof x === "kind"` comparison and
//! computing the type each branch, or `switch (typeof x)` arm, leaves behind.

use crate::lowering::ModuleBuilder;
use crate::lowering::js_text::js_str_text;
use oxc::ast::ast::Expression;
use oxc::syntax::operator::{BinaryOperator, UnaryOperator};
use smelt_hir::{Body, ErasureReason, FunctionType, Type};

impl ModuleBuilder<'_> {
    /// Recognize `typeof value === "kind"` guards whose true branch exits.
    pub(in crate::lowering) fn typeof_inverse_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let (name, kind, matches_kind) = Self::typeof_comparison(expression)?;
        if matches_kind {
            self.typeof_excluded_type(&name, &kind, body)
        } else {
            self.typeof_matched_type(&name, &kind, body)
        }
    }

    /// Return a type with members matching a `typeof` kind removed.
    pub(in crate::lowering) fn remove_typeof_member(
        &mut self,
        ty: smelt_hir::TypeId,
        kind: &str,
    ) -> Option<smelt_hir::TypeId> {
        let resolved_ty = self.type_param_constraint_or_self(ty);
        match self.ctx.krate.types.get(resolved_ty).cloned() {
            Some(Type::Union(items)) => {
                let remaining = items
                    .into_iter()
                    .filter(|item| !self.type_always_answers_typeof(*item, kind))
                    .collect::<Vec<_>>();
                match remaining.as_slice() {
                    [] => None,
                    [single] => Some(*single),
                    _ => Some(self.ctx.krate.types.intern(Type::Union(remaining))),
                }
            }
            Some(Type::Optional(..)) => {
                // `undefined` and `null` answer kinds of their own, so the
                // test removes an arm of the value and the absence it names.
                let (present, undefined, null) =
                    smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, resolved_ty);
                let is_union = matches!(self.ctx.krate.types.get(present), Some(Type::Union(_)));
                let remaining = if is_union {
                    self.remove_typeof_member(present, kind)?
                } else if self.type_always_answers_typeof(present, kind) {
                    return Some(resolved_ty);
                } else {
                    present
                };
                Some(smelt_hir::type_normalize::rebuild_optional(
                    &mut self.ctx.krate.types,
                    remaining,
                    undefined && kind != "undefined",
                    null && kind != "object",
                ))
            }
            Some(_) if self.type_always_answers_typeof(resolved_ty, kind) => None,
            Some(_) => Some(resolved_ty),
            None => None,
        }
    }

    /// Return whether a value of HIR type `ty` can answer the JavaScript
    /// `typeof` string `kind`.
    ///
    /// A union can when any member can. `null` answers `"object"`, `undefined`
    /// itself, and an optional what its value or an absence of it does. Every other type answers through the shared
    /// concrete-type map, [`Type::runtime_kind`], so a `Map` or a generator is
    /// an `"object"` here exactly as it is in `typeof_type_name` and in codegen.
    pub(in crate::lowering) fn type_matches_typeof(
        &self,
        ty: smelt_hir::TypeId,
        kind: &str,
    ) -> bool {
        let resolved_ty = self.type_param_constraint_or_self(ty);
        match self.ctx.krate.types.get(resolved_ty) {
            Some(Type::Union(items)) => items
                .iter()
                .copied()
                .any(|item| self.type_matches_typeof(item, kind)),
            Some(Type::None(absence)) => kind == absence.typeof_name(),
            Some(Type::Optional(inner, absence)) => {
                kind == absence.typeof_name() || self.type_matches_typeof(*inner, kind)
            }
            Some(concrete) => {
                concrete
                    .runtime_kind()
                    .is_some_and(|actual| actual.typeof_name() == kind)
                    || (kind == "function" && self.may_be_a_class(resolved_ty))
            }
            None => false,
        }
    }

    /// Whether the union arm `ty` can be left out where `typeof` is not `kind`: every
    /// value of it answers `kind`.
    ///
    /// A type parameter answers what its constraint does: `T extends string | number`
    /// stays where `typeof` is not `"string"`. An interface a class can be seen through
    /// answers `"object"` or `"function"`.
    fn type_always_answers_typeof(&self, ty: smelt_hir::TypeId, kind: &str) -> bool {
        let resolved_ty = self.type_param_constraint_or_self(ty);
        match self.ctx.krate.types.get(resolved_ty) {
            Some(Type::Union(items)) => items
                .iter()
                .all(|item| self.type_always_answers_typeof(*item, kind)),
            Some(Type::Optional(inner, absence)) => {
                kind == absence.typeof_name() && self.type_always_answers_typeof(*inner, kind)
            }
            _ => self.type_matches_typeof(resolved_ty, kind) && !self.may_be_a_class(resolved_ty),
        }
    }

    /// Whether a value of `ty` can be a class: `ty` is an interface, and the program
    /// uses a class as a value that may have what it requires ([`crate::ClassObjects`]).
    pub(in crate::lowering) fn may_be_a_class(&self, ty: smelt_hir::TypeId) -> bool {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        if self.find_class(name).is_some() {
            return false;
        }
        self.find_interface(name).is_some_and(|interface| {
            let krate = &self.ctx.krate;
            let fields = interface.fields.iter().filter_map(|field| {
                let is_optional =
                    smelt_hir::type_normalize::peel_optional(&krate.types, field.ty).1;
                (!is_optional).then_some(field.name)
            });
            let required = fields
                .chain(interface.methods.iter().map(|method| method.name))
                .filter_map(|member| {
                    let written = krate.names.get(member);
                    written.or_else(|| krate.symbols.source(member))
                });
            self.ctx.class_objects.may_have(required)
        })
    }

    /// Whether the union arm `ty` can hold a class ([`Self::may_be_a_class`]): itself, or
    /// what the constraint of a type parameter allows.
    fn arm_may_be_a_class(&self, ty: smelt_hir::TypeId) -> bool {
        let resolved_ty = self.type_param_constraint_or_self(ty);
        match self.ctx.krate.types.get(resolved_ty) {
            Some(Type::Union(items)) => items.iter().any(|item| self.arm_may_be_a_class(*item)),
            Some(Type::Optional(inner, _)) => self.arm_may_be_a_class(*inner),
            _ => self.may_be_a_class(resolved_ty),
        }
    }

    /// The type of the local `name` where `typeof` of it is `kind`, when one of its
    /// arms can be a class. Such an arm answers `"object"` and `"function"`, so
    /// neither test says more of it than its interface does.
    fn typeof_arms_with_a_class(
        &mut self,
        name: &str,
        kind: &str,
        body: &Body,
    ) -> Option<smelt_hir::TypeId> {
        let local = self.scope.lookup(name)?;
        let held = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        let (present, _, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, held);
        let arms = match self.ctx.krate.types.get(present) {
            Some(Type::Union(items)) => items.clone(),
            _ => vec![present],
        };
        if !arms.iter().any(|arm| self.arm_may_be_a_class(*arm)) {
            return None;
        }
        let retained = arms
            .into_iter()
            .filter(|arm| self.typeof_any_kind(*arm) || self.type_matches_typeof(*arm, kind))
            .collect();
        let kept = self.intern_filtered_union(retained)?;
        Some(smelt_hir::type_normalize::rebuild_optional(
            &mut self.ctx.krate.types,
            kept,
            false,
            null && kind == "object",
        ))
    }

    /// Whether a value of `ty` may answer ANY `typeof` kind: an erased value,
    /// or a type parameter with no constraint to say which. A positive guard
    /// keeps such an arm (it may be the kind tested); a negative one keeps it
    /// too (it may be another kind), which [`Self::type_matches_typeof`]
    /// answering `false` for it already does.
    fn typeof_any_kind(&self, ty: smelt_hir::TypeId) -> bool {
        let resolved_ty = self.type_param_constraint_or_self(ty);
        matches!(
            self.ctx.krate.types.get(resolved_ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_))
        )
    }

    /// Whether `ty`, or an arm of the union it is, may answer any `typeof`
    /// kind ([`Self::typeof_any_kind`]): such a union is stored erased.
    pub(in crate::lowering) fn holds_any_kind(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Union(arms)) => arms.iter().any(|arm| self.typeof_any_kind(*arm)),
            _ => self.typeof_any_kind(ty),
        }
    }

    /// Recognize `typeof value === "kind"` guard expressions.
    pub(in crate::lowering) fn typeof_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let (name, kind, matches_kind) = Self::typeof_comparison(expression)?;
        if matches_kind {
            self.typeof_matched_type(&name, &kind, body)
        } else {
            self.typeof_excluded_type(&name, &kind, body)
        }
    }

    /// Return a normalized local `typeof` comparison.
    ///
    /// JavaScript code commonly writes both `typeof value === "kind"` and
    /// `"kind" !== typeof value`; the boolean indicates whether the expression
    /// proves that the local matches the `typeof` kind.
    pub(in crate::lowering) fn typeof_comparison(
        expression: &Expression<'_>,
    ) -> Option<(String, String, bool)> {
        let Expression::BinaryExpression(binary) = expression else {
            return None;
        };
        let matches_kind = match binary.operator {
            BinaryOperator::StrictEquality | BinaryOperator::Equality => true,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality => false,
            _ => return None,
        };
        let left = Self::typeof_identifier_name(&binary.left);
        let right = Self::typeof_identifier_name(&binary.right);
        match (left, &binary.right, right, &binary.left) {
            (Some(name), Expression::StringLiteral(kind), _, _)
            | (_, _, Some(name), Expression::StringLiteral(kind)) => {
                Some((name, js_str_text(kind.value).into_owned(), matches_kind))
            }
            _ => None,
        }
    }

    /// Return a string literal's value, if the expression is one.
    ///
    /// Used to read `switch (typeof x)` case labels (`case 'string':`) as raw
    /// `typeof` kind strings for per-arm narrowing.
    pub(in crate::lowering) fn string_literal_value(expression: &Expression<'_>) -> Option<String> {
        match expression {
            Expression::StringLiteral(literal) => Some(js_str_text(literal.value).into_owned()),
            _ => None,
        }
    }

    /// Return the identifier operand of a `typeof name` expression.
    pub(in crate::lowering) fn typeof_identifier_name(
        expression: &Expression<'_>,
    ) -> Option<String> {
        let Expression::UnaryExpression(unary) = expression else {
            return None;
        };
        if unary.operator != UnaryOperator::Typeof {
            return None;
        }
        let Expression::Identifier(identifier) = &unary.argument else {
            return None;
        };
        Some(identifier.name.to_string())
    }

    /// Return the local type proven by a positive `typeof` comparison.
    pub(in crate::lowering) fn typeof_matched_type(
        &mut self,
        name: &str,
        kind: &str,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        if matches!(kind, "object" | "function")
            && let Some(kept) = self.typeof_arms_with_a_class(name, kind, body)
        {
            return Some((name.to_owned(), kept));
        }
        let ty = match kind {
            "boolean" => self.ctx.krate.types.intern(Type::Bool),
            "number" => self.ctx.krate.types.intern(Type::Float),
            "bigint" => self.ctx.krate.types.intern(Type::BigInt),
            "string" => self.ctx.krate.types.intern(Type::String),
            "function" => {
                let local_ty = self.scope.lookup(name).map(|local| {
                    self.narrowed_type(name)
                        .unwrap_or_else(|| Self::local_ty(body, local))
                });
                // An erased value (`unknown`, or `unknown | undefined`) stays
                // `unknown`: the guard proves only that it is SOME function,
                // which its runtime tag already says, so a function type would
                // add no static shape, only a cast temporary holding the same
                // erased value. `undefined` is ruled out, so an optional one
                // narrows to its payload; a call or a field read of it takes
                // the stored local without an unwrap of its own
                // (`erased_callee_read_ty`, MIR's
                // `erased_optional_field_base`). A call goes through the
                // dynamic dispatch, which passes every argument the source
                // passes (`f(origin, c)`), and `f.call(t)` is one
                // `ErasedFunctionMethodCall`.
                let erased_payload = local_ty.and_then(|ty| match self.ctx.krate.types.get(ty) {
                    Some(Type::Unknown) => Some(ty),
                    Some(Type::Optional(inner, _))
                        if matches!(self.ctx.krate.types.get(*inner), Some(Type::Unknown)) =>
                    {
                        Some(*inner)
                    }
                    _ => None,
                });
                if let Some(erased) = erased_payload {
                    return Some((name.to_owned(), erased));
                }
                local_ty
                    .and_then(|ty| self.function_member_type(ty))
                    .unwrap_or_else(|| {
                        // The guard proves a function but not its arity, so
                        // the call takes every argument the source passes
                        // (`f(origin, c)` on an erased `f`): a variadic erased
                        // signature. A one-parameter one dropped the rest.
                        let unknown_ty =
                            self.erase_with(ErasureReason::RuntimeNarrowing, "typeof function");
                        let rest_ty = self.ctx.krate.types.intern(Type::List(unknown_ty));
                        self.ctx.krate.types.intern(Type::Function(FunctionType {
                            params: vec![rest_ty],
                            rest: Some(0),
                            required_params: Some(0),
                            mutable_params: Vec::new(),
                            return_ty: unknown_ty,
                            is_async: false,
                            may_throw: false,
                        }))
                    })
            }
            "undefined" => self.ctx.krate.types.intern(Type::UNDEFINED),
            // `typeof x === 'object'` on a UNION keeps the object-kinded arms
            // rather than erasing the value. Answering `Unknown` here threw
            // away everything the union knew — Hono's
            // `typeof arg === 'object' && arg.headers`, on
            // `StatusCode | ResponseInit | Response`, left `arg` erased inside
            // its own guard, so the member read became a runtime property
            // lookup and every consumer downstream saw `SmeltUnknown`. The
            // guard PROVES the value is one of the object arms, which is
            // strictly more than "some runtime value".
            //
            // A union with no object arm (or a non-union receiver) still
            // answers `Unknown`: there is nothing more precise to say, and a
            // tagged runtime value is the honest type for it.
            "object" => self.typeof_object_arms(name, body).unwrap_or_else(|| {
                self.erase_with(ErasureReason::RuntimeNarrowing, "typeof object")
            }),
            _ => return None,
        };
        Some((name.to_owned(), ty))
    }

    /// The object-kinded arms of a union local, as proven by
    /// `typeof local === 'object'`.
    ///
    /// `None` when the local is not a union, or when no arm is object-kinded —
    /// both cases where the caller has nothing better than the erased boundary
    /// to narrow to.
    ///
    /// Of the absences, the guard excludes `undefined` and keeps `null`:
    /// `typeof null === "object"` in JavaScript.
    fn typeof_object_arms(&mut self, name: &str, body: &Body) -> Option<smelt_hir::TypeId> {
        let local = self.scope.lookup(name)?;
        let local_ty = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        let (inner, _, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, local_ty);
        let Some(Type::Union(items)) = self.ctx.krate.types.get(inner).cloned() else {
            return None;
        };
        // An arm of any runtime kind (`unknown`, an unconstrained `T`) may hold
        // an object (an array, a class instance), so it stays: dropping it
        // read `isPlainObject<T>([1, 2, 3])` at its record arm.
        let retained = items
            .into_iter()
            .filter(|item| self.typeof_any_kind(*item) || self.type_matches_typeof(*item, "object"))
            .collect::<Vec<_>>();
        let arms = match retained.as_slice() {
            [] => return None,
            [single] => *single,
            _ => self.ctx.krate.types.intern(Type::Union(retained)),
        };
        Some(smelt_hir::type_normalize::rebuild_optional(
            &mut self.ctx.krate.types,
            arms,
            false,
            null,
        ))
    }

    /// Return the local type proven by excluding one `typeof` kind.
    pub(in crate::lowering) fn typeof_excluded_type(
        &mut self,
        name: &str,
        kind: &str,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        self.typeof_kinds_excluded_type(name, &[kind], body)
    }

    /// Return the local type proven by excluding every `typeof` kind of
    /// `kinds`: one for a guard, all the labels for a `switch`'s `default`.
    pub(in crate::lowering) fn typeof_kinds_excluded_type(
        &mut self,
        name: &str,
        kinds: &[&str],
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let local = self.scope.lookup(name)?;
        let local_ty = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        // A record lookup (`lowering::record_reads`) holds an `undefined` its
        // source type does not mention. `typeof v !== "string"` excludes an arm
        // of the value, and leaves that absence.
        let looked_up = (!kinds.contains(&"undefined") && self.holds_record_lookup(body, local))
            .then(|| self.ctx.krate.types.get(local_ty).cloned())
            .flatten();
        let (value_ty, absence) = match looked_up {
            Some(Type::Optional(value_ty, absence)) => (value_ty, Some(absence)),
            Some(_) | None => (local_ty, None),
        };
        let remaining = kinds
            .iter()
            .try_fold(value_ty, |left, kind| self.remove_typeof_member(left, kind))?;
        let narrowed = absence.map_or(remaining, |missing| {
            self.ctx
                .krate
                .types
                .intern(Type::Optional(remaining, missing))
        });
        Some((name.to_owned(), narrowed))
    }

    /// Compute the fact proven inside a `switch (typeof x) { case 'k': … }` arm.
    ///
    /// A `typeof` switch discriminates the same union that a chain of
    /// `if (typeof x === 'k')` guards would: each arm proves `x` is the
    /// member(s) whose runtime `typeof` matches the arm's label(s). Grouped
    /// labels (`case 'a': case 'b':`) union their matching members. When `x`'s
    /// static type is a union (under any absences), the members are
    /// filtered structurally via [`Self::type_matches_typeof`] so a
    /// `case 'object'` arm keeps the array/record/class members instead of
    /// widening to `unknown`; a non-union local falls back to the canonical
    /// single-kind type from [`Self::typeof_matched_type`] (a narrowing no-op
    /// when the local already has that type). `kinds` are the arm's string
    /// labels; an empty result (no member matches, or grouped labels we cannot
    /// read as kinds) records no fact.
    pub(in crate::lowering) fn switch_typeof_case_narrowing(
        &mut self,
        name: &str,
        kinds: &[String],
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let local = self.scope.lookup(name)?;
        let current_ty = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        // Each absence answers a kind of its own: `undefined` its name and
        // `null` `"object"`. The arm keeps the ones its labels name.
        let (inner_ty, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, current_ty);
        if let Some(Type::Union(items)) = self.ctx.krate.types.get(inner_ty).cloned() {
            let case_keeps = |builder: &Self, item: smelt_hir::TypeId, mapped_any_kind: bool| {
                match builder.ctx.krate.types.get(item) {
                    // A mapped type over a parameter (`Partial<T>`) is an
                    // object to TypeScript, which narrows it to `never` under
                    // every other kind; the arm leaves the narrowed type the
                    // same way. Its value is still `T`'s, of any kind at run
                    // time (`Partial<number>` is `number`), and still reaches
                    // the branch: codegen reads an arm the narrowed type
                    // lacks back by its value (`arm_read_by_value`). When no
                    // other arm can take the case, the mapped arms are all
                    // the value can be, so they stay.
                    Some(Type::Mapped(_)) if !mapped_any_kind => {
                        kinds.iter().any(|kind| kind == "object")
                    }
                    // A dynamic member is any kind at run time, so it stays.
                    _ => {
                        builder.typeof_any_kind(item)
                            || kinds
                                .iter()
                                .any(|kind| builder.type_matches_typeof(item, kind))
                    }
                }
            };
            let retained = items
                .iter()
                .copied()
                .filter(|item| case_keeps(self, *item, false))
                .collect::<Vec<_>>();
            let retained = if retained.is_empty() {
                items
                    .into_iter()
                    .filter(|item| case_keeps(self, *item, true))
                    .collect()
            } else {
                retained
            };
            if let Some(narrowed) = self.intern_filtered_union(retained) {
                // An erased value holds its absences itself.
                if self.holds_any_kind(narrowed) {
                    return Some((name.to_owned(), narrowed));
                }
                let kept = smelt_hir::type_normalize::rebuild_optional(
                    &mut self.ctx.krate.types,
                    narrowed,
                    undefined && kinds.iter().any(|kind| kind == "undefined"),
                    null && kinds.iter().any(|kind| kind == "object"),
                );
                return Some((name.to_owned(), kept));
            }
        }
        // Non-union local (or no arm matched the label): the canonical primitive
        // for a single kind still narrows a widened scrutinee usefully.
        if let [kind] = kinds {
            return self.typeof_matched_type(name, kind, body);
        }
        None
    }
}
