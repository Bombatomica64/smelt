//! The JavaScript computed read `value[key]` on an erased receiver.
//!
//! JavaScript has one operation behind `a[k]`: the key becomes a property key
//! (`ToPropertyKey`) and the read follows the property chain `a.k` follows. An
//! array or a string answers an array-index key (a non-negative integer below
//! 2^32 - 1) with its element or UTF-16 unit, and every other key, `-1`, `1.5`
//! and `NaN` included, with the property that key names (normally `undefined`).
//!
//! The emitter used to inline a `match` over the receiver's tags at every read
//! site, with a `match` over the key's tags inside each arm: a dozen
//! `SmeltUnknown` tokens and some twenty lines per `obj[key]`, where a hand port
//! calls one function. It also read `a[-1]` as the last element, `a[1.5]` as
//! `a[1]` and `a[NaN]` or `a[true]` as `a[0]` or `a[1]`: Python's negative
//! indexing and a numeric cast, not JavaScript's property keys. Each site now
//! calls one runtime helper (`smelt_index_number` for a numeric key,
//! `smelt_index_key` for any other, both in `smelt-runtime`'s
//! `property_access.rs`).
//!
//! Behavioral requirement: `value[key]` answers what Node answers for every
//! receiver tag and key type: node-parity fixture `erased_subscript_keys` (keys of
//! every type on erased arrays, strings and records, `?.[key]`, `.at(i)`), and
//! the end-to-end example `206_fractional_index_is_a_property_key` for the
//! numeric-key rule it shares with typed reads (`js_element_position`).
//! Type-preservation requirement: none changes; the receiver was erased before
//! and the result is the erased carrier it was, and a numeric key is passed as
//! the `f64` it is instead of being boxed. A key typed as a lifted type
//! parameter stays generic in the signature and crosses into the carrier
//! only for this read (`generic_lifting_cli_tests::
//! member_read_off_a_type_parameter_is_an_inspection`).
//!
//! Python keeps its own read in `place.rs` (negative indices count from the
//! end there).

use super::*;

impl FunctionEmitter<'_> {
    /// The JavaScript read `base[index]` of an erased `base` whose key is not
    /// a string (string keys read through `smelt_get_unknown_field` directly).
    pub(super) fn js_erased_index_expr(
        &self,
        base_text: &RustExpr,
        index: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let index_ty = self.operand_ty(index)?;
        let index_text = self.operand_expr(index)?;
        let looked_at = base_text.looked_at();
        let base = looked_at.delimited();
        if matches!(self.mir.types.get(index_ty), Some(Type::Int | Type::Float)) {
            return Ok(RustExpr::atom(format!(
                "smelt_index_number({base}, {index} as f64)",
                index = index_text.as_cast_operand()
            ))
            .owned());
        }
        // A key typed as a type parameter this function lifts (`K extends
        // PropertyKey`, `K extends keyof T`) is a Rust generic, not the
        // carrier: its erased copy comes through the `IntoSmeltUnknown` bound
        // every lifted parameter declares.
        if let Some(key) = self.lifted_param_copy(index)? {
            return Ok(RustExpr::atom(format!(
                "smelt_index_key({base}, {key})",
                key = key.looked_at().delimited()
            ))
            .owned());
        }
        let erased_key = matches!(
            self.mir.types.get(index_ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) || self.is_erased_class_type(index_ty);
        let key = if erased_key {
            self.erase_concrete_union_expr(&index_text.cloned_value(), index_ty)?
        } else {
            self.erase_rendered(&index_text.cloned_value(), index_ty)?
        };
        Ok(RustExpr::atom(format!(
            "smelt_index_key({base}, {key})",
            key = key.looked_at().delimited()
        ))
        .owned())
    }
}
