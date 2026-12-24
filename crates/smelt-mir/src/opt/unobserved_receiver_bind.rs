//! Drops receiver binds no function in the program can observe.
//!
//! `this` is a dynamically scoped channel: [`Rvalue::BindThis`] installs a
//! receiver for the duration of one call and [`Rvalue::ThisRead`] reads
//! whatever the innermost active call installed. A bind is therefore observable
//! only through a read — if the whole program contains no [`Rvalue::ThisRead`],
//! installing a receiver cannot change what any function computes, and the bind
//! is a pure cost: it wraps the callable and, more visibly, it is what makes
//! codegen emit the `SMELT_THIS` channel at all.
//!
//! That matters because a receiver is bound at every ordinary method call whose
//! callee is invoked through the erased call ABI (see
//! `bind_member_call_receiver` in `smelt-frontend-ts`) — JavaScript supplies
//! `this` from the CALL, so the frontend cannot know whether the callee reads
//! it. This pass answers that question once the whole program is in MIR: with
//! no reader anywhere, every bind becomes a plain use of its callee and the
//! channel disappears from programs that never mention `this`.

use crate::{Mir, Rvalue, Statement, opt::Pass};

/// Replaces every [`Rvalue::BindThis`] with a use of its callee when the
/// program contains no [`Rvalue::ThisRead`].
#[derive(Debug, Default)]
pub struct UnobservedReceiverBind;

impl Pass for UnobservedReceiverBind {
    /// Applies the pass to `mir`, returning true if it was modified.
    fn run(&self, mir: &mut Mir) -> bool {
        if program_reads_this(mir) {
            return false;
        }
        let mut changed = false;
        for function in &mut mir.functions {
            changed |= forward_bound_callees(&mir.types, function);
        }
        let types = &mir.types;
        let function_bodies = mir
            .functions
            .iter_mut()
            .map(|function| (&function.locals, &mut function.blocks));
        let closure_bodies = mir
            .closures
            .iter_mut()
            .map(|closure| (&closure.locals, &mut closure.blocks));
        for (locals, blocks) in function_bodies.chain(closure_bodies) {
            for statement in blocks.iter_mut().flat_map(|block| &mut block.statements) {
                let Some(value) = statement.value_mut() else {
                    continue;
                };
                let Rvalue::BindThis { callee, .. } = value else {
                    continue;
                };
                if runtime_may_read_receiver(types, locals, callee) {
                    continue;
                }
                *value = Rvalue::Use(callee.clone());
                changed = true;
            }
        }
        changed
    }

    /// Codegen calls a bound callee through the erased call ABI and gives the
    /// bind the binding's own type; without this pass a bound typed callee is
    /// Rust that does not compile (fixtures `rest_value_calls`,
    /// `async_method_value`).
    fn is_required(&self) -> bool {
        true
    }
}

/// Whether the bound callee may be a runtime builtin method, which reads the
/// receiver from the `this` channel without any [`Rvalue::ThisRead`] in MIR.
///
/// An erased member read (`smelt_get_unknown_field(a, "map")` on an `any`
/// array) yields the builtin itself, and the builtin takes its receiver from
/// the channel, so the bind on an erased value HELD IN A LOCAL is observable
/// (`a.map?.(cb)` reads the member once into a local and calls it bound to
/// `a`). Two erased callees stay out of this rule, because the emitter
/// already supplies their receiver: the member place itself (`%a.map`; with
/// the bind dropped the call reads the member in place and passes its base),
/// and a compiler temporary assigned a member read (the emitter snapshots the
/// read's base as the call's receiver, `receiver_snapshot_statement`).
fn runtime_may_read_receiver(
    types: &smelt_hir::TypeInterner,
    locals: &[crate::LocalDecl],
    callee: &crate::Operand,
) -> bool {
    let (crate::Operand::Copy(crate::Place::Local(local))
    | crate::Operand::Move(crate::Place::Local(local))) = callee
    else {
        return false;
    };
    usize::try_from(local.0)
        .ok()
        .and_then(|index| locals.get(index))
        .is_some_and(|decl| {
            !matches!(decl.kind, crate::LocalKind::Temp)
                && matches!(types.get(decl.ty), Some(smelt_hir::Type::Unknown))
        })
}

/// Call a dropped bind's callee directly where the bound temporary was only
/// the callee of one call.
///
/// A receiver bind at an ordinary `obj.field(..)` call is
/// `%t = bind_this obj.field, obj` followed by `closure_call %t(..)`. With
/// the bind gone the temporary is a pure copy of the callee, so the call reads
/// the callee in place again and the copy is deleted: the function is exactly
/// what it was before the frontend offered the receiver, rather than carrying
/// a detour through a temporary the program never needed. Only the simple,
/// provably equivalent shape is forwarded -- a compiler temporary assigned
/// once and read once, by a later call in the same block; anything else keeps
/// the plain `Use` the caller installs.
fn forward_bound_callees(
    types: &smelt_hir::TypeInterner,
    function: &mut crate::MirFunction,
) -> bool {
    // Decide every forwarding first (the use counts read the whole function),
    // then apply them block by block.
    let forwardable = |body: &crate::MirFunction, dest: crate::LocalId| {
        body.is_temp(dest) && body.assignment_count(dest) == 1 && body.read_count(dest) == 1
    };
    let candidates = function
        .blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| match statement {
            Statement::Assign {
                dest,
                value: Rvalue::BindThis { callee, .. },
            } if !runtime_may_read_receiver(types, &function.locals, callee) => Some(*dest),
            Statement::Assign { .. }
            | Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => None,
        })
        .filter(|dest| forwardable(function, *dest))
        .collect::<Vec<_>>();
    let mut changed = false;
    for block in &mut function.blocks {
        for bound in &candidates {
            let Some(bind_at) = block.statements.iter().position(|statement| {
                matches!(statement, Statement::Assign { dest, value: Rvalue::BindThis { .. } } if dest == bound)
            }) else {
                continue;
            };
            let Some(Statement::Assign {
                value:
                    Rvalue::BindThis {
                        callee: bound_callee,
                        ..
                    },
                ..
            }) = block.statements.get(bind_at).cloned()
            else {
                continue;
            };
            let call = block
                .statements
                .iter_mut()
                .skip(bind_at.saturating_add(1))
                .find_map(|statement| match statement {
                    Statement::Assign {
                        value:
                            Rvalue::ClosureCall {
                                callee: call_callee,
                                ..
                            },
                        ..
                    } if call_callee.local() == Some(*bound) => Some(call_callee),
                    Statement::Assign { .. }
                    | Statement::AssignPlace { .. }
                    | Statement::DictEntryUpdate { .. }
                    | Statement::StorageLive(_) => None,
                });
            let Some(call_callee) = call else {
                continue;
            };
            *call_callee = bound_callee;
            block.statements.remove(bind_at);
            changed = true;
        }
    }
    changed
}

/// Returns whether any function or closure in the program reads `this`
/// (a `this` expression, or a builtin's receiver check).
fn program_reads_this(mir: &Mir) -> bool {
    let function_blocks = mir
        .functions
        .iter()
        .flat_map(|function| function.blocks.iter());
    let closure_blocks = mir
        .closures
        .iter()
        .flat_map(|closure| closure.blocks.iter());
    function_blocks
        .chain(closure_blocks)
        .flat_map(|block| block.statements.iter())
        .any(|statement| {
            matches!(
                statement.value(),
                Some(
                    Rvalue::ThisRead
                        | Rvalue::RequirePromiseReceiver { .. }
                        | Rvalue::BindOwnThis { .. }
                )
            )
        })
}
