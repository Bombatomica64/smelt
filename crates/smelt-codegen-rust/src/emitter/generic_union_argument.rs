//! Arguments passed where the callee declares one of its own generic unions.
//!
//! ```ts
//! function set<T>(o: Box<T> | Record<string, T>, next: T): void { o.v = next; }
//! ```
//!
//! emits `fn set<T>(o: SmeltUnion12<T>, next: T)`. A call at `T = number` hands
//! over that enum at `f64`. No type of the program names it (the union of
//! `Box<number>` and `Record<string, number>` is another enum, if the program has
//! it at all), so the argument is wrapped arm by arm: a `Box<number>` in
//! `SmeltUnion12::M0`, and a union in the arm for each of its own.

use super::*;
use crate::generic_bindings::{
    CalleeTypeParamBindings, TypeParamBinding, substituted_type_id_interning,
};
use crate::rust::RustExpr;
use crate::union_instances::UnionInstance;

/// An argument's type, and the arms of the parameter it meets.
struct UnionArgument {
    /// The union the parameter declares.
    union_ty: TypeId,
    /// The absent values the parameter also takes, outermost first: a
    /// `v?: T[] | T | null` is an `Option<Option<SmeltUnionN<T>>>`.
    absences: Vec<smelt_hir::Absence>,
    /// Its arms at the call's bindings, in order.
    arms: Vec<TypeId>,
    /// Whether the call binds nothing: each of the callee's parameters in an
    /// arm is the erased carrier, and an argument of the arm's shape converts.
    erased: bool,
}

impl crate::generic_bindings::UnionStorage for FunctionEmitter<'_> {
    fn is_stored_union(&self, ty: TypeId) -> bool {
        self.context.is_stored_union(self.mir, ty)
    }

    fn enum_instance(&self, ty: TypeId) -> Option<&UnionInstance> {
        self.context.field_union(self.mir, ty)
    }
}

/// Where a parameter keeps an absent value it is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AbsentPlace {
    /// The `None` of this one of its `Option`s, counted from the outermost.
    Layer(usize),
    /// The arm at this position, whose type at the call is absent itself: `null`
    /// for a `Set<T> | T | undefined` at `T = number | null`.
    Arm(usize),
}

impl UnionArgument {
    /// The type of the arm at `position`.
    fn arm(&self, position: usize) -> Result<TypeId, EmitError> {
        self.arms
            .get(position)
            .copied()
            .ok_or_else(|| EmitError::new("a generic union has no such arm"))
    }
}

/// `value` in `depth` layers of `Some`.
fn present_in(depth: usize, value: &RustExpr) -> RustExpr {
    (0..depth).fold(value.clone(), |inner, _| {
        RustExpr::opaque(format!("Some({})", inner.delimited()))
    })
}

