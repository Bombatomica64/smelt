//! Locals bound as a reference to a variable, or to a part of one.
//!
//! `const { name } = user` copies the name. A hand port writes `let name = &user.name;`
//! where `name` is only looked at and `user` keeps it for as long
//! ([`smelt_mir::sharing::BodyViews::references`]). Such a local is declared `&T` and
//! read as a parameter taken by reference is
//! ([`FunctionEmitter::by_reference_param_locals`]).
//!
//! The answer is about the program. The Rust text adds its own conditions
//! ([`FunctionEmitter::binds_reference`]). Where one does not hold, the local keeps
//! a copy, and so does every other that refers through it: the answer allows that
//! the local gets another value meanwhile, which a variable of its own does not.

use super::definitions::{base_of, read_of};
use super::*;
use crate::rust::RustExpr;

/// A value read where it is.
struct PartOf {
    /// The local it is read out of.
    base: LocalId,
    /// The text of the read, if it is a place and nothing else.
    text: Option<RustExpr>,
}

impl FunctionEmitter<'_> {
    /// The locals of this body bound as references to a variable or a part of one.
    pub(super) fn part_references(&self) -> HashSet<LocalId> {
        let Some(body) = self.body_views() else {
            return HashSet::new();
        };
        let is_bound = |local: &LocalId| self.binds_reference(*local).unwrap_or(false);
        let bound = body.references.iter().copied().filter(is_bound);
        let mut found: HashSet<LocalId> = bound.collect();
        let refused = found.iter().copied().filter(|local| {
            let mut bases = self.assigned_to(*local).filter_map(base_of);
            !bases.all(|base| self.is_bound_as_answered(base, &found))
        });
        let mut open: Vec<LocalId> = refused.collect();
        while let Some(local) = open.pop() {
            if found.remove(&local) {
                open.extend(self.read_out_of(local));
            }
        }
        found
    }

    /// Whether `base` is a reference in the generated code if the answer says so.
    /// `bound` has the references to variables.
    fn is_bound_as_answered(&self, base: LocalId, bound: &HashSet<LocalId>) -> bool {
        let answered = self.body_views();
        let is_answered = self.context.is_lent(self.function.id, base)
            || answered
                .is_some_and(|it| it.references.contains(&base) || it.views.contains_key(&base));
        !is_answered
            || bound.contains(&base)
            || self.is_element_view(base)
            || self.by_reference_param_locals.contains(&base)
    }

    /// The Rust-side conditions on binding `local` as a reference: a copy would cost
    /// something, both variables are plain bindings that hold their type, what is
    /// assigned is a place in a variable that lasts as long, and no call takes the
    /// local by `&mut`.
    fn binds_reference(&self, local: LocalId) -> Result<bool, EmitError> {
        if !self.can_be_a_reference(local)? || !self.is_plain_binding(local)? {
            return Ok(false);
        }
        let views = self.views_through(local);
        for value in self.assigned_to(local) {
            let base = if let Some((base, _)) = self.present_reference(local, value)? {
                Some(base).filter(|_| self.is_plain_binding(base).unwrap_or(false))
            } else {
                self.part_read(value)?
                    .and_then(|part| part.text.is_some().then_some(part.base))
            };
            let mut through = views.iter().chain([&local]);
            if !base.is_some_and(|it| through.all(|local| self.outlives(it, *local))) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether the variable of `local` can hold a reference to a value of its type, and
    /// a copy would cost something.
    pub(super) fn can_be_a_reference(&self, local: LocalId) -> Result<bool, EmitError> {
        let ty = self.local_decl(local)?.ty;
        Ok(self.copy_costs(ty)
            && !self.is_copy_type(ty)
            && !self.holds_function(ty)
            && self.is_stored_whole(local)?
            && !self.local_may_be_used_before_assignment(local)?
            && !self.lends_mutably(local))
    }

    /// Whether the variable of `local` is a binding that holds a value of its type.
    fn is_plain_binding(&self, local: LocalId) -> Result<bool, EmitError> {
        Ok(self.is_stored_whole(local)?
            && self.union_projection(local).is_none()
            && !self.is_named_field(local))
    }

    /// The same, of a local that is given no field and no arm of another: which of
    /// those have a variable depends on which locals are views.
    fn is_stored_whole(&self, local: LocalId) -> Result<bool, EmitError> {
        Ok(!self.local_uses_shared_capture_storage(local)
            && !self.local_is_maybe_unbound(local)?
            && !self.local_is_vec_list(local)
            && !self.local_is_static_typeof_str(local)
            && !self.code_unit_locals.contains_key(&local)
            && self.keyed_local(local).is_none()
            && !self.is_folded_throw_payload(local))
    }

    /// What `value` reads, where it is. `None` if it is no read of a place, or one
    /// out of a variable that does not hold its value itself.
    fn part_read(&self, value: &Rvalue) -> Result<Option<PartOf>, EmitError> {
        let (Some((place, item)), Some(base)) = (read_of(value), base_of(value)) else {
            return Ok(None);
        };
        if !self.is_plain_binding(base)? || self.place_is_reference_class_field(place) {
            return Ok(None);
        }
        let variable = self.local_value(base)?;
        let whole = match place {
            // A method that a subclass inherits is written for the subclass, and its
            // `self` is one, whatever class the local has.
            Place::Local(_) if variable.is_receiver() => return Ok(None),
            Place::Local(_) => variable,
            Place::Field { field, .. } => {
                variable.part(self.context.names().field_text(self.mir, *field))
            }
            Place::Index { index, .. } => match self.mir.types.get(self.local_decl(base)?.ty) {
                Some(Type::Tuple(items)) => variable.part(self.tuple_index(index, items.len())?),
                _ => return Ok(None),
            },
            Place::Global { .. } => return Ok(None),
        };
        // A read that converts what it finds, or runs code, reads as something else.
        let is_place = self.place_expr(place)?.inspected().as_str() == whole.as_str();
        Ok(Some(PartOf {
            base,
            text: is_place.then(|| match item {
                Some(index) => whole.part(index),
                None => whole,
            }),
        }))
    }

    /// The value that `local = value` gives a local bound as a reference. `None` for
    /// any other local.
    fn part_reference_definition(
        &self,
        local: LocalId,
        value: &Rvalue,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.refers_to_a_part(local) {
            return Ok(None);
        }
        if let Some((_, reference)) = self.present_reference(local, value)? {
            return Ok(Some(reference));
        }
        let text = self.part_read(value)?.and_then(|part| part.text);
        text.map(|place| Some(place.lent()))
            .ok_or_else(|| EmitError::new("a reference is given a value that is no place"))
    }

    /// What `local = value` gives the variable of `local`: a reference to what is
    /// read, a view of the element (`emitter::element_ref`), or a value of its own.
    pub(super) fn bound_value(
        &self,
        local: LocalId,
        value: &Rvalue,
    ) -> Result<RustExpr, EmitError> {
        if let Some(reference) = self.part_reference_definition(local, value)? {
            return Ok(reference);
        }
        match self.element_view_definition(local, value)? {
            Some(view) => Ok(view),
            None => self.local_value_expr(local, value, self.local_decl(local)?.ty),
        }
    }

    /// The views of an element, by the answer, that are reached through `local`.
    pub(super) fn views_through(&self, local: LocalId) -> Vec<LocalId> {
        let Some(body) = self.body_views() else {
            return Vec::new();
        };
        let is_answered =
            |it: LocalId| body.references.contains(&it) || body.views.contains_key(&it);
        let reached = self.reached_through(local, is_answered).into_iter();
        reached.filter(|it| body.views.contains_key(it)).collect()
    }

    /// The locals bound as a reference to a part of what `root` refers to, or as a
    /// view of an element of it, also through each other.
    pub(super) fn referring_through(&self, root: LocalId) -> HashSet<LocalId> {
        self.reached_through(root, |local| {
            self.refers_to_a_part(local) || self.is_element_view(local)
        })
    }

    /// Whether `value` reads the variable of `local`, by its name or through a
    /// reference to it or to a part of it.
    pub(super) fn reads_variable(&self, value: &Rvalue, local: LocalId) -> bool {
        let mut read = HashSet::new();
        value.read_locals(|it| {
            read.insert(it);
        });
        read.contains(&local)
            || read.iter().any(|it| self.refers_to_a_part(*it))
                && !self.referring_through(local).is_disjoint(&read)
    }

    /// The locals given a part of `root`, or of another of them, that `is_reference`
    /// holds for.
    fn reached_through(
        &self,
        root: LocalId,
        is_reference: impl Fn(LocalId) -> bool,
    ) -> HashSet<LocalId> {
        let mut found = HashSet::new();
        let mut open = vec![root];
        while let Some(base) = open.pop() {
            for local in self.read_out_of(base) {
                if is_reference(local) && found.insert(local) {
                    open.push(local);
                }
            }
        }
        found
    }

    /// Whether `local` is no parameter, and bound as a reference.
    pub(super) fn refers_to_a_part(&self, local: LocalId) -> bool {
        self.by_reference_param_locals.contains(&local) && !self.function.params.contains(&local)
    }
}
