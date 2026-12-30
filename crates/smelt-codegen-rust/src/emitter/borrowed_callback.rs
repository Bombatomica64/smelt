//! A closure handed to one call that borrows it, written there with the
//! parameters the call lends.
//!
//! A generic callee takes its callback as `Fn(&T, ..)`. The closure a program
//! writes for it has a type of its own, `(a: P, b: P) => ..`, whose parameters
//! pass by value, so an adapter between the two copies each argument. A closure
//! that only reads its parameters needs no adapter: it takes the references.
//!
//! What a reference points to is the callee's business, and the same with an
//! adapter in between: the callee lends an element of a list only where
//! [`smelt_mir::list_borrow`] lets its walk hold the list, else a copy of its own.

use super::*;
use smelt_hir::FunctionType;
use smelt_mir::Read;

/// A closure to be written as the argument of the one call that takes it.
pub(super) struct BorrowedCallback<'a> {
    /// The closure.
    pub(super) closure: smelt_mir::ClosureId,
    /// The callee's declared type of it.
    pub(super) wanted: &'a FunctionType,
    /// That type's parameters as this call fills them.
    pub(super) params: Vec<TypeId>,
}

/// The one use of a closure's binding.
struct SoleCall<'a> {
    /// The closure the binding holds.
    closure: smelt_mir::ClosureId,
    /// The function called.
    callee: &'a Callee,
    /// The call's arguments, the closure among them.
    args: &'a [Operand],
    /// Which of them it is.
    index: usize,
    /// Where the call's result goes.
    dest: LocalId,
}

/// Whether `closure` only reads `param`: it takes a member or an element of it, or
/// compares it. A closure that assigns it, or hands it on whole, needs its own.
fn only_reads(closure: &MirClosure, param: LocalId) -> bool {
    let reads_part = |operand: &Operand| match operand.place() {
        Some(Place::Index { index, .. }) => !index.reads_local(param),
        Some(Place::Local(local)) => *local != param,
        Some(Place::Field { .. } | Place::Global { .. }) | None => true,
    };
    closure.blocks.iter().all(|block| {
        block.statements.iter().all(|statement| {
            let compares = matches!(statement.value(), Some(Rvalue::Binary { .. }));
            let mut holds = statement.defs() != Some(param);
            statement.reads(|read| {
                holds &= match read {
                    Read::Base(local) => local != param,
                    Read::Operand(operand) => compares || reads_part(operand),
                };
            });
            holds
        }) && block.terminator.as_ref().is_none_or(|terminator| {
            let mut holds = terminator.defs() != Some(param);
            terminator.reads(|operand| holds &= reads_part(operand));
            holds
        })
    })
}

