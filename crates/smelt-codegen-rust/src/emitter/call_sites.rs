//! Every call of a MIR body, enumerated once.
//!
//! Two views read calls: the typedness counts ([`super::typedness`]), which a
//! ratchet judges, and the call attribution ([`super::call_attribution`]),
//! which explains them. Both walk this enumeration, so the explanation covers
//! exactly the calls the counts hold, plus the calls they leave out
//! ([`CallSite::counted`] is `None`), and neither can drift from the other.
//!
//! # What the counts hold
//!
//! `CallSite::counted` says how the typedness metric classifies a call. The
//! metric counts call terminators and the closure calls and bound-method calls
//! assigned to a local; lowering picks between the terminator and the
//! statement by context alone (a `try` needs the unwind edge). It does not
//! count a call through a union's or an optional's method, a construction
//! through a value, or a call whose result is stored straight into a field or
//! an entry. Those are calls of the program all the same, so they are
//! enumerated and marked, never dropped.

use smelt_hir::{Span, Symbol, TypeArguments};
use smelt_mir::{
    BasicBlock, BuiltinFn, Callee, FuncId, LocalId, Operand, Rvalue, Statement, Terminator,
};

/// What one call calls, as MIR spells it.
#[derive(Clone, Copy)]
pub(super) enum Callable<'mir> {
    /// A function known by id.
    Static(FuncId),
    /// A base constructor run over a derived instance.
    BaseInit(FuncId),
    /// A runtime builtin.
    Builtin(&'mir BuiltinFn),
    /// A runtime operation that can throw.
    Operation(&'mir Rvalue),
    /// A function value called by a terminator.
    Indirect(&'mir Operand),
    /// A function value called by a statement with its arguments spelled out.
    Closure(&'mir Operand),
    /// A function value called with one runtime argument list.
    ClosureSpread(&'mir Operand),
    /// A function value whose signature is one rest parameter, called with the
    /// rest list's elements.
    ClosureRest(&'mir Operand),
    /// `f.call(..)` / `f.apply(..)` on an erased value.
    ErasedFunctionMethod(&'mir Operand),
    /// A method reached through a type parameter's bound.
    BoundMethod {
        /// The value of the bounded type parameter.
        receiver: &'mir Operand,
        /// The bound's class or interface.
        bound: Symbol,
        /// The method.
        method: Symbol,
    },
    /// A method every arm of a union has.
    UnionMethod {
        /// The union value.
        receiver: &'mir Operand,
        /// The method.
        method: Symbol,
    },
    /// A method called through `?.`.
    OptionalMethod {
        /// The optional value.
        receiver: &'mir Operand,
        /// The method.
        method: Symbol,
    },
    /// `new value(..)` through a function value.
    Construct(&'mir Operand),
    /// `new value.constructor(..)` on an erased value.
    ConstructLike(&'mir Operand),
}

/// The value a counted call is classified through, besides its result.
#[derive(Clone, Copy)]
pub(super) enum Through<'mir> {
    /// Nothing: the callee is not a value.
    Nothing,
    /// A value, classified only when it is a whole local.
    Local(&'mir Operand),
    /// A value, classified by its projection too.
    Projected(&'mir Operand),
}

/// One call of a body.
pub(super) struct CallSite<'mir> {
    /// What it calls.
    pub(super) callable: Callable<'mir>,
    /// The arguments, in order; a method's receiver is not among them, except
    /// for a static call, whose MIR arguments start with it. Empty for a
    /// [`Callable::Operation`], whose operands are its own fields.
    pub(super) args: Vec<&'mir Operand>,
    /// The type arguments its source gives the callee; `None` for a callee that
    /// is a value or an operation, which takes none.
    pub(super) type_args: Option<&'mir TypeArguments>,
    /// The local the result lands in; `None` when it is stored in a place.
    pub(super) dest: Option<LocalId>,
    /// How the typedness metric classifies the call besides its result;
    /// `None` for a call the metric does not count.
    pub(super) counted: Option<Through<'mir>>,
    /// Whether an exception handler of this body catches what it throws.
    pub(super) handled: bool,
    /// The span of the block holding the call.
    pub(super) block_span: Span,
}

/// The type arguments an rvalue's call gives the item it names.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "recognises the rvalues that call an item by name; no other carries type arguments"
)]
const fn rvalue_type_args(rvalue: &Rvalue) -> Option<&TypeArguments> {
    match rvalue {
        Rvalue::BoundMethod { type_args, .. }
        | Rvalue::UnionMethod { type_args, .. }
        | Rvalue::OptionalMethod { type_args, .. }
        | Rvalue::StaticDispatch { type_args, .. } => Some(type_args),
        _ => None,
    }
}

/// The call an rvalue makes, with its arguments, and what a counted call of
/// its kind is classified through; `None` for an rvalue that calls nothing.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "recognises the rvalues that call; every other rvalue only computes"
)]
fn rvalue_call(rvalue: &Rvalue) -> Option<(Callable<'_>, Vec<&Operand>, Option<Through<'_>>)> {
    Some(match rvalue {
        Rvalue::ClosureCall { callee, args } => (
            Callable::Closure(callee),
            args.iter().collect(),
            Some(Through::Projected(callee)),
        ),
        Rvalue::ClosureCallSpread { callee, args } => (
            Callable::ClosureSpread(callee),
            vec![args],
            Some(Through::Projected(callee)),
        ),
        Rvalue::ClosureCallRest { callee, items } => (
            Callable::ClosureRest(callee),
            items.iter().collect(),
            Some(Through::Projected(callee)),
        ),
        Rvalue::ErasedFunctionMethodCall { receiver, args, .. } => (
            Callable::ErasedFunctionMethod(receiver),
            args.iter().collect(),
            Some(Through::Projected(receiver)),
        ),
        Rvalue::BoundMethod {
            receiver,
            bound,
            method,
            args,
            ..
        } => (
            Callable::BoundMethod {
                receiver,
                bound: *bound,
                method: *method,
            },
            args.iter().collect(),
            Some(Through::Local(receiver)),
        ),
        Rvalue::UnionMethod {
            receiver,
            method,
            args,
            ..
        } => (
            Callable::UnionMethod {
                receiver,
                method: *method,
            },
            args.iter().collect(),
            None,
        ),
        Rvalue::OptionalMethod {
            receiver,
            method,
            args,
            ..
        } => (
            Callable::OptionalMethod {
                receiver,
                method: *method,
            },
            args.iter().collect(),
            None,
        ),
        Rvalue::Construct { callee, args } => {
            (Callable::Construct(callee), args.iter().collect(), None)
        }
        Rvalue::ConstructLike { value, args } => {
            (Callable::ConstructLike(value), args.iter().collect(), None)
        }
        _ => return None,
    })
}

/// Visit every call of a body, in block order.
pub(super) fn for_each_call<'mir>(
    blocks: &'mir [BasicBlock],
    mut visit: impl FnMut(CallSite<'mir>),
) {
    for block in blocks {
        for statement in &block.statements {
            let Some((callable, args, through)) = statement.value().and_then(rvalue_call) else {
                continue;
            };
            let dest = if let Statement::Assign { dest, .. } = statement {
                Some(*dest)
            } else {
                None
            };
            visit(CallSite {
                callable,
                args,
                type_args: statement.value().and_then(rvalue_type_args),
                dest,
                counted: dest.and(through),
                handled: false,
                block_span: block.span,
            });
        }
        let Some(Terminator::Call {
            callee,
            args,
            dest,
            unwind,
            ..
        }) = &block.terminator
        else {
            continue;
        };
        let mut arguments: Vec<&Operand> = args.iter().collect();
        let (callable, counted) = match callee {
            Callee::Static(id, _) => (Callable::Static(*id), Some(Through::Nothing)),
            Callee::BaseInit(id) => (Callable::BaseInit(*id), Some(Through::Nothing)),
            Callee::Builtin(builtin) => (Callable::Builtin(builtin), Some(Through::Nothing)),
            Callee::Indirect(value) => (Callable::Indirect(value), Some(Through::Local(value))),
            Callee::Op(operation, callback_ty) => {
                // An operation carried here only for the unwind edge of a
                // callback it runs is a call when it is one elsewhere too.
                let counted = callback_ty.is_none().then_some(Through::Nothing);
                match rvalue_call(operation) {
                    Some((callable, operands, _)) => {
                        arguments = operands;
                        (callable, counted)
                    }
                    None if counted.is_some() => (Callable::Operation(operation), counted),
                    None => continue,
                }
            }
        };
        let type_args = match callee {
            Callee::Static(_, type_args) => Some(type_args),
            Callee::Op(operation, _) => rvalue_type_args(operation),
            Callee::BaseInit(_) | Callee::Builtin(_) | Callee::Indirect(_) => None,
        };
        visit(CallSite {
            callable,
            args: arguments,
            type_args,
            dest: Some(*dest),
            counted,
            handled: unwind.is_some(),
            block_span: block.span,
        });
    }
}
