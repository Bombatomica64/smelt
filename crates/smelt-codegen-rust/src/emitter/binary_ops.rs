//! JavaScript binary-operator semantics: optional/unknown/erased arithmetic, equality, and relational comparison text emission.

use super::*;
use crate::deep_equality::Scope;
use crate::rust::RustExpr;

/// Whether `op` is an equality operator, in either polarity.
const fn is_equality_op(op: smelt_hir::BinOp) -> bool {
    op.is_equality()
}

/// Whether `op` is an inequality, whose text is the negation of its equality.
const fn is_negated_equality(op: smelt_hir::BinOp) -> bool {
    op.is_negated_equality()
}

impl FunctionEmitter<'_> {
    /// Emit `xs[i] === undefined` / `rec[k] == null` as a PRESENCE test.
    ///
    /// Without `noUncheckedIndexedAccess` TypeScript types `rec[k]` over a
    /// `Record<string, string>` as plain `string`, so the comparison looks
    /// statically `false`. At run time a missing key (or an out-of-range
    /// index) reads `undefined`, which is exactly what the source is asking
    /// about. The read is therefore emitted through its own `Option`
    /// ([`Self::optional_element_read_expr`], the same producer `rec[k] ?? f`
    /// uses) and tested with `is_none()` — the `rec.get(k).is_none()` a
    /// hand-written Rust port would write.
    ///
    /// Applies to the equality operators with an `undefined` literal on one
    /// side, or a `null` literal under loose `==`/`!=` (a missing key is
    /// `undefined`, never `null`, so `=== null` stays with the ordinary
    /// rules). The element type must be one that cannot itself hold a
    /// nullish value; an optional or erased element keeps the existing
    /// nullish-tag comparisons, which already see a present `undefined`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only the four equality operators against a nullish constant compare presence"
    )]
    pub(super) fn element_presence_comparison_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let negated = match op {
            smelt_hir::BinOp::Eq | smelt_hir::BinOp::JsStrictEq => false,
            smelt_hir::BinOp::NotEq | smelt_hir::BinOp::JsStrictNotEq => true,
            _ => return Ok(None),
        };
        let loose = matches!(op, smelt_hir::BinOp::Eq | smelt_hir::BinOp::NotEq);
        let is_nullish_literal = |operand: &Operand| match operand {
            Operand::Const(Constant::Undefined) => true,
            Operand::Const(Constant::None) => loose,
            _ => false,
        };
        let read = if is_nullish_literal(rhs) {
            lhs
        } else if is_nullish_literal(lhs) {
            rhs
        } else {
            return Ok(None);
        };
        if !matches!(
            read,
            Operand::Copy(Place::Index { .. }) | Operand::Move(Place::Index { .. })
        ) {
            return Ok(None);
        }
        let element_ty = self.operand_ty(read)?;
        if !matches!(
            self.mir.types.get(element_ty),
            Some(
                Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::String
                    | Type::PyStr
                    | Type::List(_)
                    | Type::Dict(_, _)
                    | Type::Set(_)
                    | Type::Tuple(_)
                    | Type::Class { .. }
            )
        ) || self.type_contains_unknown(element_ty)
            || self.is_erased_class_type(element_ty)
        {
            return Ok(None);
        }
        let optional_read =
            if let Some(optional_read) = self.optional_element_read_expr(read, element_ty)? {
                optional_read
            } else if let Some(presence) = self.map_key_presence_expr(read)? {
                // A keyed read of a map that is not a `SmeltRecord` (a
                // `HashMap`-backed record): only presence is asked, so the
                // borrowed `get` is enough.
                presence
            } else {
                return Ok(None);
            };
        Ok(Some(if negated {
            RustExpr::atom(format!(
                "({optional_read}).is_some()",
                optional_read = optional_read.delimited()
            ))
        } else {
            RustExpr::atom(format!(
                "({optional_read}).is_none()",
                optional_read = optional_read.delimited()
            ))
        }))
    }

    /// Render `map.get(&key)` for a keyed read of a non-`SmeltRecord` map.
    ///
    /// The key is converted exactly as the total keyed read converts it
    /// (property-key stringification for string keys, the declared key type
    /// otherwise). Returns `None` for any other operand, including
    /// `SmeltRecord`-backed maps, which `optional_element_read_expr` answers.
    fn map_key_presence_expr(&self, read: &Operand) -> Result<Option<RustExpr>, EmitError> {
        let (Operand::Copy(Place::Index { base, index, .. })
        | Operand::Move(Place::Index { base, index, .. })) = read
        else {
            return Ok(None);
        };
        let base_ty = self.local_decl(*base)?.ty;
        let Some(Type::Dict(key_ty, _)) = self.mir.types.get(base_ty).cloned() else {
            return Ok(None);
        };
        if self.dict_uses_smelt_record(key_ty) {
            return Ok(None);
        }
        let key_text = if self.mir.types.get(key_ty).is_some_and(Type::is_text) {
            let source_key = self.operand_ty(index)?;
            let index_text = self.operand_expr(index)?;
            self.property_key_to_string_expr(&index_text, source_key)?
        } else {
            self.value_at_type(index, key_ty)?
        };
        let base_text = self.local_value(*base)?;
        Ok(Some(base_text.postfix(format!(
            ".get(&{key_text})",
            key_text = key_text.tight()
        ))))
    }

    /// Emits binary operations involving `Option<T>` by coercing through the
    /// optional's inner type instead of letting Rust compare unrelated shapes.
    pub(super) fn optional_binary_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let lhs_ty = self.operand_ty(lhs)?;
        let rhs_ty = self.operand_ty(rhs)?;
        let lhs_inner = self.optional_inner_ty(lhs_ty);
        let rhs_inner = self.optional_inner_ty(rhs_ty);
        if lhs_inner.is_none() && rhs_inner.is_none() {
            return Ok(None);
        }

        if is_equality_op(op) {
            return self.optional_equality_expr(op, lhs, rhs, lhs_inner, rhs_inner);
        }

        // JS relational operators (`<`, `>`, `<=`, `>=`) with an optional operand
        // whose held value is erased (`unknown`, a concrete/erased union, a type
        // param) coerce BOTH sides with `ToNumber` and compare as `f64` — an
        // absent/`undefined`/non-numeric value becomes `NaN`, so every comparison
        // against it is `false`, which `f64`'s own `NaN` ordering already yields.
        // Without this arm the comparison falls through to a raw `Option<…> < f64`
        // (E0277). Skip when a side is statically a `String` (JS does lexical
        // string comparison there) so this stays a numeric-coercion path only.
        if matches!(
            op,
            smelt_hir::BinOp::Lt
                | smelt_hir::BinOp::Lte
                | smelt_hir::BinOp::Gt
                | smelt_hir::BinOp::Gte
        ) {
            let side_is_string = |emitter: &Self, ty: TypeId, inner: Option<TypeId>| {
                matches!(emitter.mir.types.get(ty), Some(Type::String | Type::PyStr))
                    || inner.is_some_and(|inner_ty| {
                        matches!(
                            emitter.mir.types.get(inner_ty),
                            Some(Type::String | Type::PyStr)
                        )
                    })
            };
            // A side counts as erased when its held value is erased: the inner
            // type for an optional operand, or the operand's own type when it is
            // a bare (non-optional) erased value. The latter covers comparing an
            // optional number against an erased `SmeltUnknown` such as a
            // `.length` read (es-toolkit `includes`).
            let side_erased = |emitter: &Self, ty: TypeId, inner: Option<TypeId>| match inner {
                Some(inner_ty) => emitter.has_dynamic_shape(inner_ty),
                None => emitter.has_dynamic_shape(ty),
            };
            let lhs_erased_inner = side_erased(self, lhs_ty, lhs_inner);
            let rhs_erased_inner = side_erased(self, rhs_ty, rhs_inner);
            if (lhs_erased_inner || rhs_erased_inner)
                && !side_is_string(self, lhs_ty, lhs_inner)
                && !side_is_string(self, rhs_ty, rhs_inner)
            {
                let float_ty = self.type_id(Type::Float)?;
                let unknown_ty = self.type_id(Type::Unknown)?;
                // Coerce one operand to an `f64`. An optional side is first
                // projected to a bare `SmeltUnknown` (`erase()` maps absence to
                // `SmeltUnknown::Undefined`), then `ToNumber`-extracted; a numeric
                // optional keeps the existing unwrap-with-default extraction; a
                // non-optional side extracts directly at its own type.
                let side_text = |emitter: &Self, operand: &Operand, inner: Option<TypeId>| {
                    if let Some(number) = emitter.converted_number_expr(operand)? {
                        return Ok(number);
                    }
                    match inner {
                        Some(inner_ty) if emitter.has_dynamic_shape(inner_ty) => {
                            let erased = emitter.erase(operand)?;
                            emitter.rendered_at_type(
                                &erased,
                                unknown_ty,
                                float_ty,
                                &self.render_scope(),
                            )
                        }
                        Some(inner_ty) => {
                            emitter.option_value_as_type_expr(operand, inner_ty, float_ty)
                        }
                        None => emitter.value_at_type(operand, float_ty),
                    }
                };
                let lhs_text = side_text(self, lhs, lhs_inner)?;
                let rhs_text = side_text(self, rhs, rhs_inner)?;
                return Ok(Some(RustExpr::loose(format!(
                    "({lhs_text}) {} ({rhs_text})",
                    smelt_hir::bin_op_text(op),
                    lhs_text = lhs_text.delimited(),
                    rhs_text = rhs_text.delimited()
                ))));
            }
        }

        if let Some(inner) = lhs_inner
            && rhs_inner.is_none()
            && self.is_numeric_type(inner)
            && self.is_numeric_type(rhs_ty)
        {
            let common_ty = self.common_numeric_type(inner, rhs_ty, dest_ty)?;
            return Ok(Some(RustExpr::loose(format!(
                "{} {} {}",
                self.option_value_as_type_expr(lhs, inner, common_ty)?
                    .delimited(),
                smelt_hir::bin_op_text(op),
                self.value_at_type(rhs, common_ty)?.delimited()
            ))));
        }

        if let Some(inner) = rhs_inner
            && lhs_inner.is_none()
            && self.is_numeric_type(lhs_ty)
            && self.is_numeric_type(inner)
        {
            let common_ty = self.common_numeric_type(lhs_ty, inner, dest_ty)?;
            return Ok(Some(RustExpr::loose(format!(
                "{} {} {}",
                self.value_at_type(lhs, common_ty)?.delimited(),
                smelt_hir::bin_op_text(op),
                self.option_value_as_type_expr(rhs, inner, common_ty)?
                    .delimited()
            ))));
        }

        Ok(None)
    }

    /// The operand of a nullish test against an erased value, as a
    /// `SmeltUnknown` the `matches!` patterns can name.
    ///
    /// A dynamically shaped union (one with an arm only the erased value
    /// carries, such as `symbol`) is still rendered as its generated union
    /// enum, which has no `SmeltUnknown::Null` arm to match; it is erased first.
    /// An operand already rendered as `SmeltUnknown` is used as is.
    fn erased_nullish_scrutinee(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(operand)?;
        let value = self.operand_expr(operand)?;
        if self.renders_erased(ty)? {
            return Ok(value);
        }
        self.erase_rendered(&value, ty)
    }

    /// `union === primitive`, in either order, as a test of the one arm that can
    /// hold the primitive: `matches!(&o.v, SmeltUnion1::M0(held) if *held == 5.0)`.
    ///
    /// `None` when no single arm holds that primitive kind, or some arm's kind is
    /// only known at run time.
    fn union_primitive_equality(
        &self,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        for (union, primitive) in [(lhs, rhs), (rhs, lhs)] {
            let union_ty = self.operand_ty(union)?;
            let primitive_ty = self.operand_ty(primitive)?;
            let Some(members) = self.concrete_union_members(union_ty) else {
                continue;
            };
            let known = members.iter().all(|member| {
                matches!(
                    self.mir.types.get(*member),
                    Some(
                        Type::String
                            | Type::Float
                            | Type::Bool
                            | Type::BigInt
                            | Type::Symbol
                            | Type::List(_)
                            | Type::Class { .. }
                    )
                )
            });
            if !known
                || !matches!(
                    self.mir.types.get(primitive_ty),
                    Some(Type::String | Type::Float | Type::Bool | Type::Symbol)
                )
            {
                continue;
            }
            let Some(arm) = members.iter().position(|member| *member == primitive_ty) else {
                continue;
            };
            return Ok(Some(RustExpr::atom(format!(
                "matches!(&{}, {}::M{arm}(smelt_held) if *smelt_held == {})",
                self.operand_borrow_expr(union)?.tight(),
                self.union_name(union_ty),
                self.operand_borrow_expr(primitive)?.as_binary_operand(),
            ))));
        }
        Ok(None)
    }

    /// Emits equality checks for erased `SmeltUnknown` operands.
    pub(super) fn unknown_binary_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !is_equality_op(op) {
            return Ok(None);
        }
        let lhs_ty = self.operand_ty(lhs)?;
        let rhs_ty = self.operand_ty(rhs)?;
        let lhs_is_erased = self.has_dynamic_shape(lhs_ty);
        let rhs_is_erased = self.has_dynamic_shape(rhs_ty);
        let lhs_is_none = self.mir.types.get(lhs_ty).is_some_and(Type::is_bare_absent);
        let rhs_is_none = self.mir.types.get(rhs_ty).is_some_and(Type::is_bare_absent);
        let strict = matches!(
            op,
            smelt_hir::BinOp::StrictEq | smelt_hir::BinOp::StrictNotEq
        );
        let js_strict = matches!(
            op,
            smelt_hir::BinOp::JsStrictEq | smelt_hir::BinOp::JsStrictNotEq
        );
        let strict_nullish = strict || js_strict;
        // Which absent value each bare absent operand is (its type says), and
        // the erased tag a strict comparison against it matches. Python has one
        // absent value, so an erased `null` or `undefined` is its `None`.
        let lhs_absence = self.mir.types.get(lhs_ty).and_then(Type::bare_absence);
        let rhs_absence = self.mir.types.get(rhs_ty).and_then(Type::bare_absence);
        let nullish_pattern = |operand_absence: Option<smelt_hir::Absence>| {
            self.context.note_carrier_use();
            match operand_absence {
                Some(absence) if strict_nullish && self.indexes_utf16() => {
                    Self::absent_tag(absence)
                }
                _ => "SmeltUnknown::Null | SmeltUnknown::Undefined",
            }
        };
        let text = if lhs_is_none && rhs_is_none {
            // Two bare absent values are loosely equal, and strictly equal
            // when they are the same absent value.
            let equal = !strict_nullish || lhs_absence == rhs_absence;
            self.after_stray_reads(&[lhs, rhs], RustExpr::path(equal.to_string()))?
        } else if lhs_is_none && self.is_never_absent(rhs_ty)
            || rhs_is_none && self.is_never_absent(lhs_ty)
        {
            self.after_stray_reads(&[lhs, rhs], RustExpr::path("false"))?
        } else if lhs_is_erased && rhs_is_none {
            RustExpr::atom(format!(
                "matches!({}, {})",
                self.erased_nullish_scrutinee(lhs)?.delimited(),
                nullish_pattern(rhs_absence)
            ))
        } else if rhs_is_erased && lhs_is_none {
            RustExpr::atom(format!(
                "matches!({}, {})",
                self.erased_nullish_scrutinee(rhs)?.delimited(),
                nullish_pattern(lhs_absence)
            ))
        } else if let Some(hole_test) =
            self.number_hole_nullish_expr(lhs, rhs, lhs_is_none, strict_nullish)?
        {
            hole_test
        } else if lhs_is_none || rhs_is_none {
            RustExpr::path("false")
        } else if js_strict && let Some(arm_test) = self.union_primitive_equality(lhs, rhs)? {
            arm_test
        } else if lhs_is_erased || rhs_is_erased {
            self.erased_equality_text(op, lhs, rhs)?
        } else {
            return Ok(None);
        };
        Ok(Some(if is_negated_equality(op) {
            RustExpr::loose(format!("!({text})", text = text.delimited()))
        } else {
            text
        }))
    }

    /// The equality of `op` between two erased operands, before its negation.
    pub(super) fn erased_equality_text(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        // Both sides are compared through `SmeltUnknown`'s JS-equality impls,
        // so both operands must be genuine `SmeltUnknown` values. `erase()` is
        // idempotent for operands whose Rust representation is already
        // `SmeltUnknown` (`Type::Unknown`, generic type params, erased class
        // types, non-concrete unions), but a CONCRETE union renders as a
        // tagged enum (`SmeltUnionN`) and must be projected via
        // `into_smelt_unknown()` before `same_js_key`/`js_strict_eq`/`==`
        // resolve. Routing both sides through `erase()` handles that case
        // without special-casing the union arm.
        let lhs_text = self.erase(lhs)?;
        // `js_strict_eq`/`same_js_key` take `&SmeltUnknown` and only read it,
        // so an already-erased right-hand side is BORROWED rather than cloned
        // and then borrowed. `erase` on such an operand is the ordinary value
        // read, which appends a `.clone()`; for a string-valued unknown that
        // clone was a refcount bump the comparison never kept.
        let rhs_reference_text = if matches!(
            self.mir.types.get(self.operand_ty(rhs)?),
            Some(Type::Unknown)
        ) {
            format!("&{}", self.operand_borrow_expr(rhs)?.tight())
        } else {
            format!("&{}", self.erase(rhs)?.tight())
        };
        let rhs_text = self.erase(rhs)?;
        Ok(
            if matches!(
                op,
                smelt_hir::BinOp::JsStrictEq | smelt_hir::BinOp::JsStrictNotEq
            ) {
                // JavaScript `===`/`!==` on erased values: reference identity for
                // objects/arrays/functions, value for primitives, NaN-unequal.
                lhs_text.postfix(self.carrier_format(
                    self.carrier()?,
                    format_args!(".js_strict_eq({rhs_reference_text})"),
                ))
            } else if matches!(
                op,
                smelt_hir::BinOp::StrictEq | smelt_hir::BinOp::StrictNotEq
            ) {
                // `Object.is` (SameValue): `NaN` equals `NaN` and `0` differs
                // from `-0`, references compare by identity. SameValueZero
                // (`same_js_key`) would answer `true` for `Object.is(0, -0)`.
                RustExpr::atom(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "smelt_js_same_value(&{lhs}, {rhs_reference_text})",
                        lhs = lhs_text.tight()
                    ),
                ))
            } else {
                // Loose/structural `==`/`!=` on erased values: SmeltUnknown's
                // structural `Eq` (deep), which the `toEqual`/`toStrictEqual`
                // matchers and `isDeepEqual` depend on.
                RustExpr::loose(format!(
                    "{lhs_text} == {rhs_text}",
                    lhs_text = lhs_text.as_binary_operand(),
                    rhs_text = rhs_text.as_binary_operand()
                ))
            },
        )
    }

    /// Emits equality and inequality for optional operands.
    fn optional_equality_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
        lhs_inner: Option<TypeId>,
        rhs_inner: Option<TypeId>,
    ) -> Result<Option<RustExpr>, EmitError> {
        let negate = is_negated_equality(op);
        let strict = matches!(
            op,
            smelt_hir::BinOp::StrictEq | smelt_hir::BinOp::StrictNotEq
        );
        let js_strict = matches!(
            op,
            smelt_hir::BinOp::JsStrictEq | smelt_hir::BinOp::JsStrictNotEq
        );
        let strict_nullish = strict || js_strict;
        // `Optional` of a reference type keeps JavaScript identity semantics on
        // the present values while absence stays comparable: two absent values
        // are the same (`undefined === undefined`), and present-vs-absent never
        // is. Applies to every identity-bearing container, not just the
        // string-keyed record this arm originally covered.
        if strict
            && let (Some(left_inner), Some(right_inner)) = (lhs_inner, rhs_inner)
            && let (Some(left_identity), Some(right_identity)) = (
                self.identity_against(&RustExpr::path("left"), left_inner, right_inner),
                self.identity_against(&RustExpr::path("right"), right_inner, left_inner),
            )
        {
            let text = RustExpr::atom(format!(
                "match ({}.as_ref(), {}.as_ref()) {{ (Some(left), Some(right)) => {left_identity} == {right_identity}, (None, None) => true, _ => false }}",
                self.operand_expr(lhs)?.tight(),
                self.operand_expr(rhs)?.tight(),
                left_identity = left_identity.delimited(),
                right_identity = right_identity.as_binary_operand()
            ));
            return Ok(Some(if negate {
                RustExpr::loose(format!("!({text})", text = text.delimited()))
            } else {
                text
            }));
        }
        // Exactly one side is optional and both hold reference values: an absent
        // optional is `undefined`, which is never the same reference as a
        // present object, so only the present case compares identities.
        if strict
            && let Some(pair) = match (lhs_inner, rhs_inner) {
                (Some(inner), None) => Some((lhs, inner, rhs)),
                (None, Some(inner)) => Some((rhs, inner, lhs)),
                _ => None,
            }
        {
            let (option_operand, inner, bare_operand) = pair;
            let bare_ty = self.operand_ty(bare_operand)?;
            if let (Some(inner_identity), Some(bare_identity)) = (
                self.identity_against(&RustExpr::path("smelt_value"), inner, bare_ty),
                self.identity_against(&self.operand_expr(bare_operand)?, bare_ty, inner),
            ) {
                let text = {
                    let receiver = self.operand_expr(option_operand)?;
                    receiver.postfix(format!(
                        ".as_ref().is_some_and(|smelt_value| {inner_identity} == {bare_identity})",
                        inner_identity = inner_identity.as_binary_operand(),
                        bare_identity = bare_identity.as_binary_operand()
                    ))
                };
                return Ok(Some(if negate {
                    RustExpr::loose(format!("!({text})", text = text.delimited()))
                } else {
                    text
                }));
            }
        }
        // No Rust equality is known of a type parameter: an optional one compares
        // by its value, as the bare one does.
        let sides = [self.operand_ty(lhs)?, self.operand_ty(rhs)?];
        let on_type_param = !sides.iter().any(|ty| self.is_bare_absent(*ty))
            && sides.iter().any(|ty| {
                matches!(
                    self.mir.types.get(self.flatten_optional_inner(*ty)),
                    Some(Type::TypeParam { .. })
                )
            });
        let text = if on_type_param {
            self.erased_equality_text(op, lhs, rhs)?
        } else if let Some(inner) = lhs_inner
            && self.is_bare_absent(self.operand_ty(rhs)?)
        {
            // Every presence test below only inspects the optional.
            let lhs_text = self.operand_borrow_expr(lhs)?;
            if let Some(text) =
                self.null_or_undefined_equality_expr(&lhs_text, inner, rhs, strict_nullish)
            {
                text
            } else if let Some(text) =
                self.absence_equality_expr(&lhs_text, self.operand_ty(lhs)?, rhs, strict_nullish)
            {
                text
            } else if self.optional_inner_preserves_erased_singletons(inner) {
                self.optional_erased_singleton_equality_expr(&lhs_text, rhs, strict_nullish, inner)?
            } else {
                lhs_text.postfix(".is_none()")
            }
        } else if let Some(inner) = rhs_inner
            && self.is_bare_absent(self.operand_ty(lhs)?)
        {
            let rhs_text = self.operand_borrow_expr(rhs)?;
            if let Some(text) =
                self.null_or_undefined_equality_expr(&rhs_text, inner, lhs, strict_nullish)
            {
                text
            } else if let Some(text) =
                self.absence_equality_expr(&rhs_text, self.operand_ty(rhs)?, lhs, strict_nullish)
            {
                text
            } else if self.optional_inner_preserves_erased_singletons(inner) {
                self.optional_erased_singleton_equality_expr(&rhs_text, lhs, strict_nullish, inner)?
            } else {
                rhs_text.postfix(".is_none()")
            }
        } else if !strict_nullish
            && let Some(text) = self.present_leaf_equality_expr(lhs, rhs, lhs_inner)?
        {
            text
        } else if !strict_nullish
            && let Some(text) = self.present_leaf_equality_expr(rhs, lhs, rhs_inner)?
        {
            text
        } else if let Some(inner) = lhs_inner
            && rhs_inner.is_none()
        {
            RustExpr::loose(format!(
                "{} == Some({})",
                self.operand_value_place_expr(lhs)?.as_binary_operand(),
                self.value_at_type(rhs, inner)?.delimited()
            ))
        } else if let Some(inner) = rhs_inner
            && lhs_inner.is_none()
        {
            RustExpr::loose(format!(
                "Some({}) == {}",
                self.value_at_type(lhs, inner)?.delimited(),
                self.operand_value_place_expr(rhs)?.as_binary_operand()
            ))
        } else {
            return Ok(None);
        };
        Ok(Some(if negate {
            RustExpr::loose(format!("!({text})", text = text.delimited()))
        } else {
            text
        }))
    }

    /// Structural equality of `optional`, an `Option` of `inner`, and `present`,
    /// a value of `inner`: the present case compares leaf by leaf, by the rule
    /// two values of `inner` follow (`expect(maybe).toEqual([NaN])`).
    ///
    /// `===` is not structural: it compares two objects by identity, and `NaN`
    /// is not itself, so the caller asks only for the deep operators.
    ///
    /// `None` for operands of other types, and for a type Rust's own `==`
    /// compares as JavaScript does.
    fn present_leaf_equality_expr(
        &self,
        optional: &Operand,
        present: &Operand,
        inner: Option<TypeId>,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(leaf) = inner.filter(|held| self.has_js_equality_leaf(*held)) else {
            return Ok(None);
        };
        if self.operand_ty(present)? != leaf {
            return Ok(None);
        }
        let equal = self.structural_leaf_equality_expr(
            &RustExpr::path("smelt_present"),
            &self.operand_expr(present)?,
            leaf,
        )?;
        Ok(Some(self.operand_expr(optional)?.postfix(format!(
            ".as_ref().is_some_and(|smelt_present| {})",
            equal.delimited()
        ))))
    }

    /// Equality between a `null | undefined` value (`Option<()>`: present is
    /// `null`, absent is `undefined`) and a `null` or `undefined` constant.
    ///
    /// `===` tells the two apart (`x === null` is the present case), while `==`
    /// holds for both. `None` when `inner` is not the unit or the other side is
    /// not a nullish constant, which keeps the ordinary presence rule.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only a `null` or `undefined` constant is a nullish singleton"
    )]
    fn null_or_undefined_equality_expr(
        &self,
        option_text: &RustExpr,
        inner: TypeId,
        singleton: &Operand,
        strict_nullish: bool,
    ) -> Option<RustExpr> {
        if !self.is_bare_absent(inner) {
            return None;
        }
        let is_null = match singleton {
            Operand::Const(Constant::None) => true,
            Operand::Const(Constant::Undefined) => false,
            _ => return None,
        };
        Some(match (strict_nullish, is_null) {
            (false, _) => RustExpr::path("true"),
            (true, true) => option_text.postfix(".is_some()"),
            (true, false) => option_text.postfix(".is_none()"),
        })
    }

    /// Whether `ty` is a union stored in an enum none of whose arms has a value
    /// for `null` or `undefined`. A number has one (the hole), and so may a type
    /// parameter: those are asked at run time.
    fn is_never_absent(&self, ty: TypeId) -> bool {
        self.concrete_union_members(ty).is_some_and(|arms| {
            arms.iter().all(|arm| {
                !matches!(self.mir.types.get(*arm), Some(Type::Float))
                    && self.static_tag_check(*arm, smelt_hir::UnknownKind::Undefined) == Some(false)
                    && self.static_tag_check(*arm, smelt_hir::UnknownKind::Null) == Some(false)
            })
        })
    }

    /// Equality between a TypeScript `number` and `undefined` (or, loosely,
    /// `null`): whether the number is the hole (`smelt_number_hole`).
    ///
    /// The number carrier spells `undefined` as the hole, the value an empty
    /// or out-of-range `number[]` slot reads as (also through a generic `T`
    /// instantiated at `number`). So `xs[9] === undefined` and `n == null` on
    /// such a read are `true` as in Node, where folding to `false` answered as
    /// if the slot held a number. `=== null` stays `false`: the hole is never
    /// `null`, and a strict comparison only tests the hole against the
    /// `undefined` literal itself. `None` when neither side is that shape.
    fn number_hole_nullish_expr(
        &self,
        lhs: &Operand,
        rhs: &Operand,
        lhs_is_none: bool,
        strict_nullish: bool,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.indexes_utf16() {
            return Ok(None);
        }
        let (number, nullish) = if lhs_is_none { (rhs, lhs) } else { (lhs, rhs) };
        if !matches!(
            self.mir.types.get(self.operand_ty(number)?),
            Some(Type::Float)
        ) || self
            .mir
            .types
            .get(self.operand_ty(nullish)?)
            .is_none_or(|ty| !ty.is_bare_absent())
        {
            return Ok(None);
        }
        if strict_nullish && !matches!(nullish, Operand::Const(Constant::Undefined)) {
            return Ok(None);
        }
        Ok(Some(RustExpr::atom(format!(
            "smelt_is_number_hole({})",
            self.operand_expr(number)?.delimited()
        ))))
    }

    /// Equality between a typed optional and a `null` or `undefined` literal,
    /// answered by which absences the optional's type admits.
    ///
    /// An optional of one absence holds only that one: `x === null` on a
    /// `T | null` is `x.is_none()`, and `x === undefined` on it is `false`
    /// (`==` holds for either). The `undefined` tag does not rule `null`
    /// out (see the match below). One that admits both is
    /// `Option<Option<T>>`, `undefined` outside: `=== undefined` is
    /// `x.is_none()`, `=== null` is `Some(None)`, and `==` is either.
    ///
    /// `None` (the caller's presence rule applies) when the other side is
    /// not a nullish literal, when the payload is the `null | undefined`
    /// unit, or when the payload is erased and may hold a nullish tag itself.
    fn absence_equality_expr(
        &self,
        option_text: &RustExpr,
        optional_ty: TypeId,
        singleton: &Operand,
        strict_nullish: bool,
    ) -> Option<RustExpr> {
        let literal = match singleton {
            Operand::Const(Constant::None) => smelt_hir::Absence::Null,
            Operand::Const(Constant::Undefined) => smelt_hir::Absence::Undefined,
            Operand::Const(_) | Operand::Copy(_) | Operand::Move(_) => return None,
        };
        let (base, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.mir.types, optional_ty);
        if self.is_bare_absent(base) {
            return None;
        }
        // A payload on the erased carrier can hold a nullish tag of its own.
        // A real Rust generic (`Option<V>` in `impl<V> Slot<V>`) cannot be
        // matched against tags, and its `None` is the absent value.
        if self.optional_inner_preserves_erased_singletons(base)
            && self.renders_erased(base).unwrap_or(true)
        {
            self.context.note_carrier_use();
            // `T | null | undefined` over an erased payload: each layer's
            // `None` is its own absence, and a present payload may carry
            // either tag.
            if undefined && null {
                let pattern = match (strict_nullish, literal) {
                    (false, _) => {
                        "None | Some(None) | Some(Some(SmeltUnknown::Null | SmeltUnknown::Undefined))"
                    }
                    (true, smelt_hir::Absence::Null) => {
                        "Some(None) | Some(Some(SmeltUnknown::Null))"
                    }
                    (true, smelt_hir::Absence::Undefined) => {
                        "None | Some(Some(SmeltUnknown::Undefined))"
                    }
                };
                return Some(RustExpr::atom(format!(
                    "matches!({}.as_ref().map(Option::as_ref), {pattern})",
                    option_text.delimited()
                )));
            }
            // `T | undefined` keeps the long-standing erased rule.
            if undefined || !null {
                return None;
            }
            // `T | null` over an erased payload: `None` is `null`, and a
            // present payload may be either tag.
            self.context.note_carrier_use();
            let pattern = match (strict_nullish, literal) {
                (false, _) => "SmeltUnknown::Null | SmeltUnknown::Undefined",
                (true, smelt_hir::Absence::Null) => "SmeltUnknown::Null",
                (true, smelt_hir::Absence::Undefined) => "SmeltUnknown::Undefined",
            };
            let combinator = if !strict_nullish || literal == smelt_hir::Absence::Null {
                "map_or(true, "
            } else {
                "is_some_and("
            };
            return Some(option_text.postfix(format!(
                ".as_ref().{combinator}|smelt_value| matches!(smelt_value, {pattern}))"
            )));
        }
        Some(match (undefined, null) {
            (true, true) if !strict_nullish => {
                option_text.postfix(".as_ref().map_or(true, Option::is_none)")
            }
            (true, true) if literal == smelt_hir::Absence::Undefined => {
                option_text.postfix(".is_none()")
            }
            (true, true) => {
                RustExpr::atom(format!("matches!({}, Some(None))", option_text.delimited()))
            }
            // `=== undefined` on a `T | null` is `false`: a `null` tag comes
            // only from a source type that spells `null`. The reverse is not
            // decided: `undefined` is also the tag of every optional the
            // source did not spell (a parameter widened for a presence test,
            // a value converted in from `unknown`), which may hold `null`, so
            // `=== null` on it keeps the presence test.
            _ if strict_nullish
                && self.optional_absence(optional_ty) == smelt_hir::Absence::Null
                && literal == smelt_hir::Absence::Undefined =>
            {
                RustExpr::path("false")
            }
            _ => option_text.postfix(".is_none()"),
        })
    }

    /// Emits equality between `Option<SmeltUnknown>`-like storage and a JS
    /// nullish singleton.
    fn optional_erased_singleton_equality_expr(
        &self,
        option_text: &RustExpr,
        singleton: &Operand,
        strict_nullish: bool,
        inner: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // A CONCRETE payload can never hold a nullish tag, so the comparison is
        // presence and nothing else: `res.body === null` on an
        // `Option<SmeltBody>` is `res.body.is_none()`. Matching `SmeltUnknown`
        // patterns against such a payload does not even type-check, which is
        // what a body handle (`StdlibClass::ReadableStream`) hit first.
        if self.static_tag_check(inner, smelt_hir::UnknownKind::Null) == Some(false)
            && self.static_tag_check(inner, smelt_hir::UnknownKind::Undefined) == Some(false)
        {
            return Ok(option_text.postfix(".is_none()"));
        }
        self.context.note_carrier_use();
        let pattern = if strict_nullish {
            if matches!(singleton, Operand::Const(Constant::Undefined)) {
                "SmeltUnknown::Undefined"
            } else {
                "SmeltUnknown::Null"
            }
        } else {
            "SmeltUnknown::Null | SmeltUnknown::Undefined"
        };
        // A concrete-union `Option` payload stores a tagged enum; project each
        // present value to `SmeltUnknown` before the nullish tag match. A present
        // union value never holds `null`/`undefined` (those are the `None`), so
        // this preserves the exact loose/strict comparison semantics.
        let scrutinee = if self.concrete_union_members(inner).is_some() {
            "smelt_value.clone().into_smelt_unknown()"
        } else {
            "smelt_value"
        };
        let missing_matches =
            !strict_nullish || matches!(singleton, Operand::Const(Constant::Undefined));
        if missing_matches {
            Ok(option_text.postfix(format!(
                ".as_ref().map_or(true, |smelt_value| matches!({scrutinee}, {pattern}))"
            )))
        } else {
            Ok(option_text.postfix(format!(
                ".as_ref().is_some_and(|smelt_value| matches!({scrutinee}, {pattern}))"
            )))
        }
    }

    /// Emits a JS relational comparison (`<`, `<=`, `>`, `>=`) where at least one
    /// bare (non-optional) operand is erased for relational purposes — an
    /// `unknown`, a concrete/erased union (e.g. `string | number`), a type param,
    /// or an erased class — and neither operand is statically a `String`.
    ///
    /// JavaScript's relational algorithm runs `ToNumber` on both operands unless
    /// *both* are strings (the lexical case, left to other arms). A comparison of
    /// a number against a `string | number` union therefore coerces the union side
    /// with `ToNumber` and compares as `f64`; a non-numeric value becomes `NaN`, so
    /// every comparison against it is `false`, which `f64`'s own `NaN` ordering
    /// already yields. Without this arm such a comparison reaches a raw
    /// `f64 {op} SmeltUnion…` which does not type-check (E0277).
    ///
    /// This mirrors the erased-relational coercion in `optional_binary_expr`, but
    /// for operands whose erased value is held directly rather than behind an
    /// `Option`. It only fires when every side is either numeric or erased, so the
    /// coercion to `f64` is always well-defined.
    pub(super) fn bare_erased_relational_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !matches!(
            op,
            smelt_hir::BinOp::Lt
                | smelt_hir::BinOp::Lte
                | smelt_hir::BinOp::Gt
                | smelt_hir::BinOp::Gte
        ) {
            return Ok(None);
        }
        let lhs_ty = self.operand_ty(lhs)?;
        let rhs_ty = self.operand_ty(rhs)?;
        // Beside a string, an erased value compares as text when it is one and
        // as a number otherwise, which only the running program can tell.
        let types = &self.mir.types;
        let is_js_string = |ty| types.get(ty) == Some(&Type::String);
        let is_erased = |ty| {
            let held = self.optional_inner_ty(ty).unwrap_or(ty);
            self.has_dynamic_shape(held)
        };
        let beside_string = (is_js_string(lhs_ty) && is_erased(rhs_ty))
            || (is_js_string(rhs_ty) && is_erased(lhs_ty));
        if beside_string {
            return self.erased_ordering_expr(op, lhs, rhs).map(Some);
        }
        // Optional operands are handled earlier by `optional_binary_expr`; any
        // other statically `String` side is handled by the lexical / mixed arms.
        if self.optional_inner_ty(lhs_ty).is_some() || self.optional_inner_ty(rhs_ty).is_some() {
            return Ok(None);
        }
        if matches!(self.mir.types.get(lhs_ty), Some(Type::String | Type::PyStr))
            || matches!(self.mir.types.get(rhs_ty), Some(Type::String | Type::PyStr))
        {
            return Ok(None);
        }
        let lhs_erased = self.has_dynamic_shape(lhs_ty);
        let rhs_erased = self.has_dynamic_shape(rhs_ty);
        if !lhs_erased && !rhs_erased {
            return Ok(None);
        }
        // A `bigint` side compares by mathematical value, never through
        // `f64` (`2n ** 64n < x` must not round): the runtime relational
        // helper does that for an erased pair, so the bigint side crosses
        // into the carrier for the comparison only. The other operand is
        // already erased, so no typed value loses its type here.
        let lhs_bigint = matches!(self.mir.types.get(lhs_ty), Some(Type::BigInt));
        let rhs_bigint = matches!(self.mir.types.get(rhs_ty), Some(Type::BigInt));
        // Every side must be numeric, a bigint or erased so the coercion is
        // well-defined; anything else falls through to the remaining arms.
        if !(lhs_erased || lhs_bigint || self.is_numeric_type(lhs_ty))
            || !(rhs_erased || rhs_bigint || self.is_numeric_type(rhs_ty))
        {
            return Ok(None);
        }
        // When BOTH operands are erased, either could hold a string at runtime.
        // JavaScript's relational algorithm compares two strings *lexically*, so
        // blind `ToNumber` coercion (`NaN` for non-numeric text) would make every
        // string comparison `false` and break generic string-keyed sorts / binary
        // searches (remeda's `sortedIndex`, `firstBy`, `sortBy`, …). Route these
        // through the runtime abstract-relational helper, which stays lexical for
        // two strings and falls back to `ToNumber` for every other pairing.
        if (lhs_erased && rhs_erased) || lhs_bigint || rhs_bigint {
            return self.erased_ordering_expr(op, lhs, rhs).map(Some);
        }
        // Exactly one side is erased and the other is statically numeric: JS keeps
        // this on the `ToNumber` path (only the both-strings case is lexical), so
        // coerce both operands to `f64` and compare directly.
        let lhs_text = self.number_operand_expr(lhs)?;
        let rhs_text = self.number_operand_expr(rhs)?;
        Ok(Some(RustExpr::loose(format!(
            "({lhs_text}) {} ({rhs_text})",
            smelt_hir::bin_op_text(op),
            lhs_text = lhs_text.delimited(),
            rhs_text = rhs_text.delimited()
        ))))
    }

    /// The relational operator `op` on two erased operands, by the runtime's
    /// abstract relational comparison.
    fn erased_ordering_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let lhs_text = self.converted_operand_expr(lhs)?;
        let rhs_text = self.converted_operand_expr(rhs)?;
        // The callers admit only the four relational operators, so the `Gte`
        // wildcard is the only remaining case.
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "sub-dispatch: the callers admit only the four relational operators"
        )]
        let ordering_pattern = match op {
            smelt_hir::BinOp::Lt => "::std::cmp::Ordering::Less",
            smelt_hir::BinOp::Lte => "::std::cmp::Ordering::Less | ::std::cmp::Ordering::Equal",
            smelt_hir::BinOp::Gt => "::std::cmp::Ordering::Greater",
            _ => "::std::cmp::Ordering::Greater | ::std::cmp::Ordering::Equal",
        };
        Ok(RustExpr::atom(format!(
            "matches!(smelt_unknown_js_relational_ordering(&({lhs_text}), &({rhs_text})), Some({ordering_pattern}))",
            lhs_text = lhs_text.delimited(),
            rhs_text = rhs_text.delimited()
        )))
    }

    /// Emits an equality or relational comparison between two statically numeric
    /// operands, coercing both to a shared scalar type (`i64`/`f64`) first so Rust
    /// does not reject a mixed `i64`-vs-`f64` comparison.
    ///
    /// HIR preserves TypeScript numeric intent even when one side has been
    /// inferred as `number` and the other as an integer-like literal. Rust does
    /// not compare `i64` and `f64` directly, so this keeps generated assertions
    /// and branch predicates type-directed instead of relying on literal shape.
    pub(super) fn numeric_comparison_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !matches!(
            op,
            smelt_hir::BinOp::Eq
                | smelt_hir::BinOp::NotEq
                | smelt_hir::BinOp::JsStrictEq
                | smelt_hir::BinOp::JsStrictNotEq
                | smelt_hir::BinOp::Lt
                | smelt_hir::BinOp::Lte
                | smelt_hir::BinOp::Gt
                | smelt_hir::BinOp::Gte
        ) {
            return Ok(None);
        }
        let lhs_ty = self.operand_ty(lhs)?;
        let rhs_ty = self.operand_ty(rhs)?;
        if !self.is_numeric_type(lhs_ty) || !self.is_numeric_type(rhs_ty) {
            return Ok(None);
        }
        let lhs_text = self.operand_expr(lhs)?;
        let rhs_text = self.operand_expr(rhs)?;
        let common_ty = self.common_numeric_type(lhs_ty, rhs_ty, dest_ty)?;
        Ok(Some(RustExpr::loose(format!(
            "{} {} {}",
            self.rendered_at_type(&lhs_text, lhs_ty, common_ty, &self.render_scope())?
                .delimited(),
            smelt_hir::bin_op_text(op),
            self.rendered_at_type(&rhs_text, rhs_ty, common_ty, &self.render_scope())?
                .delimited()
        ))))
    }

    /// Emits a JS relational comparison (`<`, `<=`, `>`, `>=`) where exactly one
    /// operand is statically a `String` and the other is numeric.
    ///
    /// JavaScript's relational algorithm runs `ToNumber` on both operands unless
    /// *both* are strings (then it compares lexically). A `String`-vs-number
    /// comparison therefore coerces the string side with `ToNumber`: numeric
    /// strings parse to their value and non-numeric strings become `NaN`, so
    /// every comparison against them is `false` — matching JS. Without this arm
    /// the operands reach a raw `String {op} f64` which does not type-check
    /// (E0308). String-vs-string lexical comparison is left untouched (handled by
    /// the default path), and cases where a side is optional are handled earlier
    /// by `optional_binary_expr`.
    pub(super) fn mixed_string_number_relational_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !matches!(
            op,
            smelt_hir::BinOp::Lt
                | smelt_hir::BinOp::Lte
                | smelt_hir::BinOp::Gt
                | smelt_hir::BinOp::Gte
        ) {
            return Ok(None);
        }
        let lhs_ty = self.operand_ty(lhs)?;
        let rhs_ty = self.operand_ty(rhs)?;
        let lhs_is_string = matches!(self.mir.types.get(lhs_ty), Some(Type::String | Type::PyStr));
        let rhs_is_string = matches!(self.mir.types.get(rhs_ty), Some(Type::String | Type::PyStr));
        // Only a genuine string-vs-number mix; string-vs-string stays lexical and
        // number-vs-number is handled by `numeric_comparison_expr`.
        if lhs_is_string == rhs_is_string {
            return Ok(None);
        }
        let numeric_side_ty = if lhs_is_string { rhs_ty } else { lhs_ty };
        if !self.is_numeric_type(numeric_side_ty) {
            return Ok(None);
        }
        // `ToNumber` a string operand through the shared `StringToNumber`
        // helper, the same rule the `SmeltUnknown` paths apply.
        let js_text = self
            .mir
            .types
            .get(if lhs_is_string { lhs_ty } else { rhs_ty })
            == Some(&Type::String);
        let float_ty = self.type_id(Type::Float)?;
        let lhs_text = if lhs_is_string {
            primitive_cast::string_to_number_call(&self.operand_expr(lhs)?, js_text)
        } else {
            self.value_at_type(lhs, float_ty)?
        };
        let rhs_text = if rhs_is_string {
            primitive_cast::string_to_number_call(&self.operand_expr(rhs)?, js_text)
        } else {
            self.value_at_type(rhs, float_ty)?
        };
        Ok(Some(RustExpr::loose(format!(
            "({lhs_text}) {} ({rhs_text})",
            smelt_hir::bin_op_text(op),
            lhs_text = lhs_text.delimited(),
            rhs_text = rhs_text.delimited()
        ))))
    }

    /// Emits equality for first-class callback values.
    ///
    /// Stored callbacks lower to `Rc<dyn Fn...>`, which has no
    /// structural equality. JavaScript compares function values by identity, so
    /// matching callback shapes can use `Rc::ptr_eq`; mismatched shapes are
    /// unequal and compile to a constant.
    ///
    /// Two containers of different types may still hold equal values (a list
    /// of records against a list of dictionaries), so those compare as the
    /// objects they are, where a function keeps its identity.
    pub(super) fn function_equality_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !is_equality_op(op) {
            return Ok(None);
        }
        let lhs_ty = self.operand_ty(lhs)?;
        let rhs_ty = self.operand_ty(rhs)?;
        let lhs_contains_function = type_holds_function(self.mir, lhs_ty, NominalStorage::Opaque);
        let rhs_contains_function = type_holds_function(self.mir, rhs_ty, NominalStorage::Opaque);
        if !lhs_contains_function && !rhs_contains_function {
            return Ok(None);
        }
        let equal_text = if let Some(by_key) = self.function_identity_key_equality(lhs, rhs)? {
            by_key
        } else if lhs_ty == rhs_ty && lhs_contains_function && rhs_contains_function {
            self.structural_leaf_equality_expr(
                &self.operand_expr(lhs)?,
                &self.operand_expr(rhs)?,
                lhs_ty,
            )?
        } else if type_holds_function(self.mir, lhs_ty, NominalStorage::Followed)
            && type_holds_function(self.mir, rhs_ty, NominalStorage::Followed)
            && !self.is_function_slot_type(lhs_ty)
            && !self.is_function_slot_type(rhs_ty)
            && !self.equality_shapes_are_definitely_incompatible(lhs_ty, rhs_ty)
        {
            RustExpr::loose(format!(
                "{} == {}",
                self.erase(lhs)?.as_binary_operand(),
                self.erase(rhs)?.as_binary_operand()
            ))
        } else {
            RustExpr::path("false")
        };
        Ok(Some(if is_negated_equality(op) {
            RustExpr::loose(format!(
                "!({equal_text})",
                equal_text = equal_text.delimited()
            ))
        } else {
            equal_text
        }))
    }

    /// Equality of two values of one type that holds records with callbacks
    /// (`[{ run: () => 1 }]`): such a record's struct has no `==` of its own,
    /// so the two compare as the objects they are, a callback by its identity.
    /// One compared field by field (`crate::deep_equality`) stays typed.
    fn callback_record_equality_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let ty = self.operand_ty(lhs)?;
        if !is_equality_op(op)
            || ty != self.operand_ty(rhs)?
            || !type_holds_function(self.mir, ty, NominalStorage::Followed)
            || self
                .context
                .deep_equality()
                .holds_trait_record(self.mir, ty, 0)
            || crate::derive_impls::type_supports_partial_eq(
                self.mir,
                self.context,
                ty,
                &mut Vec::new(),
            )
        {
            return Ok(None);
        }
        let equal_text = RustExpr::loose(format!(
            "{} == {}",
            self.erase(lhs)?.as_binary_operand(),
            self.erase(rhs)?.as_binary_operand()
        ));
        Ok(Some(if is_negated_equality(op) {
            RustExpr::loose(format!("!({})", equal_text.delimited()))
        } else {
            equal_text
        }))
    }

    /// Whether `ty` is a function, or an optional one.
    fn is_function_slot_type(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::Function(_)) => true,
            Some(Type::Optional(inner, _)) => self.is_function_slot_type(*inner),
            _ => false,
        }
    }

    /// Whether `operand` is held as a `SmeltErasedFunction` (an erased-rest
    /// callable, or a generic one the erased ABI renders so), whose identity
    /// key is its inner callback.
    fn renders_erased_function(&self, operand: &Operand) -> Result<bool, EmitError> {
        let ty = self.operand_ty(operand)?;
        Ok(matches!(
            self.mir.types.get(ty),
            Some(Type::Function(function)) if self.is_erased_unknown_rest_function(function)
        ) || (matches!(self.mir.types.get(ty), Some(Type::Function(_)))
            && self.rendered_type(ty)?.to_string() == "SmeltErasedFunction"))
    }

    /// `===` of two function operands by their identity keys, when either one
    /// is held in a form `Rc::ptr_eq` cannot take: a borrowed `&dyn Fn`
    /// parameter, or a `SmeltErasedFunction` (an erased-rest callable).
    /// `None` keeps the shared-`Rc` comparison for every other pair.
    ///
    /// A borrowed callback points at the callable allocation itself, so its
    /// address is the same key `smelt_callable_object_key` gives that
    /// allocation's `Rc`; an erased-rest callable is keyed by its inner
    /// callback. Keys then compare through the identity links when the erased
    /// runtime exists, so two representations of one function are equal.
    fn function_identity_key_equality(
        &self,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let special = |operand: &Operand| -> Result<bool, EmitError> {
            let is_borrowed = match operand.place() {
                Some(place) => self.is_function_parameter_place(place)?,
                None => false,
            };
            Ok(is_borrowed
                || self.renders_erased_function(operand)?
                || self.operand_is_at_slot_abi(operand)?)
        };
        let both_functions = [lhs, rhs].iter().all(|operand| {
            self.operand_ty(operand)
                .is_ok_and(|ty| matches!(self.mir.types.get(ty), Some(Type::Function(_))))
        });
        let with_runtime = self.context.demand().has(Need::FunctionIdentity);
        // Two function values of DIFFERENT static types can still be one
        // JavaScript function: an adapter between the two shares its
        // source's identity (`function_adapter`, `erased_rest_function_value`),
        // so with the identity registry they compare by identity rather than
        // folding to `false`.
        let distinct_types = self.operand_ty(lhs)? != self.operand_ty(rhs)?;
        if !both_functions || !(special(lhs)? || special(rhs)? || (with_runtime && distinct_types))
        {
            return Ok(None);
        }
        let (left, right) = (
            self.function_identity_key_text(lhs, FunctionKeyForm::Key)?,
            self.function_identity_key_text(rhs, FunctionKeyForm::Key)?,
        );
        Ok(Some(RustExpr::loose(if with_runtime {
            format!("smelt_function_identity_of({left}) == smelt_function_identity_of({right})")
        } else {
            format!("({left}) == ({right})")
        })))
    }

    /// `===` between a possibly-absent function (`Option<F>`: a record or map
    /// element that may be missing, `boxes.p`, `byName.get(k)`) and a function
    /// or another possibly-absent one.
    ///
    /// Rule: JavaScript compares functions by reference and `undefined` only
    /// equals `undefined`, so each side's identity key is read as an
    /// `Option<usize>` (`None` for an absent value) and the two options are
    /// compared: two present functions are equal when they are the same
    /// function (through adapters too, via the identity registry when the
    /// program has one), two absent values are equal, and a present one never
    /// equals an absent one. Requirement: `boxes.p === plain` answers as Node
    /// does wherever `box.f === plain` does for a declared field, and Python's
    /// `==` and `is`, which both compare functions by identity, answer as
    /// CPython does; no operand is erased to be compared. `None` when neither side is an optional function.
    fn optional_function_identity_equality(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !is_equality_op(op) {
            return Ok(None);
        }
        let negate = is_negated_equality(op);
        let (Some((_, left_optional)), Some((_, right_optional))) =
            (self.function_slot(lhs)?, self.function_slot(rhs)?)
        else {
            return Ok(None);
        };
        if !left_optional && !right_optional {
            return Ok(None);
        }
        let (left_key, right_key) = (
            self.optional_function_key(lhs)?,
            self.optional_function_key(rhs)?,
        );
        Ok(Some(RustExpr::loose(if negate {
            format!("{left_key} != {right_key}")
        } else {
            format!("{left_key} == {right_key}")
        })))
    }

    /// Whether a value of type `ty` may be `null` and may be `undefined`.
    fn holds_both_absences(&self, ty: TypeId) -> bool {
        let (_, undefined, null) = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        undefined && null
    }

    /// The function type `operand` holds and whether it may be absent, or
    /// `None` when it is neither a function nor an optional one.
    pub(super) fn function_slot(
        &self,
        operand: &Operand,
    ) -> Result<Option<(TypeId, bool)>, EmitError> {
        let ty = self.operand_ty(operand)?;
        let (present, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        Ok(
            matches!(self.mir.types.get(present), Some(Type::Function(_)))
                .then_some((present, undefined || null)),
        )
    }

    /// The identity key behind `reference`, a reference to a stored function
    /// value of type `function_ty`.
    pub(super) fn function_reference_key(
        &self,
        reference: &RustExpr,
        function_ty: TypeId,
    ) -> Result<String, EmitError> {
        let erased = self
            .rendered_type(function_ty)?
            .to_string()
            .starts_with("SmeltErasedFunction");
        Ok(if erased {
            format!(
                "::std::rc::Rc::as_ptr(&{reference}.callback) as *const () as usize",
                reference = reference.tight()
            )
        } else {
            format!(
                "::std::rc::Rc::as_ptr({reference}) as *const () as usize",
                reference = reference.delimited()
            )
        })
    }

    /// The identity key of a function slot as an `Option<usize>`, `None` for
    /// an absent value, resolved through the identity registry when the
    /// program has one.
    pub(super) fn optional_function_key(&self, operand: &Operand) -> Result<String, EmitError> {
        let key = match self.function_slot(operand)? {
            Some((function_ty, true)) => format!(
                "{text}{present}.map(|smelt_fn| {pointer})",
                text = self.operand_value_place_expr(operand)?.tight(),
                // `null` beside `undefined` is a second `Option`.
                present = if self.holds_both_absences(self.operand_ty(operand)?) {
                    ".as_ref().and_then(Option::as_ref)"
                } else {
                    ".as_ref()"
                },
                pointer = self.function_reference_key(&RustExpr::path("smelt_fn"), function_ty)?
            ),
            _ => format!(
                "Some({})",
                self.function_identity_key_text(operand, FunctionKeyForm::Key)?
            ),
        };
        Ok(if self.context.demand().has(Need::FunctionIdentity) {
            format!("{key}.map(smelt_function_identity_of)")
        } else {
            key
        })
    }

    /// The token a record built from the function `text`, of type `function_ty`,
    /// carries ([`FunctionKeyForm::Token`]).
    pub(super) fn function_reference_token(
        &self,
        text: &RustExpr,
        function_ty: TypeId,
    ) -> Result<String, EmitError> {
        let erased = self
            .rendered_type(function_ty)?
            .to_string()
            .starts_with("SmeltErasedFunction");
        Ok(format!(
            "{token}::of(&{text}{callback})",
            token = crate::function_identity::FUNCTION_TOKEN_TYPE,
            text = text.tight(),
            callback = if erased { ".callback" } else { "" }
        ))
    }

    /// The identity key of the function value `operand` (`usize`), or, for
    /// [`FunctionKeyForm::Token`], the `SmeltFunctionToken` a record built from
    /// it carries ([`crate::function_identity`]).
    ///
    /// A borrowed callback points at the callable allocation itself, so its
    /// address is the same key `smelt_callable_object_key` gives that
    /// allocation's `Rc`; an erased-rest callable is keyed by its inner
    /// callback; every other function value is its `Rc`.
    pub(super) fn function_identity_key_text(
        &self,
        operand: &Operand,
        form: FunctionKeyForm,
    ) -> Result<String, EmitError> {
        let text = self.operand_expr(operand)?;
        let is_borrowed = match operand.place() {
            Some(place) => self.is_function_parameter_place(place)?,
            None => false,
        };
        let erased_rest = self.renders_erased_function(operand)?;
        let token = crate::function_identity::FUNCTION_TOKEN_TYPE;
        Ok(match form {
            FunctionKeyForm::Key if is_borrowed => format!(
                "(({text}) as *const _ as *const () as usize)",
                text = text.delimited()
            ),
            FunctionKeyForm::Key if erased_rest => format!(
                "::std::rc::Rc::as_ptr(&{text}.callback) as *const () as usize",
                text = text.tight()
            ),
            FunctionKeyForm::Key => format!(
                "::std::rc::Rc::as_ptr(&{text}) as *const () as usize",
                text = text.tight()
            ),
            FunctionKeyForm::Token if is_borrowed => {
                format!("{token}::of_borrowed({text})", text = text.delimited())
            }
            FunctionKeyForm::Token if erased_rest => {
                format!("{token}::of(&{text}.callback)", text = text.tight())
            }
            FunctionKeyForm::Token => format!("{token}::of(&{text})", text = text.tight()),
        })
    }

    /// Emits structural equality for a value that NESTS floats, or that is or
    /// holds a live record.
    ///
    /// Requirement for records: `BinOp::Eq`/`NotEq` is deep equality (`===`
    /// is `JsStrictEq` and never reaches here), and a reference record's
    /// `PartialEq` is identity, so `SmeltList<Person> == SmeltList<Person>`
    /// asked whether the two lists hold the same objects.
    /// `expect(keyBy(people, ..)).toEqual({ mike: { .. } })` compared two
    /// dictionaries of distinct, equal records and failed. The record leaf
    /// compares own properties instead (`smelt_live_deep_eq`). Type
    /// preservation: both operands keep their types; no value is erased to be
    /// compared.
    ///
    /// A record that is not live (a generic reference record, a by-value
    /// struct holding a record) compares field with field through its
    /// generated `impl SmeltDeepEq` (`crate::deep_equality`, which also lists
    /// what still compares with its `PartialEq`).
    ///
    /// Rust's derived `PartialEq` compares an `f64` leaf with IEEE `==`, so
    /// `SmeltList<f64> == SmeltList<f64>` answers `false` for two lists that
    /// both hold `NaN` at the same index. JavaScript's deep-equality algorithms
    /// compare numeric leaves with `Object.is`, under which `NaN` equals `NaN`
    /// — the rule the scalar case already follows (see the test matchers'
    /// `test_numbers_need_same_value`). This applies it at every nested leaf.
    ///
    /// Returns `None` for anything without a nested float, and for operands of
    /// different types, which the heterogeneous path handles.
    pub(super) fn nested_float_equality_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !is_equality_op(op) {
            return Ok(None);
        }
        let lhs_ty = self.operand_ty(lhs)?;
        if lhs_ty != self.operand_ty(rhs)? || !self.has_js_equality_leaf(lhs_ty) {
            return Ok(None);
        }
        let equal_text = self.structural_leaf_equality_expr(
            &self.operand_expr(lhs)?,
            &self.operand_expr(rhs)?,
            lhs_ty,
        )?;
        Ok(Some(if is_negated_equality(op) {
            RustExpr::loose(format!(
                "!({equal_text})",
                equal_text = equal_text.delimited()
            ))
        } else {
            equal_text
        }))
    }

    /// Whether a value of `ty` holds a leaf that Rust's `PartialEq` compares
    /// otherwise than JavaScript's deep equality: a number (`NaN`), or a record
    /// compared by its own properties.
    fn has_js_equality_leaf(&self, ty: TypeId) -> bool {
        self.type_nests_float(ty)
            || self.type_holds_live_record(ty, 0)
            || self
                .context
                .deep_equality()
                .holds_trait_record(self.mir, ty, 0)
    }

    /// Returns whether `ty` holds a `Float` INSIDE a structure Smelt compares
    /// structurally (a list, tuple, string-keyed dict, or optional).
    ///
    /// A bare `Float` answers `false` on purpose: a top-level numeric `==`/`!=`
    /// is IEEE comparison in JavaScript too.
    fn type_nests_float(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::List(item) | Type::Optional(item, _)) => self.type_holds_float(*item),
            Some(Type::Tuple(items)) => items
                .clone()
                .iter()
                .any(|item| self.type_holds_float(*item)),
            Some(Type::Dict(key, value)) if self.mir.types.get(*key).is_some_and(Type::is_text) => {
                self.type_holds_float(*value)
            }
            _ => false,
        }
    }

    /// Returns whether `ty` is a live record or holds one inside a structure
    /// [`Self::structural_leaf_equality_expr`] walks (a list, tuple,
    /// string-keyed or property-keyed dict, or optional).
    fn type_holds_live_record(&self, ty: TypeId, depth: u8) -> bool {
        if depth > 16 {
            return false;
        }
        let deeper = depth.saturating_add(1);
        match self.mir.types.get(ty) {
            Some(Type::Class { .. }) => self.is_live_record_type(ty),
            Some(Type::List(item) | Type::Optional(item, _)) => {
                self.type_holds_live_record(*item, deeper)
            }
            Some(Type::Tuple(items)) => items
                .iter()
                .any(|item| self.type_holds_live_record(*item, deeper)),
            Some(Type::Dict(key, value))
                if self.mir.types.get(*key).is_some_and(Type::is_text)
                    || self.is_prop_key_record_key(*key) =>
            {
                self.type_holds_live_record(*value, deeper)
            }
            _ => false,
        }
    }

    /// Returns whether `ty` is a `Float` or nests one, i.e. whether the
    /// structural comparison of a value of this type reaches a float leaf.
    fn type_holds_float(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Float)) || self.type_nests_float(ty)
    }

    /// Emits structural equality recursively with JavaScript leaf rules.
    ///
    /// Two leaf kinds do not follow Rust's derived `PartialEq`:
    ///
    /// * a **function** leaf compares by identity, because JavaScript compares
    ///   function values by reference;
    /// * a **float** leaf compares with `Object.is`, so `NaN` equals `NaN`.
    ///   Rust's `f64: PartialEq` is IEEE `==`, under which `NaN != NaN`, which
    ///   made `expect([NaN, 1]).toEqual([NaN, 1])` fail with the right value on
    ///   both sides. JavaScript's deep-equality algorithms (`toEqual`,
    ///   `isDeepEqual`) all compare numeric leaves with `Object.is`. A BARE
    ///   float never reaches here: a top-level `a != b` on two numbers is
    ///   ordinary IEEE comparison in JavaScript too, and the test matchers
    ///   already route a scalar `toEqual(NaN)` through the SameValue path;
    /// * a **live record** leaf compares own properties through its views
    ///   (`smelt_live_deep_eq`): the handle's `PartialEq` is identity;
    /// * a **record with an `impl SmeltDeepEq`** leaf compares field with
    ///   field through it (`crate::deep_equality`).
    fn structural_leaf_equality_expr(
        &self,
        left: &RustExpr,
        right: &RustExpr,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        self.structural_leaf_equality_in(left, right, ty, Scope::Body)
    }

    /// [`Self::structural_leaf_equality_expr`] written in `scope`: a function
    /// body, or a record's own `impl SmeltDeepEq`
    /// (`emitter::deep_equality`), where the comparison continues the one it
    /// is part of and a field of the record's type parameter is compared
    /// through the parameter's bound.
    pub(in crate::emitter) fn structural_leaf_equality_in(
        &self,
        left: &RustExpr,
        right: &RustExpr,
        ty: TypeId,
        scope: Scope,
    ) -> Result<RustExpr, EmitError> {
        let (left_operand, right_operand) = (left.as_binary_operand(), right.as_binary_operand());
        let (left_receiver, right_receiver) = (
            left.parenthesized_if_needed(),
            right.parenthesized_if_needed(),
        );
        Ok(match self.mir.types.get(ty) {
            Some(Type::Function(_)) => self.function_ptr_eq_expr(left, right, ty)?,
            // `.clone()` copies the handle (an `Rc`), and reads through a
            // borrowed item of a container walk as well as an owned operand.
            Some(Type::Class { .. }) if self.is_live_record_type(ty) => RustExpr::atom(format!(
                "smelt_live_deep_eq({}, {})",
                left.cloned_value().delimited(),
                right.cloned_value().delimited()
            )),
            Some(Type::Class { .. })
                if self
                    .context
                    .deep_equality()
                    .compares_through_trait(self.mir, ty, scope) =>
            {
                Self::trait_deep_equality_expr(left, right, scope)
            }
            Some(Type::TypeParam { .. }) if scope == Scope::Impl => {
                Self::trait_deep_equality_expr(left, right, scope)
            }
            Some(Type::Float) => RustExpr::atom(format!(
                "({left_operand} == {right_operand} || ({left_receiver}.is_nan() && {right_receiver}.is_nan()))"
            )),
            Some(Type::Tuple(items)) => {
                let mut parts = Vec::with_capacity(items.len());
                for (index, item) in items.iter().enumerate() {
                    let part = self.structural_leaf_equality_in(
                        &RustExpr::tuple_field(left, index),
                        &RustExpr::tuple_field(right, index),
                        *item,
                        scope,
                    )?;
                    parts.push(part.as_binary_operand());
                }
                if parts.is_empty() {
                    RustExpr::path("true")
                } else {
                    RustExpr::loose(parts.join(" && "))
                }
            }
            Some(Type::List(item)) => {
                let item_equal = self.structural_leaf_equality_in(
                    &RustExpr::path("smelt_left_item"),
                    &RustExpr::path("smelt_right_item"),
                    *item,
                    scope,
                )?;
                // `.len()` is the list's own inherent method; `.iter()` reads
                // the shared buffer. Both are shared borrows, so comparing a
                // list against itself is fine.
                let left_read = list_read_expr(left);
                let right_read = list_read_expr(right);
                RustExpr::loose(format!(
                    "{left_receiver}.len() == {right_receiver}.len() && {}.iter().zip({}.iter()).all(|(smelt_left_item, smelt_right_item)| {item_equal})",
                    left_read.parenthesized_if_needed(),
                    right_read.parenthesized_if_needed(),
                    item_equal = item_equal.delimited(),
                ))
            }
            // A property-key record answers the same `len`/`iter`/`get`.
            Some(Type::Dict(key, value))
                if self.mir.types.get(*key).is_some_and(Type::is_text)
                    || self.is_prop_key_record_key(*key) =>
            {
                let value_equal = self.structural_leaf_equality_in(
                    &RustExpr::path("smelt_left_value"),
                    &RustExpr::path("smelt_right_value"),
                    *value,
                    scope,
                )?;
                RustExpr::loose(format!(
                    "{left_receiver}.len() == {right_receiver}.len() && {left_receiver}.iter().all(|(smelt_key, smelt_left_value)| {right_receiver}.get(&smelt_key).is_some_and(|smelt_right_value| {value_equal}))",
                    value_equal = value_equal.delimited()
                ))
            }
            Some(Type::Optional(inner, _)) => {
                let item_equal = self.structural_leaf_equality_in(
                    &RustExpr::path("smelt_left_value"),
                    &RustExpr::path("smelt_right_value"),
                    *inner,
                    scope,
                )?;
                RustExpr::atom(format!(
                    "match ({left_receiver}.as_ref(), {right_receiver}.as_ref()) {{ (Some(smelt_left_value), Some(smelt_right_value)) => {item_equal}, (None, None) => true, _ => false }}",
                    item_equal = item_equal.delimited()
                ))
            }
            _ => RustExpr::loose(format!("{left_operand} == {right_operand}")),
        })
    }

    /// Emits an identity comparison for two function values.
    ///
    /// Both operands share the same MIR `Type::Function`, but their emitted
    /// Rust types can differ: a value produced by a combinator such as
    /// `flow(...)` is already the erased `Rc<dyn Fn(...) -> _>` trait object,
    /// while a locally bound closure keeps its concrete `Rc<{closure}>` type.
    /// `Rc::ptr_eq` requires both references to have the identical `Rc<T>`, so
    /// each operand is first coerced to the common `Rc<dyn Fn(...)>` type
    /// (an unsizing coercion that preserves the shared allocation, keeping
    /// pointer identity intact). The clone is cheap and does not affect the
    /// `ptr_eq` result.
    fn function_ptr_eq_expr(
        &self,
        left: &RustExpr,
        right: &RustExpr,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let fn_ty = self.rendered_type(ty)?;
        // `smelt_same_function_identity` (which also answers through identity
        // links a callable gains crossing the erased ABI) lives in the
        // `SmeltUnknown` runtime. A program without that runtime has no erased
        // callables to link, so pointer identity of the shared `Rc` is the
        // whole answer.
        let compare = if self.context.demand().has(Need::FunctionIdentity) {
            RustExpr::path("smelt_same_function_identity")
        } else {
            RustExpr::loose("::std::rc::Rc::ptr_eq")
        };
        Ok(compare.postfix(format!(
            "(&{{ let smelt_lhs_fn: {fn_ty} = {}; smelt_lhs_fn }}, &{{ let smelt_rhs_fn: {fn_ty} = {}; smelt_rhs_fn }})",
            left.cloned_value().delimited(),
            right.cloned_value().delimited(),
        )))
    }

    /// Returns whether a MIR type is a JavaScript *reference* type — a value
    /// that `===` compares by object identity rather than by contents.
    ///
    /// This is the type-level half of the identity rule; whether the chosen Rust
    /// representation can actually *observe* that identity is a separate
    /// question answered by [`Self::reference_identity_expr`].
    pub(super) fn is_reference_type(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(
                Type::List(_)
                    | Type::Dict(_, _)
                    | Type::JsMap(_, _)
                    | Type::Set(_)
                    | Type::Tuple(_)
                    | Type::Class { .. }
                    | Type::Function(_)
                    | Type::Generator {
                        is_async: false,
                        ..
                    }
            )
        )
    }

    /// Returns the Rust expression reading a typed reference value's JavaScript
    /// object identity, or `None` when its Rust representation carries none.
    ///
    /// Reference identity is only available where the emitted container keeps a
    /// stable object id, and each such container is listed here so the rule
    /// stays keyed on the *representation* rather than on any library spelling:
    ///
    /// * `SmeltList` (`Type::List`) exposes `id()`.
    /// * `SmeltRecord` (a string-keyed `Type::Dict`, when the `SmeltUnknown`
    ///   prelude is emitted) and `SmeltJsMap` (an object-keyed `Type::Dict`, or
    ///   any source-spelled `Type::JsMap`) both carry an `id` field.
    /// * `SmeltJsSet` (a `Type::Set` whose element cannot key a Rust `HashSet`)
    ///   carries an `id` field.
    ///
    /// Every id comes from the one `smelt_next_object_id` counter, so ids from
    /// different containers are directly comparable. In each of those
    /// containers Rust `Clone` deliberately *shares* the id (codegen inserts
    /// `.clone()` freely, and a JS value copy would otherwise lose its
    /// identity), so an identity comparison survives codegen's own clones.
    ///
    /// A reference record's handle (`Rc<RefCell<Inner>>`) carries its identity
    /// as the cell address.
    ///
    /// The representations deliberately left without identity are the plain
    /// `HashMap`/`HashSet` dicts and sets, Rust tuples (`Type::Tuple`) and
    /// by-value class structs (`Type::Class`): none of them stores an object
    /// id today, so there is no identity to read and this returns `None` rather
    /// than inventing one. A class compared by `===` is lifted to the handle
    /// representation by `classify::reference_classes` for exactly that reason.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only class handles and the stdlib containers with an object id carry a JavaScript identity"
    )]
    pub(super) fn reference_identity_expr(&self, text: &RustExpr, ty: TypeId) -> Option<RustExpr> {
        match self.mir.types.get(ty)? {
            Type::List(_) => Some(text.postfix(".id()")),
            // A generator is its state machine, or the hand-written iterator
            // object it adapts: `SmeltGenerator::identity` answers that
            // object's cell address, the space a reference class's identity
            // below reads, so `obj[Symbol.iterator]() === obj` holds for an
            // iterator class that answers `this`.
            Type::Generator {
                is_async: false, ..
            } => Some(text.postfix(".identity()")),
            Type::Dict(key, _)
                if self.dict_uses_smelt_record(*key) || self.dict_uses_js_key_map(*key) =>
            {
                Some(text.postfix(".id"))
            }
            Type::JsMap(_, _) => Some(text.postfix(".id")),
            // Both set backings mint a stable object id, so `setA === setB`
            // compares identity as JavaScript does. Before `SmeltPrimSet` a
            // primitive set had no id and fell through to structural equality,
            // which answered `true` for two distinct sets of the same members.
            Type::Set(_) => Some(text.postfix(".id")),
            // The two prelude-backed builtin classes — `SmeltRegExp` (a source
            // `RegExp`) and `SmeltMatch` (a match result) — both mint an object
            // id on construction and share it through `Clone`, exactly like the
            // containers above, so their identity is observable. User-declared
            // classes still fall through: a value struct has no id at all.
            Type::Class { name, .. }
                if self.is_regexp_class_symbol(*name).unwrap_or(false)
                    || self.is_match_class_symbol(*name).unwrap_or(false) =>
            {
                Some(text.postfix(".id"))
            }
            // Every OTHER modeled class backed by a generated runtime type.
            // Each of those types mints an object id on construction and shares
            // it through `Clone` — that is what makes them JavaScript reference
            // values — so their identity is observable and `===` has to read
            // it. The registry answers which classes those are
            // (`erases_through_adapter`, the same question that decides whether
            // a class has an erasure adapter at all), so a class that gains a
            // runtime type is answered here without touching this function.
            //
            // Reached AFTER the `RegExp`/`SmeltMatch` arm above, which spells
            // its id as a public FIELD rather than an accessor; ordering is what
            // keeps the two spellings from needing a second predicate.
            //
            // Structural `PartialEq` stays for the loose and deep comparisons
            // (`toEqual`, `isDeepEqual`), which is why these types still derive
            // it: `expect(encoder.encode("a")).toEqual(new Uint8Array([97]))`
            // compares contents. `===` never does — before this arm,
            // `new Blob(["x"]) === new Blob(["x"])` answered `true` where every
            // JavaScript engine answers `false`, and so did `Headers`,
            // `FormData`, `Response`, `Request`, the byte view and the codecs.
            Type::Class { name, .. }
                if self
                    .stdlib_class_of_symbol(*name)
                    .ok()
                    .flatten()
                    .is_some_and(smelt_stdlib::StdlibClass::erases_through_adapter) =>
            {
                Some(text.postfix(".id()"))
            }
            // A reference record (`classify::reference_classes`) IS one shared
            // cell, so the cell's address is its JavaScript identity: every
            // handle on it — including one recovered from an erased view (see
            // `crate::reference_origin`) — reads the same address. Before this
            // arm `c === c` on a handle class answered the constant `false`.
            // The address shares no space with the object-id counter above,
            // but `tsc` rejects `===` between a class and an unrelated
            // container, so the two never meet in one comparison.
            // A widened handle may be a placeholder over a view
            // (`crate::class_widening`); its identity is the cell the view
            // roots at, which for a real cell is its own address.
            Type::Class { name, .. }
                if self.context.is_widened_class(*name)
                    || self.context.structural_views().retargets(*name) =>
            {
                Some(RustExpr::atom(format!(
                    "(({text}).smelt_identity() as usize)",
                    text = text.delimited()
                )))
            }
            Type::Class { name, .. } if self.context.is_reference_class(*name) => {
                Some(RustExpr::atom(format!(
                    "(::std::rc::Rc::as_ptr(&({text}).0) as *const () as usize)",
                    text = text.delimited()
                )))
            }
            _ => None,
        }
    }

    /// The identity of `text`, a `ty`, in the id space it shares with a value
    /// of type `other`.
    ///
    /// A reference record compared with a dictionary (one that may be its
    /// adopted view, `SmeltRecord::smelt_adopt_typed`) is read by its erased
    /// object id, which is the dictionary's space. An instance of a class that
    /// extends `Map` or `Set` compared with a container is read by the container
    /// it holds. Two records one of which may stand in for another object
    /// (`crate::stray_storage::records`) are read by the object they are; any
    /// other pair by [`Self::reference_identity_expr`].
    pub(super) fn identity_against(
        &self,
        text: &RustExpr,
        ty: TypeId,
        other: TypeId,
    ) -> Option<RustExpr> {
        let record = match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) if self.context.is_reference_class(*name) => Some(*name),
            _ => None,
        };
        let against_dictionary = matches!(self.mir.types.get(other), Some(Type::Dict(key, _)) if self.dict_uses_smelt_record(*key));
        if let Some(name) = record
            && against_dictionary
            && self.context.demand().has(Need::Unknown)
        {
            return Some(RustExpr::atom(
                crate::function_identity::reference_object_id(
                    self.context,
                    name,
                    &format!("({})", text.delimited()),
                ),
            ));
        }
        if record.is_some()
            && matches!(
                self.mir.types.get(other),
                Some(Type::JsMap(..) | Type::Set(_))
            )
            && let Ok(Some((contents, held))) = self.held_container(text, ty)
        {
            return self.reference_identity_expr(&contents, held);
        }
        if self.is_plain_record(ty)
            && self.is_plain_record(other)
            && (self.may_stand_in(ty) || self.may_stand_in(other))
        {
            return Some(RustExpr::atom(format!(
                "smelt_record_identity(&({}).0)",
                text.delimited()
            )));
        }
        self.reference_identity_expr(text, ty)
    }

    /// Whether `ty` is a reference record whose handle holds its object's own cell.
    fn is_plain_record(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Class { name, .. })
                if self.context.is_reference_class(*name)
                    && !self.context.is_widened_class(*name)
                    && !self.context.structural_views().retargets(*name)
        )
    }

    /// Whether an object of type `ty` may stand in for another one, or be stood in for.
    fn may_stand_in(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Class { name, .. }) if self.context.strays().stands_in(*name)
        )
    }

    /// Emits JavaScript SameValue checks for numeric and reference values.
    ///
    /// Reference-typed operands compare by JavaScript object identity, matching
    /// what the erased `SmeltUnknown` path (`js_strict_eq` / `same_js_key`) does
    /// for the same values: two distinct objects with identical contents are
    /// `!==`. Structural `PartialEq` stays reserved for the loose/deep
    /// comparisons (`toEqual`, `toStrictEqual`, `isDeepEqual`), which this
    /// function never handles — it only fires for `StrictEq`/`StrictNotEq`.
    ///
    /// When a reference operand's representation carries no observable identity
    /// (see [`Self::reference_identity_expr`]) the result is the constant `false`:
    /// two such values cannot be proven to be the same reference.
    pub(super) fn strict_identity_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        // Two operators reach here, and they are NOT the same operator.
        //
        // `StrictEq` is SameValue — `Object.is` — and `JsStrictEq` is the
        // source's `===`. They agree on reference values and disagree on
        // exactly two numbers: `Object.is(NaN, NaN)` is `true` where
        // `NaN === NaN` is `false`, and `Object.is(-0, 0)` is `false` where
        // `-0 === 0` is `true`. Numbers are the ONLY place they differ, so the
        // numeric arm below answers for SameValue only and every other arm
        // answers for both: functions and references compare by identity under
        // either operator. The reference arm is the one `===` was missing, and
        // why `===` between two concrete modeled-class values fell through to
        // structural `PartialEq`.
        let same_value = matches!(
            op,
            smelt_hir::BinOp::StrictEq | smelt_hir::BinOp::StrictNotEq
        );
        if !same_value
            && !matches!(
                op,
                smelt_hir::BinOp::JsStrictEq | smelt_hir::BinOp::JsStrictNotEq
            )
        {
            return Ok(None);
        }
        let negate = matches!(
            op,
            smelt_hir::BinOp::StrictNotEq | smelt_hir::BinOp::JsStrictNotEq
        );
        let lhs_ty = self.operand_ty(lhs)?;
        let rhs_ty = self.operand_ty(rhs)?;
        let equal_text = match (self.mir.types.get(lhs_ty), self.mir.types.get(rhs_ty)) {
            (Some(Type::Int | Type::Float), Some(Type::Int | Type::Float)) if same_value => {
                let lhs_text = self.float_operand_expr(lhs)?;
                let rhs_text = self.float_operand_expr(rhs)?;
                RustExpr::atom(format!(
                    "{{ let smelt_lhs: f64 = {lhs_text}; let smelt_rhs: f64 = {rhs_text}; (smelt_lhs.is_nan() && smelt_rhs.is_nan()) || (smelt_lhs == smelt_rhs && (smelt_lhs != 0.0 || smelt_lhs.is_sign_negative() == smelt_rhs.is_sign_negative())) }}",
                    lhs_text = lhs_text.delimited(),
                    rhs_text = rhs_text.delimited()
                ))
            }
            (Some(Type::Function(_)), Some(Type::Function(_))) if lhs_ty == rhs_ty => {
                match self.function_identity_key_equality(lhs, rhs)? {
                    Some(by_key) => by_key,
                    None => self.function_ptr_eq_expr(
                        &self.operand_expr(lhs)?,
                        &self.operand_expr(rhs)?,
                        lhs_ty,
                    )?,
                }
            }
            // Two function types: one function seen through an adapter
            // shares its identity, so the identity keys decide; without the
            // identity registry two distinct types stay unequal.
            (Some(Type::Function(_)), Some(Type::Function(_))) => {
                match self.function_identity_key_equality(lhs, rhs)? {
                    Some(by_key) => by_key,
                    None => RustExpr::path("false"),
                }
            }
            _ if self.is_reference_type(lhs_ty) || self.is_reference_type(rhs_ty) => {
                let lhs_text = self.operand_expr(lhs)?;
                let rhs_text = self.operand_expr(rhs)?;
                let lhs_identity = self.identity_against(&lhs_text, lhs_ty, rhs_ty);
                let rhs_identity = self.identity_against(&rhs_text, rhs_ty, lhs_ty);
                match (lhs_identity, rhs_identity) {
                    (Some(left), Some(right)) => RustExpr::loose(format!(
                        "{left} == {right}",
                        left = left.as_binary_operand(),
                        right = right.as_binary_operand()
                    )),
                    // Either a reference value whose representation has no id,
                    // or a reference compared against a non-reference: neither
                    // can be the same JS reference.
                    _ => RustExpr::path("false"),
                }
            }
            // Values of two static `typeof` spellings are never the same value
            // (`data === ""` in a body instantiated at a bigint).
            _ if self
                .static_typeof_text(lhs_ty)
                .zip(self.static_typeof_text(rhs_ty))
                .is_some_and(|(left, right)| left != right) =>
            {
                RustExpr::path("false")
            }
            _ => return Ok(None),
        };
        Ok(Some(if negate {
            RustExpr::loose(format!(
                "!({equal_text})",
                equal_text = equal_text.delimited()
            ))
        } else {
            equal_text
        }))
    }

    /// JavaScript `==`/`!=` across value kinds ([`smelt_hir::BinOp::JsLooseEq`]):
    /// both operands erased and compared by the runtime's IsLooselyEqual
    /// (`smelt_js_loose_eq`), so `2n == 2`, `"1" == 1` and `null == undefined`
    /// answer as in JavaScript whatever arm a union holds.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only `JsLooseEq`/`JsLooseNotEq` compare by IsLooselyEqual"
    )]
    fn js_loose_equality_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let negated = match op {
            smelt_hir::BinOp::JsLooseEq => false,
            smelt_hir::BinOp::JsLooseNotEq => true,
            _ => return Ok(None),
        };
        if let Some(typed) = self.typed_loose_equality_expr(lhs, rhs)? {
            return Ok(Some(if negated {
                RustExpr::loose(format!("!({typed})", typed = typed.delimited()))
            } else {
                typed
            }));
        }
        self.context.note_carrier_use();
        let call = format!(
            "smelt_js_loose_eq(&{}, &{})",
            self.erase(lhs)?.tight(),
            self.erase(rhs)?.tight()
        );
        Ok(Some(if negated {
            RustExpr::loose(format!("!{call}"))
        } else {
            RustExpr::atom(call)
        }))
    }

    /// The kinds `operand` can hold for a typed loose comparison
    /// ([`crate::loose_equality::operand_kinds`]), with the generated union
    /// it is matched through when it has several.
    fn loose_operand_kinds(
        &self,
        operand: &Operand,
    ) -> Result<Option<(Vec<crate::loose_equality::LooseKind>, Option<String>)>, EmitError> {
        if let Operand::Const(constant) = operand {
            return Ok(
                crate::loose_equality::constant_kind(constant).map(|kind| (vec![kind], None))
            );
        }
        let ty = self.operand_ty(operand)?;
        let Some(kinds) = crate::loose_equality::operand_kinds(self.mir, ty) else {
            return Ok(None);
        };
        if kinds.len() == 1 {
            return Ok(Some((kinds, None)));
        }
        Ok(self
            .concrete_union_members(ty)
            .map(|_| (kinds, Some(self.union_name(ty)))))
    }

    /// JavaScript `==` between two operands whose every value is a `number`,
    /// `bigint`, `string`, `boolean` or `symbol`: a `match` over both operands' arms,
    /// each pair compared by its own `IsLooselyEqual` rule
    /// ([`crate::loose_equality`]), with nothing erased.
    ///
    /// Requirements. Behaviour: the answer is `IsLooselyEqual`'s for every
    /// pair of values (Node-parity fixture `loose_equality_symbols`). Type
    /// preservation: neither operand reaches `SmeltUnknown`, and the runtime
    /// demand scan asks the same classifier, so the carrier is not demanded.
    fn typed_loose_equality_expr(
        &self,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (Some((left_kinds, left_union)), Some((right_kinds, right_union))) = (
            self.loose_operand_kinds(lhs)?,
            self.loose_operand_kinds(rhs)?,
        ) else {
            return Ok(None);
        };
        // Two scalars: one rule, no `match`. A number or boolean is compared
        // by value, the others through a reference to it.
        if let ([left_kind], None, [right_kind], None) = (
            left_kinds.as_slice(),
            &left_union,
            right_kinds.as_slice(),
            &right_union,
        ) {
            let left = self.operand_expr(lhs)?;
            let right = self.operand_expr(rhs)?;
            if left_kind == right_kind {
                return Ok(Some(RustExpr::loose(format!(
                    "{left} == {right}",
                    left = left.as_binary_operand(),
                    right = right.as_binary_operand()
                ))));
            }
            let value = |kind: crate::loose_equality::LooseKind, text: &RustExpr| match kind {
                crate::loose_equality::LooseKind::Number
                | crate::loose_equality::LooseKind::Bool => text.as_binary_operand(),
                crate::loose_equality::LooseKind::BigInt
                | crate::loose_equality::LooseKind::String
                | crate::loose_equality::LooseKind::Symbol => format!("&{}", text.tight()),
            };
            return Ok(Some(RustExpr::loose(crate::loose_equality::pair_equality(
                *left_kind,
                &value(*left_kind, &left),
                *right_kind,
                &value(*right_kind, &right),
            ))));
        }
        let pattern = |union: &Option<String>, index: usize, binding: &str| match union {
            Some(name) => format!("{name}::M{index}({binding})"),
            None => binding.to_owned(),
        };
        let mut arms = Vec::new();
        for (left_index, left_kind) in left_kinds.iter().enumerate() {
            for (right_index, right_kind) in right_kinds.iter().enumerate() {
                let equal = crate::loose_equality::pair_equality(
                    *left_kind,
                    &crate::loose_equality::arm_value(*left_kind, "smelt_loose_l"),
                    *right_kind,
                    &crate::loose_equality::arm_value(*right_kind, "smelt_loose_r"),
                );
                arms.push(format!(
                    "({left}, {right}) => {equal}",
                    left = pattern(&left_union, left_index, "smelt_loose_l"),
                    right = pattern(&right_union, right_index, "smelt_loose_r"),
                ));
            }
        }
        Ok(Some(RustExpr::atom(format!(
            "{{ let smelt_loose_left = {left}; let smelt_loose_right = {right}; match (&smelt_loose_left, &smelt_loose_right) {{ {arms} }} }}",
            left = self.operand_expr(lhs)?.delimited(),
            right = self.operand_expr(rhs)?.delimited(),
            arms = arms.join(", "),
        ))))
    }

    /// Emits equality for structurally compatible values with erased members.
    ///
    /// Test assertions often compare a concrete expected value with a result
    /// whose item type was erased by a generic Remeda entrypoint, for example
    /// `Vec<SmeltUnknown>` against `Vec<f64>`. Rust needs both sides to have the
    /// same `PartialEq` shape, so this coerces the concrete side into the erased
    /// container before comparing.
    pub(super) fn heterogeneous_equality_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !is_equality_op(op) {
            return Ok(None);
        }
        let lhs_ty = self.operand_ty(lhs)?;
        let rhs_ty = self.operand_ty(rhs)?;
        if lhs_ty == rhs_ty {
            return Ok(None);
        }
        if self.equality_shapes_are_definitely_incompatible(lhs_ty, rhs_ty) {
            let text = RustExpr::path("false");
            return Ok(Some(if is_negated_equality(op) {
                RustExpr::loose(format!("!({text})", text = text.delimited()))
            } else {
                text
            }));
        }
        let lhs_needs_erased = self.type_contains_unknown(lhs_ty) || self.has_dynamic_shape(lhs_ty);
        let rhs_needs_erased = self.type_contains_unknown(rhs_ty) || self.has_dynamic_shape(rhs_ty);
        let text = if lhs_needs_erased && !rhs_needs_erased {
            RustExpr::loose(format!(
                "{} == {}",
                self.operand_expr(lhs)?.as_binary_operand(),
                self.value_at_type(rhs, lhs_ty)?.as_binary_operand()
            ))
        } else if rhs_needs_erased && !lhs_needs_erased {
            if matches!(self.mir.types.get(lhs_ty), Some(Type::Tuple(_)))
                && matches!(self.mir.types.get(rhs_ty), Some(Type::List(_)))
            {
                RustExpr::loose(format!(
                    "{} == {}",
                    self.erase(lhs)?.as_binary_operand(),
                    self.erase(rhs)?.as_binary_operand()
                ))
            } else {
                RustExpr::loose(format!(
                    "{} == {}",
                    self.value_at_type(lhs, rhs_ty)?.as_binary_operand(),
                    self.operand_expr(rhs)?.as_binary_operand()
                ))
            }
        } else {
            return Ok(None);
        };
        Ok(Some(if op == smelt_hir::BinOp::NotEq {
            RustExpr::loose(format!("!({text})", text = text.delimited()))
        } else {
            text
        }))
    }

    /// Returns whether two static types cannot be equal under JavaScript-style deep equality.
    fn equality_shapes_are_definitely_incompatible(&self, left: TypeId, right: TypeId) -> bool {
        match (self.mir.types.get(left), self.mir.types.get(right)) {
            (Some(Type::Int | Type::Float), Some(Type::Int | Type::Float)) => false,
            (Some(Type::Optional(left_inner, _)), Some(Type::Optional(right_inner, _))) => {
                self.equality_shapes_are_definitely_incompatible(*left_inner, *right_inner)
            }
            (Some(Type::Optional(inner, _)), _) => {
                self.equality_shapes_are_definitely_incompatible(*inner, right)
            }
            (_, Some(Type::Optional(inner, _))) => {
                self.equality_shapes_are_definitely_incompatible(left, *inner)
            }
            (Some(Type::List(_)), Some(Type::List(_)))
            | (Some(Type::Dict(_, _)), Some(Type::Dict(_, _)))
            | (Some(Type::Set(_)), Some(Type::Set(_))) => false,
            // Two function types are one JavaScript function when an adapter
            // between them shares its source's identity
            // (`function_identity_key_equality`).
            (Some(Type::Function(_)), Some(Type::Function(_))) => false,
            (Some(Type::Tuple(left_items)), Some(Type::Tuple(right_items))) => {
                left_items.len() != right_items.len()
                    || left_items
                        .iter()
                        .zip(right_items.iter())
                        .any(|(left_item, right_item)| {
                            self.equality_shapes_are_definitely_incompatible(
                                *left_item,
                                *right_item,
                            )
                        })
            }
            // A tuple (e.g. `splitAt`'s `[T[], T[]]`) and a list literal of the
            // same shape are structurally comparable once both are erased to
            // `SmeltUnknown::Array`; they are NOT definitely incompatible. Let the
            // erase-both equality path handle them instead of folding to `false`.
            (Some(Type::Tuple(_)), Some(Type::List(_)))
            | (Some(Type::List(_)), Some(Type::Tuple(_))) => false,
            (
                Some(
                    Type::List(_)
                    | Type::Dict(_, _)
                    | Type::Set(_)
                    | Type::Tuple(_)
                    | Type::Function(_),
                ),
                Some(
                    Type::List(_)
                    | Type::Dict(_, _)
                    | Type::Set(_)
                    | Type::Tuple(_)
                    | Type::Function(_),
                ),
            ) => true,
            (
                Some(
                    Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::String
                    | Type::PyStr
                    | Type::None(_),
                ),
                Some(
                    Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::String
                    | Type::PyStr
                    | Type::None(_),
                ),
            ) => {
                !matches!(
                    (self.mir.types.get(left), self.mir.types.get(right)),
                    (Some(Type::Int | Type::Float), Some(Type::Int | Type::Float))
                        | (Some(Type::None(_)), Some(Type::None(_)))
                ) && self.mir.types.get(left) != self.mir.types.get(right)
            }
            (
                Some(Type::Class { .. }),
                Some(
                    Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::String
                    | Type::PyStr
                    | Type::None(_),
                ),
            )
            | (
                Some(
                    Type::Bool
                    | Type::Int
                    | Type::Float
                    | Type::String
                    | Type::PyStr
                    | Type::None(_),
                ),
                Some(Type::Class { .. }),
            ) => true,
            _ => false,
        }
    }

    /// Returns the inner type for `Option<T>`.
    fn optional_inner_ty(&self, ty: TypeId) -> Option<TypeId> {
        match self.mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => Some(*inner),
            _ => None,
        }
    }

    /// Returns whether an operand's static type makes `+` a STRING
    /// CONCATENATION rather than an addition.
    ///
    /// ECMAScript's `ApplyStringOrNumericBinaryOperator` coerces both operands
    /// of `+` with `ToPrimitive` and concatenates as soon as either result is a
    /// String; only when neither is does it add. Statically that question is
    /// answered by the operand types, and this predicate mirrors the frontend's
    /// `has_static_string_type` exactly so the emitted code agrees with the
    /// result type HIR already gave the expression:
    ///
    /// - `string` is the direct case;
    /// - an optional whose inner type is string-like still concatenates
    ///   (`undefined + "x"` is `"undefinedx"`, not `NaN`);
    /// - a union with at least ONE string arm concatenates, because a value of
    ///   that type can be the String that flips the operator, and TypeScript
    ///   types the whole expression `string` for that reason. A non-string arm
    ///   reaching the site is stringified with the same `ToString` coercion a
    ///   `${}` template uses, which is what JavaScript does to the non-string
    ///   side of a concatenation.
    ///
    /// `unknown` and type parameters are deliberately NOT included: nothing is
    /// statically known about them, so they keep the erased
    /// number-or-string runtime path in `erased_arithmetic_expr`.
    pub(super) fn add_operand_is_string_like(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::String | Type::PyStr) => true,
            Some(Type::Optional(inner, _)) => self.add_operand_is_string_like(*inner),
            Some(Type::Union(items)) => items
                .iter()
                .copied()
                .any(|item| self.add_operand_is_string_like(item)),
            _ => false,
        }
    }

    /// Emits `+` as a string concatenation when JavaScript's rule says it is
    /// one, coercing the concatenated `String` into the destination type.
    ///
    /// The destination is not always `String`. A compound assignment writes the
    /// result back into the place it read (`buffer[0] += str` on a
    /// `(string | Promise<string>)[]`), so the statement's destination is the
    /// element's own union while the `+` itself is still a concatenation. The
    /// concatenation is therefore built at `String` and then handed to the
    /// ordinary coercion seam, which re-wraps it in the union's string arm.
    /// Without this the union operand fell through to the erased numeric path
    /// and the whole expression became a `ToNumber` `match` over the wrong enum.
    ///
    /// An `Int`/`Float` destination keeps the numeric path: a destination the
    /// frontend typed as a number is an addition whatever the operands look
    /// like here.
    pub(super) fn string_addition_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        if op != smelt_hir::BinOp::Add {
            return Ok(None);
        }
        let dest_is_string = matches!(
            self.mir.types.get(dest_ty),
            Some(Type::String | Type::PyStr)
        );
        if !dest_is_string {
            if matches!(self.mir.types.get(dest_ty), Some(Type::Int | Type::Float)) {
                return Ok(None);
            }
            let concatenates = self.add_operand_is_string_like(self.operand_ty(lhs)?)
                || self.add_operand_is_string_like(self.operand_ty(rhs)?);
            if !concatenates {
                return Ok(None);
            }
        }
        // `+` converts an object under its own hint. A concatenation whose
        // result is text says so by a conversion of the operand.
        let own_text = |operand: &Operand| -> Result<Option<RustExpr>, EmitError> {
            if dest_is_string || !self.may_convert_itself(self.operand_ty(operand)?) {
                return Ok(None);
            }
            let string_ty = self.type_id(Type::String)?;
            self.primitive_cast_expr(smelt_hir::PrimitiveCastOp::ToPrimitive, operand, string_ty)
                .map(Some)
        };
        let lhs_text = match own_text(lhs)? {
            Some(text) => text,
            None => self.string_like_operand_expr(lhs, "string addition")?,
        };
        let rhs_borrow = match own_text(rhs)? {
            Some(text) => RustExpr::loose(format!("&{}", text.tight())),
            None => self.appended_text_borrow(rhs)?,
        };
        let text = RustExpr::loose(format!(
            "{lhs_text} + {rhs_borrow}",
            lhs_text = lhs_text.as_binary_operand(),
            rhs_borrow = rhs_borrow.as_str()
        ));
        if dest_is_string {
            return Ok(Some(text));
        }
        let string_ty = self.type_id(Type::String)?;
        Ok(Some(self.rendered_at_type(
            &text,
            string_ty,
            dest_ty,
            &self.render_scope(),
        )?))
    }

    /// The text `piece` adds to a string, borrowed: the right side of a
    /// concatenation and the argument of `push_str`.
    ///
    /// The text is only read, so a copied place (`&s.clone()`) borrows the place
    /// itself. A `name: &T` parameter's copy keeps its `.clone()`: dropping it
    /// would borrow the reference (`&&T`).
    pub(super) fn appended_text_borrow(&self, piece: &Operand) -> Result<RustExpr, EmitError> {
        if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = piece
            && self.code_unit_locals.contains_key(local)
        {
            return Ok(RustExpr::atom(format!(
                "JsStr::from_units(&{units})",
                units = self.local_value(*local)?.tight()
            )));
        }
        let text = self.string_like_operand_expr(piece, "string addition")?;
        Ok(
            if text.has_clone_tail() && !self.operand_renders_as_shared_reference(piece) {
                text.borrowed_value()
            } else {
                RustExpr::loose(format!("&{}", text.tight()))
            },
        )
    }

    /// The statement adding `piece` at the end of a string: `push` writes it from
    /// the borrowed text it is handed.
    ///
    /// `push` may take a cell's mutable borrow before it evaluates its argument.
    /// A piece that reads a cell of its own (`this.text += other.text`, where
    /// `other` can be `this`) is therefore read first, by a `let`.
    pub(super) fn text_append_statement(
        &self,
        piece: &Operand,
        push: impl FnOnce(&str) -> String,
    ) -> Result<String, EmitError> {
        let holds_no_borrow = match piece {
            Operand::Const(_) => true,
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                self.local_shared_cell(*local)?.is_none()
                    && self
                        .mir
                        .types
                        .get(self.local_decl(*local)?.ty)
                        .is_some_and(|ty| ty.is_text() || matches!(ty, Type::Float | Type::Int))
            }
            Operand::Copy(_) | Operand::Move(_) => false,
        };
        if holds_no_borrow {
            let text = self.appended_text_borrow(piece)?;
            return Ok(format!("{};", push(text.delimited())));
        }
        let text = self.string_like_operand_expr(piece, "string addition")?;
        Ok(format!(
            "{{ let smelt_piece = {text}; {push}; }}",
            text = text.delimited(),
            push = push("&smelt_piece")
        ))
    }

    /// Emits JavaScript `+` whose result the frontend typed as the erased
    /// carrier: ECMA-262 `ApplyStringOrNumericBinaryOperator` on the erased
    /// operands, decided by their RUN-TIME values.
    ///
    /// This is a genuine dynamic boundary (the operands are already
    /// `SmeltUnknown` or a union that may hold a string; see
    /// `ModuleBuilder::addition_is_dynamic`): whether `+` concatenates or adds
    /// is a property of the values, not of any static type, so the answer is
    /// the carrier. An operand that is a string or an object (whose
    /// `ToPrimitive` is its string) makes `+` concatenate the two `ToString`
    /// texts; two bigints add as bigints, a bigint beside a number is a
    /// `TypeError`, a symbol is a `TypeError`, and anything else adds the two
    /// `ToNumber` values. `None` for any other operation or destination.
    fn js_dynamic_addition_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        if op != smelt_hir::BinOp::Add || self.mir.types.get(dest_ty) != Some(&Type::Unknown) {
            return Ok(None);
        }
        let lhs_ty = self.operand_ty(lhs)?;
        let rhs_ty = self.operand_ty(rhs)?;
        if !self.has_dynamic_shape(lhs_ty) && !self.has_dynamic_shape(rhs_ty) {
            return Ok(None);
        }
        // Both operands are evaluated before either is converted. A primitive
        // is its own conversion.
        let converts = self.may_convert_itself(lhs_ty) || self.may_convert_itself(rhs_ty);
        // A `Number` object adds as the number it holds.
        let out_of_box = |value: RustExpr, ty| {
            if !converts
                && self.has_dynamic_shape(ty)
                && self.context.demand().has(Need::BoxedPrimitives)
            {
                RustExpr::chain(format!("smelt_out_of_box({})", value.delimited()))
            } else {
                value
            }
        };
        let lhs_text = out_of_box(self.erase(lhs)?, lhs_ty);
        let rhs_text = out_of_box(self.erase(rhs)?, rhs_ty);
        let mut to_primitives = String::new();
        let mut bound_name = |ty, value: &'static str, primitive: &'static str| {
            let already_primitive = matches!(
                self.mir.types.get(ty),
                Some(
                    Type::Float
                        | Type::Int
                        | Type::FixedInt(_)
                        | Type::BigInt
                        | Type::String
                        | Type::Bool
                )
            );
            if !converts || already_primitive {
                return primitive;
            }
            to_primitives.push_str(&format!(
                "let {primitive} = smelt_erased_to_primitive({value}, \"default\"); "
            ));
            value
        };
        let lhs_name = bound_name(lhs_ty, "smelt_add_left", "smelt_add_lhs");
        let rhs_name = bound_name(rhs_ty, "smelt_add_right", "smelt_add_rhs");
        let to_text = self.js_string_coercion_match_expr(
            &RustExpr::path("smelt_add_operand"),
            self.absent_spelling(),
            true,
        )?;
        let bigint_arms = self.bigint_unknown_arm(
            "(SmeltUnknown::BigInt(smelt_left), SmeltUnknown::BigInt(smelt_right)) => SmeltUnknown::BigInt(smelt_left + smelt_right), \
             (SmeltUnknown::BigInt(_), _) | (_, SmeltUnknown::BigInt(_)) => smelt_add_type_error(\"Cannot mix BigInt and other types, use explicit conversions\"),",
        );
        Ok(Some(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let {lhs_name}: SmeltUnknown = {lhs_text}; let {rhs_name}: SmeltUnknown = {rhs_text}; {to_primitives}\
             let smelt_add_type_error = |smelt_message: &str| -> SmeltUnknown {{ smelt_panic_throw(smelt_throw(SmeltUnknown::Object(SmeltObject::new(::std::vec::Vec::from([(\"__smelt_error\".to_owned(), SmeltUnknown::String(\"TypeError\".into())), (\"message\".to_owned(), SmeltUnknown::String(smelt_message.into())), (\"stack\".to_owned(), SmeltUnknown::Undefined), (\"cause\".to_owned(), SmeltUnknown::Undefined)]))))) }}; \
             let smelt_add_concatenates = |smelt_value: &SmeltUnknown| matches!(smelt_value, SmeltUnknown::String(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_)); \
             let smelt_add_strings = smelt_add_concatenates(&smelt_add_lhs) || smelt_add_concatenates(&smelt_add_rhs); \
             if matches!(smelt_add_lhs, SmeltUnknown::Symbol(_)) || matches!(smelt_add_rhs, SmeltUnknown::Symbol(_)) {{ \
             smelt_add_type_error(if smelt_add_strings {{ \"Cannot convert a Symbol value to a string\" }} else {{ \"Cannot convert a Symbol value to a number\" }}) \
             }} else if smelt_add_strings {{ \
             let smelt_add_text = |smelt_add_operand: SmeltUnknown| -> JsString {{ {to_text} }}; \
             let mut smelt_sum = smelt_add_text(smelt_add_lhs); smelt_sum += &smelt_add_text(smelt_add_rhs); SmeltUnknown::String(smelt_sum) \
             }} else {{ match (smelt_add_lhs, smelt_add_rhs) {{ {bigint_arms}(smelt_left, smelt_right) => SmeltUnknown::Number(smelt_unknown_to_number(&smelt_left) + smelt_unknown_to_number(&smelt_right)) }} }} }}",
            lhs_text = lhs_text.delimited(),
            rhs_text = rhs_text.delimited(),
            to_text = to_text.delimited(),
        )))))
    }

    /// Emits arithmetic involving erased operands through JavaScript-like numbers.
    pub(super) fn erased_arithmetic_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !matches!(
            op,
            smelt_hir::BinOp::Add
                | smelt_hir::BinOp::Sub
                | smelt_hir::BinOp::Mul
                | smelt_hir::BinOp::Div
                | smelt_hir::BinOp::Rem
        ) {
            return Ok(None);
        }
        let lhs_ty = self.operand_ty(lhs)?;
        let rhs_ty = self.operand_ty(rhs)?;
        let lhs_erased = self.has_dynamic_shape(lhs_ty);
        let rhs_erased = self.has_dynamic_shape(rhs_ty);
        let has_non_add_string = op != smelt_hir::BinOp::Add
            && matches!(
                (self.mir.types.get(lhs_ty), self.mir.types.get(rhs_ty)),
                (Some(Type::String | Type::PyStr), _) | (_, Some(Type::String | Type::PyStr))
            );
        if !lhs_erased && !rhs_erased && !has_non_add_string {
            return Ok(None);
        }
        let lhs_text = self.number_operand_expr(lhs)?;
        let rhs_text = self.number_operand_expr(rhs)?;
        // The combined `lhs <op> rhs` is a binary expression: a loose operand
        // that must be parenthesized before it becomes a cast operand
        // (`(...) as f64`) or a method receiver (`(...).to_string()`). Carrying
        // its precedence in a `RenderedValue` lets the value wrap itself instead
        // of relying on each arm below to remember the parentheses by hand.
        let numeric = RustExpr::loose(format!(
            "{lhs_text} {} {rhs_text}",
            smelt_hir::bin_op_text(op),
            lhs_text = lhs_text.delimited(),
            rhs_text = rhs_text.delimited()
        ));
        Ok(Some(match self.mir.types.get(dest_ty) {
            Some(Type::Int) => RustExpr::loose(format!(
                "({} as f64).trunc() as i64",
                numeric.parenthesized_if_needed()
            )),
            Some(Type::Float) => numeric,
            Some(Type::String) => RustExpr::chain(format!(
                "JsString::from({}.to_string())",
                numeric.parenthesized_if_needed()
            )),
            Some(Type::PyStr) => numeric.postfix(".to_string()"),
            // The erased target is already an `f64` value in argument position
            // (no reassociation); the coercion seam owns the `Number` tag text.
            _ => self.erase_f64_expr(&numeric)?,
        }))
    }

    /// Returns whether a type is a Rust numeric scalar.
    fn is_numeric_type(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Int | Type::Float))
    }

    /// Chooses the Rust scalar type for mixed numeric arithmetic.
    fn common_numeric_type(
        &self,
        lhs: TypeId,
        rhs: TypeId,
        dest_ty: TypeId,
    ) -> Result<TypeId, EmitError> {
        if self.is_numeric_type(dest_ty) {
            return Ok(dest_ty);
        }
        if matches!(self.mir.types.get(lhs), Some(Type::Float))
            || matches!(self.mir.types.get(rhs), Some(Type::Float))
        {
            return self.type_id(Type::Float);
        }
        self.type_id(Type::Int)
    }

    /// Emits an `Option<T>` value expression with a default for arithmetic.
    fn option_value(&self, operand: &Operand, inner: TypeId) -> Result<RustExpr, EmitError> {
        let fallback = match self.mir.types.get(inner) {
            Some(Type::Int) => "0_i64",
            Some(Type::Float) => "0.0",
            _ => return Ok(self.operand_expr(operand)?),
        };
        Ok({
            let receiver = self.operand_expr(operand)?;
            receiver.postfix(format!(".unwrap_or({fallback})"))
        })
    }

    /// Emits an unwrapped optional arithmetic operand coerced to `target`.
    fn option_value_as_type_expr(
        &self,
        operand: &Operand,
        inner: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let value = self.option_value(operand, inner)?;
        self.rendered_at_type(&value, inner, target, &self.render_scope())
    }

    /// A JavaScript string compared for (in)equality with a string constant:
    /// `text == "literal"`, through `JsString`'s `PartialEq<&str>`.
    ///
    /// Comparing against `JsString::from("literal")` builds a string to
    /// compare and drops it; the text comparison encodes nothing and
    /// allocates nothing. Equality of code units and of UTF-8 text agree for
    /// every constant, since a constant that holds a lone surrogate is not a
    /// `Constant::String`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only the equality operators against a string constant compare text"
    )]
    fn js_string_literal_equality_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let negate = match op {
            smelt_hir::BinOp::Eq | smelt_hir::BinOp::StrictEq | smelt_hir::BinOp::JsStrictEq => {
                false
            }
            smelt_hir::BinOp::NotEq
            | smelt_hir::BinOp::StrictNotEq
            | smelt_hir::BinOp::JsStrictNotEq => true,
            _ => return Ok(None),
        };
        let (value, literal) = match (lhs, rhs) {
            (value, Operand::Const(Constant::String(literal)))
            | (Operand::Const(Constant::String(literal)), value) => (value, literal),
            _ => return Ok(None),
        };
        if matches!(value, Operand::Const(_))
            || self.mir.types.get(self.operand_ty(value)?) != Some(&Type::String)
        {
            return Ok(None);
        }
        let value_text = self.operand_borrow_expr(value)?;
        let op_text = if negate { "!=" } else { "==" };
        Ok(Some(RustExpr::loose(format!(
            "{} {op_text} {literal:?}",
            value_text.parenthesized_if_needed()
        ))))
    }

    /// Equality of two JavaScript numbers that may hold the number hole.
    ///
    /// IEEE equality, except that two number holes (`smelt_number_hole`, the
    /// `undefined` a missing element of a `number[]` reads as) are equal, as
    /// `undefined === undefined` and `undefined == undefined` are. A hole is
    /// one signalling-NaN bit pattern arithmetic never produces, so a computed
    /// `NaN` still equals nothing, itself included. A constant is never a hole,
    /// so a comparison with one keeps the plain `==` of the later rules.
    fn number_hole_equality_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let lhs_ty = self.operand_ty(lhs)?;
        let rhs_ty = self.operand_ty(rhs)?;
        let negated = if matches!(op, smelt_hir::BinOp::Eq | smelt_hir::BinOp::JsStrictEq) {
            false
        } else if matches!(
            op,
            smelt_hir::BinOp::NotEq | smelt_hir::BinOp::JsStrictNotEq
        ) {
            true
        } else {
            return Ok(None);
        };
        if self.indexes_utf16()
            && matches!(self.mir.types.get(lhs_ty), Some(Type::Float))
            && matches!(self.mir.types.get(rhs_ty), Some(Type::Float))
            && !matches!(lhs, Operand::Const(_))
            && !matches!(rhs, Operand::Const(_))
        {
            let lhs_text = self.float_operand_expr(lhs)?;
            let rhs_text = self.float_operand_expr(rhs)?;
            return Ok(Some(RustExpr::atom(format!(
                "{{ let smelt_lhs: f64 = {lhs_text}; let smelt_rhs: f64 = {rhs_text}; {not}(smelt_lhs == smelt_rhs || (smelt_is_number_hole(smelt_lhs) && smelt_is_number_hole(smelt_rhs))) }}",
                not = if negated { "!" } else { "" },
                lhs_text = lhs_text.delimited(),
                rhs_text = rhs_text.delimited()
            ))));
        }
        Ok(None)
    }

    /// A binary operator, trying each operand-shaped rule before the plain Rust form.
    pub(super) fn binary_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Some(text) = self.python_value_equality(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.python_container_equality(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.number_hole_equality_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.js_dynamic_addition_expr(op, lhs, rhs, dest_ty)? {
            return Ok(text);
        }
        // A bigint against a number has its typed rule, which `==` shares.
        if let Some(text) = self.bigint_binary_expr(op, lhs, rhs, dest_ty)? {
            return Ok(text);
        }
        if let Some(text) = self.py_int_binary_expr(op, lhs, rhs, dest_ty)? {
            return Ok(text);
        }
        // An absence test of a lifted type parameter value reads its erased
        // copy (`emitter::generic_scrutinee`).
        if let Some(text) = self.lifted_param_absence_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.function_token_equality_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.optional_pair_equality_expr(op, lhs, rhs, dest_ty)? {
            return Ok(text);
        }
        if let Some(text) = self.js_loose_equality_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.fixed_int_binary_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.element_presence_comparison_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.optional_function_identity_equality(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.optional_binary_expr(op, lhs, rhs, dest_ty)? {
            return Ok(text);
        }
        if let Some(text) = self.unknown_binary_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.strict_identity_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.js_string_literal_equality_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.string_addition_expr(op, lhs, rhs, dest_ty)? {
            return Ok(text);
        }
        if let Some(text) = self.erased_arithmetic_expr(op, lhs, rhs, dest_ty)? {
            return Ok(text);
        }
        if let Some(text) = self.function_equality_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.callback_record_equality_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.nested_float_equality_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.heterogeneous_equality_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.mixed_string_number_relational_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.bare_erased_relational_expr(op, lhs, rhs)? {
            return Ok(text);
        }
        if let Some(text) = self.numeric_comparison_expr(op, lhs, rhs, dest_ty)? {
            return Ok(text);
        }
        if matches!(
            op,
            smelt_hir::BinOp::Add
                | smelt_hir::BinOp::Sub
                | smelt_hir::BinOp::Mul
                | smelt_hir::BinOp::Div
                | smelt_hir::BinOp::Rem
        ) && matches!(self.mir.types.get(dest_ty), Some(Type::Int | Type::Float))
        {
            return Ok(RustExpr::loose(format!(
                "{} {} {}",
                self.value_at_type(lhs, dest_ty)?.delimited(),
                smelt_hir::bin_op_text(op),
                self.value_at_type(rhs, dest_ty)?.delimited()
            )));
        }
        if matches!(op, smelt_hir::BinOp::And | smelt_hir::BinOp::Or)
            && matches!(self.mir.types.get(dest_ty), Some(Type::Bool))
        {
            return Ok(RustExpr::loose(format!(
                "{} {} {}",
                self.truthy_operand_expr(lhs)?.delimited(),
                smelt_hir::bin_op_text(op),
                self.truthy_operand_expr(rhs)?.delimited()
            )));
        }
        if op == smelt_hir::BinOp::UShr {
            let lhs_text = self.bitwise_operand_number_expr(lhs)?;
            let rhs_text = self.bitwise_operand_number_expr(rhs)?;
            let lhs_trunc_text = self.numeric_trunc_f64_expr(&lhs_text);
            let rhs_trunc_text = self.numeric_trunc_f64_expr(&rhs_text);
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_shift_value = {lhs_trunc_text}; let smelt_shift_value = if smelt_shift_value.is_finite() {{ smelt_shift_value.rem_euclid(4294967296.0) as u32 }} else {{ 0_u32 }}; let smelt_shift_count = {rhs_trunc_text}; let smelt_shift_count = if smelt_shift_count.is_finite() {{ smelt_shift_count.rem_euclid(4294967296.0) as u32 }} else {{ 0_u32 }}; (smelt_shift_value >> (smelt_shift_count & 31)) as {result_cast} }}",
                result_cast = self.bit_result_type(dest_ty),
                lhs_trunc_text = lhs_trunc_text.delimited(),
                rhs_trunc_text = rhs_trunc_text.delimited()
            )));
        }
        if matches!(
            op,
            smelt_hir::BinOp::Shl | smelt_hir::BinOp::Shr | smelt_hir::BinOp::IMul
        ) && self.absent_spelling() == AbsentSpelling::Undefined
            // A TypeScript `bigint` (`Int`) shift is a BigInt shift, not int32.
            && !matches!(self.mir.types.get(self.operand_ty(lhs)?), Some(Type::Int))
            && !matches!(self.mir.types.get(self.operand_ty(rhs)?), Some(Type::Int))
        {
            let lhs_text = self.bitwise_operand_number_expr(lhs)?;
            let rhs_text = self.bitwise_operand_number_expr(rhs)?;
            let result_cast = self.bit_result_type(dest_ty);
            return Ok(Self::js_int32_binary_expr(
                op,
                &lhs_text,
                &rhs_text,
                result_cast,
            ));
        }
        if matches!(op, smelt_hir::BinOp::Shl | smelt_hir::BinOp::Shr) {
            let lhs_text = self.bitwise_operand_number_expr(lhs)?;
            let rhs_text = self.bitwise_operand_number_expr(rhs)?;
            let lhs_trunc_text = self.numeric_trunc_f64_expr(&lhs_text);
            let rhs_trunc_text = self.numeric_trunc_f64_expr(&rhs_text);
            let op_text = smelt_hir::bin_op_text(op);
            let result_cast = self.bit_result_type(dest_ty);
            return Ok(RustExpr::loose(format!(
                "(({lhs_trunc_text} as i128) {op_text} (({rhs_trunc_text} as u32).min(127))) as {result_cast}",
                lhs_trunc_text = lhs_trunc_text.as_cast_operand(),
                rhs_trunc_text = rhs_trunc_text.as_cast_operand()
            )));
        }
        let is_bitwise = matches!(
            op,
            smelt_hir::BinOp::BitAnd | smelt_hir::BinOp::BitOr | smelt_hir::BinOp::BitXor
        );
        // Python's `&`, `|` and `^` of two `bool`s answer a `bool`. In
        // JavaScript they always answer a number.
        if is_bitwise && self.mir.types.get(dest_ty) == Some(&Type::Bool) {
            return Ok(RustExpr::loose(format!(
                "{} {} {}",
                self.operand_expr(lhs)?.as_binary_operand(),
                smelt_hir::bin_op_text(op),
                self.operand_expr(rhs)?.as_binary_operand()
            )));
        }
        if is_bitwise {
            // JavaScript bitwise `&`, `|`, `^` coerce both operands with
            // `ToInt32` (truncate to integer, take modulo 2^32 as a signed
            // 32-bit value), operate, and yield a signed 32-bit number.
            let lhs_text = self.bitwise_operand_number_expr(lhs)?;
            let rhs_text = self.bitwise_operand_number_expr(rhs)?;
            let lhs_trunc_text = self.numeric_trunc_f64_expr(&lhs_text);
            let rhs_trunc_text = self.numeric_trunc_f64_expr(&rhs_text);
            let op_text = smelt_hir::bin_op_text(op);
            let result_cast = self.bit_result_type(dest_ty);
            return Ok(RustExpr::atom(format!(
                "({{ let smelt_bit_lhs = {{ let smelt_bit_v = {lhs_trunc_text}; if smelt_bit_v.is_finite() {{ smelt_bit_v.trunc().rem_euclid(4294967296.0) as u32 as i32 }} else {{ 0_i32 }} }}; let smelt_bit_rhs = {{ let smelt_bit_v = {rhs_trunc_text}; if smelt_bit_v.is_finite() {{ smelt_bit_v.trunc().rem_euclid(4294967296.0) as u32 as i32 }} else {{ 0_i32 }} }}; (smelt_bit_lhs {op_text} smelt_bit_rhs) as {result_cast} }})",
                lhs_trunc_text = lhs_trunc_text.delimited(),
                rhs_trunc_text = rhs_trunc_text.delimited()
            )));
        }
        if op == smelt_hir::BinOp::Add
            && matches!(
                self.mir.types.get(self.operand_ty(lhs)?),
                Some(Type::String | Type::PyStr)
            )
        {
            let rhs_text = self.operand_expr(rhs)?;
            let rhs_expr = match self.mir.types.get(self.operand_ty(rhs)?) {
                Some(Type::String | Type::PyStr) => {
                    format!("&{rhs_text}", rhs_text = rhs_text.tight())
                }
                Some(Type::Optional(inner, _))
                    if matches!(
                        self.mir.types.get(*inner),
                        Some(Type::Bool | Type::Int | Type::Float | Type::String | Type::PyStr)
                    ) =>
                {
                    // Concatenating an ABSENT optional appends the
                    // language's absent word: `"" + undefined` is
                    // `"undefined"` in JavaScript, which is also what a
                    // `${maybeValue}` interpolation lowers to here.
                    // `unwrap_or_default()` appended nothing.
                    format!(
                        "&{rhs_text}.map_or_else(|| {:?}.to_owned(), |smelt_value| {present})",
                        self.absent_spelling().text(),
                        present = self.primitive_string_text("smelt_value", *inner),
                        rhs_text = rhs_text.tight(),
                    )
                }
                _ => format!("&{rhs_text}.to_string()", rhs_text = rhs_text.tight()),
            };
            return Ok(RustExpr::loose(format!(
                "{} + {rhs_expr}",
                self.operand_expr(lhs)?.as_binary_operand()
            )));
        }
        if matches!(op, smelt_hir::BinOp::Eq | smelt_hir::BinOp::NotEq) {
            let lhs_ty = self.operand_ty(lhs)?;
            let rhs_ty = self.operand_ty(rhs)?;
            if lhs_ty != rhs_ty
                || self.type_contains_unknown(lhs_ty)
                || self.type_contains_unknown(rhs_ty)
            {
                let comparison = RustExpr::loose(format!(
                    "{} == {}",
                    self.erase(lhs)?.as_binary_operand(),
                    self.erase(rhs)?.as_binary_operand()
                ));
                return Ok(if op == smelt_hir::BinOp::NotEq {
                    RustExpr::loose(format!(
                        "!({comparison})",
                        comparison = comparison.delimited()
                    ))
                } else {
                    comparison
                });
            }
        }
        Ok(RustExpr::loose(format!(
            "{} {} {}",
            self.operand_expr(lhs)?.delimited(),
            smelt_hir::bin_op_text(op),
            self.operand_expr(rhs)?.delimited()
        )))
    }

    /// A unary operator.
    pub(super) fn unary_expr(
        &self,
        op: smelt_hir::UnaryOp,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match op {
            smelt_hir::UnaryOp::Not => Ok(RustExpr::loose(format!(
                "!({})",
                self.truthy_operand_expr(operand)?.delimited()
            ))),
            smelt_hir::UnaryOp::Neg => {
                if self.is_py_int_type(self.operand_ty(operand)?) {
                    return Ok(RustExpr::loose(format!(
                        "-{}",
                        self.py_int_ref_expr(operand)?.tight()
                    )));
                }
                if let Some(text) = self.bigint_negation_expr(operand)? {
                    if self.mir.types.get(dest_ty) == Some(&Type::Unknown) {
                        return self.erase_rendered(&text, self.type_id(Type::BigInt)?);
                    }
                    return Ok(text);
                }
                let operand_ty = self.operand_ty(operand)?;
                let numeric_text = if matches!(
                    self.mir.types.get(operand_ty),
                    Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. } | Type::Never)
                ) {
                    let float_ty = self.type_id(Type::Float)?;
                    // `-x` is the number of `x` negated.
                    let cast = if self.may_convert_itself(operand_ty) {
                        smelt_hir::PrimitiveCastOp::ToJsNumber
                    } else {
                        smelt_hir::PrimitiveCastOp::ToFloat
                    };
                    self.primitive_cast_expr(cast, operand, float_ty)?
                } else {
                    self.operand_expr(operand)?
                };
                if self.mir.types.get(dest_ty) == Some(&Type::Unknown) {
                    self.erase_rendered(
                        &RustExpr::cast(format!(
                            "-({numeric_text})",
                            numeric_text = numeric_text.delimited()
                        )),
                        self.type_id(Type::Float)?,
                    )
                } else {
                    Ok(RustExpr::loose(format!(
                        "-{numeric_text}",
                        numeric_text = numeric_text.tight()
                    )))
                }
            }
        }
    }

    /// The Rust type a 32-bit result is cast to for a destination of type `dest_ty`.
    fn bit_result_type(&self, dest_ty: TypeId) -> &'static str {
        match self.mir.types.get(dest_ty) {
            Some(Type::Int) => "i64",
            // The range analysis proved that this type holds the result.
            Some(Type::FixedInt(width)) => width.rust_name(),
            _ => "f64",
        }
    }

    /// An operand of a bitwise or shift operator, as a JavaScript number.
    ///
    /// Those operators apply `ToNumber` and then `ToInt32`/`ToUint32` to each
    /// operand. A statically numeric operand is already the number; any other
    /// (an erased value, a boolean) is converted with the same `ToNumber`
    /// coercion the comparison operators use. A bare `as f64` cast is only
    /// valid Rust for a primitive, so an erased operand (`opt.maxAge | 0` on an
    /// erased options record) did not compile.
    fn bitwise_operand_number_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(operand)?;
        if matches!(self.mir.types.get(ty), Some(Type::Int | Type::Float)) {
            return self.operand_expr(operand);
        }
        Ok(RustExpr::atom(format!(
            "({})",
            self.number_operand_expr(operand)?.delimited()
        )))
    }

    /// An operand of an operator that applies `ToNumber` to it, as an `f64`.
    fn number_operand_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        match self.converted_number_expr(operand)? {
            Some(number) => Ok(number),
            None => self.value_at_type(operand, self.type_id(Type::Float)?),
        }
    }
}

/// What [`FunctionEmitter::function_identity_key_text`] spells for a function
/// value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FunctionKeyForm {
    /// Its identity key, a `usize`.
    Key,
    /// The `SmeltFunctionToken` a record built from it carries.
    Token,
}
