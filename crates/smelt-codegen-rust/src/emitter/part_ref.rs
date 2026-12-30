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
        loop {
            let refused: Vec<LocalId> = found
                .iter()
                .copied()
                .filter(|local| {
                    let mut bases = self.assigned_to(*local).filter_map(|it| self.base_of(it));
                    !bases.all(|base| self.is_bound_as_answered(base, &found))
                })
                .collect();
            if refused.is_empty() {
                return found;
            }
            for local in refused {
                found.remove(&local);
            }
        }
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
        let ty = self.local_decl(local)?.ty;
        if !self.copy_costs(ty)
            || self.is_copy_type(ty)
            || self.holds_function(ty)
            || !self.is_plain_binding(local)?
            || self.local_may_be_used_before_assignment(local)?
            || self.lends_mutably(local)
        {
            return Ok(false);
        }
        let views = self.views_through(local);
        for value in self.assigned_to(local) {
            let Some(part) = self.part_read(value)? else {
                return Ok(false);
            };
            let lasts = self.outlives(part.base, local)
                && views
                    .iter()
                    .all(|view| self.outlives_view(part.base, *view));
            if part.text.is_none() || !lasts {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether the variable of `local` is a binding that holds a value of its type.
    fn is_plain_binding(&self, local: LocalId) -> Result<bool, EmitError> {
        Ok(!self.local_uses_shared_capture_storage(local)
            && !self.local_is_maybe_unbound(local)?
            && !self.local_is_vec_list(local)
            && !self.local_is_static_typeof_str(local)
            && !self.code_unit_locals.contains_key(&local)
            && self.keyed_local(local).is_none()
            && self.union_projection(local).is_none()
            && !self.is_named_field(local)
            && !self.is_folded_throw_payload(local))
    }

    /// Whether the variable of `base` is there wherever that of `local` is.
    fn outlives(&self, base: LocalId, local: LocalId) -> bool {
        let is_declared_first = || {
            let entry = self.function.blocks.iter();
            entry
                .filter(|block| block.id == self.function.entry)
                .flat_map(|block| &block.statements)
                .any(|statement| statement.defs() == Some(base))
        };
        self.function.params.contains(&base)
            || !self.predeclared_locals.contains(&local)
            || self.predeclared_locals.contains(&base)
            || is_declared_first()
    }

    /// The values assigned to `local`.
    fn assigned_to(&self, local: LocalId) -> impl Iterator<Item = &Rvalue> {
        self.function
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter(move |statement| statement.defs() == Some(local))
            .filter_map(Statement::value)
    }

    /// The operand that `value` reads, and the item of a tuple it takes out of it.
    fn read_of(value: &Rvalue) -> Option<(&Place, Option<usize>)> {
        if let Rvalue::Use(operand) = value {
            return Some((operand.place()?, None));
        }
        let Rvalue::TupleIndex { tuple, index } = value else {
            return None;
        };
        Some((tuple.place()?, Some(*index)))
    }

    /// The local that `value` is read out of.
    fn base_of(&self, value: &Rvalue) -> Option<LocalId> {
        match Self::read_of(value)?.0 {
            Place::Local(base) | Place::Field { base, .. } | Place::Index { base, .. } => {
                Some(*base)
            }
            Place::Global { .. } => None,
        }
    }

    /// What `value` reads, where it is. `None` if it is no read of a place, or one
    /// out of a variable that does not hold its value itself.
    fn part_read(&self, value: &Rvalue) -> Result<Option<PartOf>, EmitError> {
        let (Some((place, item)), Some(base)) = (Self::read_of(value), self.base_of(value)) else {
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
    fn views_through(&self, local: LocalId) -> Vec<LocalId> {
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
            for statement in self.function.blocks.iter().flat_map(|it| &it.statements) {
                if let Some((local, value)) = statement.defs().zip(statement.value())
                    && self.base_of(value) == Some(base)
                    && is_reference(local)
                    && found.insert(local)
                {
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
