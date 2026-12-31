//! What a function, a member of a bound and a place that is read need of the
//! erased runtime: the part of [`super::carrier_use`] about what is reached
//! through a value of a type parameter, or called with one.

use smelt_hir::FunctionType;

use super::carrier_use::Moves;
use super::coercion::{AdapterPlan, Answer, Argument, ArgumentSource};
use super::*;
use crate::bound_traits::{BoundMemberKind, BoundTrait};

impl FunctionEmitter<'_> {
    /// Whether the function `given`, an argument of type `target` whose type
    /// parameters `bindings` fills, needs the erased runtime to be called as
    /// one: its adapter, if it takes one, may convert what it passes on.
    ///
    /// It is `lent` to the call, or else a value of its own.
    pub(super) fn callback_needs(
        &self,
        given: &Operand,
        target: TypeId,
        lent: bool,
        bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<bool, EmitError> {
        let own = self.operand_ty(given)?;
        if given.place().is_none() || !matches!(self.mir.types.get(own), Some(Type::Function(_))) {
            return Ok(self.is_generic(own)
                || self.is_generic(target)
                || self.move_needs(own, target)?);
        }
        Ok(self
            .with_adapter(given, target, lent, bindings, |asked| {
                self.adapter_needs(asked.plan, asked.wanted.abi, asked.substitution)
            })?
            .unwrap_or(false))
    }

    /// Whether a function value of type `source` needs the erased runtime to be
    /// called as a `target`.
    pub(super) fn function_needs(&self, source: TypeId, target: TypeId) -> Result<bool, EmitError> {
        let (Some(Type::Function(from)), Some(Type::Function(to))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Ok(true);
        };
        if [from, to]
            .into_iter()
            .any(|function| self.is_erased_unknown_rest_function(function))
        {
            return Ok(true);
        }
        let plan = self.plan_between(from, to)?;
        let names = self.current_function_type_params();
        self.adapter_needs(&plan, to, &TypeSubstitution::lexical(&names))
    }

    /// Whether the adapter `plan`, of the function type `declared` whose
    /// parameters `substitution` spells, needs the erased runtime.
    fn adapter_needs(
        &self,
        plan: &AdapterPlan,
        declared: &FunctionType,
        substitution: &TypeSubstitution<'_>,
    ) -> Result<bool, EmitError> {
        for param in &declared.params {
            if self.is_generic(*param)
                && self.rust_type(*param, false, substitution)?.holds_carrier()
            {
                return Ok(true);
            }
        }
        for argument in &plan.arguments {
            if self.adapter_argument_needs(argument)? {
                return Ok(true);
            }
        }
        match plan.answer {
            Answer::Nothing { .. } => Ok(false),
            Answer::Absent { wanted, .. } => Ok(!self.default_is_typed(wanted)),
            Answer::Value { from, wanted } => self.move_needs(from, wanted),
        }
    }

    /// Whether an adapter needs the erased runtime to pass `argument` on.
    pub(super) fn adapter_argument_needs(&self, argument: &Argument) -> Result<bool, EmitError> {
        match argument.from {
            ArgumentSource::Lent { .. } => Ok(false),
            ArgumentSource::Own { declared, .. } => self.move_needs(declared, argument.param),
            ArgumentSource::Missing => Ok(!self.default_is_typed(argument.param)),
            // One of a list that may be shorter, or a new list of some.
            ArgumentSource::Element { item, .. } => {
                Ok(self.holds_generic_or_enum(item) || self.holds_generic_or_enum(argument.param))
            }
            ArgumentSource::Tail { item, wanted, .. } => {
                Ok(self.holds_generic_or_enum(item) || self.holds_generic_or_enum(wanted))
            }
            ArgumentSource::Collected { wanted, .. } => Ok(self.holds_generic_or_enum(wanted)),
        }
    }

    /// Whether the value that stands for one never given, of type `ty`, is one
    /// of the type itself, and not the erased `null`.
    pub(super) fn default_is_typed(&self, ty: TypeId) -> bool {
        if !self.is_generic(ty) {
            return true;
        }
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { name }) => self.current_function_has_type_param(*name),
            Some(Type::Tuple(parts)) => parts.iter().all(|part| self.default_is_typed(*part)),
            Some(Type::Future(answer)) => self.default_is_typed(*answer),
            // A function that answers one.
            Some(Type::Function(signature)) => self.default_is_typed(signature.return_ty),
            Some(Type::Class { args, .. }) => !args.is_empty(),
            Some(Type::List(_) | Type::Set(_) | Type::Dict(..) | Type::Optional(..)) => true,
            _ => false,
        }
    }

    /// The values the read or the call `value` of a member that the bound of a
    /// type parameter declares moves, where the bound's trait answers; `None`
    /// where the member is looked up on the erased value.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "`moves_of` names every operation and sends the ones of a bound here"
    )]
    pub(super) fn bound_moves(
        &self,
        value: &Rvalue,
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        Ok(match value {
            Rvalue::BoundField {
                receiver,
                bound,
                field,
            } => match self
                .bound_trait_member(self.operand_ty(receiver)?, *bound, *field)
                .map(|member| &member.kind)
            {
                Some(BoundMemberKind::Field { ty }) => Some(vec![(*ty, slot)]),
                _ => None,
            },
            Rvalue::BoundMethod {
                receiver,
                bound,
                method,
                args,
                ..
            } => match self
                .bound_trait_member(self.operand_ty(receiver)?, *bound, *method)
                .map(|member| &member.kind)
            {
                Some(BoundMemberKind::Method { params, ret, .. }) => {
                    let mut moves = vec![(*ret, slot)];
                    for (arg, param) in args.iter().zip(params) {
                        moves.push((self.operand_ty(arg)?, *param));
                    }
                    Some(moves)
                }
                _ => None,
            },
            Rvalue::BoundValue { value: held, bound } => self
                .dispatched_trait(self.operand_ty(held)?, *bound)
                .and_then(BoundTrait::upcast)
                .map(|(_, ty)| vec![(ty, slot)]),
            _ => None,
        })
    }

    /// Whether reading `operand` needs the erased runtime: a property or an
    /// item of a value of a type parameter, which nothing declares, is looked
    /// up on its erased copy.
    pub(super) fn read_needs(&self, operand: &Operand) -> Result<bool, EmitError> {
        let (base, index) = match operand.place() {
            Some(Place::Field { base, .. }) => (*base, None),
            Some(Place::Index { base, index, .. }) => (*base, Some(index)),
            Some(Place::Local(_) | Place::Global { .. }) | None => return Ok(false),
        };
        let ty = self.present(self.local_decl(base)?.ty);
        if self.is_generic(ty)
            && matches!(
                self.mir.types.get(ty),
                Some(Type::TypeParam { .. } | Type::IndexedAccess { .. })
            )
        {
            return Ok(true);
        }
        let Some(key) = index else {
            return Ok(false);
        };
        let given = self.operand_ty(key)?;
        // A position is a number, whatever type the program gives it.
        let own = match self.mir.types.get(ty) {
            Some(Type::Dict(own, _)) => *own,
            _ => return Ok(self.holds_generic_or_enum(given) || self.read_needs(key)?),
        };
        Ok(self.move_needs(given, own)? || self.read_needs(key)?)
    }
}