impl FunctionEmitter<'_> {
    /// Whether an argument of type `actual` enters the parameter `declared`, a
    /// generic union of the callee at `bindings`, as the object it is.
    pub(super) fn enters_generic_union(
        &self,
        declared: TypeId,
        actual: TypeId,
        bindings: &CalleeTypeParamBindings,
    ) -> bool {
        self.union_parameter(declared, bindings)
            .is_some_and(|parameter| self.argument_enters(&parameter, actual))
    }

    /// What the type parameters of a callee are in the generic union `declared`
    /// its callback slot answers, when what the callback answers, of type
    /// `actual`, enters it: `bindings`, or erased where the call gives none.
    ///
    /// The program's own union at those types is another enum, so the answer is
    /// wrapped arm by arm as an argument is.
    pub(super) fn callback_union_bindings(
        &self,
        actual: TypeId,
        declared: TypeId,
        bindings: Option<&CalleeTypeParamBindings>,
    ) -> Option<CalleeTypeParamBindings> {
        if actual == declared || !self.is_generic_union(declared) {
            return None;
        }
        let known = bindings.cloned().or_else(|| {
            let mut names = HashSet::new();
            crate::generic_bindings::collect_type_param_occurrences(self.mir, declared, &mut names);
            names.retain(|name| !self.current_function_has_type_param(*name));
            (!names.is_empty()).then(|| CalleeTypeParamBindings::all_erased(names))
        })?;
        self.enters_generic_union(declared, actual, &known)
            .then_some(known)
    }

    /// Whether the callback `actual` answers the generic union its slot
    /// `declared` does, each arm at its type under `bindings`, and takes what
    /// the slot gives it. It is then evidence for the type parameters.
    pub(super) fn callback_answers_union(
        &self,
        declared: TypeId,
        actual: TypeId,
        bindings: &CalleeTypeParamBindings,
    ) -> bool {
        let (Some(Type::Function(slot)), Some(Type::Function(callback))) =
            (self.mir.types.get(declared), self.mir.types.get(actual))
        else {
            return false;
        };
        let (Some(parameter), Some(answered)) = (
            self.union_parameter(slot.return_ty, bindings),
            self.concrete_union_members(callback.return_ty),
        ) else {
            return false;
        };
        parameter.absences.is_empty()
            && parameter.arms == answered
            && crate::generic_bindings::callback_takes_slot(self.mir, slot, callback, bindings)
    }

    /// Whether `declared`, a type of the callee, is at `bindings` the Rust type
    /// that stores `actual`, with a union somewhere in it: the argument is then
    /// passed as it is, and a list of unions stays the caller's list.
    ///
    /// Two unions are one Rust type when one enum stores both
    /// ([`EmitContext::union_instance`]) and its arguments are. Everything else
    /// is compared part by part, like
    /// [`crate::generic_bindings::substitution_matches`], which has no type to
    /// name a substituted union by.
    pub(super) fn is_stored_as_instance(
        &self,
        declared: TypeId,
        actual: TypeId,
        bindings: &CalleeTypeParamBindings,
    ) -> bool {
        let types = &self.mir.types;
        let (Some(pattern), Some(held)) = (types.get(declared), types.get(actual)) else {
            return false;
        };
        match (pattern, held) {
            (Type::TypeParam { name }, _) => match bindings.get(*name) {
                Some(TypeParamBinding::Concrete(bound)) => bound == actual,
                _ => false,
            },
            (Type::Union(_), Type::Union(_)) => {
                let (Some(own), Some(other)) = (
                    self.context.field_union(self.mir, declared),
                    self.context.field_union(self.mir, actual),
                ) else {
                    return crate::generic_bindings::substitution_matches(
                        self.mir, declared, actual, bindings,
                    );
                };
                own.generic == other.generic
                    && own.arguments().all(|(name, argument)| {
                        other.argument(name).is_some_and(|passed| {
                            self.is_stored_as_instance(argument, passed, bindings)
                        })
                    })
            }
            _ => {
                let mut parts = held.children();
                pattern
                    .try_map_children(|child| {
                        parts
                            .next()
                            .filter(|part| self.is_stored_as_instance(child, *part, bindings))
                    })
                    .is_some_and(|rebuilt| rebuilt == *held)
            }
        }
    }

    /// The type at which the argument of type `source` is passed to the
    /// parameter `declared` as it is ([`Self::is_stored_as_instance`]): its own,
    /// or the present one of an optional the program checked.
    pub(super) fn passed_as_stored(
        &self,
        declared: TypeId,
        source: TypeId,
        bindings: &CalleeTypeParamBindings,
    ) -> Option<TypeId> {
        let present = match self.mir.types.get(source) {
            Some(Type::Optional(present, _))
                if !matches!(self.mir.types.get(declared), Some(Type::Optional(..))) =>
            {
                *present
            }
            _ => source,
        };
        self.is_stored_as_instance(declared, present, bindings)
            .then_some(present)
    }

    /// The argument `operand` for the generic union `declared`, and its type. An
    /// element read (`f(items[i])`) for a parameter that may be absent is an
    /// optional: the element may be missing.
    pub(super) fn union_argument_value(
        &self,
        operand: &Operand,
        declared: TypeId,
    ) -> Result<(RustExpr, TypeId), EmitError> {
        let source = self.operand_ty(operand)?;
        let optional = |ty| matches!(self.mir.types.get(ty), Some(Type::Optional(..)));
        if optional(declared)
            && !optional(source)
            && let Some(read) = self.optional_element_read_expr(operand, source)?
        {
            let absence = smelt_hir::Absence::Undefined;
            let read_ty = self.mir.types.intern_late(Type::Optional(source, absence));
            return Ok((read, read_ty));
        }
        Ok((self.value_at_type(operand, source)?, source))
    }

    /// `value`, an argument of type `actual`, as the parameter `declared`, a
    /// generic union of the callee at `bindings`. `None` when it does not enter
    /// one ([`Self::enters_generic_union`]).
    pub(super) fn generic_union_argument_expr(
        &self,
        value: &RustExpr,
        actual: TypeId,
        declared: TypeId,
        bindings: &CalleeTypeParamBindings,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(parameter) = self
            .union_parameter(declared, bindings)
            .filter(|parameter| self.argument_enters(parameter, actual))
        else {
            return Ok(None);
        };
        self.in_absences(value, actual, (&parameter, &parameter.absences), bindings)
            .map(Some)
    }

    /// Where `parameter`, with the `Option`s of `absences` left, keeps `absent`:
    /// in its own `Option`, else in the arm that can be it, else in the outermost
    /// `Option`.
    fn absent_place(
        &self,
        parameter: &UnionArgument,
        absences: &[smelt_hir::Absence],
        absent: smelt_hir::Absence,
    ) -> Option<AbsentPlace> {
        let own = absences.iter().position(|own| *own == absent);
        let arm = || {
            let mut arms = parameter.arms.iter();
            arms.position(|arm| self.admits_absence(*arm, absent))
        };
        own.map(AbsentPlace::Layer)
            .or_else(|| arm().map(AbsentPlace::Arm))
            .or_else(|| (!absences.is_empty()).then_some(AbsentPlace::Layer(0)))
    }

    /// The absent value `absent` as `parameter`, with the `Option`s of `absences`
    /// left.
    fn absent_argument(
        &self,
        (parameter, absences): (&UnionArgument, &[smelt_hir::Absence]),
        absent: smelt_hir::Absence,
    ) -> Result<RustExpr, EmitError> {
        match self.absent_place(parameter, absences, absent) {
            Some(AbsentPlace::Layer(depth)) => Ok(present_in(depth, &RustExpr::path("None"))),
            Some(AbsentPlace::Arm(position)) => {
                let held = self.absent_value_at(parameter.arm(position)?, absent)?;
                let enum_name = self.union_name(parameter.union_ty);
                let wrapped =
                    RustExpr::opaque(format!("{enum_name}::M{position}({})", held.delimited()));
                Ok(present_in(absences.len(), &wrapped))
            }
            None => Err(EmitError::new("an absent argument enters no arm")),
        }
    }

    /// `value`, of type `actual`, in the `Option`s of `absences` around the enum
    /// of `parameter`: an absent value in the one it is the absence of, or in the
    /// arm it is a value of.
    fn in_absences(
        &self,
        value: &RustExpr,
        actual: TypeId,
        (parameter, absences): (&UnionArgument, &[smelt_hir::Absence]),
        bindings: &CalleeTypeParamBindings,
    ) -> Result<RustExpr, EmitError> {
        let left = (parameter, absences);
        let present_value = RustExpr::path("smelt_present");
        match self.mir.types.get(actual) {
            Some(Type::None(absent)) => return self.absent_argument(left, *absent),
            Some(&Type::Optional(present, absent)) => {
                match self.absent_place(parameter, absences, absent) {
                    Some(AbsentPlace::Layer(0)) => {
                        let within = (parameter, absences.get(1..).unwrap_or_default());
                        let converted =
                            self.in_absences(&present_value, present, within, bindings)?;
                        return Ok(value
                            .postfix(format!(".map(|smelt_present| {})", converted.delimited())));
                    }
                    Some(AbsentPlace::Arm(_)) if !self.is_held_whole(left, actual) => {
                        let converted =
                            self.in_absences(&present_value, present, left, bindings)?;
                        return Ok(RustExpr::atom(format!(
                            "match {} {{ None => {}, Some(smelt_present) => {} }}",
                            value.delimited(),
                            self.absent_argument(left, absent)?.delimited(),
                            converted.delimited()
                        )));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        let Some((_, inner)) = absences.split_first() else {
            return self.wrapped_in_arm(value, actual, parameter, bindings);
        };
        let within = (parameter, inner);
        let converted = self.in_absences(value, actual, within, bindings)?;
        Ok(RustExpr::opaque(format!("Some({})", converted.delimited())))
    }

    /// Whether `actual`, an optional, enters one arm of `parameter` as it is, and
    /// none of its absent values has an `Option` of its own in `absences`.
    fn is_held_whole(
        &self,
        (parameter, absences): (&UnionArgument, &[smelt_hir::Absence]),
        actual: TypeId,
    ) -> bool {
        let (_, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.mir.types, actual);
        let has_layer = absences.iter().any(|own| match own {
            smelt_hir::Absence::Undefined => undefined,
            smelt_hir::Absence::Null => null,
            // `NotImplemented` is an answer, which `peel_optional` leaves in place.
            smelt_hir::Absence::Declined => false,
        });
        !has_layer && self.arm_entered(parameter, actual).is_some()
    }

    /// The parameter `declared` at `bindings`, when it is a generic union of its
    /// callee, or one that may be absent.
    fn union_parameter(
        &self,
        declared: TypeId,
        bindings: &CalleeTypeParamBindings,
    ) -> Option<UnionArgument> {
        let mut union_ty = declared;
        let mut absences = Vec::new();
        while let Type::Optional(present, absence) = self.mir.types.get(union_ty)? {
            union_ty = *present;
            absences.push(*absence);
        }
        if !self.is_generic_union(union_ty) {
            return None;
        }
        let carrier = self.mir.types.intern_late(Type::Unknown);
        let erased = !bindings.all_concrete();
        let pinned = bindings.erased_pinned_to(carrier);
        let arms = self
            .concrete_union_members(union_ty)?
            .iter()
            .map(|arm| substituted_type_id_interning(self.mir, *arm, &pinned))
            .collect::<Option<Vec<_>>>()?;
        Some(UnionArgument {
            union_ty,
            absences,
            arms,
            erased,
        })
    }

    /// Whether every value of type `actual` enters one arm of `parameter`, or
    /// is an absent value it takes.
    fn argument_enters(&self, parameter: &UnionArgument, actual: TypeId) -> bool {
        self.enters_within(parameter, &parameter.absences, actual)
    }

    /// [`Self::argument_enters`] with the `Option`s of `absences` left.
    fn enters_within(
        &self,
        parameter: &UnionArgument,
        absences: &[smelt_hir::Absence],
        actual: TypeId,
    ) -> bool {
        match self.mir.types.get(actual) {
            Some(Type::None(absent)) => self.absent_place(parameter, absences, *absent).is_some(),
            Some(Type::Optional(present, absent)) => {
                let left = match self.absent_place(parameter, absences, *absent) {
                    Some(AbsentPlace::Layer(depth)) => {
                        absences.get(depth.saturating_add(1)..).unwrap_or_default()
                    }
                    Some(AbsentPlace::Arm(_)) => absences,
                    None => return self.present_enters(parameter, actual),
                };
                self.enters_within(parameter, left, *present)
                    || self.is_held_whole((parameter, absences), actual)
            }
            _ => self.present_enters(parameter, actual),
        }
    }

    /// [`Self::argument_enters`] for a value that is not absent.
    fn present_enters(&self, parameter: &UnionArgument, actual: TypeId) -> bool {
        self.arm_entered(parameter, actual).is_some()
            || self.concrete_union_members(actual).is_some_and(|members| {
                members
                    .iter()
                    .all(|member| self.arm_entered(parameter, *member).is_some())
            })
    }

    /// The one arm of `parameter` a value of type `source` enters: the arm of its
    /// own type (at the erased arguments of an erased call), the only one it is wrapped or seen in place as, or, when there is
    /// none, the arm that stores any value (`Partial<T>` at an erased `T`).
    fn arm_entered(&self, parameter: &UnionArgument, source: TypeId) -> Option<(usize, TypeId)> {
        let arms = || parameter.arms.iter().copied().enumerate();
        if let Some(own) = arms().find(|(_, arm)| *arm == source) {
            return Some(own);
        }
        // The arm of its own record at other arguments, whatever other arm it
        // has the properties of.
        if parameter.erased
            && let Some(own) = self.union_member_same_nominal(source, &parameter.arms)
        {
            return Some(own);
        }
        let mut entered = arms().filter(|(_, arm)| {
            crate::generic_bindings::injects(self.mir, self.function.language, source, *arm)
                || self.record_fits(source, *arm)
                || parameter.erased && self.union_member_shape_matches_source(source, *arm)
        });
        let first = entered.next();
        if first.is_some() {
            return first.filter(|_| entered.next().is_none());
        }
        let types = &self.mir.types;
        let is_erased = |ty: TypeId| types.get(types.stored(ty)) == Some(&Type::Unknown);
        // An erased value is routed by its tag, not by its type.
        (!is_erased(source))
            .then(|| arms().find(|(_, arm)| is_erased(*arm)))
            .flatten()
    }

    /// `value`, of type `source`, in the arm of `parameter` it enters.
    fn wrapped_in_arm(
        &self,
        value: &RustExpr,
        source: TypeId,
        parameter: &UnionArgument,
        bindings: &CalleeTypeParamBindings,
    ) -> Result<RustExpr, EmitError> {
        let own = self.concrete_union_members(parameter.union_ty);
        if source == parameter.union_ty && own == Some(parameter.arms.as_slice()) {
            return Ok(value.to_owned());
        }
        let enum_name = self.union_name(parameter.union_ty);
        let wrapped = |held: &RustExpr, held_ty: TypeId| {
            let (index, arm) = self.arm_entered(parameter, held_ty).ok_or_else(|| {
                EmitError::new("an argument enters no arm of its callee's generic union")
            })?;
            let at_arm = self.rendered_at_type(held, held_ty, arm, &self.render_scope())?;
            // A callback arm takes a bare `T` by reference (`Fn(&T)`), which
            // its type at the bindings alone does not say.
            let converted = match own.and_then(|arms| arms.get(index)) {
                Some(declared) if !parameter.erased => {
                    let caller_scope = self.current_function_type_params();
                    let given = TypeSubstitution::lexical(&caller_scope);
                    let slot = TypeSubstitution::lexical(&caller_scope).with_bindings(bindings);
                    self.slot_abi_bridge(&at_arm, (arm, &given), (*declared, &slot))?
                }
                _ => at_arm,
            };
            Ok::<_, EmitError>(format!("{enum_name}::M{index}({})", converted.delimited()))
        };
        if self.arm_entered(parameter, source).is_some() {
            return wrapped(value, source).map(RustExpr::opaque);
        }
        let source_name = self.union_name(source);
        let arms = self
            .concrete_union_members(source)
            .unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(index, member)| {
                let converted = wrapped(&RustExpr::path("value"), *member)?;
                Ok(format!("{source_name}::M{index}(value) => {converted}"))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        Ok(RustExpr::atom(format!(
            "match {} {{ {} }}",
            value.delimited(),
            arms.join(", ")
        )))
    }
}
