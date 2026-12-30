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
//! Type preservation: only a call that omits an argument has the second way,
//! where some function that counts them can be the one called
//! ([`CountingFunction::can_be`]) and the slot it is read from is not known to
//! hold others ([`SlotFunctions::only_holds`]). A function is kept whole only
//! at a type such a call can reach ([`CountedCalls::reach`]).

use std::borrow::Cow;
use std::collections::HashSet;

use smelt_hir::{FunctionType, Language, Symbol, Type, TypeId};
use smelt_mir::opt::shared_locals::SharedLocals;
use smelt_mir::{
    BasicBlock, Callee, HirOrigin, Mir, MirClosure, MirFunction, Operand, Place, Read, Rvalue,
    Statement, Terminator,
};

use super::FunctionEmitter;
use super::callback_handle::CallbackHandleKind;
use super::slot_function_names::{CalledBody, HeldFunction, OwnBody, SlotFunctions};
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

/// The calls of a program that omit arguments some function counts.
#[derive(Default)]
pub(crate) struct CountedCalls {
    /// The functions that count their arguments.
    counting: Vec<CountingFunction>,
    /// The function types some call omits an argument at, where what it calls
    /// can be one of those.
    omitted_at: HashSet<TypeId>,
    /// Whether one of the functions is a method.
    has_method: bool,
}

impl CountedCalls {
    /// Reads every call of `mir`; `views` are its views.
    pub(crate) fn of(mir: &Mir, views: &crate::structural_views::StructuralViews) -> Self {
        let counting = counting_functions(mir);
        if counting.is_empty() {
            return Self::default();
        }
        let known = std::cell::OnceCell::new();
        let mut omitted_at = HashSet::new();
        for body in mir.bodies() {
            let is_other = |callee: &Operand| {
                let (slots, shared) =
                    known.get_or_init(|| (SlotFunctions::of(mir, views), SharedLocals::of(mir)));
                let own = OwnBody::of(mir, body, shared);
                HeldFunction::of(mir, &own, body.locals, callee).is_some_and(|held| {
                    slots.only_holds(mir, &held, |called| !counts_its_list(called))
                })
            };
            for block in body.blocks {
                let of_slot = slot_call(mir, block);
                let of_values =
                    value_calls(block).map(|(callee, args)| (Cow::Borrowed(callee), args));
                for (called, args) in of_values.chain(of_slot) {
                    let callee = &*called;
                    let ty = crate::record_identity::operand_type(mir, body.locals, callee);
                    let Some((at, function)) = called_type(mir, ty) else {
                        continue;
                    };
                    if !omitted_at.contains(&at)
                        && omits_argument(mir, &counting, function, args)
                        && !is_other(callee)
                    {
                        omitted_at.insert(at);
                    }
                }
            }
        }
        let has_method = mir
            .functions
            .iter()
            .any(|function| is_method(function) && counts_arguments(function));
        Self {
            counting,
            omitted_at,
            has_method,
        }
    }

    /// Whether some call omits an argument that the function it calls may
    /// count.
    pub(crate) fn omits_some(&self) -> bool {
        !self.omitted_at.is_empty()
    }

    /// Whether a method of some class counts its arguments.
    pub(crate) const fn counts_in_a_method(&self) -> bool {
        self.has_method
    }

    /// Whether a function that counts its arguments, held at the type
    /// `(..params) => return_ty`, can be what a call that omits some runs: such
    /// a call is made at that type, or at one a function of it can be used as.
    pub(super) fn reach(&self, mir: &Mir, params: &[TypeId], return_ty: TypeId) -> bool {
        self.omitted_at.iter().any(|at| {
            called_type(mir, Some(*at)).is_some_and(|(_, called)| {
                called
                    .params
                    .iter()
                    .zip(params)
                    .all(|(handed, taken)| can_hold(mir, *handed, *taken))
                    && answers(mir, return_ty, called.return_ty)
            })
        }) && self
            .counting
            .iter()
            .any(|counted| counted.can_be(mir, params, return_ty))
    }
}

/// Whether a function that answers a `given` can be one that promises a
/// `wanted`.
fn answers(mir: &Mir, given: TypeId, wanted: TypeId) -> bool {
    mir.types.get(wanted).is_some_and(Type::is_bare_absent) || can_hold(mir, given, wanted)
}

