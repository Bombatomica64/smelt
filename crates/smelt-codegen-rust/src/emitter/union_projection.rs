//! A narrowing whose only consumer reads one primitive field of a by-value
//! record can snapshot just that field. Match by reference at the original
//! cast, preserving the excluded arms' `TypeError` (`excluded_union_arms`) and
//! evaluation order. No reference
//! survives the statement, even if a callback later replaces the source.

use smelt_mir::arm_fields::ArmField;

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

    /// The narrowings of this body that only serve to read a field
    /// ([`smelt_mir::arm_fields`]), where the union is stored as an enum of
    /// records.
    fn collect_projections(&self) -> HashMap<LocalId, Projection> {
        let moved = self.moved_narrowings();
        self.list_body
            .and_then(|body| self.context.arm_fields(self.mir).of(body.into()))
            .into_iter()
            .flatten()
            .filter(|(narrowed, read)| {
                (self.is_borrowed(read.source) || !moved.contains(*narrowed))
                    && matches!(
                        self.local_may_be_used_before_assignment(**narrowed),
                        Ok(false)
                    )
            })
            .filter_map(|(narrowed, read)| Some((*narrowed, self.projection_for(read)?)))
            .collect()
    }

    /// Whether the variable of `local` only refers to its value: nothing moves out of
    /// it, and the whole enum would be cloned instead.
    fn is_borrowed(&self, local: LocalId) -> bool {
        self.is_element_view(local) || self.by_reference_param_locals.contains(&local)
    }

    /// The narrowed locals that are given their source for good: the last use of an
    /// owned enum moves the arm out of it.
    fn moved_narrowings(&self) -> HashSet<LocalId> {
        let blocks = self.function.blocks.iter();
        blocks
            .flat_map(|block| &block.statements)
            .filter_map(|statement| {
                if let Statement::Assign {
                    dest,
                    value:
                        Rvalue::UnknownCast {
                            value: Operand::Move(_),
                            ..
                        },
                } = statement
                {
                    Some(*dest)
                } else {
                    None
                }
            })
            .collect()
    }

    /// The variants that `read` admits, if each holds its record as it is.
    fn projection_for(&self, read: &ArmField) -> Option<Projection> {
        let members = self.concrete_union_members(self.local_decl(read.source).ok()?.ty)?;
        let admitted = self
            .concrete_union_members(read.target)
            .unwrap_or_else(|| std::slice::from_ref(&read.target));
        let arms = admitted
            .iter()
            .map(|arm| {
                (!self.is_erased_class_type(*arm))
                    .then(|| members.iter().position(|member| member == arm))
                    .flatten()
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Projection {
            source: read.source,
            field: read.field,
            arms,
            ty: read.ty,
            target: read.target,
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
