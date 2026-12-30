//! A narrowing whose only consumer reads one field of a by-value record takes
//! just that field. It matches by reference at the original cast, preserving the
//! excluded arms' `TypeError` (`excluded_union_arms`) and evaluation order. No
//! reference survives the statement, even if a callback later replaces the source.

use smelt_mir::arm_fields::ArmField;

use super::union::MatchedUnion;
use super::*;
use crate::rust::RustExpr;

/// A field, and the variants of the source that the narrowing admits.
pub(super) struct Projection {
    /// The original enum binding.
    source: LocalId,
    /// What it is narrowed into.
    narrowed: LocalId,
    /// The field to read.
    field: Symbol,
    /// The variant of each arm of what the source is narrowed to.
    variants: Vec<usize>,
    /// The type the original cast narrowed the source to.
    target: TypeId,
}

impl FunctionEmitter<'_> {
    /// How the variable of `local` holds one field of what the program narrows into
    /// it, if it does.
    pub(super) fn union_projection(&self, local: LocalId) -> Option<&Projection> {
        self.union_projections
            .get_or_init(|| self.collect_projections())
            .get(&local)
    }

    /// The narrowings of this body that only serve to read a field
    /// ([`smelt_mir::arm_fields`]), where the union is stored as an enum of
    /// records.
    ///
    /// Decided by the types of the arms: how the text of a variable reads depends on
    /// this answer ([`Self::is_named_field`] asks for it), so nothing here may ask for
    /// one.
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
            .filter_map(|(narrowed, read)| Some((*narrowed, self.projection_for(*narrowed, read)?)))
            .filter(|(_, it)| matches!(self.read_from_arms(it, "smelt_union"), Ok(Some(_))))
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
    fn projection_for(&self, narrowed: LocalId, read: &ArmField) -> Option<Projection> {
        let members = self.concrete_union_members(self.local_decl(read.source).ok()?.ty)?;
        let admitted = self
            .concrete_union_members(read.target)
            .unwrap_or_else(|| std::slice::from_ref(&read.target));
        let variants = admitted.iter().map(|arm| {
            let found = members.iter().position(|member| member == arm);
            found.filter(|_| !self.is_erased_class_type(*arm))
        });
        Some(Projection {
            source: read.source,
            narrowed,
            field: read.field,
            variants: variants.collect::<Option<_>>()?,
            target: read.target,
        })
    }

    /// The type of the variable that holds the field: what a read of it answers.
    pub(super) fn projected_field_type(
        &self,
        projection: &Projection,
    ) -> Result<TypeId, EmitError> {
        self.place_ty(&Place::Field {
            base: projection.narrowed,
            field: projection.field,
        })
    }

    /// The value of the field, a copy of its own.
    pub(super) fn project_union_field(&self, read: &Projection) -> Result<RustExpr, EmitError> {
        let source = self.local_value(read.source)?;
        let found = self.read_from_arms(read, &source.tight())?;
        let value = found.ok_or_else(|| EmitError::new("a union has no arm with a field read"))?;
        let stored = self.field_place_ty(read.narrowed, read.field)?;
        Ok(self.settled_read(value, stored)?.0)
    }

    /// The field where the arms of the source, written `value`, store it. `None` if a
    /// read of the narrowed value does more than take it out of them, which does not
    /// depend on `value`.
    fn read_from_arms(
        &self,
        read: &Projection,
        value: &str,
    ) -> Result<Option<RustExpr>, EmitError> {
        let of = MatchedUnion {
            value: value.to_owned(),
            source: self.local_decl(read.source)?.ty,
            ty: read.target,
            variants: read.variants.clone(),
        };
        if self.concrete_union_members(read.target).is_some() {
            return match self.matched_field_read(&of, read.field)? {
                Some(found) => Ok(Some(found)),
                None => self.matched_erased_read(&of, read.field),
            };
        }
        let stored = self.union_arm_stored_read(read.target, read.field)?;
        let name = self.union_name(of.source);
        let arms = read.variants.iter().map(|index| {
            format!(
                "{name}::M{index}(smelt_union_arm) => {}",
                stored.delimited()
            )
        });
        self.arms_matched(&of, &arms.collect::<Vec<_>>()).map(Some)
    }
}
