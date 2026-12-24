//! Emission of the fused dictionary-entry read-modify-write statement.
//!
//! [`Statement::DictEntryUpdate`] is formed by
//! `smelt_mir::opt::DictEntryUpdate` out of the triple a source
//! `result[key] = (result[key] ?? 0) + 1` lowers to. This module renders it as
//! the single-probe form a hand-written Rust port uses:
//!
//! ```text
//! { let mut smelt_slot = result.entry_or_insert(key, || 0.0);
//!   let current = (*smelt_slot).clone();
//!   *smelt_slot = current + 1.0; }
//! ```
//!
//! The container's entry accessor is the same one `list_push_expr` reaches for,
//! chosen the same way: `SmeltJsMap`/`SmeltRecord` expose `entry_or_insert`,
//! which hands back a `RefMut<V>` guard, while a plain `HashMap` backing uses
//! `entry(..).or_insert_with(..)` and hands back a `&mut V`. The `RefMut` guard
//! is a live borrow of the container's shared store, so the MIR pass has already
//! proved that the stored rvalue reads nothing but `current` and constants —
//! nothing evaluated inside the block can touch the container.
//!
//! A container a closure shares lives in a cell, and the slot borrows from the
//! cell's guard. The block names that guard, or it would be dropped at the end of
//! the `let` that makes the slot ([`FunctionEmitter::entry_base`]):
//!
//! ```text
//! { let smelt_key = key;
//!   let smelt_owner = smelt_capture_result.borrow_mut();
//!   let mut smelt_slot = smelt_owner.entry_or_insert(smelt_key, || 0.0); .. }
//! ```
//!
//! `current` is bound with a `let` INSIDE the block rather than assigned into
//! the local's function-scope predeclaration. The MIR pass requires `current` to
//! be a single-assignment, single-read temporary whose only reader is the stored
//! rvalue, so a block-local binding is exactly as visible as it needs to be, and
//! it keeps the emission independent of whether the local analysis chose to
//! predeclare the temporary.

use super::*;

/// The receiver and key of an entry accessor ([`FunctionEmitter::entry_base`]).
pub(super) struct EntryBase {
    /// The `let`s that go before the accessor, in its block.
    pub(super) bindings: String,
    /// The dictionary.
    pub(super) dict: RustExpr,
    /// The key.
    pub(super) key: RustExpr,
}

impl FunctionEmitter<'_> {
    /// Whether the container of a fused entry update needs a mutable binding.
    ///
    /// `SmeltRecord` is a reference value with interior mutability, so its
    /// `entry_or_insert` takes `&self` and a `mut` binding would raise
    /// `unused_mut`. `SmeltJsMap::entry_or_insert` and `HashMap::entry` both
    /// take `&mut self`. Same split as [`Self::rvalue_borrows_local_mutably`]
    /// applies to `DictAssign`.
    pub(super) fn dict_entry_update_needs_mut_base(&self, base: LocalId) -> bool {
        let Ok(decl) = self.local_decl(base) else {
            return true;
        };
        let Some(Type::Dict(key_ty, _)) = self.mir.types.get(decl.ty) else {
            return true;
        };
        !self.dict_uses_smelt_record(*key_ty)
    }

    /// The dictionary `base` as the receiver of an entry accessor whose slot is
    /// bound by a `let`, with `key`.
    ///
    /// For a dictionary in a shared cell the bindings hold the cell's guard, so
    /// that it outlives the slot. The key is evaluated before the guard is
    /// taken, since it may read the same cell.
    pub(super) fn entry_base(&self, base: LocalId, key: RustExpr) -> Result<EntryBase, EmitError> {
        let Some(cell) = self.local_shared_cell(base)? else {
            return Ok(EntryBase {
                bindings: String::new(),
                dict: self.local_mut_value(base)?,
                key,
            });
        };
        self.binding_uses.record_mut_borrow(&cell);
        let maybe_unbound = self.local_is_maybe_unbound(base)?;
        let mutability = if maybe_unbound || self.dict_entry_update_needs_mut_base(base) {
            "mut "
        } else {
            ""
        };
        let owner = RustExpr::path("smelt_owner");
        Ok(EntryBase {
            bindings: format!(
                "let smelt_key = {key}; let {mutability}smelt_owner = {guard}; ",
                key = key.delimited(),
                guard = cell.guard_expr().delimited()
            ),
            dict: if maybe_unbound {
                owner.postfix(".bound_mut()")
            } else {
                owner
            },
            key: RustExpr::path("smelt_key"),
        })
    }

    /// Emits a fused dict-entry update as one entry probe.
    ///
    /// `base` must be a `Dict`-typed local; the MIR pass guarantees that, and a
    /// mismatch is an internal error rather than a fallback, because there is no
    /// unfused form left to emit.
    pub(super) fn emit_dict_entry_update_statement(
        &self,
        base: LocalId,
        index: &Operand,
        default: &Operand,
        current: LocalId,
        value: &Rvalue,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let Some(Type::Dict(dict_key_ty, dict_entry_ty)) = self.mir.types.get(base_ty) else {
            return Err(EmitError::new(
                "fused dict entry update base must be a dictionary",
            ));
        };
        let (key_ty, entry_ty) = (*dict_key_ty, *dict_entry_ty);
        // The key is coerced exactly as every other dict write coerces it: a
        // string-keyed container takes a JavaScript property-key string, any
        // other key type takes the container's key type directly.
        let entry_key = if self.mir.types.get(key_ty).is_some_and(Type::is_text) {
            let source_key = self.operand_ty(index)?;
            let index_text = self.operand_expr(index)?;
            self.property_key_to_string_expr(&index_text, source_key)?
        } else {
            self.value_at_type(index, key_ty)?
        };
        let default_text = self.value_at_type(default, entry_ty)?;
        let EntryBase {
            bindings,
            dict: base_text,
            key: key_text,
        } = self.entry_base(base, entry_key)?;
        // `SmeltJsMap` and `SmeltRecord` both expose `entry_or_insert`, which
        // seeds the entry from a CLOSURE so the seed is built only on the absent
        // path. A plain `HashMap` backing uses the standard-library spelling of
        // the same thing. Selected by the same predicate pair `list_push_expr`
        // uses, so the two entry-mutating emitters cannot disagree about which
        // container is in play.
        let guarded = self.dict_uses_js_key_map(key_ty) || self.dict_uses_smelt_record(key_ty);
        let accessor = if guarded {
            format!(
                "{base_text}.entry_or_insert({key_text}, || {default_text})",
                base_text = base_text.tight(),
                key_text = key_text.delimited(),
                default_text = default_text.delimited()
            )
        } else {
            format!(
                "{base_text}.entry({key_text}).or_insert_with(|| {default_text})",
                base_text = base_text.tight(),
                key_text = key_text.delimited(),
                default_text = default_text.delimited()
            )
        };
        // A `RefMut<V>` needs a mutable binding to be assigned THROUGH (its
        // `DerefMut` takes `&mut self`); a `&mut V` does not, and marking it
        // `mut` would raise `unused_mut` in the generated crate.
        let slot = if guarded {
            "let mut smelt_slot"
        } else {
            "let smelt_slot"
        };
        let current_name = self.local_name(current)?.into_owned();
        let current_ty = self.rendered_type(self.local_decl(current)?.ty)?;
        let stored = self.rvalue_expr_for_dest(value, entry_ty)?;
        out.push_str(&format!(
            "    {{ {bindings}{slot} = {accessor}; let {current_name}: {current_ty} = (*smelt_slot).clone(); *smelt_slot = {stored}; }}\n", stored = stored.delimited()
        ));
        Ok(())
    }
}
