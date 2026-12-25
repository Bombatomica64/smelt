//! Whether a class member answers the member of the interface it implements.
//!
//! The type checker has compared the two in full before lowering starts, and a
//! declared type may stand in many shapes for another (`Square` for the `Shape`
//! it implements, a class whose method returns itself for an interface whose
//! method returns the interface). So this check only refuses what no program
//! that type-checks can hold: two different scalars, a container of another
//! kind, a declared type without a member the other one requires.

use crate::lowering::{FunctionType, ModuleBuilder, Type};
use smelt_hir::{Function, TypeId};

/// The part of a callable member's signature a caller depends on, whether it is
/// written as a method or as a property holding a function.
#[derive(Debug, Clone)]
pub(super) struct CallableSignature {
    /// The parameters, without the receiver.
    params: Vec<TypeId>,
    /// The index of the rest parameter in `params`.
    rest: Option<usize>,
    /// How many leading arguments a call must pass.
    required: usize,
    /// What a call answers.
    return_ty: TypeId,
}

impl CallableSignature {
    /// The signature of a value of function type.
    pub(super) fn of_function_type(function: &FunctionType) -> Self {
        Self {
            params: function.params.clone(),
            rest: function.rest,
            required: function.required_params.unwrap_or(function.params.len()),
            return_ty: function.return_ty,
        }
    }

    /// The signature a method declares in an interface or as `abstract`.
    pub(super) fn of_method_signature(method: &smelt_hir::MethodSig) -> Self {
        Self {
            params: method.params.iter().map(|param| param.ty).collect(),
            rest: method.rest,
            required: method.required_params.unwrap_or(method.params.len()),
            return_ty: method.return_ty,
        }
    }
}