/// The functions of `mir` that count their arguments.
fn counting_functions(mir: &Mir) -> Vec<CountingFunction> {
    let functions = mir.functions.iter().map(|function| {
        // A method is called without its receiver.
        let first = usize::from(is_method(function));
        (
            function.language,
            function.params.get(first..).unwrap_or_default(),
            function.rest.and_then(|rest| rest.checked_sub(first)),
            &function.locals,
            &function.blocks,
            function.return_ty,
        )
    });
    let closures = mir.closures.iter().map(|closure: &MirClosure| {
        (
            closure.language,
            closure.params.as_slice(),
            closure.rest,
            &closure.locals,
            &closure.blocks,
            closure.return_ty,
        )
    });
    functions
        .chain(closures)
        .filter(|&(language, params, rest, _, blocks, _)| {
            language == Language::TypeScript
                && counts_its_list(CalledBody {
                    params,
                    rest,
                    blocks,
                })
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
            && answers(mir, self.return_ty, return_ty)
    }
}

/// Whether some value can have both types: they are of one kind, or one of
/// them says nothing about its values. What is inside them is not compared.
pub(super) fn can_hold(mir: &Mir, handed: TypeId, taken: TypeId) -> bool {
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
            | Type::Never
            | Type::Future(_),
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

/// Whether `function` is a method of an instance.
const fn is_method(function: &MirFunction) -> bool {
    matches!(function.origin, HirOrigin::ClassMethod { .. })
}

/// Whether `function` counts its arguments.
pub(super) fn counts_arguments(function: &MirFunction) -> bool {
    function.language == Language::TypeScript
        && counts_its_list(CalledBody {
            params: &function.params,
            rest: function.rest,
            blocks: &function.blocks,
        })
}

/// Whether a body asks its rest list for more than the element at some index.
pub(super) fn counts_its_list(
    CalledBody {
        params,
        rest,
        blocks,
    }: CalledBody<'_>,
) -> bool {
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

/// The calls of function values `block` makes, each with its arguments.
fn value_calls(block: &BasicBlock) -> impl Iterator<Item = (&Operand, &[Operand])> {
    let made = |statement| match Statement::value(statement) {
        Some(Rvalue::ClosureCall { callee, args }) => Some((callee, args.as_slice())),
        _ => None,
    };
    let last = match &block.terminator {
        Some(Terminator::Call {
            callee: Callee::Indirect(callee),
            args,
            ..
        }) => Some((callee, args.as_slice())),
        _ => None,
    };
    block.statements.iter().filter_map(made).chain(last)
}

/// The call of a method that ends `block`, as a call of the function its
/// receiver keeps under the method's name, where it does
/// ([`super::virtual_slots`]).
fn slot_call<'b>(mir: &Mir, block: &'b BasicBlock) -> Option<(Cow<'b, Operand>, &'b [Operand])> {
    let Some(Terminator::Call {
        callee: Callee::Static(id, _),
        args,
        ..
    }) = &block.terminator
    else {
        return None;
    };
    let HirOrigin::ClassMethod { method, .. } = mir.function(*id)?.origin else {
        return None;
    };
    let (receiver, given) = args.split_first()?;
    Some((Cow::Owned(kept_method(receiver, method)?), given))
}

/// The function that `receiver` keeps under the name of its method `method`.
pub(super) fn kept_method(receiver: &Operand, method: Symbol) -> Option<Operand> {
    match receiver.place()? {
        Place::Local(base) => Some(Operand::Copy(Place::Field {
            base: *base,
            field: method,
        })),
        Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => None,
    }
}

/// The function type a value of type `ty` is called at, present or not.
fn called_type(mir: &Mir, ty: Option<TypeId>) -> Option<(TypeId, &FunctionType)> {
    let present = smelt_hir::type_normalize::peel_optional(&mir.types, ty?).0;
    match mir.types.get(present) {
        Some(Type::Function(function)) => Some((present, function)),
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
    /// Whether the call of `callee` with `args` omits an argument that the
    /// function called may count.
    pub(super) fn may_be_counted(
        &self,
        callee: &Operand,
        args: &[Operand],
    ) -> Result<bool, EmitError> {
        let callee_ty = self.operand_ty(callee)?;
        Ok(self.context.demand().has(Need::CountedCalls)
            && called_type(self.mir, Some(callee_ty)).is_some_and(|(_, function)| {
                omits_argument(
                    self.mir,
                    &self.context.counted_calls().counting,
                    function,
                    args,
                )
            })
            && !self.only_holds(callee, |called| !counts_its_list(called)))
    }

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
        if !self.may_be_counted(callee, args)? {
            return Ok(call);
        }
        let callee_ty = self.operand_ty(callee)?;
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
