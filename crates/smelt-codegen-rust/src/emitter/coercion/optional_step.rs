//! How a value that may be absent, or goes where one may be, becomes one of
//! another type, decided before it is written.
//!
//! A type that admits `null` and `undefined` is stored in two layers of
//! `Option`, `undefined` outside; one that admits a single absence in one.

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Absence, Type, TypeId};

use super::super::FunctionEmitter;
use super::super::absent_value::PRESENT_AFTER_NARROWING;
use super::super::render_scope::RenderScope;
use crate::EmitError;
use crate::rust::RustExpr;
use crate::type_substitution::TypeSubstitution;

/// How a value becomes one of another type when either may be absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum OptionalStep {
    /// It is one already.
    Same,
    /// A call's union that holds an optional in an arm: its absence and the
    /// arm's are layers of the one target.
    BoundArm,
    /// Two layers of one absence are one value.
    OneAbsence,
    /// The two layers of a type argument that may be absent itself, each absent
    /// value as the target holds it.
    SettledLayers,
    /// Each absent value on the layer the target has for it, by its tag where
    /// the payload is erased.
    ByAbsence,
    /// Present, whatever two absences its type admits: a read narrowed to the
    /// payload.
    NarrowedOfBoth {
        /// Whether the payload is a record, which a parameter nobody checked
        /// may still lack.
        record: bool,
    },
    /// One layer of `undefined` as the outer of two.
    IntoOuter,
    /// One layer of `null` as the inner of two.
    IntoInner,
    /// The inner of two layers erased into the payload.
    ErasedInner,
    /// Two layers as one.
    OneLayer,
    /// The absent value of the inner optional is the outer one's.
    Flat,
    /// The payload converts, the absence stays.
    Payload,
    /// An erased value whose tag says which of two layers holds it.
    TagOfTwo,
    /// An erased value whose tag says whether it is present.
    Tag,
    /// A present value of the payload's own type.
    Present,
    /// A value that converts to the payload's type and is present.
    PresentConverted,
    /// Out of the optional: the absent value as the target holds it.
    Unwrapped,
    /// Out of the optional and converted.
    UnwrappedConverted,
}