impl ModuleBuilder<'_> {
    /// The signature of a class method, without its receiver.
    pub(super) fn method_signature(&self, method: &Function) -> CallableSignature {
        let params = method
            .params
            .iter()
            .filter(|param| self.ctx.krate.symbols.get(param.name) != Some("this"))
            .map(|param| param.ty)
            .collect::<Vec<_>>();
        let receivers = method.params.len() - params.len();
        CallableSignature {
            required: method.required_params.unwrap_or(params.len()),
            rest: method.rest.map(|rest| rest.saturating_sub(receivers)),
            params,
            return_ty: method.return_ty,
        }
    }

    /// Whether a member of type `actual` answers one declared `required`.
    pub(super) fn member_type_answers(&self, actual: TypeId, required: TypeId) -> bool {
        if self.type_assignable_to(actual, required) {
            return true;
        }
        let types = &self.ctx.krate.types;
        let (Some(actual_ty), Some(required_ty)) = (
            types.get(self.type_param_constraint_or_self(actual)),
            types.get(self.type_param_constraint_or_self(required)),
        ) else {
            return false;
        };
        match (actual_ty, required_ty) {
            (Type::Union(arms), _) => arms
                .iter()
                .all(|arm| self.member_type_answers(*arm, required)),
            (_, Type::Union(arms)) => arms
                .iter()
                .any(|arm| self.member_type_answers(actual, *arm)),
            (Type::Optional(held, _), Type::Optional(wanted, _))
            | (Type::List(held), Type::List(wanted))
            | (Type::Set(held), Type::Set(wanted))
            | (Type::Future(held), Type::Future(wanted)) => {
                self.member_type_answers(*held, *wanted)
            }
            (_, Type::Optional(wanted, _)) => self.member_type_answers(actual, *wanted),
            (Type::Tuple(held), Type::Tuple(wanted)) => {
                held.len() == wanted.len()
                    && held
                        .iter()
                        .zip(wanted)
                        .all(|(item, slot)| self.member_type_answers(*item, *slot))
            }
            (Type::Tuple(held), Type::List(wanted)) => held
                .iter()
                .all(|item| self.member_type_answers(*item, *wanted)),
            (
                Type::Dict(held_key, held) | Type::JsMap(held_key, held),
                Type::Dict(wanted_key, wanted) | Type::JsMap(wanted_key, wanted),
            ) => {
                self.member_type_answers(*held_key, *wanted_key)
                    && self.member_type_answers(*held, *wanted)
            }
            (
                Type::Generator {
                    is_async: held_async,
                    yield_ty: held_yield,
                    return_ty: held_return,
                    ..
                },
                Type::Generator {
                    is_async: wanted_async,
                    yield_ty: wanted_yield,
                    return_ty: wanted_return,
                    ..
                },
            ) => {
                held_async == wanted_async
                    && self.member_type_answers(*held_yield, *wanted_yield)
                    && self.member_type_answers(*held_return, *wanted_return)
            }
            (Type::Function(held), Type::Function(wanted)) => self.signature_answers(
                &CallableSignature::of_function_type(held),
                &CallableSignature::of_function_type(wanted),
            ),
            (Type::Class { .. }, Type::Class { .. }) => {
                self.declares_members_of(actual, required)
            }
            // `length` of a string answers `interface Sized { length: number }`.
            (_, Type::Class { .. }) => true,
            _ => false,
        }
    }

    /// Whether a callable member of signature `actual` answers a call written
    /// against `required`.
    ///
    /// TypeScript compares a method's parameters in either direction, ignores
    /// the arguments the method does not declare, lets it declare further
    /// optional ones, and drops an answer nobody asked for (`void`).
    pub(super) fn signature_answers(
        &self,
        actual: &CallableSignature,
        required: &CallableSignature,
    ) -> bool {
        let passes_enough = required.rest.is_some() || actual.required <= required.params.len();
        let positions = actual.params.len().max(required.params.len());
        let takes_each = (0..positions).all(|index| {
            let (Some(taken), Some(passed)) = (
                self.argument_type_at(actual, index),
                self.argument_type_at(required, index),
            ) else {
                return true;
            };
            self.member_type_answers(passed, taken) || self.member_type_answers(taken, passed)
        });
        let drops_answer = self
            .ctx
            .krate
            .types
            .get(required.return_ty)
            .is_some_and(Type::is_bare_absent);
        passes_enough
            && takes_each
            && (drops_answer || self.member_type_answers(actual.return_ty, required.return_ty))
    }

    /// The type of the argument at `index`: a rest parameter's element from its
    /// own position on.
    fn argument_type_at(&self, signature: &CallableSignature, index: usize) -> Option<TypeId> {
        let Some(rest) = signature.rest.filter(|rest| index >= *rest) else {
            return signature.params.get(index).copied();
        };
        let list = signature.params.get(rest).copied()?;
        match self.ctx.krate.types.get(list) {
            Some(Type::List(element)) => Some(*element),
            _ => None,
        }
    }

    /// Whether the declared type `actual` has every member the declared type
    /// `required` cannot do without. A type whose members are not all known
    /// here (a host class, one declared further down) is not found wanting.
    fn declares_members_of(&self, actual: TypeId, required: TypeId) -> bool {
        let (Some(held), Some(wanted)) = (self.member_names(actual), self.member_names(required))
        else {
            return true;
        };
        wanted
            .iter()
            .filter(|member| !member.optional)
            .all(|member| held.iter().any(|candidate| candidate.name == member.name))
    }

    /// The members of a declared class or interface, or `None` when they are
    /// not all known here.
    fn member_names(&self, ty: TypeId) -> Option<Vec<MemberName>> {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        if let Some(interface) = self.find_interface(*name) {
            return Some(
                interface
                    .fields
                    .iter()
                    .map(|field| MemberName {
                        name: field.name,
                        optional: field.optional,
                    })
                    .collect(),
            );
        }
        let members = self.instance_members(self.find_class(*name)?);
        (!members.open).then(|| {
            members
                .names(&self.ctx.krate.items)
                .map(|name| MemberName {
                    name,
                    optional: false,
                })
                .collect()
        })
    }
}

/// A member of a declared type.
struct MemberName {
    /// The member's name.
    name: smelt_hir::Symbol,
    /// Whether an instance may leave it out (`tag?: string`).
    optional: bool,
}
