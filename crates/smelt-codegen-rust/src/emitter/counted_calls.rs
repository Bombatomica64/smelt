//! Calls through a typed function that omit arguments, where the function may
//! ask how many it was given.
//!
//! `f: (a?: number) => number` is a `Fn(Option<f64>) -> f64`, and `f()` and
//! `f(undefined)` both pass it `None`. To a function that reads
//! `arguments.length`, or the length of a rest list, they are two calls. Such a
//! function takes a list, and the adapter that makes it an `f` remembers it
//! whole (`smelt_register_narrowed_callable`, `coercion::adapter_plan::Tie`). A
//! call that passes every argument calls the adapter. One that omits some calls
//! the whole function, when there is one, with the arguments it has.
//!
//! # Requirements
//!
//! Behavior: a function receives as many arguments as the call writes, in a
//! typed slot as anywhere else.
//!
//! Type preservation: only a call that omits an argument, in a program where some
//! function counts them ([`Need::CountedCalls`]), has the second way, and only
//! the function that takes a list of any values is called that way.

use smelt_hir::{FunctionType, Language, Type, TypeId};
use smelt_mir::{BasicBlock, LocalDecl, LocalId};
use smelt_mir::{Callee, Mir, MirClosure, Operand, Place, Read, Rvalue, Statement, Terminator};

use super::FunctionEmitter;
use super::callback_handle::CallbackHandleKind;
use crate::EmitError;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

/// Whether some function of `mir` counts its arguments and some call through a
/// function value omits one.
pub(crate) fn program_counts_omitted(mir: &Mir) -> bool {
    let counts = mir.functions.iter().any(|function| {
        function.language == Language::TypeScript
            && counts_its_list(&function.params, function.rest, &function.blocks)
    }) || mir.closures.iter().any(|closure: &MirClosure| {
        closure.language == Language::TypeScript
            && counts_its_list(&closure.params, closure.rest, &closure.blocks)
    });
    counts
        && crate::record_identity::bodies(mir)
            .any(|(locals, blocks, _)| blocks.iter().any(|block| omits_one(mir, locals, block)))
}

/// Whether a body asks its rest list for more than the element at some index.
fn counts_its_list(params: &[LocalId], rest: Option<usize>, blocks: &[BasicBlock]) -> bool {
    let Some(&list) = rest.and_then(|index| params.get(index)) else {
        return false;
    };
    let is_whole = |operand: &Operand| {
        matches!(operand, Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))
            if *local == list)
    };
    blocks.iter().any(|block| {
        let mut asked = false;
        for statement in &block.statements {
            if matches!(statement.value(), Some(Rvalue::OptionalIndex { .. })) {
                continue;
            }
            statement.reads(|read| match read {
                Read::Operand(operand) => asked |= is_whole(operand),
                Read::Base(_) => {}
            });
            if let Some(Rvalue::Closure { .. }) = statement.value() {
                asked |= Statement::reads_local(statement, list);
            }
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| asked |= is_whole(operand));
        }
        asked
    })
}

/// Whether `block` calls a function value with fewer arguments than its type has
/// parameters.
fn omits_one(mir: &Mir, locals: &[LocalDecl], block: &BasicBlock) -> bool {
    let omits = |callee: &Operand, args: &[Operand]| {
        called_type(
            mir,
            crate::record_identity::operand_type(mir, locals, callee),
        )
        .is_some_and(|function| omits_argument(function, args))
    };
    block.statements.iter().any(|statement| {
        matches!(statement.value(), Some(Rvalue::ClosureCall { callee, args }) if omits(callee, args))
    }) || matches!(&block.terminator, Some(Terminator::Call { callee: Callee::Indirect(callee), args, .. })
        if omits(callee, args))
}

/// The function type a value of type `ty` is called at, present or not.
fn called_type(mir: &Mir, ty: Option<TypeId>) -> Option<&FunctionType> {
    let present = smelt_hir::type_normalize::peel_optional(&mir.types, ty?).0;
    match mir.types.get(present) {
        Some(Type::Function(function)) => Some(function),
        _ => None,
    }
}

/// Whether a call of `function` with `args` leaves some parameter without one.
fn omits_argument(function: &FunctionType, args: &[Operand]) -> bool {
    function.rest.is_none() && args.len() < function.params.len()
}

impl FunctionEmitter<'_> {
    /// `call`, the call of `callee` with `args` at type `dest_ty`, or the same
    /// call of the function that `callee` holds only a part of.
    ///
    /// # Errors
    /// When an argument or the answer cannot be written.
    pub(super) fn counted_call(
        &self,
        callee: &Operand,
        args: &[Operand],
        call: RustExpr,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let callee_ty = self.operand_ty(callee)?;
        if !self.context.demand().has(Need::CountedCalls)
            || !called_type(self.mir, Some(callee_ty))
                .is_some_and(|function| omits_argument(function, args))
        {
            return Ok(call);
        }
        let is_optional = matches!(self.mir.types.get(callee_ty), Some(Type::Optional(..)));
        let held = self.operand_expr(callee)?;
        let whole = match self.callback_handle_kind(callee)? {
            Some(CallbackHandleKind::BorrowedDyn | CallbackHandleKind::MonomorphizedGeneric)
                if !is_optional =>
            {
                format!(
                    "smelt_whole_function_at(::std::ptr::from_ref(&*{}).cast::<()>() as usize)",
                    held.tight()
                )
            }
            // The callee takes the list itself.
            Some(_) => return Ok(call),
            None if is_optional => format!(
                "{}.as_ref().and_then(|smelt_function| smelt_whole_function_at(smelt_callable_object_key(smelt_function)))",
                held.tight()
            ),
            None => format!(
                "smelt_whole_function_at(smelt_callable_object_key(&{}))",
                held.tight()
            ),
        };
        let given = self.erased_call_args_expr(args)?;
        let raised = if self.body_can_propagate_error() {
            "?"
        } else {
            ".unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))"
        };
        let answer = RustExpr::atom(format!("(smelt_whole)({}){raised}", given.delimited()));
        let answered = if self
            .mir
            .types
            .get(dest_ty)
            .is_some_and(Type::is_bare_absent)
        {
            RustExpr::atom(format!(
                "{{ {}; {} }}",
                answer.delimited(),
                self.default_value(dest_ty)?.delimited()
            ))
        } else {
            self.rendered_at_type(
                &answer,
                self.type_id(Type::Unknown)?,
                dest_ty,
                &self.render_scope(),
            )?
        };
        // The lookup is over before the function runs.
        Ok(RustExpr::atom(format!(
            "{{ let smelt_whole = {whole}; match smelt_whole {{ Some(smelt_whole) => {}, None => {} }} }}",
            answered.delimited(),
            call.delimited()
        )))
    }
}