impl FunctionEmitter<'_> {
    /// How a value of `source` becomes one of `target` when either is an
    /// optional; `None` when neither is, or when nothing converts.
    pub(super) fn optional_step(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<OptionalStep>, EmitError> {
        let types = &self.mir.types;
        let optional = |ty| match types.get(ty) {
            Some(Type::Optional(inner, _)) => Some(*inner),
            _ => None,
        };
        let (from, into) = (optional(source), optional(target));
        if from.is_some_and(|inner| self.binds_optional_arm(inner, scope)) {
            return Ok(Some(OptionalStep::BoundArm));
        }
        if let Some(step) = self.layer_step(source, target, scope) {
            return Ok(Some(step));
        }
        // A `None` is a value beside `NotImplemented` or an argument left out.
        if let Some(&Type::Optional(inner, Absence::Declined)) = types.get(target)
            && !matches!(
                types.get(source),
                Some(Type::Optional(_, Absence::Declined) | &Type::DECLINED)
            )
        {
            return Ok(Some(if source == inner {
                OptionalStep::Present
            } else {
                OptionalStep::PresentConverted
            }));
        }
        if let (Some(held), Some(wanted)) = (from, into) {
            return Ok(Some(
                if types.get(held) == Some(&Type::Optional(wanted, Absence::Undefined)) {
                    OptionalStep::Flat
                } else if held == wanted {
                    OptionalStep::Same
                } else {
                    OptionalStep::Payload
                },
            ));
        }
        if let Some(inner) = into {
            return self.step_into_optional(source, target, inner);
        }
        Ok(from.map(|inner| {
            if inner == target {
                OptionalStep::Unwrapped
            } else {
                OptionalStep::UnwrappedConverted
            }
        }))
    }

    /// How a value of `source`, no optional, goes into the optional `target`
    /// over `inner`.
    fn step_into_optional(
        &self,
        source: TypeId,
        target: TypeId,
        inner: TypeId,
    ) -> Result<Option<OptionalStep>, EmitError> {
        let types = &self.mir.types;
        let (base, undefined, null) = peel_optional(types, target);
        let erased = match types.get(source) {
            Some(Type::Unknown) if undefined && null && !self.is_bare_absent(base) => {
                return Ok(Some(OptionalStep::TagOfTwo));
            }
            Some(Type::Unknown | Type::Union(_)) => true,
            // One that is a Rust generic is a value of its own type, not the
            // carrier. Asked without recording an erasure.
            Some(Type::TypeParam { .. }) => {
                let names = self.current_function_type_params();
                let stored = self.erased_at(source, &TypeSubstitution::lexical(&names));
                source != inner || !matches!(stored, Ok(None))
            }
            _ => false,
        };
        if erased {
            return Ok(Some(
                if self.optional_inner_preserves_erased_singletons(inner) {
                    OptionalStep::PresentConverted
                } else {
                    OptionalStep::Tag
                },
            ));
        }
        if source == inner {
            return Ok(Some(OptionalStep::Present));
        }
        let holds_both = matches!(types.get(inner), Some(Type::Optional(..)));
        let is_exception = self.is_user_exception(source) && self.is_py_exception_type(inner);
        Ok((holds_both
            || is_exception
            || self.error_step(source, inner).is_some()
            || self.fits_as_tuple(source, inner)
            || self.can_coerce_to_optional_inner(source, inner)
            || self.is_payload_value(source, inner)?)
        .then_some(OptionalStep::PresentConverted))
    }

    /// How an optional of `source` becomes one of `target` when the two store
    /// their absent values in other layers, or an erased payload holds one as a
    /// tag; `None` when the layers agree or either is no optional.
    pub(super) fn layer_step(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Option<OptionalStep> {
        let types = &self.mir.types;
        if !matches!(types.get(source), Some(Type::Optional(..))) {
            return None;
        }
        if let Some(step) = self.settled_step(source, target) {
            return Some(step);
        }
        if self.settled_absences(target).is_some() {
            return Some(OptionalStep::ByAbsence);
        }
        let (held, source_undefined, source_null) = peel_optional(types, source);
        let (wanted, target_undefined, target_null) = peel_optional(types, target);
        let (from, into) = (
            Layers::of(source_undefined, source_null),
            Layers::of(target_undefined, target_null),
        );
        // An absent value the target has no layer for is one of its type
        // parameter's, in that arm of the union.
        if self.erased_parameter_arm(wanted).is_some()
            && into != Layers::None
            && (source_undefined && !target_undefined || source_null && !target_null)
        {
            return Some(OptionalStep::ByAbsence);
        }
        // An erased target can hold either absence as a tag, so it takes the
        // ordinary erasure, which keeps them apart.
        let into_erased = matches!(
            types.get(wanted),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) || self.is_erased_class_type(wanted);
        if (from, into) == (Layers::Two, Layers::None)
            && (self.concrete_union_members(wanted).is_some() || !into_erased)
        {
            return Some(OptionalStep::NarrowedOfBoth {
                record: matches!(types.get(held), Some(Type::Class { .. } | Type::Dict(..))),
            });
        }
        let carried = |payload| self.is_carrier_payload(payload, scope);
        let tag_changes_layer = match (from, into) {
            (Layers::One, Layers::One) => carried(wanted) && source_null != target_null,
            (Layers::One, Layers::Two) => carried(held) && source_null,
            (Layers::Two, Layers::One) => carried(wanted) && target_null,
            _ => false,
        };
        if tag_changes_layer {
            return Some(OptionalStep::ByAbsence);
        }
        match (from, into) {
            (Layers::One, Layers::Two) if source_undefined => Some(OptionalStep::IntoOuter),
            (Layers::One, Layers::Two) => Some(OptionalStep::IntoInner),
            (Layers::Two, Layers::One) if into_erased && target_undefined => {
                Some(OptionalStep::ErasedInner)
            }
            (Layers::Two, Layers::One) => Some(OptionalStep::OneLayer),
            _ => None,
        }
    }

    /// How the optional a generic function answered at a type argument that is
    /// itself optional, `T | null` at `T = number | undefined`, becomes one of
    /// `target`.
    ///
    /// The callee's `Option<T>` is then `Option<Option<f64>>` with `null`
    /// outside, where a value of the written type has `undefined` outside
    /// (`docs/null-and-undefined.md`). Two layers of one absent value are one
    /// value: `T | null` at `T = number | null` has a single `null`.
    ///
    /// `None` when `source` has the layers its own type is written with.
    fn settled_step(&self, source: TypeId, target: TypeId) -> Option<OptionalStep> {
        let types = &self.mir.types;
        if source == target {
            return None;
        }
        let Some(&Type::Optional(inner, outer)) = types.get(source) else {
            return None;
        };
        let Some(&Type::Optional(base, second)) = types.get(inner) else {
            return None;
        };
        let is_written_so = (outer, second) == (Absence::Undefined, Absence::Null)
            && !matches!(types.get(base), Some(Type::Optional(..)));
        if is_written_so {
            return None;
        }
        Some(if outer == second {
            OptionalStep::OneAbsence
        } else {
            OptionalStep::SettledLayers
        })
    }
}

/// The writing of each step.
impl FunctionEmitter<'_> {
    /// Write `value` of the first of `ends` as one of the second, a type of a
    /// slot read in `scope`, when either may be absent.
    ///
    /// # Errors
    /// When the payload cannot be converted.
    pub(super) fn write_optional_step(
        &self,
        step: OptionalStep,
        value: &RustExpr,
        ends: (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (source, target) = ends;
        let types = &self.mir.types;
        let payload = |ty| match types.get(ty) {
            Some(Type::Optional(inner, _)) => *inner,
            _ => ty,
        };
        let owned = value.cloned_value();
        let held = RustExpr::path("smelt_value");
        match step {
            OptionalStep::Same => Ok(owned),
            OptionalStep::BoundArm
            | OptionalStep::SettledLayers
            | OptionalStep::ByAbsence
            | OptionalStep::OneAbsence => self.write_absences(step, &owned, ends, scope),
            OptionalStep::NarrowedOfBoth { .. }
            | OptionalStep::IntoOuter
            | OptionalStep::IntoInner
            | OptionalStep::ErasedInner
            | OptionalStep::OneLayer => self.write_layers(step, &owned, ends, scope),
            OptionalStep::Flat => Ok(owned.postfix(".flatten()")),
            OptionalStep::Payload => {
                self.optional_value_map_expr(&owned, payload(source), payload(target), scope)
            }
            OptionalStep::TagOfTwo => {
                let (base, ..) = peel_optional(types, target);
                let mapped = self.rendered_at_type(&held, source, base, scope)?;
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match smelt_unknown_absences({}) {{ None => None, Some(None) => Some(None), Some(Some(smelt_value)) => Some(Some({})) }}",
                    owned.delimited(),
                    mapped.delimited()
                ))))
            }
            OptionalStep::Tag => {
                let mapped = self.rendered_at_type(&held, source, payload(target), scope)?;
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {} {{ SmeltUnknown::Null | SmeltUnknown::Undefined => None, smelt_value => Some({}) }}",
                    owned.delimited(),
                    mapped.delimited()
                ))))
            }
            OptionalStep::Present => Ok(RustExpr::chain(format!("Some({})", value.delimited()))),
            OptionalStep::PresentConverted => {
                let present = self.rendered_at_type(value, source, payload(target), scope)?;
                Ok(RustExpr::chain(format!("Some({})", present.delimited())))
            }
            OptionalStep::Unwrapped => {
                let absence = self.optional_absence(source);
                Ok(match self.absence_unwrapped(target, absence, scope)? {
                    Some(absent) => owned.postfix(format!(".unwrap_or({})", absent.delimited())),
                    None => owned.postfix(PRESENT_AFTER_NARROWING),
                })
            }
            OptionalStep::UnwrappedConverted => {
                let optional = (payload(source), self.optional_absence(source));
                self.converted_payload(&owned, optional, target, scope)
            }
        }
    }

    /// Write the optional `owned` where each absent value goes to a layer of its
    /// own.
    fn write_absences(
        &self,
        step: OptionalStep,
        owned: &RustExpr,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let Some(&Type::Optional(payload, absence)) = self.mir.types.get(source) else {
            return Err(EmitError::new("an optional value has an optional type"));
        };
        let held = RustExpr::bound("smelt_value");
        if step == OptionalStep::OneAbsence {
            let flat = owned.postfix(".flatten()");
            return if payload == target {
                Ok(flat)
            } else {
                self.rendered_at_type(&flat, payload, target, scope)
            };
        }
        if step == OptionalStep::BoundArm {
            let present = self.rendered_at_type(&held, payload, target, scope)?;
            let (_, undefined, null) = peel_optional(&self.mir.types, target);
            let absent = if undefined && null && absence == Absence::Null {
                "Some(None)"
            } else {
                "None"
            };
            return Ok(RustExpr::atom(format!(
                "match {} {{ Some(smelt_value) => {}, None => {absent} }}",
                owned.delimited(),
                present.delimited()
            )));
        }
        // Each absent value is asked for at `target` by name. A `None` that is
        // `null` is a present `null` in an erased slot whose own `None` is
        // `undefined` (`given(n)` for `value?: T` and a `number | null`), and an
        // `undefined` payload is that slot's `None`.
        let by_tag = step == OptionalStep::ByAbsence;
        let present = if by_tag && self.is_carrier_payload(payload, scope) {
            self.extract_rendered(&held, target, scope)?
        } else {
            self.rendered_at_type(&held, payload, target, scope)?
        };
        let absent = match self.mir.types.get(target) {
            Some(&Type::Optional(slot, own))
                if by_tag && own != absence && self.is_carrier_payload(slot, scope) =>
            {
                let tag = RustExpr::atom(Self::absent_tag(absence));
                RustExpr::chain(format!(
                    "Some({})",
                    self.carrier_expr(self.carrier()?, &tag).delimited()
                ))
            }
            _ => self.absent_value_at(target, absence)?,
        };
        Ok(RustExpr::atom(format!(
            "match {} {{ None => {}, Some(smelt_value) => {} }}",
            owned.delimited(),
            absent.delimited(),
            present.delimited()
        )))
    }

    /// Write the optional `owned` in another number of layers.
    fn write_layers(
        &self,
        step: OptionalStep,
        owned: &RustExpr,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let types = &self.mir.types;
        let (held, ..) = peel_optional(types, source);
        let (wanted, ..) = peel_optional(types, target);
        let inner = |ty| match types.get(ty) {
            Some(Type::Optional(layer, _)) => *layer,
            _ => ty,
        };
        let mapped = |from: TypeId, to: TypeId| {
            let item = RustExpr::bound("smelt_value");
            if from == to {
                Ok(item)
            } else {
                self.rendered_at_type(&item, from, to, scope)
            }
        };
        Ok(match step {
            OptionalStep::NarrowedOfBoth { record } => {
                // Present by construction, as one narrowed from one layer is. A
                // record may also be a parameter that an unchecked `null`
                // reached: storing it where only a record fits is a use of it.
                let present = if record {
                    self.present_record(owned)
                } else {
                    owned.postfix(".flatten()").postfix(PRESENT_AFTER_NARROWING)
                };
                return if held == target {
                    Ok(present)
                } else {
                    self.rendered_at_type(&present, held, target, scope)
                };
            }
            // `undefined` stays the outer `None`; a present payload is converted
            // to the inner `T | null`, so an erased one that holds `null` lands
            // on `Some(None)`, and one that holds `undefined` on `None`.
            OptionalStep::IntoOuter => {
                self.optional_value_map_expr(owned, held, inner(target), scope)?
            }
            OptionalStep::IntoInner => RustExpr::atom(format!(
                "Some({}.map(|smelt_value| {}))",
                owned.tight(),
                mapped(held, wanted)?.delimited()
            )),
            // `undefined` stays the outer `None`; `null` is the payload's tag.
            OptionalStep::ErasedInner => owned.postfix(format!(
                ".map(|smelt_value| {})",
                mapped(inner(source), wanted)?.delimited()
            )),
            OptionalStep::Flat
            | OptionalStep::Same
            | OptionalStep::BoundArm
            | OptionalStep::OneAbsence
            | OptionalStep::SettledLayers
            | OptionalStep::ByAbsence
            | OptionalStep::OneLayer
            | OptionalStep::Payload
            | OptionalStep::TagOfTwo
            | OptionalStep::Tag
            | OptionalStep::Present
            | OptionalStep::PresentConverted
            | OptionalStep::Unwrapped
            | OptionalStep::UnwrappedConverted => owned.postfix(format!(
                ".flatten().map(|smelt_value| {})",
                mapped(held, wanted)?.delimited()
            )),
        })
    }
}

/// The layers of `Option` a type is stored in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layers {
    /// It is always present.
    None,
    /// One absence.
    One,
    /// `undefined` outside and `null` inside.
    Two,
}

impl Layers {
    /// The layers of a type that admits these absences.
    const fn of(undefined: bool, null: bool) -> Self {
        match (undefined, null) {
            (true, true) => Self::Two,
            (false, false) => Self::None,
            _ => Self::One,
        }
    }
}
