//! Reading an operand: its owned or borrowed Rust expression, its MIR type, and
//! the rendered type text helpers those reads share.

use super::*;
use crate::emitter::early_argument::in_block;
use crate::emitter::local_binding::LocalBinding;
use crate::rust::{RustExpr, RustType};

impl FunctionEmitter<'_> {
    /// Converts a type ID to Rust text for storage positions.
    ///
    /// Struct fields, generic arguments, and other named storage positions
    /// cannot use root `impl Trait`, so function values are rendered as boxed
    /// trait objects here.
    pub(crate) fn type_text_for(mir: &Mir, ty: TypeId) -> Result<String, EmitError> {
        let context = EmitContext::new(mir)?;
        Self::type_text_for_with_context(mir, &context, ty)
    }

    /// Converts a type ID to Rust text using an existing emission context.
    pub(crate) fn type_text_for_with_context(
        mir: &Mir,
        context: &EmitContext,
        ty: TypeId,
    ) -> Result<String, EmitError> {
        FunctionEmitter::type_renderer(mir, context, ty)?
            // TODO(plan-197): this synthetic emitter's `function` is
            // `mir.functions.first()`, so the lexical scope it renders under is an
            // arbitrary *foreign* function's — neither empty nor the caller's, and
            // dependent on MIR function ordering. Four of the five callers reach it
            // from inside a live emitter that discards its own correct scope.
            // Preserved verbatim here because replacing it with an explicitly empty
            // substitution changes emitted output whenever `functions[0]` is
            // generic; fixing it needs its own byte-verified change.
            .rendered_type(ty)
            .map(RustType::into_string)
    }

    /// Converts a type ID to Rust text under an explicitly supplied
    /// type-parameter environment.
    ///
    /// This is used for class and interface storage emission, where MIR has
    /// already retained the declaring type parameter list. A type parameter
    /// outside the supplied scope renders as `SmeltUnknown`. Function bodies
    /// render under their own lexical scope (`MirFunction::type_params`).
    pub(crate) fn type_text_for_with_scoped_type_params(
        mir: &Mir,
        context: &EmitContext,
        ty: TypeId,
        substitution: &TypeSubstitution<'_>,
    ) -> Result<String, EmitError> {
        Self::rust_type_with_scoped_type_params(mir, context, ty, substitution)
            .map(RustType::into_string)
    }

    /// The rendered type of `ty` under `substitution`, outside any function.
    pub(crate) fn rust_type_with_scoped_type_params(
        mir: &Mir,
        context: &EmitContext,
        ty: TypeId,
        substitution: &TypeSubstitution<'_>,
    ) -> Result<RustType, EmitError> {
        FunctionEmitter::type_renderer(mir, context, ty)?.rust_type(ty, false, substitution)
    }

    /// The value of `field` in its record's `Default`, with scoped type
    /// parameters (see `absent_member_value`).
    pub(crate) fn absent_member_value_for(
        mir: &Mir,
        context: &EmitContext,
        field: &MirField,
        substitution: &TypeSubstitution<'_>,
    ) -> Result<RustExpr, EmitError> {
        FunctionEmitter::type_renderer(mir, context, field.ty)?.absent_member_value(
            field.name,
            field.ty,
            substitution,
        )
    }

    /// Returns the Rust suffix needed when calling a throwing function.
    pub(super) fn throwing_call_suffix(&self, callee: &MirFunction) -> &'static str {
        if self.call_is_throwing(callee) {
            "?"
        } else {
            ""
        }
    }

    /// Whether a call of `callee` yields a `Result` this body propagates.
    pub(super) fn call_is_throwing(&self, callee: &MirFunction) -> bool {
        callee.can_throw && !callee.is_async && !callee.is_generator
    }

    /// Converts an operand to its Rust text representation.
    pub(super) fn operand_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        // A throw-payload temporary is rendered as the expression it was
        // assigned, at the point that consumes it; the staging statement and
        // declaration are suppressed elsewhere. See `emitter::throw`.
        if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = operand
            && let Some(text) = self.folded_throw_payload_expr(*local)?
        {
            return Ok(text);
        }
        // A frame-owned list held in a plain `Vec<T>` leaves the frame here:
        // a move is its last use (`vec_list_locals`), so the shared array the
        // destination expects is built from the elements, and nothing in this
        // frame names the buffer again.
        if let Operand::Move(Place::Local(local)) = operand
            && self.local_is_vec_list(*local)
        {
            return Ok(self.local_expr(*local)?.vec_into_smelt_list());
        }
        // A second name of an element of columns has a copy of the record.
        if let Some(Place::Local(local)) = operand.place()
            && let Some(row) = self.row_value(*local)?
        {
            return self.row_record(&row, self.local_decl(*local)?.ty);
        }
        // Reading a variable of a `Copy` type leaves the value in it, so every
        // read has a value of its own.
        if let Operand::Copy(place @ Place::Local(local))
        | Operand::Move(place @ Place::Local(local)) = operand
            && self.is_copy_type(self.local_decl(*local)?.ty)
            && !self.move_reads_through_reference(place)?
        {
            return Ok(self.place_expr(place)?.given_up());
        }
        match operand {
            Operand::Copy(place) => {
                if let Place::Field { base, .. } = place
                    && self.is_copy_type(self.place_ty(place)?)
                {
                    return self.number_left_in_place(*base, &self.place_expr(place)?);
                }
                if matches!(
                    self.mir.types.get(self.place_ty(place)?),
                    Some(Type::Function(_))
                ) && !self.place_reads_element_view(place)
                    // A reference-class field read already clones the value out of
                    // the borrowed cell, so it is owned; a second `.clone()` would
                    // be redundant.
                    || self.place_is_reference_class_field(place)
                    // An index read constructs its result rather than projecting
                    // to a place, so it is likewise already owned.
                    || self.index_place_read_is_owned(place)
                    // A scalar lowers to a `Copy` Rust type, so reading it out of
                    // a place already yields an owned value. `i.clone()` on an
                    // `f64` is what `clippy::clone_on_copy` exists to reject, and
                    // no hand-written port would spell a loop counter that way.
                    || self.place_type_is_copy_scalar(place)?
                {
                    self.place_expr(place)
                } else {
                    Ok(self.place_expr(place)?.cloned_value())
                }
            }
            Operand::Move(place) => {
                // A value that lives in a shared capture cell is read as
                // `(*smelt_capture_x.borrow())`, a place behind a `Ref` guard.
                // Rust cannot MOVE out of that, so a move operand over such a
                // place has to clone — the same answer the `Copy` arm above
                // gives, for the same reason (the cell keeps owning the value).
                // A `Copy` scalar is excluded exactly as it is there.
                // A possibly-unbound binding reads as `(*binding.bound())`, a
                // place behind a reference, which no move can take either; so
                // does an element view binding, `(*item)` (`element_ref`).
                // A binding that is itself a borrow (`&self`, a `name: &T`
                // closure parameter, a `&mut` collection parameter, a weak
                // emitter capture) cannot be moved out of either, so its move
                // copies the referent out (`name.clone()` is a `T`).
                if let Place::Field { base, field } = place {
                    let name = self.context.names().field_text(self.mir, *field);
                    let read = (self.place_expr(place)?, self.place_ty(place)?);
                    return self.taken_apart(operand, (*base, name), read);
                }
                if let Place::Index { base, index, .. } = place
                    && let Some(Type::Tuple(items)) = self.mir.types.get(self.local_decl(*base)?.ty)
                {
                    let item = self.tuple_index(index, items.len())?;
                    let read = (self.place_expr(place)?, self.place_ty(place)?);
                    return self.taken_apart(operand, (*base, item), read);
                }
                let is_reference = self.move_reads_through_reference(place)?;
                let is_scalar = self.place_type_is_copy_scalar(place)?;
                let is_function = matches!(
                    self.mir.types.get(self.place_ty(place)?),
                    Some(Type::Function(_))
                ) && !self.place_reads_element_view(place);
                let read = self.place_expr(place)?;
                Ok(if is_reference && !is_scalar && !is_function {
                    read.cloned_value()
                } else if matches!(place, Place::Local(_)) && !is_reference && !is_scalar {
                    read.given_up()
                } else {
                    read
                })
            }
            Operand::Const(constant) => constant_expr(constant, self.indexes_utf16(), self.context),
        }
    }

    /// Whether a move out of `place` has to copy the value, because its Rust
    /// binding only reaches it through a reference (a shared capture cell, a
    /// possibly-unbound binding, a borrowed parameter, an element view).
    pub(super) fn move_reads_through_reference(&self, place: &Place) -> Result<bool, EmitError> {
        Ok(self.place_reads_through_shared_capture(place)
            || self.place_reads_element_view(place)
            || self.place_reads_named_field(place)
            || self.place_reads_row(place)?
            || self.place_reads_through_binding(place)?
            || self.local_binding_is_borrowed(place)?)
    }

    /// The value that `operand` reads out of the variable `base`: its field or
    /// tuple item `name`, which reads as `read`, of type `ty`. A move takes it out and leaves
    /// the variable the rest, if the variable holds its parts itself. One behind a
    /// handle, a guard or a reference keeps the part and gives a copy, and so does
    /// a read that is more than the place.
    pub(super) fn taken_apart(
        &self,
        operand: &Operand,
        (base, name): (LocalId, impl std::fmt::Display),
        (read, ty): (RustExpr, TypeId),
    ) -> Result<RustExpr, EmitError> {
        if self.is_copy_type(ty) {
            return self.number_left_in_place(base, &read);
        }
        let variable = self.local_value(base)?;
        let is_place = read.inspected().as_str() == variable.part(&name).as_str();
        let gives_up = is_place
            && matches!(operand, Operand::Move(_))
            && !self.is_reference_class_type(self.local_decl(base)?.ty)
            && !self.move_reads_through_reference(&Place::Local(base))?;
        Ok(if gives_up {
            variable.given_up().part(&name)
        } else {
            read.cloned_value()
        })
    }

    /// A number read out of the variable `base` as `read`, which leaves it where it
    /// is. The accessor of a handle that may be a view answers a guard, and the
    /// copy is what looks through it.
    fn number_left_in_place(&self, base: LocalId, read: &RustExpr) -> Result<RustExpr, EmitError> {
        let is_guard = self.field_goes_through_accessors(base, self.local_decl(base)?.ty);
        Ok(if is_guard {
            read.cloned_value()
        } else {
            read.inspected().owned()
        })
    }

    /// Whether `value` changes a container in place and answers that container,
    /// only so that a call can follow it (`set.add(a).add(b)`).
    pub(super) const fn answers_receiver(value: &Rvalue) -> bool {
        matches!(
            value,
            Rvalue::DictSet { .. }
                | Rvalue::DictAssign { .. }
                | Rvalue::SetAdd { .. }
                | Rvalue::ListReverse { .. }
                | Rvalue::ListSort { .. }
                | Rvalue::ListFill { .. }
                | Rvalue::ListCopyWithin { .. }
        )
    }

    /// Whether `local` is the answer of such an operation that nothing reads: the
    /// operation is then written for its effect, and `local` is not declared.
    ///
    /// Only a temporary of the compiler can be one, never a name of the program.
    pub(super) fn is_discarded_receiver(&self, local: LocalId) -> Result<bool, EmitError> {
        Ok(matches!(self.local_decl(local)?.kind, LocalKind::Temp)
            && self.local_assignment_count(local) == 1
            && !self.local_has_uses(local)
            && self
                .function
                .blocks
                .iter()
                .flat_map(|block| &block.statements)
                .any(|statement| {
                    matches!(statement, Statement::Assign { dest, value }
                        if *dest == local && Self::answers_receiver(value))
                }))
    }

    /// `value`, whose answer nothing reads, as a statement.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an insertion is a method call that needs no block; every other operation is a block of its own"
    )]
    pub(super) fn discarded_receiver_statement(
        &self,
        value: &Rvalue,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match value {
            Rvalue::DictSet { dict, key, value } => {
                Ok(self.dict_insert(dict, key, value, dest_ty)?.0)
            }
            Rvalue::SetAdd { set, item } => {
                let (binding, insert, _) = self.set_insert(set, item)?;
                Ok(in_block(&binding, insert))
            }
            _ => self.rvalue_expr(value),
        }
    }

    /// What an operation that changes `target` in place answers at `dest_ty`:
    /// nothing, or `target` itself, whose text is `target_text`, given up where
    /// the operation is its last use.
    pub(super) fn changed_in_place(
        &self,
        target: &Operand,
        target_text: &RustExpr,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if matches!(self.mir.types.get(dest_ty), Some(Type::None(_))) {
            return Ok(RustExpr::unit());
        }
        match target {
            Operand::Move(Place::Local(local)) if !self.local_is_vec_list(*local) => {
                self.operand_expr(target)
            }
            Operand::Move(_) | Operand::Copy(_) | Operand::Const(_) => {
                Ok(target_text.cloned_value())
            }
        }
    }

    /// Whether an operation on a container of type `target_ty` can answer at
    /// `dest_ty`: the container, or nothing.
    pub(super) fn answers_target_or_nothing(&self, dest_ty: TypeId, target_ty: TypeId) -> bool {
        dest_ty == target_ty || matches!(self.mir.types.get(dest_ty), Some(Type::None(_)))
    }

    /// The owned handle of a typed list read for the last time: `list` is a
    /// move of a local whose binding holds the `SmeltList` itself, so the
    /// rendered text gives up this function's handle rather than cloning it.
    /// `None` for any other operand (a copy, a projection, a borrowed binding,
    /// a non-list), which the caller reads by borrow as before.
    ///
    /// A new array built from such a handle may take over its buffer
    /// (`SmeltList::into_owned_vec`): MIR proved no later read through this
    /// name, and the runtime checks that no other handle holds the buffer.
    pub(super) fn owned_last_list_handle(
        &self,
        list: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Operand::Move(place @ Place::Local(local)) = list else {
            return Ok(None);
        };
        if self.folded_throw_payload_expr(*local)?.is_some()
            || self.move_reads_through_reference(place)?
            || !matches!(
                self.mir.types.get(self.place_ty(place)?),
                Some(Type::List(_))
            )
        {
            return Ok(None);
        }
        self.place_expr(place).map(Some)
    }

    /// Whether `place` is a bare local whose Rust binding is a borrow of the
    /// value rather than the value: the `&self` receiver, a weak emitter
    /// capture, a closure parameter spelled `name: &T`, or a function
    /// parameter passed `&mut` (`parameter_needs_mutable_reference`). MIR may
    /// move a parameter at its last use; such a binding still has to copy.
    pub(super) fn local_binding_is_borrowed(&self, place: &Place) -> Result<bool, EmitError> {
        let Place::Local(local) = place else {
            return Ok(false);
        };
        if self.by_reference_param_locals.contains(local) {
            return Ok(true);
        }
        Ok(match self.local_binding(*local)? {
            LocalBinding::Receiver | LocalBinding::WeakEmitter { .. } => true,
            LocalBinding::Plain(_) | LocalBinding::ClosureArg(_) => {
                self.function.params.contains(local)
                    && self.parameter_needs_mutable_reference(*local)
            }
            LocalBinding::SelfOwned | LocalBinding::SharedCapture(_) => false,
        })
    }

    /// A reference to `place`, where it stands: a binding that is lent to this
    /// function is one already.
    pub(super) fn place_reference(&self, place: &Place) -> Result<RustExpr, EmitError> {
        let text = self.place_expr(place)?;
        Ok(if self.local_binding_is_borrowed(place)? {
            RustExpr::reference(text.into_string())
        } else {
            RustExpr::loose(format!("&{}", text.tight()))
        })
    }

    /// Whether reading `place` projects out of a shared closure-capture cell.
    ///
    /// A local captured by reference from a sibling closure is stored in an
    /// `Rc<RefCell<T>>` and every read of it renders as
    /// `(*smelt_capture_x.borrow())`, including a field or index projection off
    /// it, whose base is that same local. Such a read borrows; it does not own.
    pub(super) fn place_reads_through_shared_capture(&self, place: &Place) -> bool {
        let root = match place {
            Place::Local(local) => *local,
            Place::Field { base, .. } | Place::Index { base, .. } => *base,
            Place::Global { .. } => return false,
        };
        self.local_uses_shared_capture_storage(root) && self.is_local_declared(root)
    }

    /// Whether reading `place` projects out of a possibly-unbound binding,
    /// which is read as `(*binding.bound())`: a place behind a reference.
    fn place_reads_through_binding(&self, place: &Place) -> Result<bool, EmitError> {
        match place {
            Place::Local(local)
            | Place::Field { base: local, .. }
            | Place::Index { base: local, .. } => self.local_is_maybe_unbound(*local),
            Place::Global { .. } => Ok(false),
        }
    }

    /// Whether a value of `ty` lowers to a `Copy` Rust type: a number, a boolean,
    /// `null` or `undefined`, and an optional or a tuple of such values.
    pub(super) fn is_copy_type(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(
                Type::Bool
                | Type::Int
                | Type::Float
                | Type::FixedInt(_)
                | Type::Variants(_)
                | Type::None(_),
            ) => true,
            Some(Type::Optional(item, _)) => self.is_copy_type(*item),
            Some(Type::Tuple(items)) => items.iter().all(|item| self.is_copy_type(*item)),
            _ => false,
        }
    }

    /// Whether a place reads a scalar that lowers to a `Copy` Rust type.
    ///
    /// `bool`, the integers and `f64` are `Copy`, so a place read of one is already an
    /// owned value and needs no `.clone()`. Only these scalars are accepted: every
    /// other Smelt type either owns a heap allocation (`String`, `SmeltList`) or
    /// lowers to a type whose `Copy`-ness depends on its parameters, and a wrong
    /// answer here would emit a move out of a borrowed place.
    fn place_type_is_copy_scalar(&self, place: &Place) -> Result<bool, EmitError> {
        Ok(self.passes_by_copy(self.place_ty(place)?))
    }

    /// Render one argument for a parameter the callee takes by shared reference.
    ///
    /// When the argument already has the parameter's type the place is borrowed
    /// directly — that is the whole point of the by-reference parameter, and it
    /// is what removes the per-element deep copy. A place that is ALREADY a
    /// shared reference in the emitted Rust (a callback parameter spelled `name:
    /// &T`, see [`Self::operand_renders_as_shared_reference`]) is passed
    /// straight through: borrowing it again would hand the callee a `&&T` that
    /// only compiles because Rust deref-coerces it away, and a hand-writing Rust
    /// team would not spell that. When a coercion is needed, the coerced
    /// temporary is referenced instead; Rust extends its lifetime to the end of
    /// the statement, so `&(expr)` is valid even though the value is unnamed.
    pub(super) fn shared_reference_argument_expr(
        &self,
        arg: &Operand,
        target_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if self.holds_function(target_ty) {
            return Ok(RustExpr::loose(format!(
                "&{}",
                self.function_value_at_slot(arg, target_ty)?.tight()
            )));
        }
        if self.operand_ty(arg)? != target_ty {
            return Ok(self.value_at_type(arg, target_ty)?.lent());
        }
        let borrowed = self.operand_borrow_expr(arg)?;
        if self.operand_renders_as_shared_reference(arg) {
            Ok(borrowed)
        } else {
            Ok(borrowed.looked_at())
        }
    }

    /// Whether a slot of type `ty` holds a function, which may be absent.
    pub(super) fn holds_function(&self, ty: TypeId) -> bool {
        let (present, ..) = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        matches!(self.mir.types.get(present), Some(Type::Function(_)))
    }

    /// A function value at the type `ty` of a slot that
    /// [holds a function](Self::holds_function), pinned to that type.
    ///
    /// A function local initialized from a closure is declared without an
    /// annotation and holds the closure's own `Rc<{closure}>`, which Rust
    /// unsizes to `Rc<dyn Fn(..)>` only at a coercion site with a known
    /// target. Two slots have none: a value behind a reference (`set.has(&g)`,
    /// `map.get(&g)`), and an element of an array literal handed to a
    /// trait-generic constructor (`SmeltJsSet::from([g.clone()])`). There the
    /// value is bound at the slot's type first, the coercion site Rust needs.
    pub(super) fn function_value_at_slot(
        &self,
        arg: &Operand,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(format!(
            "{{ let smelt_fn: {} = {}; smelt_fn }}",
            self.rendered_type(ty)?,
            self.value_at_type(arg, ty)?.delimited()
        )))
    }

    /// Whether an operand's emitted Rust text is already a `&T`.
    ///
    /// Only a parameter binding recorded in
    /// [`FunctionEmitter::by_reference_param_locals`] qualifies: a closure whose
    /// contextual `dyn Fn` passes a parameter by shared reference spells that
    /// parameter `name: &T` while MIR keeps typing the local as the bare `T`. A
    /// projection off such a place reads through the reference and yields an
    /// owned place again, so only the bare local is answered `true`.
    pub(super) fn operand_renders_as_shared_reference(&self, operand: &Operand) -> bool {
        matches!(
            operand,
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))
                if self.by_reference_param_locals.contains(local)
        )
    }

    /// The operand as a place of its own value type, never copied: for a read
    /// that only compares or inspects the value (`==` takes both sides by
    /// reference), where an owned copy would be dropped right after.
    ///
    /// Unlike [`Self::operand_borrow_expr`], a binding that refers to its value
    /// (`name: &T`, `name: &mut T`, a method's `self`) is dereferenced, so the
    /// text has type `T` and compares against a `T`.
    pub(super) fn operand_value_place_expr(
        &self,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        Ok(self.operand_borrow_expr(operand)?.referent())
    }

    /// Converts an operand to Rust text for a read whose every use is a `&self`
    /// receiver — `.len()`, `.iter()`, `.chars()`, indexing.
    ///
    /// `operand_expr` conservatively clones a `Copy` read, because in general the
    /// caller wants an owned value it can move on. When the caller only ever
    /// *borrows* the result, that clone is a whole-collection copy for nothing, and
    /// inside a loop it changes the algorithm's complexity class rather than adding a
    /// constant: `chunk`'s `data.slice(start, start + size)` lowered to
    /// `data.clone().iter().skip(.. data.clone().len() ..)`, deep-copying every
    /// element on each of `ceil(n / size)` iterations. A hand-written Rust
    /// implementation would borrow, so the emitted code should too.
    ///
    /// Only call this when the emitted expression cannot move or mutate through the
    /// text: `&self` methods qualify, `into_*`/`push`/assignment do not. `Move`
    /// operands already elide the clone in `operand_expr`, so this only changes
    /// `Copy` reads.
    pub(super) fn operand_borrow_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        // A folded throw payload is rendered as the expression it was assigned
        // rather than as a place, so there is no clone to elide; defer to the
        // shared path so both reads agree on that text.
        if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = operand
            && self.folded_throw_payload_expr(*local)?.is_some()
        {
            return self.operand_expr(operand);
        }
        // A local held in shared closure storage reads as
        // `(*smelt_capture_x.borrow())`, and that `Ref` guard lives to the end of the
        // FULL enclosing statement. The clone is what ends the borrow early: eliding
        // it would let the guard span a nested closure call that re-borrows the same
        // cell, panicking "already borrowed" — a `RefCell` crash single-threaded JS
        // never produces. See the invariant documented on `local_value`. Keep
        // the shared-storage read on the ordinary path, whatever the caller asked
        // for; a borrow-only receiver is not worth a runtime panic.
        if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = operand
            && self.local_uses_shared_capture_storage(*local)
        {
            return self.operand_expr(operand);
        }
        // An element of a list nothing writes during the statement is looked
        // at in place, not copied (`element_ref`).
        if let Operand::Copy(place) | Operand::Move(place) = operand
            && let Some(element) = self.list_element_ref_expr(place)?
        {
            return Ok(element);
        }
        // A field of a shared object is looked at in its cell (`held_borrow`).
        if let Operand::Copy(place) | Operand::Move(place) = operand
            && let Some(field) = self.borrowed_field_expr(place)?
        {
            return Ok(field);
        }
        // So is a field that each arm of a union stores.
        if let Operand::Copy(place) | Operand::Move(place) = operand
            && let Some(field) = self.borrowed_union_field_expr(place)?
        {
            return Ok(field);
        }
        match operand {
            Operand::Copy(place) | Operand::Move(place) => self.place_expr(place),
            Operand::Const(constant) => constant_expr(constant, self.indexes_utf16(), self.context),
        }
    }

    /// A `RegExp` rendered the way JavaScript stringifies one: `/source/flags`.
    ///
    /// `String(/foo/u)` and `/foo/u.toString()` are `"/foo/u"`, not the bare
    /// pattern. Every RegExp-to-string coercion routes through here so the typed
    /// and erased paths cannot drift: remeda's `isDeepEqual` compares two regexes
    /// with `data.toString() === other.toString()`, and when one side was narrowed
    /// from `unknown` while the other was cast, the two renderings disagreed.
    pub(super) fn regexp_literal_expr(receiver_text: &RustExpr) -> RustExpr {
        RustExpr::atom(format!(
            "format!(\"/{{}}/{{}}\", {receiver_text}.source, {receiver_text}.flags)",
            receiver_text = receiver_text.tight()
        ))
    }

    /// Render conversion from a JavaScript property-key value to an owned Rust string.
    pub(super) fn property_key_to_string_expr(
        &self,
        value_text: &RustExpr,
        source_key: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if !self.indexes_utf16() {
            return self.property_key_rust_string(value_text, source_key);
        }
        // A JavaScript property key is a `JsString`: a string key is itself,
        // an absent optional key keeps its empty text, and every other key is
        // its `String` text transcoded.
        match self.mir.types.get(source_key) {
            Some(Type::String) => Ok(value_text.cloned_value()),
            // A symbol, or a property key holding one, is stored on an erased
            // object under its reserved spelling; a string key is itself.
            Some(Type::PropKey) => Ok(value_text.read_in_place().postfix(".storage_key()").owned()),
            Some(Type::Symbol) => Ok(RustExpr::chain(format!(
                "JsString::from({value_text}.storage_key())",
                value_text = value_text.read_in_place().tight()
            ))
            .owned()),
            Some(Type::Optional(inner, _)) => {
                let owned_value_text = value_text.cloned_value();
                let inner_text =
                    self.property_key_to_string_expr(&RustExpr::bound("smelt_value"), *inner)?;
                Ok(owned_value_text.postfix(format!(
                    ".map_or(JsString::new(), |smelt_value| {inner_text})",
                    inner_text = inner_text.delimited()
                )))
            }
            _ => Ok(RustExpr::chain(format!(
                "JsString::from({})",
                self.property_key_rust_string(value_text, source_key)?
                    .delimited()
            ))
            .owned()),
        }
    }

    /// The property key `key` for an argument position spelled `&JsString`: a
    /// string where it is, any other key by the string made of it.
    pub(super) fn property_key_reference_expr(&self, key: &Operand) -> Result<RustExpr, EmitError> {
        let key_ty = self.operand_ty(key)?;
        if self.indexes_utf16() && self.mir.types.get(key_ty) == Some(&Type::String) {
            return self.shared_reference_argument_expr(key, key_ty);
        }
        let mut text = self.property_key_to_string_expr(&self.operand_expr(key)?, key_ty)?;
        if !self.indexes_utf16() {
            text = RustExpr::chain(format!("JsString::from({})", text.delimited())).owned();
        }
        Ok(text.lent())
    }

    /// [`Self::property_key_to_string_expr`] as a Rust `String`, the key type
    /// of a Python dict and the text a JavaScript key is built from.
    fn property_key_rust_string(
        &self,
        value_text: &RustExpr,
        source_key: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // The caller's `value_text` is usually already an owned temporary (an
        // `operand_expr` render clones the local it reads), so ask for an owned
        // copy through `cloned_value` rather than appending `.clone()`
        // unconditionally: a property key is read once per element in every
        // `groupBy`/`countBy`/`keyBy` loop, and the second copy bought nothing.
        let owned_value_text = value_text.cloned_value();
        match self.mir.types.get(source_key) {
            Some(Type::String) => Ok(owned_value_text.postfix(".to_string()")),
            Some(Type::PyStr) => Ok(owned_value_text),
            Some(Type::PropKey) => Ok(value_text.postfix(".storage_key().to_string()")),
            Some(Type::Symbol) => Ok(value_text.postfix(".storage_key()")),
            Some(Type::Bool) => Ok(value_text.postfix(".to_string()")),
            // A property KEY is a stringified number, and JavaScript's rule is
            // the one that applies: `({ [1e21]: 1 })` has the key `"1e+21"`,
            // not twenty-two digits. `smelt_property_key` already takes it for
            // an erased key, so the two spellings agree.
            Some(Type::Int) => Ok(RustExpr::chain(format!(
                "{fn_name}({value_text} as f64)",
                fn_name = smelt_stdlib::runtime_symbols::number_text::NUMBER_TO_STRING_FN,
                value_text = value_text.as_cast_operand(),
            ))),
            Some(Type::Float) => Ok(RustExpr::chain(format!(
                "{fn_name}({value_text})",
                fn_name = smelt_stdlib::runtime_symbols::number_text::NUMBER_TO_STRING_FN,
                value_text = value_text.delimited(),
            ))),
            Some(Type::Optional(inner, _)) => {
                let inner_text =
                    self.property_key_rust_string(&RustExpr::bound("smelt_value"), *inner)?;
                Ok(owned_value_text.postfix(format!(
                    ".map_or(String::new(), |smelt_value| {inner_text})",
                    inner_text = inner_text.delimited()
                )))
            }
            Some(Type::Class { name, .. }) if self.is_regexp_class_symbol(*name)? => {
                Ok(Self::regexp_literal_expr(value_text))
            }
            Some(Type::List(item_ty)) => {
                let item_text =
                    self.property_key_rust_string(&RustExpr::bound("smelt_value"), *item_ty)?;
                Ok(RustExpr::atom_on(
                    &owned_value_text,
                    format!(
                        "{owned_value_text}.into_iter().map(|smelt_value| {item_text}).collect::<Vec<_>>().join(\",\")",
                        owned_value_text = owned_value_text.tight(),
                        item_text = item_text.delimited()
                    ),
                ))
            }
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_) | Type::Class { .. }) => {
                // `smelt_property_key` inspects `SmeltUnknown` discriminants, so
                // its argument must be erased. A concrete union (`SmeltUnion…`) or
                // class instance is not a `SmeltUnknown`; erase it first so the
                // helper receives the runtime shape it matches over (E0308). A
                // source already spelled as `Unknown` erases to itself.
                // A type parameter this scope does not declare is stored erased.
                let is_stored_erased = matches!(self.mir.types.get(source_key),
                    Some(Type::TypeParam { name }) if !self.current_function_has_type_param(*name));
                let erased = if is_stored_erased {
                    value_text.to_owned()
                } else {
                    self.erase_rendered(value_text, source_key)?
                };
                Ok(RustExpr::chain(format!(
                    "smelt_property_key({erased})",
                    erased = erased.looked_at().delimited()
                )))
            }
            Some(Type::Dict(_, _)) if self.dict_may_convert_itself(source_key) => {
                let erased = self.erase_rendered(&owned_value_text, source_key)?;
                Ok(RustExpr::chain(format!(
                    "smelt_property_key({erased})",
                    erased = erased.looked_at().delimited()
                )))
            }
            _ => Ok(RustExpr::chain("\"[object Object]\".to_owned()")),
        }
    }

    /// Gets the type of an operand.
    pub(super) fn operand_ty(&self, operand: &Operand) -> Result<TypeId, EmitError> {
        match operand {
            Operand::Copy(place) | Operand::Move(place) => self.place_ty(place),
            Operand::Const(constant @ (Constant::None | Constant::Undefined)) => {
                match constant.absence(self.function.language) {
                    Some(smelt_hir::Absence::Null) => self.type_id(Type::NULL),
                    _ => Ok(self.none_ty),
                }
            }
            Operand::Const(Constant::Bool(_)) => self.type_id(Type::Bool),
            Operand::Const(Constant::Int(_)) => self.type_id(Type::Int),
            Operand::Const(Constant::Float(_)) => self.type_id(Type::Float),
            Operand::Const(Constant::BigInt(_)) => self.type_id(Type::BigInt),
            Operand::Const(Constant::PyInt(_)) => self.type_id(Type::PyInt),
            Operand::Const(Constant::String(_)) => self.type_id(self.text_type()),
            Operand::Const(Constant::StringUnits(_)) => self.type_id(Type::String),
            Operand::Const(Constant::Variant(union, _)) => self.type_id(Type::Variants(*union)),
            Operand::Const(Constant::Symbol(_)) => self.type_id(Type::Symbol),
        }
    }
}
