//! Assignment statements: a value written to a place, per place shape.

use super::*;
use smelt_hir::AccessorHalf;

impl FunctionEmitter<'_> {
    /// Emits [`Rvalue::StoreBack`] of a shared handle: stores `changed` into
    /// `place` where reading the place converted it.
    ///
    /// Only a field whose type mentions the parameters of its class is
    /// converted, and only by a handle that is a view of an object built at
    /// other arguments, which the handle knows at run time.
    fn emit_store_back(
        &self,
        place: &Place,
        changed: &Operand,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let Place::Field { base, field } = place else {
            return Ok(());
        };
        let base_ty = self.local_decl(*base)?.ty;
        if !self.field_goes_through_accessors(*base, base_ty)
            || !crate::class_widening::is_generic_field(self.mir, base_ty, *field)
        {
            return Ok(());
        }
        let handle = self.local_value(*base)?;
        out.push_str(&format!("    if {}.smelt_is_view() {{\n", handle.tight()));
        self.emit_assign_place_statement(place, &Rvalue::Use(changed.clone()), out)?;
        out.push_str("    }\n");
        Ok(())
    }

    /// Emits an assignment to a local, field, or index place.
    pub(in crate::emitter) fn emit_assign_place_statement(
        &self,
        place: &Place,
        value: &Rvalue,
        out: &mut String,
    ) -> Result<(), EmitError> {
        if let Place::Field { base, field } = place
            && let Some(statement) = self.bound_store_statement(*base, *field, value)?
        {
            out.push_str(&statement);
            return Ok(());
        }
        if let Rvalue::StoreBack(changed) = value
            && smelt_mir::shared_storage::is_shared_handle(
                &self.mir.types,
                self.operand_ty(changed)?,
            )
        {
            return self.emit_store_back(place, changed, out);
        }
        match place {
            // A write through a module-level mutable global goes straight into
            // the cell; see `global_place_assign_expr` for why it must not go
            // through a materialized copy.
            Place::Global { base, projection } => {
                let statement = self.global_place_assign_expr(*base, projection, value)?;
                out.push_str("    ");
                out.push_str(statement.as_str());
                out.push_str(";\n");
                // The whole statement is emitted; the shared tail below asks
                // for `place_ty`, which a global place deliberately has not.
                return Ok(());
            }
            Place::Field { base, field } => {
                if self.emit_field_write(*base, *field, value, out)? {
                    return Ok(());
                }
            }
            Place::Index {
                base,
                index,
                negative,
                bounds,
            } => {
                if let Some(slot) = self.proven_slot_text(*base, index, bounds)? {
                    return self.emit_proven_store(*base, &slot, value, out);
                }
                return self.emit_index_write(*base, index, *negative, value, out);
            }
            Place::Local(_) => {}
        }

        let dest_ty = self.written_place_ty(place)?;
        // `place = place + piece` on a string, as `smelt_mir::opt::AppendInPlace`
        // leaves it.
        if let Rvalue::Binary {
            op: smelt_hir::BinOp::Add,
            lhs: Operand::Copy(read),
            rhs: piece,
        } = value
            && read == place
            && self.mir.types.get(dest_ty).is_some_and(Type::is_text)
        {
            let target = self.assignment_place_target(place)?;
            let receiver = match (place, target.guarded_cell()) {
                (Place::Local(_), Some(cell)) => cell.guard_expr(),
                // A field access takes a method call as it stands.
                (Place::Field { .. }, _) => RustExpr::chain(target.text().as_str()),
                _ => target.text().clone(),
            };
            let statement = self.text_append_statement(piece, |text| {
                format!("{}.push_str({text})", receiver.tight())
            })?;
            out.push_str(&format!("    {statement}\n"));
            return Ok(());
        }
        let (rendered, value_mut_borrows) = self.binding_uses.mut_borrows_while(|| {
            if let Place::Local(local) = place {
                self.local_value_expr(*local, value, dest_ty)
            } else {
                self.rvalue_expr_for_dest(value, dest_ty)
            }
        });
        let rendered_value = match place {
            Place::Field { base, field } => {
                self.slot_write_at_declared_abi(rendered?, self.slot_record_ty(*base)?, *field)?
            }
            Place::Local(_) | Place::Index { .. } | Place::Global { .. } => rendered?,
        };
        if let Place::Local(local) = place
            && (!self.is_local_declared(*local)
                || (matches!(self.local_decl(*local)?.kind, LocalKind::Temp)
                    && !self.mutable_locals.contains(local)
                    && !self.flow.escapes_catch(*local)))
        {
            let decl = self.local_decl(*local)?;
            let name = self.local_name(*local)?;
            // A `Vec` list is written in place by its own receivers
            // (`emitter::vec_list_locals`), which a shared list never needed
            // `mut` for.
            let mutability = if self.mutable_locals.contains(local)
                || (self.local_is_vec_list(*local) && self.local_binding_needs_mut(*local))
            {
                "mut "
            } else {
                ""
            };
            if self.local_uses_shared_capture_storage(*local) {
                out.push_str(&format!(
                    "    let smelt_capture_{name}: ::std::rc::Rc<::std::cell::RefCell<{}>> = ::std::rc::Rc::new(::std::cell::RefCell::new({rendered_value}));\n",
                    self.capture_cell_type(*local, decl.ty)?, rendered_value = rendered_value.delimited()
                ));
            } else {
                out.push_str(&format!(
                    "    let {mutability}{name}: {} = {rendered_value};\n",
                    self.local_declaration_type(*local, decl.ty)?,
                    rendered_value = rendered_value.delimited()
                ));
            }
            self.mark_local_declared(*local);
            return Ok(());
        }
        let target = self.assignment_place_target(place)?;
        let assignment = target.text();
        // The target's guard is taken after the value is evaluated, so a value
        // that holds its own guard on the same cell has to finish first. A
        // value that reads the very local it is stored into finishes first too:
        // a borrow it takes (`values.borrow().iter()..` in
        // `values = values.slice(1)`) lives to the end of its statement, and
        // the store would conflict with it (E0506). Bound by a `let`, the
        // value's temporaries are dropped before the store.
        // A scalar (`i = i + 1`) is read by copy and a string is consumed by
        // value (`out = out + &part`): neither holds a borrow of the target,
        // unless the target is itself a guarded cell (a shared capture), whose
        // `borrow_mut()` must not overlap the value's `borrow()` of it.
        let reads_target = match place {
            Place::Local(local) => {
                let scalar = matches!(
                    self.mir.types.get(self.local_decl(*local)?.ty),
                    Some(
                        Type::Bool
                            | Type::Int
                            | Type::Float
                            | Type::FixedInt(_)
                            | Type::String
                            | Type::PyStr
                    )
                );
                let mut reads = false;
                value.reads(|operand| reads |= operand.reads_local(*local));
                reads && (!scalar || target.guarded_cell().is_some())
            }
            // Only a field store reaches this tail among the projected
            // targets (an index or global store is emitted above); it stores
            // into the container rather than replacing the local the value
            // borrows, so only its guarded cell matters, checked below. A
            // reference class's field is the exception: the store takes the
            // base's `borrow_mut()`, which a value reading the same base
            // (`frame.0.borrow().k`, a statics frame's initializer reading
            // its captured binding) must have released first, or the store
            // panics "already borrowed".
            Place::Field { base, .. } => {
                let base_ty = self.local_decl(*base)?.ty;
                let mut reads = false;
                value.reads(|operand| reads |= operand.reads_local(*base));
                reads && self.is_reference_class_type(base_ty)
            }
            Place::Index { .. } | Place::Global { .. } => false,
        };
        if reads_target
            || target
                .guarded_cell()
                .is_some_and(|cell| value_mut_borrows.contains(&cell.cell))
        {
            out.push_str(&format!(
                "    {{ let smelt_next_value = {rendered_value}; {assignment} = smelt_next_value; }}\n", rendered_value = rendered_value.delimited(), assignment = assignment.delimited()
            ));
            return Ok(());
        }
        out.push_str(&format!(
            "    {assignment} = {rendered_value};\n",
            assignment = assignment.delimited(),
            rendered_value = rendered_value.delimited()
        ));
        Ok(())
    }

    /// A write to a field that needs more than a plain assignment.
    /// The store of `value` under `key` into the map `base_text` (of type
    /// `base_ty`, keyed by `key_ty`), as one Rust expression.
    ///
    /// A string-keyed record of ERASED values is where an object literal's
    /// accessors live (`{ __smelt_get, __smelt_setter }` markers), so its write
    /// is JavaScript's [[Set]], `smelt_record_put`: a stored setter runs, with
    /// the record as `this`. Every other map stores the value directly.
    pub(in crate::emitter) fn dict_store_text(
        &self,
        base_text: &RustExpr,
        base_ty: TypeId,
        key_ty: TypeId,
        key_text: &RustExpr,
        value: &RustExpr,
    ) -> String {
        if self.map_op_uses_smelt_record(base_ty, key_ty) && self.dict_holds_erased_values(base_ty)
        {
            return format!(
                "smelt_record_put(&{base_text}, {key_text}, {value})",
                base_text = base_text.tight(),
                key_text = key_text.delimited(),
                value = value.delimited()
            );
        }
        format!(
            "{base_text}.insert({key_text}, {value})",
            base_text = base_text.tight(),
            key_text = key_text.delimited(),
            value = value.delimited()
        )
    }

    /// The statement that gives the accessor field at `target` its getter or its
    /// setter: `function` as its `half`, whose type is `slot`.
    fn accessor_definition(
        &self,
        target: &str,
        half: AccessorHalf,
        function: &Operand,
        slot: TypeId,
    ) -> Result<String, EmitError> {
        let typed = self.value_at_type(function, slot)?;
        let (define, stored) = match half {
            AccessorHalf::Get => ("define_getter", typed),
            AccessorHalf::Set => ("define_setter", self.setter_by_value(&typed, slot)?),
        };
        Ok(format!(
            "    {target}.{define}({stored});\n",
            stored = stored.delimited()
        ))
    }

    /// The statement that writes `value` to the property `field` of the view `base`,
    /// where that may run a setter of the object's class
    /// (`crate::structural_views::Code`) or gives the object an accessor. `None`
    /// for every other write, and for a value that goes back after a change in
    /// place, which runs no setter.
    fn view_write(
        &self,
        base: LocalId,
        field: Symbol,
        value: &Rvalue,
    ) -> Result<Option<String>, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let Some(owner) = self.view_target_name(base_ty) else {
            return Ok(None);
        };
        if let Rvalue::AccessorFunction {
            half,
            slot,
            function,
        } = value
        {
            let target =
                self.held_accessor_place(&self.local_value(base)?.tight(), owner, field)?;
            return self
                .accessor_definition(&target, *half, function, *slot)
                .map(Some);
        }
        if matches!(value, Rvalue::StoreBack(_))
            || !self.context.structural_views().assigns_field(owner, field)
        {
            return Ok(None);
        }
        let wanted = self.place_ty(&Place::Field { base, field })?;
        let rendered_value = self.rvalue_expr_for_dest(value, wanted)?;
        let assign = self
            .view_accessors(owner, field)?
            .assign_call(&self.local_value(base)?.tight(), "smelt_next_value");
        Ok(Some(format!(
            "    {{ let smelt_next_value = {}; {assign} }}\n",
            rendered_value.delimited()
        )))
    }

    /// `setter`, of the function type `slot`, as the accessor storage calls it:
    /// with the value itself, also where the function takes it by reference.
    fn setter_by_value(&self, setter: &RustExpr, slot: TypeId) -> Result<RustExpr, EmitError> {
        let Some(Type::Function(signature)) = self.mir.types.get(slot) else {
            return Err(EmitError::new("a setter has a function type"));
        };
        let [written] = signature.params[..] else {
            return Err(EmitError::new("a setter takes one value"));
        };
        let (binding, reference) = if self.param_passed_by_mut_ref(signature, 0) {
            ("mut smelt_next_value", "&mut ")
        } else if self.callback_param_is_shared_reference(signature, 0, written) {
            ("smelt_next_value", "&")
        } else {
            return Ok(setter.clone());
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_setter = {setter}; ::std::rc::Rc::new(move |{binding}: {written}| smelt_setter({reference}smelt_next_value)) }}",
            setter = setter.delimited(),
            written = self.rendered_type(written)?
        )))
    }

    /// Renders [`Rvalue::AccessorSet`]. A field that no accessor answers always
    /// holds a value; where a class may refuse the write, this makes it.
    pub(in crate::emitter) fn accessor_set_expr(
        &self,
        receiver: &Operand,
        field: Symbol,
        value: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let Some(base) = receiver.local() else {
            return Err(EmitError::new("a property is written on a local"));
        };
        let base_ty = self.local_decl(base)?.ty;
        let place = Place::Field { base, field };
        if let Some(owner) = self.view_target_name(base_ty)
            && self.context.structural_views().assigns_field(owner, field)
        {
            // The view stores the value itself where no setter takes it.
            let assign = self
                .view_accessors(owner, field)?
                .assign_call(&self.local_value(base)?.tight(), "smelt_next_value");
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_next_value = {}; {assign} false }}",
                self.value_at_type(value, self.place_ty(&place)?)?
                    .delimited()
            )));
        }
        if let Some(owner) = self.view_target_name(base_ty)
            && self
                .context
                .strays()
                .sides_refuse(self.context.structural_views(), owner, field)
        {
            let mut write = String::new();
            self.emit_assign_place_statement(&place, &Rvalue::Use(value.clone()), &mut write)?;
            return Ok(RustExpr::atom(format!("{{ {} false }}", write.trim())));
        }
        if !self.reads_accessor(base_ty, field) {
            return Ok(RustExpr::atom("true"));
        }
        Ok(crate::accessor_prelude::set_expr(
            self.assignment_place_target(&place)?.text(),
            self.symbol_source_name(field)?,
            &self.value_at_type(value, self.place_ty(&place)?)?,
        ))
    }

    /// Renders [`Rvalue::KeyedAccessorSet`]: the write itself, where it may run an
    /// accessor.
    pub(in crate::emitter) fn keyed_accessor_set_expr(
        &self,
        receiver: &Operand,
        key: &Operand,
        value: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let Some(base) = receiver.local() else {
            return Err(EmitError::new("a property is written on a local"));
        };
        let base_ty = self.local_decl(base)?.ty;
        let object = self.local_value(base)?;
        let runs = match self.mir.types.get(base_ty) {
            Some(Type::Dict(..)) if !self.dict_holds_erased_values(base_ty) => {
                format!("{}.smelt_is_view()", object.tight())
            }
            held => {
                let is_record = matches!(held, Some(Type::Dict(..)));
                format!(
                    "smelt_write_may_run_code(&{}, {})",
                    if is_record {
                        format!("SmeltUnknown::Object({}.shared_object())", object.tight())
                    } else {
                        object.tight().to_string()
                    },
                    self.property_key_to_string_expr(
                        &self.operand_expr(key)?,
                        self.operand_ty(key)?
                    )?
                    .delimited()
                )
            }
        };
        let mut write = String::new();
        self.emit_index_write(
            base,
            key,
            NegativeIndex::OutOfRange,
            &Rvalue::Use(value.clone()),
            &mut write,
        )?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_runs = {runs}; if smelt_runs {{ {} }} !smelt_runs }}",
            write.trim()
        )))
    }

    /// Answers whether the statement is complete; `false` hands it to the shared tail of
    /// [`Self::emit_assign_place_statement`].
    fn emit_field_write(
        &self,
        base: LocalId,
        field: Symbol,
        value: &Rvalue,
        out: &mut String,
    ) -> Result<bool, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        // A field a subclass redeclares narrower is stored at its declaring
        // level's type: the subclass's value is upcast into it
        // (`redeclared_field`).
        if let Some(stored) = self.redeclared_field_storage(base_ty, field) {
            let place = Place::Field { base, field };
            let narrow = self.place_ty(&place)?;
            let rendered_value = self.rvalue_expr_for_dest(value, narrow)?;
            let stored_value =
                self.rendered_at_type(&rendered_value, narrow, stored, &self.render_scope())?;
            let target = self.assignment_place_target(&place)?;
            out.push_str(&format!(
                "    {{ let smelt_next_value = {stored_value}; {assignment} = smelt_next_value; }}\n",
                stored_value = stored_value.delimited(),
                assignment = target.text().delimited()
            ));
            return Ok(true);
        }
        // A JavaScript `RegExp.lastIndex` write stores into a
        // `RefCell<usize>`, so the numeric right-hand side (typed
        // `f64`) is narrowed back to `usize` at the write seam. The
        // matching read path lives in `regexp_field_expr`.
        if let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty)
            && self.is_regexp_class_symbol(*name)?
            && matches!(self.symbol_name(field)?, "lastIndex" | "last_index")
        {
            let rendered_value = self.rvalue_expr_for_dest(value, self.type_id(Type::Float)?)?;
            out.push_str(&format!(
                "    *{}.last_index.borrow_mut() = ({rendered_value}) as usize;\n",
                self.local_value(base)?.tight(),
                rendered_value = rendered_value.delimited()
            ));
            return Ok(true);
        }
        // A JavaScript function is an object, so a property write onto
        // a function-typed place is a real store, not a no-op, and the
        // place-text path below has no slot for it. It lands in the
        // function's identity-keyed own-property bag, which every other
        // representation of the same function reads through (see
        // `smelt-runtime`'s `function_object.rs`). This is the write side of
        // the `smelt_get_unknown_field` function arm.
        if let Some(Type::Function(function)) = self.mir.types.get(base_ty).cloned() {
            let unknown_ty = self.type_id(Type::Unknown)?;
            let rendered_value = self.rvalue_expr_for_dest(value, unknown_ty)?;
            let field_name = self.symbol_source_name(field)?;
            let base_text = self.local_value(base)?;
            // `Type::Function` has two Rust spellings (see `rust_type`):
            // the `SmeltErasedFunction` struct, which carries the store
            // as a method, and a typed `Rc<dyn Fn(..)>`, which reaches
            // the same bag through the free function.
            if self.is_erased_unknown_rest_function(&function) && !function.may_throw {
                out.push_str(&format!(
                    "    {base_text}.smelt_set_property({field_name:?}, {rendered_value});\n",
                    base_text = base_text.tight(),
                    rendered_value = rendered_value.delimited()
                ));
            } else {
                out.push_str(&format!(
                    "    smelt_set_function_property(&{base_text}, {field_name:?}, {rendered_value});\n", base_text = base_text.tight(), rendered_value = rendered_value.delimited()
                ));
            }
            return Ok(true);
        }
        if let Some(statement) = self.descriptor_setter_statement(base, field, value)? {
            out.push_str("    ");
            out.push_str(&statement);
            out.push('\n');
            return Ok(true);
        }
        if let Some(statement) = self.view_write(base, field, value)? {
            out.push_str(&statement);
            return Ok(true);
        }
        if self.reads_accessor(base_ty, field) {
            let place = Place::Field { base, field };
            let field_ty = self.place_ty(&place)?;
            if let Rvalue::AccessorFunction {
                half,
                slot,
                function,
            } = value
            {
                let target = self.assignment_place_target(&place)?;
                let slot_text = target.text().tight();
                out.push_str(&self.accessor_definition(&slot_text, *half, function, *slot)?);
                return Ok(true);
            }
            let rendered_value = self.rvalue_expr_for_dest(value, field_ty)?;
            let target = self.assignment_place_target(&place)?;
            out.push_str("    ");
            out.push_str(&if matches!(value, Rvalue::StoreBack(_)) {
                crate::accessor_prelude::store_back_statement(
                    target.text().delimited(),
                    &rendered_value,
                )
            } else {
                crate::accessor_prelude::write_statement(
                    target.text().delimited(),
                    self.symbol_source_name(field)?,
                    &rendered_value,
                )
            });
            out.push('\n');
            return Ok(true);
        }
        if let Some(Type::Dict(key, item)) = self.mir.types.get(base_ty) {
            let rendered_value = self.rvalue_expr_for_dest(value, *item)?;
            let key_text = self.dict_field_key_expr(*key, field)?;
            out.push_str(&format!(
                "    {};\n",
                self.dict_store_text(
                    &self.local_mut_value(base)?,
                    base_ty,
                    *key,
                    &key_text,
                    &rendered_value
                )
            ));
            return Ok(true);
        }
        // A CONCRETE union stores a tagged `SmeltUnion…` enum, so a
        // dotted property write cannot be matched with
        // `SmeltUnknown::Object(..)` patterns the way the erased arm
        // below does (`expected SmeltUnion778, found SmeltUnknown`).
        //
        // The dispatch rule is the union's OWN arms. An arm that
        // declares the property takes its member's typed field write
        // and nothing is erased. For an arm that does not, the write
        // crosses the same boundary adapter the INDEXED write on a
        // union receiver already uses (see the `Place::Index` arm
        // below, H26's rule on the write path): erase out, mutate the
        // erased view, convert back in and commit. Mutating a copy without committing it
        // would drop the write silently. `x.k = v` and `x["k"] = v` are
        // one operation in TypeScript, so they take one rule here.
        if self.concrete_union_members(base_ty).is_some() {
            if let Some(statement) = self.concrete_union_field_assign_expr(base, field, value)? {
                out.push_str("    ");
                out.push_str(statement.as_str());
                out.push('\n');
                return Ok(true);
            }
            out.push_str(&format!(
                "    {}\n",
                self.erased_union_field_write(base, field, value)?
            ));
            return Ok(true);
        }
        // A receiver of a type parameter this scope spells as a Rust generic
        // is opaque: the write crosses the same way. An object converts back to
        // itself, so the write lands on it.
        if self.is_lifted_type_param(base_ty) {
            let unknown_ty = self.type_id(Type::Unknown)?;
            let rendered_value = self.rvalue_expr_for_dest(value, unknown_ty)?;
            let field_name = self.symbol_source_name(field)?;
            let erased = self.erase(&Operand::Copy(Place::Local(base)))?;
            let written = self.rendered_at_type(
                &RustExpr::path("smelt_erased"),
                unknown_ty,
                base_ty,
                &self.render_scope(),
            )?;
            out.push_str(&self.carrier_format(self.carrier()?, format_args!(
                "    {{ let smelt_value = {rendered_value}; let mut smelt_erased = {erased}; smelt_index_assign(&mut smelt_erased, {field_name:?}.to_owned(), smelt_value); {} = {written}; }}\n",
                self.local_mut_value(base)?.delimited(), rendered_value = rendered_value.delimited(), erased = erased.delimited(), written = written.delimited()
            )));
            return Ok(true);
        }
        if matches!(
            self.mir.types.get(base_ty),
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. })
        ) || self.is_erased_class_type(base_ty)
        {
            let unknown_ty = self.type_id(Type::Unknown)?;
            let rendered_value = self.rvalue_expr_for_dest(value, unknown_ty)?;
            let base_text = self.local_mut_value(base)?;
            // A JavaScript array is an object with named properties too, so
            // an ARRAY receiver stores the property in the array's side
            // table (`SmeltArray::set_named_property`) and stays an array.
            // The fallback arm throws for an absent value and a primitive,
            // which hold no property (`smelt_set_non_object_property`), after
            // the assigned value was evaluated.
            //
            // The SOURCE property name, not the Rust-mangled symbol. An
            // erased object is a keyed map whose keys are JavaScript
            // property names, and every read side uses
            // `symbol_source_name` — `smelt_get_object_field(&map, "someProp")`.
            // Writing through `symbol_name` stored `"some_prop"` instead, so
            // `obj.someProp = 1; obj.someProp` read back `undefined` and
            // `Object.keys(obj)` reported the mangled spelling. Every
            // camelCase property assigned to an `any`/`unknown` receiver was
            // silently lost.
            let field_name = self.symbol_source_name(field)?;
            // When the assigned value reads the receiver (e.g. JS
            // self-aliasing `original.self = original`), evaluate it into a
            // temporary BEFORE taking the receiver's mutable borrow. Inlining
            // the value inside the `&mut` match arms would borrow the receiver
            // immutably while it is mutably borrowed (E0502). This mirrors the
            // `Index` erased-object path below. Non-self-referential values
            // keep the simpler inline form to avoid churn.
            // A write through an erased reference-class VIEW also lands
            // on the instance the view stands for; see
            // `view_write_through`. The value is bound once so the view
            // and the instance receive the same value.
            // A write through a CLASS VALUE reaches the class's live static
            // storage (`smelt_class_static_write`) when the program has class
            // values at all.
            // A proxy can be behind any erased receiver: its `set` trap decides.
            if self.context.demand().has(Need::Construct) {
                out.push_str(&self.carrier_format(self.carrier()?, format_args!(
                    "    {{ let smelt_value = {rendered_value}; smelt_index_assign(&mut {base_text}, {field_name:?}, smelt_value); }}\n", rendered_value = rendered_value.delimited(), base_text = base_text.tight()
                )));
                return Ok(true);
            }
            let write_through = self.context.erased_view_write_through();
            let class_statics = self.context.demand().has(Need::ClassValue);
            if write_through || class_statics {
                let view_write = if write_through {
                    format!(" smelt_object_write_through(smelt_map, {field_name:?}, &smelt_value);")
                } else {
                    String::new()
                };
                let static_write = if class_statics {
                    format!(" smelt_class_static_write(smelt_map, {field_name:?}, &smelt_value);")
                } else {
                    String::new()
                };
                out.push_str(&self.carrier_format(self.carrier()?, format_args!(
                    "    {{ let smelt_value = {rendered_value}; match &mut {base_text} {{ SmeltUnknown::Object(smelt_map) => {{ smelt_object_put(smelt_map, {field_name:?}.to_owned(), smelt_value.clone());{view_write}{static_write} }}, SmeltUnknown::Array(smelt_values) => {{ smelt_values.set_named_property({field_name:?}.to_owned(), smelt_value); }}, SmeltUnknown::Function(smelt_function) => {{ smelt_set_function_property(smelt_function, {field_name:?}, smelt_value); }}, other => smelt_set_non_object_property(other, {field_name:?}, smelt_value) }} }}\n", rendered_value = rendered_value.delimited(), base_text = base_text.tight()
                )));
                return Ok(true);
            }
            // A FUNCTION receiver keeps being a function: the write
            // lands in its identity-keyed own-property bag (see
            // `smelt-runtime`'s `function_object.rs`), which every other
            // representation of that function reads through. Falling
            // through to the primitive arm replaced the callable with a
            // one-property record, so `(f as any).x = 1` lost `f`.
            if value.reads_local(base) {
                out.push_str(&self.carrier_format(self.carrier()?, format_args!(
                    "    {{ let smelt_value = {rendered_value}; match &mut {base_text} {{ SmeltUnknown::Object(smelt_map) => {{ smelt_object_put(smelt_map, {field_name:?}.to_owned(), smelt_value); }}, SmeltUnknown::Array(smelt_values) => {{ smelt_values.set_named_property({field_name:?}.to_owned(), smelt_value); }}, SmeltUnknown::Function(smelt_function) => {{ smelt_set_function_property(smelt_function, {field_name:?}, smelt_value); }}, other => smelt_set_non_object_property(other, {field_name:?}, smelt_value) }} }}\n", rendered_value = rendered_value.delimited(), base_text = base_text.tight()
                )));
            } else {
                out.push_str(&self.carrier_format(self.carrier()?, format_args!(
                    "    match &mut {base_text} {{ SmeltUnknown::Object(smelt_map) => {{ smelt_object_put(smelt_map, {field_name:?}.to_owned(), {rendered_value}); }}, SmeltUnknown::Array(smelt_values) => {{ smelt_values.set_named_property({field_name:?}.to_owned(), {rendered_value}); }}, SmeltUnknown::Function(smelt_function) => {{ smelt_set_function_property(smelt_function, {field_name:?}, {rendered_value}); }}, other => smelt_set_non_object_property(other, {field_name:?}, {rendered_value}) }}\n", base_text = base_text.tight(), rendered_value = rendered_value.delimited()
                )));
            }
            return Ok(true);
        }
        // A dotted write to an UNDECLARED member on an index-signature
        // class (`bag.name = value`) inserts into the runtime store
        //, mirroring the computed `bag[k] = value` write, so
        // it round-trips to a later read. Declared fields keep their
        // concrete struct-field assignment via the tail path below.
        if let Some((key_ty, value_ty)) = self.class_index_store_types(base_ty)
            && !self.class_has_named_field(base_ty, field)
        {
            let rendered_value = self.rvalue_expr_for_dest(value, value_ty)?;
            out.push_str(&format!(
                "    {}.{}.insert({}, {rendered_value});\n",
                self.local_mut_value(base)?.tight(),
                smelt_hir::CLASS_INDEX_STORE_FIELD,
                self.dict_field_key_expr(key_ty, field)?.delimited(),
                rendered_value = rendered_value.delimited(),
            ));
            return Ok(true);
        }
        Ok(false)
    }

    /// A write to the element `slot` of a list, which is there: no length
    /// changes, and no other element.
    ///
    /// The value is computed first. It may read the same list, whose borrow has
    /// to end before the write takes its own.
    fn emit_proven_store(
        &self,
        base: LocalId,
        slot: &str,
        value: &Rvalue,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let Some(&Type::List(item)) = self.mir.types.get(self.local_decl(base)?.ty) else {
            return Err(EmitError::new("only a list element is proven in bounds"));
        };
        let list = self.local_value(base)?;
        let stored = self.rvalue_expr_for_dest(value, item)?;
        let rendered = stored.delimited();
        if list.is_plain_vec() {
            out.push_str(&format!("    {}[{slot}] = {rendered};\n", list.tight()));
            return Ok(());
        }
        // A view linked to the list follows the write; the hole is never asked for.
        let store = if self.context.demand().has(Need::LinkedLists) {
            let hole = self.element_missing_value(item)?;
            format!(
                "{}.set_index({slot}, smelt_assign_value, || {})",
                list.tight(),
                hole.delimited()
            )
        } else {
            format!(
                "{}[{slot}] = smelt_assign_value",
                list_write_expr(&list).tight()
            )
        };
        out.push_str(&format!(
            "    {{ let smelt_assign_value = {rendered}; {store}; }}\n"
        ));
        Ok(())
    }

    /// A write to an index place, by what the base holds.
    fn emit_index_write(
        &self,
        base: LocalId,
        index: &Operand,
        negative: NegativeIndex,
        value: &Rvalue,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        // An indexed write through a typed-array view encodes ONE
        // element into the shared storage, so a write through one view
        // is visible through every other view over the same buffer.
        // Out-of-range and non-integer indices are dropped, which is
        // what JavaScript does for a view (they would be named
        // properties, and a view has none).
        if let Some(statement) =
            self.typed_array_index_write_statement(base_ty, base, index, value)?
        {
            out.push_str("    ");
            out.push_str(&statement);
            out.push('\n');
            return Ok(());
        }
        match self.mir.types.get(base_ty) {
            Some(Type::Dict(key, item)) => {
                let rendered_value = self.rvalue_expr_for_dest(value, *item)?;
                let key_text = if self.mir.types.get(*key).is_some_and(Type::is_text) {
                    let index_ty = self.operand_ty(index)?;
                    if index_ty == *key {
                        self.value_at_type(index, *key)?
                    } else {
                        let index_text = self.operand_expr(index)?;
                        self.property_key_to_string_expr(&index_text, index_ty)?
                    }
                } else {
                    self.value_at_type(index, *key)?
                };
                out.push_str(&format!(
                    "    {};\n",
                    self.dict_store_text(
                        &self.local_mut_value(base)?,
                        base_ty,
                        *key,
                        &key_text,
                        &rendered_value
                    )
                ));
            }
            Some(Type::List(item)) => {
                let rendered_value = self.rvalue_expr_for_dest(value, *item)?;
                // The receiver is grown and written through `resize` /
                // `IndexMut`, which need a mutable borrow, but the two
                // length reads (normalizing the index and bounds-checking
                // the resize) only need `&self`. Rendering the length
                // through the mutable form put two `borrow_mut()` of the
                // same shared-capture `RefCell` on the resize line. The
                // index is bound to `smelt_assign_index` first, so each
                // read borrow drops at its statement boundary before the
                // mutable write; splitting the read borrow keeps every
                // emitted statement to at most one `borrow_mut()` of the
                // cell, avoiding the "already borrowed" panic. Write-path
                // twin of the list index READ arm in `place.rs`.
                let base_mut = list_write_expr(&self.local_value(base)?);
                let base_read = self.local_value(base)?;
                let index_text =
                    self.normalized_index_expr(&base_read.postfix(".len()"), index, negative)?;
                // Growing past the end leaves JS *holes*, which read as
                // `undefined`, not `null` (see `element_missing_value`).
                let default_value = self.element_missing_value(*item)?;
                // The assigned value is bound before the write for the same
                // reason the index is: `a[i] = a[j]` would otherwise evaluate
                // a READ borrow of the same shared cell whose guard is still
                // live when the write takes its `borrow_mut()`, panicking
                // "already borrowed". A `let` ends the read guard first.
                // A store at the end appends, and only a store past it builds
                // the hole value (`default_value` may allocate: an empty list
                // for a list element), so an in-bounds or appending store
                // never pays for it. `set_index` takes it as a closure for the
                // same reason.
                // A program that links typed lists to `unknown[]` views
                // (`crate::list_links`) stores through `set_index`, which
                // keeps a linked view in step by the one element written.
                // A plain `Vec` list (`emitter::vec_list_locals`) is linked to
                // no view, and is written in place below.
                if self.context.demand().has(Need::LinkedLists) && !base_read.is_plain_vec() {
                    out.push_str(&format!(
                        "    {{ let smelt_assign_index = {index_text}; let smelt_assign_value = {rendered_value}; {base_read}.set_index(smelt_assign_index, smelt_assign_value, || {default_value}); }}\n",
                        index_text = index_text.delimited(),
                        rendered_value = rendered_value.delimited(),
                        base_read = base_read.tight(),
                        default_value = default_value.delimited()
                    ));
                    return Ok(());
                }
                out.push_str(&format!(
                    "    {{ let smelt_assign_index = {index_text}; let smelt_assign_value = {rendered_value}; let smelt_assign_len = {base_read}.len(); if smelt_assign_index < smelt_assign_len {{ {base_mut}[smelt_assign_index] = smelt_assign_value; }} else {{ if smelt_assign_index > smelt_assign_len {{ {base_mut}.resize_with(smelt_assign_index, || {default_value}); }} {base_mut}.push(smelt_assign_value); }} }}\n", index_text = index_text.delimited(), rendered_value = rendered_value.delimited(), base_read = base_read.tight(), base_mut = base_mut.tight(), default_value = default_value.delimited()
                ));
            }
            Some(Type::Tuple(items)) => {
                let tuple_index = self.tuple_index(index, items.len())?;
                let item_ty = items
                    .get(tuple_index)
                    .copied()
                    .ok_or_else(|| EmitError::new("tuple index is out of bounds"))?;
                let rendered_value = self.rvalue_expr_for_dest(value, item_ty)?;
                out.push_str(&format!(
                    "    {}.{tuple_index} = {rendered_value};\n",
                    self.local_mut_value(base)?.tight(),
                    rendered_value = rendered_value.delimited()
                ));
            }
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. }) => {
                // Objects of known types keep them, and stay the objects the
                // rest of the program holds.
                if let Some(statement) =
                    self.concrete_union_keyed_assign_expr(base, index, value)?
                {
                    out.push_str("    ");
                    out.push_str(statement.as_str());
                    out.push('\n');
                    return Ok(());
                }
                let rendered_value =
                    self.rvalue_expr_for_dest(value, self.type_id(Type::Unknown)?)?;
                let index_ty = self.operand_ty(index)?;
                let index_text = self.operand_expr(index)?;
                let key_text = self.property_key_to_string_expr(&index_text, index_ty)?;
                // A CONCRETE union stores a tagged `SmeltUnion…` enum, so
                // it is not a `&mut SmeltUnknown` and cannot be handed to
                // the erased keyed-write helper — this arm matched
                // `Type::Union(_)` and passed the enum straight through
                // (`expected &mut SmeltUnknown, found &mut SmeltUnion164`,
                // 360 of the hono router slice's errors).
                //
                // This is H26's rule on the WRITE path, and a write needs
                // one more step than a read: cross the boundary adapter
                // OUT, mutate the erased view, then cross back IN and
                // commit the result to the place. Mutating a copy without
                // committing it would drop the write silently, which is the
                // failure this whole family is about — so the write-back is
                // the point, not a detail.
                //
                // A union with no generated enum still renders as
                // `SmeltUnknown` and keeps the direct call below.
                if self.concrete_union_members(base_ty).is_some() {
                    let union_text = self.union_name(base_ty);
                    let erased =
                        self.erase_concrete_union_expr(&self.local_value(base)?, base_ty)?;
                    out.push_str(&format!(
                        "    {{ let smelt_key = {key_text}; let smelt_value = {rendered_value}; let mut smelt_erased = {erased}; smelt_index_assign(&mut smelt_erased, smelt_key, smelt_value); {} = {union_text}::from_smelt_unknown(smelt_erased); }}\n",
                        self.local_mut_value(base)?.delimited(), key_text = key_text.delimited(), rendered_value = rendered_value.delimited(), erased = erased.delimited()
                    ));
                    return Ok(());
                }
                out.push_str(&format!(
                    "    {{ let smelt_key = {key_text}; let smelt_value = {rendered_value}; smelt_index_assign(&mut {}, smelt_key, smelt_value); }}\n",
                    self.local_mut_value(base)?.tight(), key_text = key_text.delimited(), rendered_value = rendered_value.delimited()
                ));
            }
            // A class with an index signature backs keyed writes with a
            // real store field: `bag[key] = value` inserts
            // into `bag.__smelt_index_store` so the write round-trips to a
            // later `bag[key]` read. The value is rendered at the store's
            // declared value type, keeping `T` concrete.
            Some(Type::Class { .. }) if self.class_index_store_types(base_ty).is_some() => {
                let (key_ty, value_ty) = self
                    .class_index_store_types(base_ty)
                    .ok_or_else(|| EmitError::new("class index store types missing"))?;
                let rendered_value = self.rvalue_expr_for_dest(value, value_ty)?;
                let key_text = if self.mir.types.get(key_ty).is_some_and(Type::is_text) {
                    let index_ty = self.operand_ty(index)?;
                    if index_ty == key_ty {
                        self.value_at_type(index, key_ty)?
                    } else {
                        let index_text = self.operand_expr(index)?;
                        self.property_key_to_string_expr(&index_text, index_ty)?
                    }
                } else {
                    self.value_at_type(index, key_ty)?
                };
                out.push_str(&format!(
                    "    {}.{}.insert({key_text}, {rendered_value});\n",
                    self.local_mut_value(base)?.tight(),
                    smelt_hir::CLASS_INDEX_STORE_FIELD,
                    key_text = key_text.delimited(),
                    rendered_value = rendered_value.delimited(),
                ));
            }
            // A computed-key write into a class instance dispatches on
            // the runtime key over the fields that can hold the value
            // (see `class_keyed_write`).
            Some(Type::Class { .. })
                if let Some(statement) =
                    self.class_keyed_field_write_expr(base, base_ty, index, value)? =>
            {
                out.push_str("    ");
                out.push_str(statement.as_str());
                out.push('\n');
            }
            _ => {
                let rendered_value = self.rvalue_expr(value)?;
                out.push_str(&format!(
                    "    let _ = {rendered_value};\n",
                    rendered_value = rendered_value.delimited()
                ));
            }
        }
        Ok(())
    }
}
