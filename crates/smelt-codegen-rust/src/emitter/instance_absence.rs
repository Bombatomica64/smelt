//! The absent values of a declared property at a type argument that is absent
//! itself.
//!
//! ```ts
//! interface Holder<T> { v?: T | null }
//! const h: Holder<number | null> = { v: null };
//! ```
//!
//! The Rust struct spells `v: Option<Option<T>>`, so at `T = Option<f64>` the
//! property has three layers, while the TypeScript type of `h.v` has two absent
//! values: `null` is one value, whoever admits it. Every other place of that type
//! is an `Option<Option<f64>>` with `undefined` outside
//! (`docs/null-and-undefined.md`), so a read of the property settles its layers
//! and a write spreads them again. A `null` is written to the outer of the two
//! layers that can hold it: the declaration's own generic code asks that one,
//! without knowing its `T`.

use super::*;
use smelt_hir::{Absence, type_normalize::peel_optional};

impl FunctionEmitter<'_> {
    /// The type the optional `ty` is used at outside the property that stores
    /// it: one layer per absent value, `undefined` outside. `None` when `ty` is
    /// that type already.
    pub(super) fn settled_absences(&self, ty: TypeId) -> Option<TypeId> {
        let layers = self.absence_layers(ty);
        let settled = matches!(
            layers.as_slice(),
            [] | [_] | [Absence::Undefined, Absence::Null] | [Absence::Declined, ..]
        );
        if settled {
            return None;
        }
        let (payload, undefined, null) = peel_optional(&self.mir.types, ty);
        let inner = if null {
            self.mir
                .types
                .intern_late(Type::Optional(payload, Absence::Null))
        } else {
            payload
        };
        Some(if undefined {
            self.mir
                .types
                .intern_late(Type::Optional(inner, Absence::Undefined))
        } else {
            inner
        })
    }

    /// The absent value of each optional layer of `ty`, from the outside.
    fn absence_layers(&self, ty: TypeId) -> Vec<Absence> {
        let mut layers = Vec::new();
        let mut held = ty;
        while let Some(&Type::Optional(inner, absence)) = self.mir.types.get(held) {
            layers.push(absence);
            held = inner;
        }
        layers
    }

    /// The outer `None` of a slot declared at `ty`, which keeps each of its
    /// layers. It spells the ones below: a call that leaves its type argument
    /// to rustc (`n_is_u::<_, ..>`) says nothing of them.
    pub(super) fn absent_in_every_layer(&self, ty: TypeId) -> Result<RustExpr, EmitError> {
        let (payload, ..) = peel_optional(&self.mir.types, ty);
        let mut held = self.rendered_type(payload)?.into_string();
        for _ in self.absence_layers(ty).iter().skip(1) {
            held = format!("Option<{held}>");
        }
        Ok(RustExpr::opaque(format!("None::<{held}>")))
    }

    /// The value `read` out of a property stored at `stored`, at the type
    /// [`Self::settled_absences`] gives, with that type.
    pub(super) fn settled_read(
        &self,
        read: RustExpr,
        stored: TypeId,
    ) -> Result<(RustExpr, TypeId), EmitError> {
        let Some(settled) = self.settled_absences(stored) else {
            return Ok((read, stored));
        };
        let layers = self.absence_layers(stored);
        let owned = read.cloned_value();
        let value = match layers.as_slice() {
            [Absence::Undefined, Absence::Undefined]
            | [Absence::Null, Absence::Null]
            | [Absence::Undefined, Absence::Undefined, Absence::Null] => {
                owned.postfix(".flatten()")
            }
            [Absence::Undefined, Absence::Null, Absence::Null] => {
                owned.postfix(".map(Option::flatten)")
            }
            _ => self.settled_by_layer(&owned, &layers, settled)?,
        };
        Ok((value, settled))
    }

    /// [`Self::settled_read`] for layers in any order: each absent value is
    /// written as `settled` has it.
    fn settled_by_layer(
        &self,
        owned: &RustExpr,
        layers: &[Absence],
        settled: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let mut present = "smelt_value".to_owned();
        for _ in self.absence_layers(settled) {
            present = format!("Some({present})");
        }
        let mut value = RustExpr::atom(present);
        for (depth, absence) in layers.iter().enumerate().rev() {
            let absent = self.absent_value_at(settled, *absence)?;
            let from = if depth == 0 {
                owned.clone()
            } else {
                RustExpr::path("smelt_value")
            };
            value = RustExpr::atom(format!(
                "match {} {{ None => {}, Some(smelt_value) => {} }}",
                from.delimited(),
                absent.delimited(),
                value.delimited()
            ));
        }
        Ok(value)
    }
}
