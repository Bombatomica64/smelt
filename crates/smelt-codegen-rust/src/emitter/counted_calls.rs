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
//! function that counts them can be the one called ([`CountingFunction::can_be`]),
//! and is not known to be another one, has the second way, and only the function that takes a list of any values is called that way.

use smelt_hir::{FunctionType, Language, Type, TypeId};
use smelt_mir::opt::shared_locals::SharedLocals;
use smelt_mir::{BasicBlock, LocalDecl, LocalId};
use smelt_mir::{Callee, Mir, MirClosure, Operand, Place, Read, Rvalue, Statement, Terminator};

use super::FunctionEmitter;
use super::callback_handle::CallbackHandleKind;
use super::slot_function_names::{OwnBody, SlotFunctions};
use crate::EmitError;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

/// The type of a function that counts its arguments.
pub(crate) struct CountingFunction {
    /// The types of the parameters before the list.
    params: Vec<TypeId>,
    /// The type of the list's items.
    item: TypeId,
    /// The type of the answer.
    return_ty: TypeId,
}

/// The functions of `mir` that count their arguments.
pub(crate) fn counting_functions(mir: &Mir) -> Vec<CountingFunction> {
    let functions = mir.functions.iter().map(|function| {
        (
            function.language,
            &function.params,
            function.rest,
            &function.locals,
            &function.blocks,
            function.return_ty,
        )
    });
    let closures = mir.closures.iter().map(|closure: &MirClosure| {
        (
            closure.language,
            &closure.params,
            closure.rest,
            &closure.locals,
            &closure.blocks,
            closure.return_ty,
        )
    });
    functions
        .chain(closures)
        .filter(|&(language, params, rest, _, blocks, _)| {
            language == Language::TypeScript && counts_its_list(params, rest, blocks)
        })
        .filter_map(|(_, params, rest, locals, _, return_ty)| {
            let mut types = params
                .iter()
                .take(rest?.saturating_add(1))
                .map(|param| locals.get(param.index()).map(|decl| decl.ty))
                .collect::<Option<Vec<_>>>()?;
            let list = types.pop()?;
            Some(CountingFunction {
                params: types,
                item: crate::record_identity::element_type(mir, list).unwrap_or(list),
                return_ty,
            })
        })
        .collect()
}

/// Whether some call through a function value omits an argument that one of
/// `counting` would count.
pub(crate) fn program_counts_omitted(mir: &Mir, counting: &[CountingFunction]) -> bool {
    let known = std::cell::OnceCell::new();
    !counting.is_empty()
        && mir.bodies().any(|body| {
            let is_other = |callee: &Operand| {
                let (slots, shared) =
                    known.get_or_init(|| (SlotFunctions::of(mir), SharedLocals::of(mir)));
                slots.only_holds(mir, &OwnBody::of(body, shared), callee, |closure| {
                    !closure_counts(closure)
                })
            };
            body.blocks
                .iter()
                .any(|block| omits_counted(mir, counting, body.locals, block, is_other))
        })
}

impl CountingFunction {
    /// Whether a function value of the type `(..params) => return_ty` can be
    /// this function: each argument handed over can be what it takes there, and
    /// its answer what the type promises.
    pub(super) fn can_be(&self, mir: &Mir, params: &[TypeId], return_ty: TypeId) -> bool {
        let given = self.params.iter().chain(std::iter::repeat(&self.item));
        params
            .iter()
            .zip(given)
            .all(|(handed, taken)| can_hold(mir, *handed, *taken))
            && (mir.types.get(return_ty).is_some_and(Type::is_bare_absent)
                || can_hold(mir, self.return_ty, return_ty))
    }
}

/// Whether some value can have both types: they are of one kind, or one of
/// them says nothing about its values. What is inside them is not compared.
fn can_hold(mir: &Mir, handed: TypeId, taken: TypeId) -> bool {
    let present = |ty| smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
    let (left, right) = (present(handed), present(taken));
    if left == right {
        return true;
    }
    let (Some(one), Some(other)) = (mir.types.get(left), mir.types.get(right)) else {
        return true;
    };
    match (one, other) {
        (Type::Union(arms), _) => arms.iter().any(|arm| can_hold(mir, *arm, right)),
        (_, Type::Union(arms)) => arms.iter().any(|arm| can_hold(mir, left, *arm)),
        (
            Type::Bool | Type::String | Type::BigInt | Type::Symbol | Type::None(_) | Type::Never,
            Type::Float
            | Type::Int
            | Type::Function(_)
            | Type::List(_)
            | Type::Tuple(_)
            | Type::Class { .. }
            | Type::Dict(..)
            | Type::Bool
            | Type::String
            | Type::BigInt
            | Type::Symbol
            | Type::None(_)
            | Type::Never,
        )
        | (
            Type::Float
            | Type::Int
            | Type::Function(_)
            | Type::List(_)
            | Type::Tuple(_)
            | Type::Class { .. }
            | Type::Dict(..),
            Type::Bool | Type::String | Type::BigInt | Type::Symbol | Type::None(_) | Type::Never,
        )
        | (Type::Float | Type::Int, Type::Function(_) | Type::List(_) | Type::Tuple(_))
        | (Type::Function(_) | Type::List(_) | Type::Tuple(_), Type::Float | Type::Int)
        | (Type::Function(_), Type::List(_) | Type::Tuple(_))
        | (Type::List(_) | Type::Tuple(_), Type::Function(_)) => {
            std::mem::discriminant(one) == std::mem::discriminant(other)
        }
        _ => true,
    }
}

/// Whether `closure` counts its arguments.
fn closure_counts(closure: &MirClosure) -> bool {
    counts_its_list(&closure.params, closure.rest, &closure.blocks)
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

/// Whether `block` calls a value that can be one of `counting` with fewer
/// arguments than its type has parameters. `is_other` tells a callee known to be
/// a function that does not count.
fn omits_counted(
    mir: &Mir,
    counting: &[CountingFunction],
    locals: &[LocalDecl],
    block: &BasicBlock,
    is_other: impl Fn(&Operand) -> bool,
) -> bool {
    let omits = |callee: &Operand, args: &[Operand]| {
        called_type(
            mir,
            crate::record_identity::operand_type(mir, locals, callee),
        )
        .is_some_and(|function| omits_argument(mir, counting, function, args))
            && !is_other(callee)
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

/// Whether a call of `function` with `args` leaves some parameter without one,
/// and one of `counting` can be what it calls.
fn omits_argument(
    mir: &Mir,
    counting: &[CountingFunction],
    function: &FunctionType,
    args: &[Operand],
) -> bool {
    function.rest.is_none()
        && args.len() < function.params.len()
        && counting
            .iter()
            .any(|counted| counted.can_be(mir, &function.params, function.return_ty))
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
            || !called_type(self.mir, Some(callee_ty)).is_some_and(|function| {
                omits_argument(self.mir, self.context.counting_functions(), function, args)
            })
        {
            return Ok(call);
        }
        if self.only_holds(callee, |closure| !closure_counts(closure))? {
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
