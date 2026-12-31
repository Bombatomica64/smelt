//! The order JavaScript's `Array.prototype.sort` gives without a comparator, and
//! where it puts `undefined` with one.

use super::*;
use crate::js_order::{a_method_has_type_parameters, a_parameter_may_be_undefined};
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Whether a Python list of `element_ty` items is ordered as erased values:
    /// an item has no order of its own in Rust.
    pub(super) fn sorts_as_erased(&self, element_ty: TypeId) -> bool {
        match self.mir.types.get(element_ty) {
            Some(Type::Unknown | Type::Union(_) | Type::Never) => true,
            Some(Type::TypeParam { name }) => !self.current_function_has_type_param(*name),
            _ => false,
        }
    }

    /// The call (no block around it, no `;`) that sorts the list `list_text` of
    /// `element_ty` items as JavaScript does without a comparator: by the text
    /// of each (`ToString`), every `undefined` after the others.
    ///
    /// A string and a scalar give their own text. Any other item gives that of
    /// its erased copy, taken once. The sort is stable, as JavaScript's is.
    pub(super) fn js_default_sort_call_expr(
        &self,
        element_ty: TypeId,
        list_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        match self.mir.types.get(element_ty) {
            // Strings compare by code unit, which is `JsString`'s own order and that of
            // the arms of a literal union.
            Some(Type::String | Type::Variants(_)) => {
                return Ok(list_text.postfix(".sort_by(|left, right| left.cmp(right))"));
            }
            Some(Type::Bool | Type::Int | Type::FixedInt(_) | Type::Float | Type::PyStr) => {
                return Ok(list_text
                    .postfix(".sort_by(|left, right| left.to_string().cmp(&right.to_string()))"));
            }
            _ => {}
        }
        let erased =
            self.erase_rendered(&RustExpr::path("smelt_item").cloned_value(), element_ty)?;
        let text = self.js_string_coercion_match_expr(
            &RustExpr::path("smelt_item"),
            self.absent_spelling(),
            self.indexes_utf16(),
        )?;
        Ok(list_text.postfix(self.carrier_format(
            self.carrier()?,
            format_args!(
                ".sort_by_cached_key(|smelt_item| {{ let smelt_item = {erased}; (matches!(smelt_item, SmeltUnknown::Undefined), {text}) }})",
                erased = erased.delimited(),
                text = text.delimited()
            ),
        )))
    }

    /// What a comparison of the elements `smelt_left` and `smelt_right` does
    /// before it asks the comparator: JavaScript puts each `undefined` last and
    /// calls no comparator for it. Empty where no element is `undefined`.
    pub(super) fn undefined_last_test(&self, element_ty: TypeId) -> Result<String, EmitError> {
        let test = |side: &str| -> Result<String, EmitError> {
            if self.is_undefined_optional(element_ty) {
                return Ok(format!("{side}.is_none()"));
            }
            if self.renders_erased(element_ty)? {
                return Ok(self.carrier_format(
                    self.carrier()?,
                    format_args!("matches!({side}, SmeltUnknown::Undefined)"),
                ));
            }
            if !self.may_order_undefined(element_ty) {
                return Ok(String::new());
            }
            // Most type arguments are never absent, which needs no copy to say.
            let erased = self.erase_rendered(&RustExpr::path(side).cloned_value(), element_ty)?;
            Ok(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "({side}.smelt_is_nullish() && matches!({erased}, SmeltUnknown::Undefined))",
                    erased = erased.delimited()
                ),
            ))
        };
        let (left, right) = (test("smelt_left")?, test("smelt_right")?);
        if left.is_empty() {
            return Ok(String::new());
        }
        Ok(format!(
            "if {left} || {right} {{ return {left}.cmp(&{right}); }} "
        ))
    }

    /// Whether the JavaScript sort `value` asks something of values of a type
    /// parameter it orders: their text, or whether they are `undefined`.
    pub(super) fn sort_asks_its_items(&self, value: &Rvalue) -> bool {
        let locals = &self.function.locals;
        let Rvalue::ListSort { list, .. } = value else {
            return false;
        };
        let item = crate::place_types::operand_ty(self.mir, locals, list)
            .and_then(|ty| self.mir.types.get(ty));
        self.function.language == smelt_hir::Language::TypeScript
            && (crate::js_order::ordered_by_text(self.mir, locals, value).is_some()
                || matches!(item, Some(Type::List(own)) if self.is_generic_undefined(*own)))
    }

    /// Whether `element_ty` is a type parameter here that some call may give an
    /// `undefined`.
    fn may_order_undefined(&self, element_ty: TypeId) -> bool {
        self.is_generic_undefined(element_ty)
            && (self.may_hold_absent(element_ty) || a_method_has_type_parameters(self.mir))
    }

    /// Whether `element_ty` is a type parameter of a program that gives one of
    /// them, whichever it is, an `undefined`. Asked while the policies are being
    /// decided, so it cannot ask them which.
    fn is_generic_undefined(&self, element_ty: TypeId) -> bool {
        matches!(self.mir.types.get(element_ty), Some(Type::TypeParam { .. }))
            && a_parameter_may_be_undefined(self.mir)
    }
}
