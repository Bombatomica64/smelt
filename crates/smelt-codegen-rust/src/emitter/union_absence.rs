//! The absent value a union holds in the arm of a type parameter.
//!
//! ```ts
//! function kind<T>(v: Set<T> | T | undefined): string { return v === null ? "null" : typeof v }
//! kind<number | null>(null)
//! ```
//!
//! `v` is an `Option<SmeltUnionN<T>>` whose `None` is `undefined`. The `null`
//! is a value of `T`, so it is in the arm of `T`, as it is in a bare `T`: the
//! caller puts it there ([`FunctionEmitter::admits_absence`]), and a question
//! about an absent value asks that arm too.
//!
//! Requirements: `=== null`, `== null`, `??` and a parameter's default answer
//! what Node does for either absent value, wherever it is stored. A union none
//! of whose arms can be absent keeps the test of its `Option`.

use smelt_hir::{Absence, Type, TypeId};

use super::FunctionEmitter;
use super::operators::NullishTest;
use crate::EmitError;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Whether `arm`, an arm of a union, is a type parameter whose value can be
    /// absent itself: one stored erased, or one some call gives such a type.
    fn arm_may_be_absent(&self, arm: TypeId) -> bool {
        matches!(self.mir.types.get(arm), Some(Type::TypeParam { .. }))
            && (!self.is_lifted_type_param(arm) || self.may_hold_absent(arm))
    }

    /// Whether `ty` is a union stored in an enum, or an optional of one, with an
    /// arm that can hold an absent value.
    pub(super) fn may_be_absent_in_an_arm(&self, ty: TypeId) -> bool {
        let (union_ty, ..) = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        self.concrete_union_members(union_ty)
            .is_some_and(|arms| arms.iter().any(|arm| self.arm_may_be_absent(*arm)))
    }

    /// Whether what `reference`, a reference to a `ty`, refers to is an absent
    /// value `test` asks for: the `None` of an optional, or the value in an arm.
    ///
    /// # Errors
    /// When an arm cannot be erased.
    pub(super) fn absent_in_an_arm(
        &self,
        reference: &RustExpr,
        ty: TypeId,
        test: NullishTest,
    ) -> Result<RustExpr, EmitError> {
        if let Some(&Type::Optional(inner, absence)) = self.mir.types.get(ty) {
            let present = self.absent_in_an_arm(&RustExpr::path("smelt_value"), inner, test)?;
            return Ok(RustExpr::atom(format!(
                "match {} {{ None => {}, Some(smelt_value) => {} }}",
                reference.delimited(),
                test.asks_for(absence),
                present.delimited()
            )));
        }
        let members = self.concrete_union_members(ty).unwrap_or_default();
        let name = self.union_name(ty);
        let mut arms = Vec::new();
        for (index, member) in members.iter().enumerate() {
            if let Some(Type::None(absence)) = self.mir.types.get(*member) {
                arms.push(format!(
                    "{name}::M{index}(_) => {}",
                    test.asks_for(*absence)
                ));
            } else if self.arm_may_be_absent(*member) {
                let asked = self.is_arm_absent(*member, test)?;
                arms.push(format!(
                    "{name}::M{index}(smelt_arm) => {}",
                    asked.delimited()
                ));
            }
        }
        if arms.len() < members.len() {
            arms.push("_ => false".to_owned());
        }
        Ok(RustExpr::atom(format!(
            "match {} {{ {} }}",
            reference.delimited(),
            arms.join(", ")
        )))
    }

    /// Whether `smelt_arm`, a reference to a value of the type parameter `arm`,
    /// is an absent value `test` asks for.
    fn is_arm_absent(&self, arm: TypeId, test: NullishTest) -> Result<RustExpr, EmitError> {
        let held = RustExpr::path("smelt_arm");
        let carrier = self.carrier()?;
        let erased = if !self.is_lifted_type_param(arm) {
            held
        } else if test == NullishTest::Either {
            // Whichever it is, so the type argument's own reading answers.
            RustExpr::atom("smelt_arm.clone().into_smelt_unknown()")
        } else {
            self.erase_rendered(&held.cloned_value(), arm)?
        };
        Ok(RustExpr::atom(self.carrier_format(
            carrier,
            format_args!("matches!({}, {})", erased.delimited(), test.pattern()),
        )))
    }

    /// The arm of the union `ty` that holds the absent value `absence` as a value
    /// of its own, and that value: a type parameter stored erased.
    pub(super) fn absence_in_an_arm(
        &self,
        ty: TypeId,
        absence: Absence,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(index) = self.erased_parameter_arm(ty) else {
            return Ok(None);
        };
        let tag = RustExpr::atom(Self::absent_tag(absence));
        Ok(Some(RustExpr::chain(format!(
            "{}::M{index}({})",
            self.union_name(ty),
            self.carrier_expr(self.carrier()?, &tag).delimited()
        ))))
    }

    /// The position of the arm of the union `ty` that is a type parameter stored
    /// erased, so that any absent value is one of its own.
    pub(super) fn erased_parameter_arm(&self, ty: TypeId) -> Option<usize> {
        self.concrete_union_members(ty)?.iter().position(|arm| {
            matches!(self.mir.types.get(*arm), Some(Type::TypeParam { .. }))
                && !self.is_lifted_type_param(*arm)
        })
    }
}