impl FunctionEmitter<'_> {
    /// The closure `local` holds, when its only use is as an argument of a call
    /// that lends it what it reads. The definition and the call both ask: the
    /// one leaves the binding out, the other writes the closure.
    pub(super) fn borrowed_callback(
        &self,
        local: LocalId,
    ) -> Result<Option<BorrowedCallback<'_>>, EmitError> {
        let decl = self.local_decl(local)?;
        let Some(Type::Function(source)) = self.mir.types.get(decl.ty) else {
            return Ok(None);
        };
        if !matches!(decl.kind, LocalKind::Temp)
            || source.may_throw
            || source.is_async
            || source.rest.is_some()
            || !source.mutable_params.is_empty()
            || self.local_assignment_count(local) != 1
        {
            return Ok(None);
        }
        let Some(call) = self.sole_call_of(local) else {
            return Ok(None);
        };
        if !self.can_be_written_at_its_use(call.closure, source)? {
            return Ok(None);
        }
        let Some((wanted, params)) = self.lent_callback_type(&call, source)? else {
            return Ok(None);
        };
        let closure = self.mir_closure(call.closure)?;
        let reads_what_it_is_lent = closure.params.iter().enumerate().all(|(index, param)| {
            !wanted.params.get(index).is_some_and(|declared| {
                self.callback_param_is_shared_reference(wanted, index, *declared)
            }) || self.passes_by_copy(params[index])
                || only_reads(closure, *param)
        });
        Ok(reads_what_it_is_lent.then_some(BorrowedCallback {
            closure: call.closure,
            wanted,
            params,
        }))
    }

    /// Whether a value of type `ty` is a number or a boolean.
    pub(super) fn passes_by_copy(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Float | Type::Int | Type::Bool | Type::FixedInt(_) | Type::Variants(_))
        )
    }

    /// The only use of `local`, when that is one argument of one static call.
    fn sole_call_of(&self, local: LocalId) -> Option<SoleCall<'_>> {
        let mut closure = None;
        let mut call = None;
        for block in &self.function.blocks {
            for statement in &block.statements {
                if statement.reads_local(local) {
                    return None;
                }
                if let Statement::Assign {
                    dest,
                    value: Rvalue::Closure { id, .. },
                } = statement
                    && *dest == local
                {
                    closure = Some(*id);
                }
            }
            let Some(terminator) = &block.terminator else {
                continue;
            };
            let mut reads = 0_usize;
            terminator.read_locals(|read| reads = reads.saturating_add(usize::from(read == local)));
            if reads == 0 {
                continue;
            }
            let Terminator::Call {
                callee: callee @ Callee::Static(..),
                args,
                dest,
                ..
            } = terminator
            else {
                return None;
            };
            let index = args.iter().position(|arg| arg.local() == Some(local))?;
            if reads != 1 || call.replace((callee, args, *dest, index)).is_some() {
                return None;
            }
        }
        let (callee, args, dest, index) = call?;
        Some(SoleCall {
            closure: closure?,
            callee,
            args,
            index,
            dest,
        })
    }

    /// Whether the closure `id`, a value of type `source`, means the same written
    /// at the call as where the program writes it. It holds nothing, so nothing it
    /// holds can have changed or been given away in between.
    fn can_be_written_at_its_use(
        &self,
        id: smelt_mir::ClosureId,
        source: &FunctionType,
    ) -> Result<bool, EmitError> {
        let closure = self.mir_closure(id)?;
        Ok(closure.captures.is_empty()
            && !self.closure_needs_frame_this(id)
            && !closure.can_throw
            && !closure.escapes
            && !closure.is_async
            && !closure.is_generator
            && closure.rest.is_none()
            && closure.params.len() == source.params.len()
            && closure.return_ty == source.return_ty)
    }

    /// The type the callee of `call` declares for the closure, a value of type
    /// `source`, with its parameters as this call fills them. `None` unless it
    /// borrows the closure, lends it a value `source` takes by value, and is
    /// otherwise the same type.
    fn lent_callback_type(
        &self,
        call: &SoleCall<'_>,
        source: &FunctionType,
    ) -> Result<Option<(&FunctionType, Vec<TypeId>)>, EmitError> {
        let dest_ty = self.local_decl(call.dest)?.ty;
        let Some(static_call) = self.static_call_of(call.callee, call.args, Some(dest_ty))? else {
            return Ok(None);
        };
        let callee = static_call.function;
        let Some(&slot) = callee.params.get(call.index) else {
            return Ok(None);
        };
        if self.function_parameter_requires_owned_in(callee, slot)? {
            return Ok(None);
        }
        let Some(site) = self.call_monomorphization(static_call)? else {
            return Ok(None);
        };
        let emitted = self.emitted_function_param_types(&self.emitted_signature_key(callee)?)?;
        let slot_ty = emitted
            .as_ref()
            .and_then(|types| types.get(call.index).copied())
            .unwrap_or(self.function_local_decl(callee, slot)?.ty);
        let Some(Type::Function(wanted)) = self.mir.types.get(slot_ty) else {
            return Ok(None);
        };
        let bindings = Some(&site.bindings);
        let filled = |ty: &TypeId| self.substituted_param_ty(*ty, bindings);
        let params: Vec<TypeId> = wanted.params.iter().map(filled).collect();
        let lends = wanted.params.iter().enumerate().any(|(index, param)| {
            self.callback_param_is_shared_reference(wanted, index, *param)
                && source.params.get(index).is_some_and(|own| {
                    !self.callback_param_is_shared_reference(source, index, *own)
                })
        });
        Ok((lends
            && !wanted.may_throw
            && !wanted.is_async
            && wanted.rest.is_none()
            && wanted.mutable_params.is_empty()
            && params.starts_with(&source.params)
            && filled(&wanted.return_ty) == source.return_ty)
            .then_some((wanted, params)))
    }
}
