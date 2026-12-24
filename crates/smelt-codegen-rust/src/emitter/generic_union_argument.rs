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

use super::union::union_name;
use super::*;
use crate::generic_bindings::{CalleeTypeParamBindings, substituted_type_id_interning};
use crate::rust::RustExpr;

/// An argument's type, and the arms of the parameter it meets.
struct UnionArgument {
    /// The union the parameter declares.
    union_ty: TypeId,
    /// Whether the parameter is that union or absent.
    optional: bool,
    /// Its arms at the call's bindings, in order.
    arms: Vec<TypeId>,
    /// Whether the call binds nothing: each of the callee's parameters in an
    /// arm is the erased carrier, and an argument of the arm's shape converts.
    erased: bool,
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
        self.union_argument(declared, bindings)
            .is_some_and(|parameter| self.argument_enters(&parameter, actual))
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
            .union_argument(declared, bindings)
            .filter(|parameter| self.argument_enters(parameter, actual))
        else {
            return Ok(None);
        };
        if !parameter.optional {
            return self.wrapped_in_arm(value, actual, &parameter).map(Some);
        }
        Ok(Some(match self.mir.types.get(actual) {
            Some(Type::None(_)) => RustExpr::path("None"),
            Some(Type::Optional(present, _)) => {
                let wrapped =
                    self.wrapped_in_arm(&RustExpr::path("smelt_present"), *present, &parameter)?;
                value.postfix(format!(".map(|smelt_present| {})", wrapped.delimited()))
            }
            _ => {
                let wrapped = self.wrapped_in_arm(value, actual, &parameter)?;
                RustExpr::opaque(format!("Some({})", wrapped.delimited()))
            }
        }))
    }

    /// The parameter `declared` at `bindings`, when it is a generic union of its
    /// callee, or one or `undefined`.
    fn union_argument(
        &self,
        declared: TypeId,
        bindings: &CalleeTypeParamBindings,
    ) -> Option<UnionArgument> {
        let (union_ty, optional) =
            if let Type::Optional(present, _) = self.mir.types.get(declared)? {
                (*present, true)
            } else {
                (declared, false)
            };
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
            optional,
            arms,
            erased,
        })
    }

    /// Whether every value of type `actual` enters one arm of `parameter`.
    fn argument_enters(&self, parameter: &UnionArgument, actual: TypeId) -> bool {
        match self.mir.types.get(actual) {
            Some(Type::None(_)) => parameter.optional,
            Some(Type::Optional(present, _)) => {
                parameter.optional && self.present_enters(parameter, *present)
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
    /// own type, or the only one it is wrapped or seen in place as.
    fn arm_entered(&self, parameter: &UnionArgument, source: TypeId) -> Option<(usize, TypeId)> {
        let arms = || parameter.arms.iter().copied().enumerate();
        if let Some(own) = arms().find(|(_, arm)| *arm == source) {
            return Some(own);
        }
        let mut entered = arms().filter(|(_, arm)| {
            crate::generic_bindings::injects(self.mir, self.function.language, source, *arm)
                || self.record_fits(source, *arm)
                || parameter.erased && self.union_member_shape_matches_source(source, *arm)
        });
        entered.next().filter(|_| entered.next().is_none())
    }

    /// `value`, of type `source`, in the arm of `parameter` it enters.
    fn wrapped_in_arm(
        &self,
        value: &RustExpr,
        source: TypeId,
        parameter: &UnionArgument,
    ) -> Result<RustExpr, EmitError> {
        let own = self.concrete_union_members(parameter.union_ty);
        if source == parameter.union_ty && own == Some(parameter.arms.as_slice()) {
            return Ok(value.to_owned());
        }
        let enum_name = union_name(parameter.union_ty);
        let wrapped = |held: &RustExpr, held_ty: TypeId| {
            let (index, arm) = self.arm_entered(parameter, held_ty).ok_or_else(|| {
                EmitError::new("an argument enters no arm of its callee's generic union")
            })?;
            let converted = self.rendered_at_type(held, held_ty, arm, &self.render_scope())?;
            Ok::<_, EmitError>(format!("{enum_name}::M{index}({})", converted.delimited()))
        };
        if self.arm_entered(parameter, source).is_some() {
            return wrapped(value, source).map(RustExpr::opaque);
        }
        let source_name = union_name(source);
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
