//! Emit a non-escaping record selector directly at its borrowed ABI. A closure
//! with another use must retain its original signature and identity.

use super::*;

impl FunctionEmitter<'_> {
    /// Both the definition and the call ask this question. Only remove the
    /// binding when the sole read will emit a literal of the exact slot type.
    pub(super) fn borrowed_selector(
        &self,
        local: LocalId,
    ) -> Result<Option<smelt_mir::ClosureId>, EmitError> {
        let decl = self.local_decl(local)?;
        let Some(Type::Function(source)) = self.mir.types.get(decl.ty) else {
            return Ok(None);
        };
        let [record] = source.params.as_slice() else {
            return Ok(None);
        };
        if !matches!(decl.kind, LocalKind::Temp)
            || !matches!(self.mir.types.get(*record), Some(Type::Class { .. }))
            || source.may_throw
            || source.is_async
            || source.rest.is_some()
            || !source.mutable_params.is_empty()
            || self.local_assignment_count(local) != 1
        {
            return Ok(None);
        }
        let mut definition = None;
        let mut call = None;
        for block in &self.function.blocks {
            for statement in &block.statements {
                if statement.reads_local(local) {
                    return Ok(None);
                }
                if let Statement::Assign {
                    dest,
                    value: Rvalue::Closure { id, .. },
                } = statement
                    && *dest == local
                {
                    definition = Some(*id);
                }
            }
            if let Some(term) = &block.terminator
                && term.reads_local(local)
            {
                let Terminator::Call {
                    callee: callee @ Callee::Static(target, _),
                    args,
                    dest,
                    ..
                } = term
                else {
                    return Ok(None);
                };
                let mut reads = 0_usize;
                term.read_locals(|id| reads = reads.saturating_add(usize::from(id == local)));
                let Some(index) = args.iter().position(|arg| arg.local() == Some(local)) else {
                    return Ok(None);
                };
                if reads != 1
                    || call
                        .replace((callee, *target, args, *dest, index))
                        .is_some()
                {
                    return Ok(None);
                }
            }
        }
        let (Some(id), Some((written, target, args, dest, index))) = (definition, call) else {
            return Ok(None);
        };
        let closure = self.mir_closure(id)?;
        let ([param], [block]) = (closure.params.as_slice(), closure.blocks.as_slice()) else {
            return Ok(None);
        };
        if !closure.captures.is_empty()
            || closure.can_throw
            || closure.escapes
            || closure.is_async
            || closure.is_generator
            || closure.rest.is_some()
            || closure.return_ty != source.return_ty
            || !block.statements.is_empty()
            || !matches!(&block.terminator, Some(Terminator::Return(Operand::Copy(Place::Field { base, .. }))) if base == param)
            || closure
                .locals
                .get(id_index(param.0, "selector parameter")?)
                .map(|l| l.ty)
                != Some(*record)
        {
            return Ok(None);
        }
        let Some(callee) = self.function_by_id(target) else {
            return Ok(None);
        };
        let Some(&slot) = callee.params.get(index) else {
            return Ok(None);
        };
        if self.function_parameter_requires_owned_in(callee, slot)? {
            return Ok(None);
        }
        let Some(static_call) =
            self.static_call_of(written, args, Some(self.local_decl(dest)?.ty))?
        else {
            return Ok(None);
        };
        let Some(site) = self.call_monomorphization(static_call)? else {
            return Ok(None);
        };
        let params = self.emitted_function_param_types(&self.emitted_signature_key(callee)?)?;
        let slot_ty = params
            .as_ref()
            .and_then(|types| types.get(index).copied())
            .unwrap_or(self.function_local_decl(callee, slot)?.ty);
        let Some(Type::Function(callback)) = self.mir.types.get(slot_ty) else {
            return Ok(None);
        };
        let [input] = callback.params.as_slice() else {
            return Ok(None);
        };
        let bindings = Some(&site.bindings);
        Ok((!callback.may_throw
            && !callback.is_async
            && callback.rest.is_none()
            && self.callback_param_is_shared_reference(callback, 0, *input)
            && self.substituted_param_ty(*input, bindings) == *record
            && self.substituted_param_ty(callback.return_ty, bindings) == source.return_ty)
            .then_some(id))
    }
}
