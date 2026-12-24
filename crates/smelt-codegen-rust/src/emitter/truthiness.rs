//! JavaScript truthiness of a value, per type.

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Converts an optional value to JavaScript truthiness for its contained type.
    pub(super) fn optional_truthy_expr(
        &self,
        operand_expr: &RustExpr,
        inner_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // A test reads the value, never keeps it: every arm inspects the
        // payload through `as_ref` (an owned `Option` and a borrowed one alike),
        // so none clones what it only tests.
        match self.mir.types.get(inner_ty) {
            // A mapped type is stored and rendered as its base.
            Some(Type::Mapped(base)) => self.optional_truthy_expr(operand_expr, *base),
            Some(Type::Bool) => Ok(RustExpr::atom(format!("matches!({}, Some(true))", operand_expr.inspected().delimited()))),
            Some(Type::Int | Type::FixedInt(_)) => Ok(operand_expr.inspected().postfix(".as_ref().is_some_and(|value| *value != 0)")),
            Some(Type::BigInt) => Ok(operand_expr.postfix(".as_ref().is_some_and(|value| !::num_traits::Zero::is_zero(value))")),
            Some(Type::PyInt) => Ok(operand_expr.postfix(".as_ref().is_some_and(SmeltPyInt::truthy)")),
            Some(Type::PyValue) => Ok(operand_expr.postfix(".as_ref().is_some_and(SmeltPyValue::truthy)")),
            Some(Type::Float) => Ok(operand_expr.inspected().postfix(".as_ref().is_some_and(|value| *value != 0.0 && !value.is_nan())")),
            Some(Type::String | Type::PyStr) => Ok(operand_expr.inspected().postfix(".as_ref().is_some_and(|value| !value.is_empty())")),
            // Every symbol is truthy; only its absence is falsy.
            Some(Type::Symbol) => Ok(operand_expr.postfix(".is_some()")),
            // A key is truthy unless it is the empty string.
            Some(Type::PropKey) => Ok(operand_expr.postfix(".as_ref().is_some_and(|value| value.as_string().is_none_or(|text| !text.is_empty()))")),
            // Every present value is an object, so only absence is falsy.
            Some(Type::Union(_)) if self.union_is_constantly_truthy(inner_ty) => {
                Ok(operand_expr.inspected().postfix(".is_some()"))
            }
            Some(Type::Union(_))
                if let Some(test) =
                    self.concrete_union_truthy_text(&RustExpr::path("smelt_value"), inner_ty) =>
            {
                Ok(operand_expr
                    .inspected()
                    .postfix(format!(".as_ref().is_some_and(|smelt_value| {test})")))
            }
            Some(Type::Union(_)) => {
                // A union with an arm whose own value is erased is not a
                // `SmeltUnknown`, so its inner value cannot be matched against
                // `SmeltUnknown::` arms directly. Erase it through the union's
                // `IntoSmeltUnknown` boundary adapter first — truthiness is a
                // genuine runtime-narrowing inspection of the tagged value, and
                // only the resulting `bool` escapes, so no static shape is lost.
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {operand_expr}.map(|smelt_value| smelt_value.into_smelt_unknown()) {{ None => false, Some(SmeltUnknown::Null) | Some(SmeltUnknown::Undefined) => false, Some(SmeltUnknown::Bool(smelt_value)) => smelt_value, Some(SmeltUnknown::Number(smelt_value)) => smelt_value != 0.0 && !smelt_value.is_nan(), Some(SmeltUnknown::String(smelt_value)) => !smelt_value.is_empty(), {smelt_bigint_arm}Some(SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_)) => true }}", smelt_bigint_arm = self.present_tag_arms(bigint::TagReading::Truth), operand_expr = operand_expr.cloned_value().tight()
                ))))
            }
            // A present value of a type with no layout (`then?: Function`) is
            // whatever the object held there, `null` included.
            Some(Type::Class { .. }) if self.is_erased_class_type(inner_ty) => {
                let unknown_ty = self.type_id(Type::Unknown)?;
                self.optional_truthy_expr(operand_expr, unknown_ty)
            }
            Some(Type::Unknown | Type::IndexedAccess { .. } | Type::TypeParam { .. } | Type::Never) => {
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {operand_expr} {{ None => false, Some(SmeltUnknown::Null) | Some(SmeltUnknown::Undefined) => false, Some(SmeltUnknown::Bool(smelt_value)) => smelt_value, Some(SmeltUnknown::Number(smelt_value)) => smelt_value != 0.0 && !smelt_value.is_nan(), Some(SmeltUnknown::String(smelt_value)) => !smelt_value.is_empty(), {smelt_bigint_arm}Some(SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_)) => true }}", smelt_bigint_arm = self.present_tag_arms(bigint::TagReading::Truth), operand_expr = operand_expr.cloned_value().tight()
                ))))
            }
            Some(Type::Optional(inner, _)) => {
                let nested = self.optional_truthy_expr(&RustExpr::path("smelt_value"), *inner)?;
                Ok(RustExpr::atom(format!(
                    "match {operand_expr} {{ Some(smelt_value) => {nested}, None => false }}", operand_expr = operand_expr.cloned_value().tight(), nested = nested.delimited()
                )))
            }
            Some(Type::None(_)) => Ok(RustExpr::path("false")),
            Some(Type::Class { .. })
            | Some(Type::Function(_))
            | Some(Type::List(_))
            | Some(Type::Tuple(_))
            | Some(Type::Dict(_, _))
            | Some(Type::JsMap(_, _))
            | Some(Type::Set(_))
            | Some(Type::Future(_)) => Ok(operand_expr.postfix(".is_some()")),
            Some(Type::Generator { .. }) => Ok(operand_expr.postfix(".is_some()")),
            Some(Type::GeneratorResult { .. }) => Ok(operand_expr.postfix(".is_some()")),
            None => Err(EmitError::new("optional truthiness inner type is unknown")),
        }
    }

    /// Return whether a union value's truthiness is `true` for every value its
    /// Rust representation can hold.
    ///
    /// Only a CONCRETE generated union (`SmeltUnion…`) qualifies: its variants
    /// are exactly the declared arms, so when every arm is an object surface
    /// (class, function, list, tuple, dict, map, set, future — never falsy in
    /// JavaScript) no value is falsy. A union stored erased as `SmeltUnknown`
    /// can also hold `undefined` — a keyed read of a missing entry produces it
    /// whatever the static type says — so it keeps the runtime test. The
    /// frontend leaves every such union guard as a `ToBool` for this decision.
    pub(super) fn union_is_constantly_truthy(&self, ty: TypeId) -> bool {
        let Some(members) = self.concrete_union_members(ty) else {
            return false;
        };
        members.iter().all(|member| self.is_object_surface(*member))
    }

    /// Whether every value of `ty` is an object, which is never falsy.
    fn is_object_surface(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(
                Type::Class { .. }
                    | Type::Function(_)
                    | Type::List(_)
                    | Type::Tuple(_)
                    | Type::Dict(_, _)
                    | Type::JsMap(_, _)
                    | Type::Set(_)
                    | Type::Future(_)
            )
        )
    }

    /// The truthiness of the concrete generated union `reference` borrows, as a
    /// `match` over its arms: each arm is tested by its own type's rule, so the
    /// value is never erased just to be tested. `None` for a union kept on the
    /// dynamic carrier, or with an arm only the runtime tag can answer for.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: an arm with no typed test of its own leaves the union to the runtime tag"
    )]
    fn concrete_union_truthy_text(&self, reference: &RustExpr, union_ty: TypeId) -> Option<String> {
        let members = self.concrete_union_members(union_ty)?;
        let name = self.union_name(union_ty);
        let mut always = Vec::new();
        let mut tested = Vec::new();
        for (index, member) in members.iter().enumerate() {
            if self.is_object_surface(*member) {
                always.push(format!("{name}::M{index}(_)"));
                continue;
            }
            let test = match self.mir.types.get(*member)? {
                Type::Bool => "*smelt_arm",
                Type::Float => "*smelt_arm != 0.0 && !smelt_arm.is_nan()",
                Type::Int | Type::FixedInt(_) => "*smelt_arm != 0",
                Type::BigInt => "!::num_traits::Zero::is_zero(smelt_arm)",
                Type::String | Type::PyStr => "!smelt_arm.is_empty()",
                Type::Symbol => {
                    always.push(format!("{name}::M{index}(_)"));
                    continue;
                }
                _ => return None,
            };
            tested.push(format!("{name}::M{index}(smelt_arm) => {test}"));
        }
        if !always.is_empty() {
            tested.push(format!("{} => true", always.join(" | ")));
        }
        Some(format!(
            "match {reference} {{ {arms} }}",
            reference = reference.delimited(),
            arms = tested.join(", ")
        ))
    }

    /// Convert an operand to a Rust boolean using source-language truthiness.
    pub(super) fn truthy_operand_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let bool_ty = self.type_id(Type::Bool)?;
        self.primitive_cast_expr(smelt_hir::PrimitiveCastOp::ToBool, operand, bool_ty)
    }

    /// Convert an already-rendered value expression to a Rust boolean using
    /// JavaScript/Python truthiness rules.
    ///
    /// This is the text-based counterpart to the `ToBool` arm of
    /// [`Self::primitive_cast_expr`]: callers that hold a rendered expression
    /// (rather than an [`Operand`]) — such as an array predicate callback result —
    /// coerce it here. `value_text` is evaluated exactly once. Objects, arrays,
    /// functions, class instances, and other reference values are always truthy;
    /// primitives follow their per-type emptiness/zero rules; optionals defer to
    /// [`Self::optional_truthy_expr`].
    pub(super) fn value_truthy_expr(
        &self,
        value_text: &RustExpr,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match self.mir.types.get(ty) {
            // A mapped type is stored and rendered as its base.
            Some(Type::Mapped(base)) => self.value_truthy_expr(value_text, *base),
            Some(Type::Bool) => Ok(value_text.to_owned()),
            Some(Type::Int | Type::FixedInt(_)) => Ok(RustExpr::loose(format!("({value_text}) != 0", value_text = value_text.delimited()))),
            Some(Type::BigInt) => Ok(RustExpr::loose(format!("!::num_traits::Zero::is_zero(&({value_text}))", value_text = value_text.delimited()))),
            Some(Type::PyInt | Type::PyValue) => Ok(RustExpr::chain(format!("({value_text}).truthy()", value_text = value_text.delimited()))),
            Some(Type::Float) => Ok(RustExpr::atom(format!(
                "{{ let smelt_number = ({value_text}); smelt_number != 0.0 && !smelt_number.is_nan() }}", value_text = value_text.delimited()
            ))),
            Some(Type::String | Type::PyStr) => Ok(RustExpr::loose(format!("!({value_text}).is_empty()", value_text = value_text.delimited()))),
            Some(Type::Symbol) => Ok(RustExpr::path("true")),
            Some(Type::PropKey) => Ok(RustExpr::atom(format!("({value_text}).as_string().is_none_or(|smelt_text| !smelt_text.is_empty())", value_text = value_text.delimited()))),
            Some(Type::Union(_))
                if let Some(test) = self.concrete_union_truthy_text(
                    &RustExpr::loose(format!("&({})", value_text.inspected().delimited())),
                    ty,
                ) =>
            {
                Ok(RustExpr::atom(test))
            }
            Some(Type::Union(_)) => {
                // A union with an erased arm is not a `SmeltUnknown`; erase it
                // through its `IntoSmeltUnknown` boundary adapter before the
                // runtime-narrowing truthiness match (see `optional_truthy_expr`).
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match ({value_text}).into_smelt_unknown() {{ SmeltUnknown::Null | SmeltUnknown::Undefined => false, SmeltUnknown::Bool(smelt_value) => smelt_value, SmeltUnknown::Number(smelt_value) => smelt_value != 0.0 && !smelt_value.is_nan(), SmeltUnknown::String(smelt_value) => !smelt_value.is_empty(), {smelt_bigint_arm}SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => true }}", smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Truth), value_text = value_text.delimited()
                ))))
            }
            Some(Type::Unknown | Type::IndexedAccess { .. } | Type::TypeParam { .. } | Type::Never) => {
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match ({value_text}) {{ SmeltUnknown::Null | SmeltUnknown::Undefined => false, SmeltUnknown::Bool(smelt_value) => smelt_value, SmeltUnknown::Number(smelt_value) => smelt_value != 0.0 && !smelt_value.is_nan(), SmeltUnknown::String(smelt_value) => !smelt_value.is_empty(), {smelt_bigint_arm}SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => true }}", smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Truth), value_text = value_text.delimited()
                ))))
            }
            Some(Type::Optional(inner, _))
                if !matches!(self.mir.types.get(*inner), Some(Type::None(_))) =>
            {
                self.optional_truthy_expr(value_text, *inner)
            }
            Some(Type::Optional(..) | Type::None(_)) => Ok(RustExpr::atom(format!("{{ let _ = ({value_text}); false }}", value_text = value_text.delimited()))),
            Some(
                Type::Class { .. }
                | Type::Function(_)
                | Type::List(_)
                | Type::Tuple(_)
                | Type::Dict(_, _)
                | Type::JsMap(_, _)
                | Type::Set(_)
                | Type::Future(_)
                | Type::Generator { .. }
                | Type::GeneratorResult { .. },
            ) => Ok(RustExpr::atom(format!("{{ let _ = ({value_text}); true }}", value_text = value_text.delimited()))),
            None => Err(EmitError::new("predicate result type is unknown")),
        }
    }
}
