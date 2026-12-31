//! Which function a value is.
//!
//! JavaScript compares functions by reference. A Rust function value is held in
//! one of three ways ([`FunctionHold`]), and the address of its callback is the
//! same key in each of them. With the identity registry in the program
//! (`Need::FunctionIdentity`) a key goes through `smelt_function_identity_of`, so
//! an adapter of a function is that function here.

use smelt_hir::{Type, TypeId};
use smelt_mir::Operand;

use super::super::FunctionEmitter;
use crate::EmitError;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

/// What is asked of a function value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::emitter) enum FunctionKeyForm {
    /// Its identity key, a `usize`.
    Key,
    /// The `SmeltFunctionToken` a record built from it carries.
    Token,
}

/// How a function value is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::emitter) enum FunctionHold {
    /// A borrowed `&dyn Fn`, which points at the callable itself.
    Borrowed,
    /// A `SmeltErasedFunction`, keyed by the callback in it.
    Erased,
    /// An `Rc` of its own.
    Handle,
}

impl FunctionEmitter<'_> {
    /// How a stored function of type `ty` is held.
    fn stored_function_hold(&self, ty: TypeId) -> Result<FunctionHold, EmitError> {
        Ok(if self.is_erased_callable(ty)? {
            FunctionHold::Erased
        } else {
            FunctionHold::Handle
        })
    }

    /// How the function `operand` is held.
    fn function_hold(&self, operand: &Operand) -> Result<FunctionHold, EmitError> {
        if let Some(local) = operand.local()
            && self.binds_borrowed_callback(local)?
        {
            return Ok(FunctionHold::Borrowed);
        }
        self.stored_function_hold(self.operand_ty(operand)?)
    }

    /// Whether two functions compare by their keys, and not by `Rc::ptr_eq`,
    /// which takes two handles of one type.
    ///
    /// Two types can still hold one function: an adapter between them shares
    /// the identity of the function it wraps, which only the registry knows.
    pub(super) fn functions_compare_by_key(
        &self,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<bool, EmitError> {
        let (left_ty, right_ty) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        let is_function = |ty| matches!(self.mir.types.get(ty), Some(Type::Function(_)));
        if !is_function(left_ty) || !is_function(right_ty) {
            return Ok(false);
        }
        let has_no_handle = |operand: &Operand| -> Result<bool, EmitError> {
            Ok(self.function_hold(operand)? != FunctionHold::Handle
                || self.operand_is_at_slot_abi(operand)?)
        };
        Ok(has_no_handle(lhs)?
            || has_no_handle(rhs)?
            || (left_ty != right_ty && self.context.demand().has(Need::FunctionIdentity)))
    }

    /// The function type `operand` holds and whether it may be absent, or
    /// `None` when it is neither a function nor an optional one.
    pub(in crate::emitter) fn function_slot(
        &self,
        operand: &Operand,
    ) -> Result<Option<(TypeId, bool)>, EmitError> {
        let ty = self.operand_ty(operand)?;
        let (present, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        Ok(
            matches!(self.mir.types.get(present), Some(Type::Function(_)))
                .then_some((present, undefined || null)),
        )
    }

    /// `===` of two functions by their keys.
    pub(super) fn write_function_keys_equality(
        &self,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let left = self.function_identity_key_text(lhs, FunctionKeyForm::Key)?;
        let right = self.function_identity_key_text(rhs, FunctionKeyForm::Key)?;
        Ok(self.same_function_key(&left, &right))
    }

    /// Whether two references to stored functions of type `ty` are one function.
    pub(super) fn write_stored_functions_equality(
        &self,
        left: &RustExpr,
        right: &RustExpr,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let left_key = self.function_reference_key(left, ty)?;
        let right_key = self.function_reference_key(right, ty)?;
        Ok(self.same_function_key(&left_key, &right_key))
    }

    /// Whether two keys are of one function.
    pub(in crate::emitter) fn same_function_key(&self, left: &str, right: &str) -> RustExpr {
        RustExpr::loose(if self.context.demand().has(Need::FunctionIdentity) {
            format!("smelt_function_identity_of({left}) == smelt_function_identity_of({right})")
        } else {
            format!("({left}) == ({right})")
        })
    }

    /// `===` of two handles of the function type `ty`, by the `Rc` they share.
    ///
    /// A local closure keeps its own Rust type, and `Rc::ptr_eq` takes two of
    /// one, so each is first held as the common `Rc<dyn Fn(..)>`. That coercion
    /// keeps the allocation.
    pub(in crate::emitter) fn write_function_handles_equality(
        &self,
        left: &RustExpr,
        right: &RustExpr,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let fn_ty = self.rendered_type(ty)?;
        let compare = if self.context.demand().has(Need::FunctionIdentity) {
            RustExpr::path("smelt_same_function_identity")
        } else {
            RustExpr::loose("::std::rc::Rc::ptr_eq")
        };
        Ok(compare.postfix(format!(
            "(&{{ let smelt_lhs_fn: {fn_ty} = {}; smelt_lhs_fn }}, &{{ let smelt_rhs_fn: {fn_ty} = {}; smelt_rhs_fn }})",
            left.cloned_value().delimited(),
            right.cloned_value().delimited(),
        )))
    }

    /// The identity key behind `reference`, a reference to a stored function
    /// value of type `function_ty`.
    pub(in crate::emitter) fn function_reference_key(
        &self,
        reference: &RustExpr,
        function_ty: TypeId,
    ) -> Result<String, EmitError> {
        Ok(match self.stored_function_hold(function_ty)? {
            FunctionHold::Erased => format!(
                "::std::rc::Rc::as_ptr(&{reference}.callback) as *const () as usize",
                reference = reference.tight()
            ),
            FunctionHold::Handle | FunctionHold::Borrowed => format!(
                "::std::rc::Rc::as_ptr({reference}) as *const () as usize",
                reference = reference.delimited()
            ),
        })
    }

    /// The identity key of a function slot as an `Option<usize>`, `None` for
    /// an absent value.
    pub(in crate::emitter) fn optional_function_key(
        &self,
        operand: &Operand,
    ) -> Result<String, EmitError> {
        let key = match self.function_slot(operand)? {
            Some((function_ty, true)) => {
                let (_, undefined, null) = smelt_hir::type_normalize::peel_optional(
                    &self.mir.types,
                    self.operand_ty(operand)?,
                );
                format!(
                    "{text}{present}.map(|smelt_fn| {pointer})",
                    text = self.operand_value_place_expr(operand)?.tight(),
                    // `null` beside `undefined` is a second `Option`.
                    present = if undefined && null {
                        ".as_ref().and_then(Option::as_ref)"
                    } else {
                        ".as_ref()"
                    },
                    pointer =
                        self.function_reference_key(&RustExpr::path("smelt_fn"), function_ty)?
                )
            }
            _ => format!(
                "Some({})",
                self.function_identity_key_text(operand, FunctionKeyForm::Key)?
            ),
        };
        Ok(if self.context.demand().has(Need::FunctionIdentity) {
            format!("{key}.map(smelt_function_identity_of)")
        } else {
            key
        })
    }

    /// The token a record built from the function `text`, of type `function_ty`,
    /// carries ([`FunctionKeyForm::Token`]).
    pub(in crate::emitter) fn function_reference_token(
        &self,
        text: &RustExpr,
        function_ty: TypeId,
    ) -> Result<String, EmitError> {
        Ok(Self::function_token(
            self.stored_function_hold(function_ty)?,
            text,
        ))
    }

    /// The token of the function `text`, held as `hold` says.
    fn function_token(hold: FunctionHold, text: &RustExpr) -> String {
        let token = crate::function_identity::FUNCTION_TOKEN_TYPE;
        match hold {
            FunctionHold::Borrowed => format!("{token}::of_borrowed({})", text.delimited()),
            FunctionHold::Erased => format!("{token}::of(&{}.callback)", text.tight()),
            FunctionHold::Handle => format!("{token}::of(&{})", text.tight()),
        }
    }

    /// The identity key of the function value `operand` (`usize`), or, for
    /// [`FunctionKeyForm::Token`], the `SmeltFunctionToken` a record built from
    /// it carries ([`crate::function_identity`]).
    pub(in crate::emitter) fn function_identity_key_text(
        &self,
        operand: &Operand,
        form: FunctionKeyForm,
    ) -> Result<String, EmitError> {
        let hold = self.function_hold(operand)?;
        let text = if hold == FunctionHold::Handle {
            self.operand_value_place_expr(operand)?
        } else {
            self.operand_expr(operand)?
        };
        if form == FunctionKeyForm::Token {
            return Ok(Self::function_token(hold, &text));
        }
        Ok(match hold {
            FunctionHold::Borrowed => format!(
                "(({text}) as *const _ as *const () as usize)",
                text = text.delimited()
            ),
            FunctionHold::Erased => format!(
                "::std::rc::Rc::as_ptr(&{text}.callback) as *const () as usize",
                text = text.tight()
            ),
            FunctionHold::Handle => format!(
                "::std::rc::Rc::as_ptr(&{text}) as *const () as usize",
                text = text.tight()
            ),
        })
    }
}
