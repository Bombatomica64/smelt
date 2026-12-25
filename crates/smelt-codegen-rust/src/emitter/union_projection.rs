//! A narrowing whose only consumer reads one primitive field of a by-value
//! record can snapshot just that field. Match by reference at the original
//! cast, preserving the excluded arms' `TypeError` (`excluded_union_arms`) and
//! evaluation order. No reference
//! survives the statement, even if a callback later replaces the source.

use super::*;

/// A concrete field and the source variants admitted by its narrowing.
pub(super) struct Projection {
    /// The original enum binding.
    source: LocalId,
    /// The shared source field to read.
    field: Symbol,
    /// Variant indices admitted by the original cast.
    arms: Vec<usize>,
    /// The declared type of that field on every admitted variant.
    pub(super) ty: TypeId,
    /// The type the original cast narrowed the source to.
    target: TypeId,
}

impl FunctionEmitter<'_> {
    /// The binding and the field read must agree on the temporary's type.
    pub(super) fn union_projection(&self, local: LocalId) -> Option<&Projection> {
        self.union_projections
            .get_or_init(|| self.collect_projections())
            .get(&local)
    }

    /// Find single-definition temporaries with one primitive field use.
    fn collect_projections(&self) -> HashMap<LocalId, Projection> {
        let mut casts = HashMap::new();
        for block in &self.function.blocks {
            for statement in &block.statements {
                if let Statement::Assign {
                    dest,
                    value: Rvalue::UnknownCast { value, target },
                } = statement
                    && let Some(source) = value.local()
                    && let Ok(decl) = self.local_decl(source)
                    && self.concrete_union_members(decl.ty).is_some()
                    // A last use of an owned enum can move the payload.
                    // Moving out of a borrowed slot would clone it instead.
                    && (matches!(value, Operand::Copy(_)) || self.is_element_view(source))
                {
                    casts.insert(*dest, (source, *target));
                }
            }
        }
        let mut result = HashMap::new();
        if casts.is_empty() {
            return result;
        }
        // A call or await can also define a local without an assignment.
        for block in &self.function.blocks {
            if let Some(dest) = block.terminator.as_ref().and_then(Terminator::defs) {
                casts.remove(&dest);
            }
        }
        let reads = throw::local_read_counts(self.function);
        let captured = throw::closure_captured_locals(self.mir, self.function);
        for statement in self.function.blocks.iter().flat_map(|b| &b.statements) {
            // A local update (such as +=) can use AssignPlace instead
            // of Assign. Neither form needs the whole narrowed record.
            let (Statement::Assign { value, .. }
            | Statement::AssignPlace {
                place: Place::Local(_),
                value,
            }) = statement
            else {
                continue;
            };
            if !matches!(
                value,
                Rvalue::Binary { .. } | Rvalue::Struct { .. } | Rvalue::Dict(_) | Rvalue::Use(_)
            ) {
                continue;
            }
            value.reads(|operand| {
                let Operand::Copy(Place::Field { base, field }) = operand else {
                    return;
                };
                if let Some(&(source, target)) = casts.get(base)
                    && reads.get(base) == Some(&1)
                    && self.local_assignment_count(*base) == 1
                    && !captured.contains(base)
                    && let Ok(local) = self.local_decl(*base)
                    && matches!(local.kind, LocalKind::Temp)
                    && local.ty == target
                    && !self.local_uses_shared_capture_storage(*base)
                    && matches!(self.local_may_be_used_before_assignment(*base), Ok(false))
                    && let Some(projection) = self.projection_for(source, target, *field)
                {
                    result.insert(*base, projection);
                }
            });
        }
        result
    }

    /// Check exact variant membership and identical by-value field storage.
    fn projection_for(&self, source: LocalId, target: TypeId, field: Symbol) -> Option<Projection> {
        let members = self.concrete_union_members(self.local_decl(source).ok()?.ty)?;
        let targets = self
            .concrete_union_members(target)
            .unwrap_or_else(|| std::slice::from_ref(&target));
        if targets.len() >= members.len() {
            return None;
        }
        let ty = self.class_named_field_ty(*targets.first()?, field)?;
        if !matches!(
            self.mir.types.get(ty),
            Some(Type::String | Type::Float | Type::Bool)
        ) {
            return None;
        }
        let mut arms = Vec::new();
        for &member in targets {
            let Type::Class { name, args } = self.mir.types.get(member)? else {
                return None;
            };
            if !args.is_empty()
                || self.mir.has_class(*name)
                || self.is_reference_class_type(member)
                || self.is_erased_class_type(member)
                || crate::presence_storage::is_presence_field_of_type(self.mir, member, field)
                || self.class_named_field_ty(member, field) != Some(ty)
            {
                return None;
            }
            arms.push(members.iter().position(|m| *m == member)?);
        }
        Some(Projection {
            source,
            field,
            arms,
            ty,
            target,
        })
    }

    /// The owned scalar or string handle is independent of the source.
    pub(super) fn project_union_field(&self, p: &Projection) -> Result<String, EmitError> {
        let name = self.union_name(self.local_decl(p.source)?.ty);
        let field = self.context.names().field_text(self.mir, p.field);
        let read = RustExpr::path(format!("value.{field}"));
        let owned = if matches!(self.mir.types.get(p.ty), Some(Type::String)) {
            read.cloned_value()
        } else {
            read
        };
        let mut arms = Vec::new();
        for index in &p.arms {
            arms.push(format!("{name}::M{index}(value) => {}", owned.delimited()));
        }
        let source_ty = self.local_decl(p.source)?.ty;
        let members = self.concrete_union_members(source_ty).unwrap_or_default();
        let excluded = self.excluded_union_arms(
            source_ty,
            members,
            |index| p.arms.contains(&index),
            p.target,
        )?;
        Ok(format!(
            "match &{} {{ {}{excluded} }}",
            self.local_value(p.source)?.tight(),
            arms.join(", ")
        ))
    }
}
