//! Who else holds a list handed to a slot of another element type.
//!
//! `add(dogs)` for `add(xs: Animal[])` needs a second view of the array
//! (`crate::list_links`) only when a write through one of the two can be seen
//! through the other. Two facts of the MIR rule that out:
//!
//! - the callee only reads its argument ([`smelt_mir::ReadOnlyArguments`]: it
//!   neither writes it, nor keeps it, nor hands it on), and nothing else can
//!   write the array while it runs: no other name has it, or the callee runs no
//!   code but its own and writes no list. It is given a converted copy that
//!   dies with the call;
//! - the list has no other holder: this body built it, no other name ever had
//!   it, and this use moves it out
//!   ([`smelt_mir::list_escape::ListLocalClass::is_frame_owned`]), so its
//!   elements are converted and the first list is gone.
//!
//! Everything else is [`Holders::Shared`], and so is a use this module does not
//! see: a wrong `Shared` costs a link, a wrong one of the others loses a write.

#![expect(
    clippy::redundant_pub_crate,
    reason = "list planning is shared by the representation plan and the function emitter"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::TypeId;
use smelt_mir::{
    BasicBlock, BodyKey, Callee, FuncId, LocalId, Mir, Operand, Statement, Terminator,
};

use crate::emitter::EmitContext;

/// Who holds a list at the place that takes it at another element type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Holders {
    /// The callee, which only reads it, while the call runs.
    ReadOnly,
    /// The place it is moved to, and nobody else.
    Moved,
    /// Possibly someone else.
    #[default]
    Shared,
}

/// The [`Holders`] of the lists a program hands on, by the body and the local
/// that holds the list and the type of the slot. Part of the representation
/// plan (`emitter::plan`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListHolders(HashMap<(BodyKey, LocalId, TypeId), Holders>);

impl ListHolders {
    /// Read them off every body of `mir`.
    pub(crate) fn of(mir: &Mir, context: &EmitContext) -> Self {
        let quiet: HashSet<FuncId> = mir
            .functions
            .iter()
            .filter(|function| writes_no_list(&function.blocks))
            .map(|function| function.id)
            .collect();
        let functions = mir.functions.iter().map(|function| {
            (
                BodyKey::Function(function.id),
                &function.locals,
                &function.blocks,
                function.return_ty,
            )
        });
        let closures = mir.closures.iter().map(|closure| {
            (
                BodyKey::Closure(closure.id),
                &closure.locals,
                &closure.blocks,
                closure.return_ty,
            )
        });
        let frame_owned: HashMap<BodyKey, HashSet<LocalId>> = smelt_mir::analyze_list_holders(mir)
            .into_iter()
            .map(|body| {
                let owned = body
                    .locals
                    .iter()
                    .filter(|fact| fact.class.is_frame_owned());
                (body.key, owned.map(|fact| fact.local).collect())
            })
            .collect();
        let mut found = Self::default();
        for (key, locals, blocks, return_ty) in functions.chain(closures) {
            let owned = |local: LocalId| {
                frame_owned
                    .get(&key)
                    .is_some_and(|lists| lists.contains(&local))
            };
            let read_only = read_only_arguments(mir, context, blocks, &quiet, &owned);
            crate::classify::for_each_operand_flow(
                mir,
                (locals, blocks),
                return_ty,
                true,
                |operand, slot, _| {
                    let Some(local) = operand.local() else {
                        return;
                    };
                    let holders = if read_only.contains(&std::ptr::from_ref(operand)) {
                        Holders::ReadOnly
                    } else if matches!(operand, Operand::Move(_)) && owned(local) {
                        Holders::Moved
                    } else {
                        Holders::Shared
                    };
                    let list_slot = crate::classify::strip_optionals(mir, slot);
                    found.note(key, local, list_slot, holders);
                },
            );
        }
        found
    }

    /// Record one use; two uses that disagree are [`Holders::Shared`].
    fn note(&mut self, body: BodyKey, local: LocalId, slot: TypeId, holders: Holders) {
        self.0
            .entry((body, local, slot))
            .and_modify(|known| {
                if *known != holders {
                    *known = Holders::Shared;
                }
            })
            .or_insert(holders);
    }

    /// The holders of the list `operand` of `body` at a slot of type `slot`.
    pub(crate) fn at(&self, body: Option<BodyKey>, operand: &Operand, slot: TypeId) -> Holders {
        body.zip(operand.local())
            .and_then(|(key, local)| self.0.get(&(key, local, slot)))
            .copied()
            .unwrap_or_default()
    }
}

/// The arguments of the calls of `blocks` that their callee only reads, while
/// nothing else can write the array they are.
fn read_only_arguments(
    mir: &Mir,
    context: &EmitContext,
    blocks: &[BasicBlock],
    quiet: &HashSet<FuncId>,
    owned: &impl Fn(LocalId) -> bool,
) -> HashSet<*const Operand> {
    let mut found = HashSet::new();
    for block in blocks {
        let Some(Terminator::Call {
            callee: Callee::Static(callee, _),
            args,
            ..
        }) = &block.terminator
        else {
            continue;
        };
        for (index, arg) in args.iter().enumerate() {
            let Some(local) = arg.local() else {
                continue;
            };
            let named_once = owned(local)
                && args
                    .iter()
                    .filter(|other| other.local() == Some(local))
                    .count()
                    == 1;
            if (named_once || quiet.contains(callee))
                && context.read_only_arguments(mir).argument_is_read_only(
                    *callee,
                    index,
                    args.len(),
                )
            {
                found.insert(std::ptr::from_ref(arg));
            }
        }
    }
    found
}

/// Whether a body writes no list and runs no code but its own.
fn writes_no_list(blocks: &[BasicBlock]) -> bool {
    blocks.iter().all(|block| {
        let calls = matches!(
            &block.terminator,
            Some(Terminator::Call {
                callee: Callee::Static(..)
                    | Callee::BaseInit(_)
                    | Callee::Indirect(_)
                    | Callee::Op(..),
                ..
            })
        );
        !calls
            && block.statements.iter().all(|statement| match statement {
                Statement::AssignPlace { .. } | Statement::DictEntryUpdate { .. } => false,
                Statement::Assign { value, .. } => {
                    !smelt_mir::list_escape::rvalue_runs_source_code(value)
                        && smelt_mir::list_escape::rvalue_mutated_list_operands(value).is_empty()
                }
                Statement::StorageLive(_) => true,
            })
    })
}
