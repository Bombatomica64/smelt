//! Records built property by property: from another record, from an object of the
//! runtime, or from the entries of a dictionary or an erased object.
//!
//! What is built and where each property comes from is decided first
//! ([`super::record_step`], [`super::record_plan`]); this module writes it.

use super::record_plan::{
    BuiltObject, CopiedProperty, EntryProperty, EntryValue, KeptInstance, PresenceSource,
    PropertySource, RecordCopy,
};
use super::*;
use crate::structural_views::cases;

impl FunctionEmitter<'_> {
    /// `mapped`, a conversion of field `key` of `target`, with a step on the
    /// error path while it runs, when the field's type holds a record.
    fn conversion_framed(
        &self,
        mapped: RustExpr,
        source_is_erased: bool,
        target: TypeId,
        key: &str,
        field_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if source_is_erased && record_coercion::is_int32_property(self.mir, field_ty) {
            let held = self.rendered_type(field_ty)?;
            return Ok(RustExpr::chain(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "<{held} as SmeltFromUnknown>::smelt_from_property(smelt_value, {key:?})"
                ),
            )));
        }
        if !source_is_erased || !record_coercion::type_holds_generated_record(self.mir, field_ty) {
            return Ok(mapped);
        }
        let record = json_decode::ts_type_text(self.mir, target);
        Ok(RustExpr::atom(format!(
            "{{ let _smelt_conv_frame = smelt_conv_enter({record:?}, {key:?}); {mapped} }}",
            mapped = mapped.delimited()
        )))
    }

    /// Returns true when a generated storage field is itself a callable value.
    ///
    /// Callable fields must be read from the struct before method-reference
    /// fallback runs; otherwise abstract virtual slots such as `this.parse`
    /// are erased into placeholder method references instead of dispatching
    /// through the concrete adapter-bound closure.
    pub(in crate::emitter) fn storage_field_is_function(&self, ty: TypeId, field: Symbol) -> bool {
        self.storage_field_function(ty, field).is_some()
    }

    /// The type of the callable a storage field holds, where it is one.
    pub(in crate::emitter) fn storage_field_function(
        &self,
        ty: TypeId,
        field: Symbol,
    ) -> Option<&FunctionType> {
        let held = self.structural_record_field(ty, field)?.ty;
        let Some(Type::Function(function)) = self.mir.types.get(held) else {
            return None;
        };
        Some(function)
    }

    /// The record `value_text` of type `source` as a new record of type `target`,
    /// by [`Self::record_copy`].
    ///
    /// A target that is a reference class is a handle over its `Inner` record, so
    /// the properties are built as the record and put in a new shared cell: the
    /// conversion between two classes TypeScript accepts because they have the same
    /// members (Hono's `basePath` returns the base class, handed to a parameter
    /// typed as the subclass that adds no members).
    pub(super) fn copied_record(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Class { name, args }) = self.mir.types.get(target) else {
            return Err(EmitError::new("internal: a copy of no record"));
        };
        let copy = self.record_copy(source, target, scope)?;
        self.trace_record_copy(source, target);
        let guard = self.enter_type_expansion(source, target);
        let record = if self.is_taken_apart(&copy, source) {
            RustExpr::bound("smelt_struct_value")
        } else {
            RustExpr::path("smelt_struct_value")
        };
        let mut field_text = copy
            .properties
            .iter()
            .map(|property| self.copied_property(property, &record, (source, target), scope))
            .collect::<Result<Vec<_>, _>>()?;
        drop(guard);
        self.push_phantom_field(&mut field_text, *name, args.len());
        // An upcast keeps the class the instance was constructed as.
        let identity_source = if self.is_reference_class_type(source) {
            "smelt_struct_value.0.borrow()"
        } else {
            "smelt_struct_value"
        };
        self.push_class_identity_field(&mut field_text, *name, Some((source, identity_source)));
        // A record built from a class instance stands for that instance
        // (`crate::function_identity`, records built from a class instance).
        if self.context.carries_function_identity(*name)
            && !self.mir.has_class(*name)
            && let Some(token) = self.instance_token(source)
        {
            field_text.push(format!(
                "{}: {}::{token}",
                crate::function_identity::FUNCTION_IDENTITY_FIELD,
                crate::function_identity::FUNCTION_TOKEN_TYPE
            ));
        }
        self.push_function_identity_field(&mut field_text, *name, Some((source, identity_source)));
        // The same object under another record type keeps the properties
        // neither type declares (`crate::json_extras`).
        let extras = self.converted_json_extras(source, *name);
        self.push_json_extras_field(&mut field_text, *name, extras.as_ref());
        let target_name = self.type_rust_name(*name)?;
        let copied = if self.is_reference_class_type(target) {
            let inner = crate::class_polymorphism::inner_literal(
                self.mir,
                self.context,
                *name,
                &field_text,
            )?;
            let cell = format!(
                "{target_name}({})",
                cases::new_cell(self.context, *name, &inner)?
            );
            match extras.as_ref().filter(|_| {
                crate::json_extras::storage(self.mir, self.context, *name)
                    == Some(crate::json_extras::ExtrasStorage::OpenShape)
            }) {
                Some(carried) => {
                    crate::json_extras::adopt_into_live(&RustExpr::atom(cell), carried)
                        .into_string()
                }
                None => cell,
            }
        } else {
            format!("{target_name} {{ {} }}", field_text.join(", "))
        };
        let kept = match &copy.kept {
            KeptInstance::None => None,
            KeptInstance::Below(classes) => Some(self.write_downcast(classes, target)?),
            KeptInstance::Viewed(viewed) => Some(self.write_viewed_record(viewed, target)?),
        };
        let built = match kept {
            Some(instance) => format!(
                "match {instance} {{ Some(smelt_downcast) => smelt_downcast, None => {copied} }}"
            ),
            None => copied,
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_struct_value = {value_text}; {built} }}",
            value_text = value_text.cloned_value().tight()
        )))
    }

    /// Whether `copy` is built of fields of a plain record of type `source`, each
    /// read once: its own copy of the record is then taken apart, and no field is
    /// copied again. A record in a cell lends its fields only, and a method, a
    /// getter or a token of the instance reads the whole.
    fn is_taken_apart(&self, copy: &RecordCopy, source: TypeId) -> bool {
        let mut read = HashSet::new();
        !self.is_reference_class_type(source)
            && self.instance_token(source).is_none()
            && matches!(copy.kept, KeptInstance::None)
            && copy.properties.iter().all(|property| match &property.from {
                PropertySource::Value {
                    field,
                    is_call: false,
                    ..
                }
                | PropertySource::WithPresence(
                    PresenceSource::Key(field)
                    | PresenceSource::OfOption(field)
                    | PresenceSource::Always(field),
                ) => read.insert(field.name),
                PropertySource::WithPresence(PresenceSource::NoKey)
                | PropertySource::Nothing
                | PropertySource::Absent => true,
                PropertySource::Value { is_call: true, .. }
                | PropertySource::WithPresence(PresenceSource::KeyConverted(_))
                | PropertySource::Getter
                | PropertySource::SameAccessor(_)
                | PropertySource::Method
                | PropertySource::BoundCallable(_) => false,
            })
    }

    /// The token of a record built from `smelt_struct_value`, an instance of
    /// type `source`: the instance's identity, and the instance itself in a
    /// program that asks for it (`crate::protocol_objects`).
    fn instance_token(&self, source: TypeId) -> Option<&'static str> {
        let is_instance = matches!(
            self.mir.types.get(source),
            Some(Type::Class { name, .. }) if self.mir.has_class(*name)
        );
        let keeps_object = is_instance && crate::protocol_objects::are_kept(self.context);
        match (self.is_reference_class_type(source), keeps_object) {
            (true, true) => Some("of_object(&smelt_struct_value.0, smelt_struct_value.clone())"),
            (true, false) => Some("of(&smelt_struct_value.0)"),
            (false, true) => Some("of_value(smelt_struct_value.clone())"),
            (false, false) => None,
        }
    }

    /// `name: value` for `property` of a new record of type `target`, built from
    /// `record`, the binding `smelt_struct_value` of type `source`.
    fn copied_property(
        &self,
        property: &CopiedProperty,
        record: &RustExpr,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let field = &property.field;
        let stored = match &property.from {
            PropertySource::WithPresence(from) => {
                self.copied_presence(from, record, (source, target), field, scope)?
            }
            PropertySource::Getter => self.class_getter_slot_expr(source, field, scope)?,
            PropertySource::SameAccessor(own) => {
                self.copied_place(record, source, own)?.cloned_value()
            }
            PropertySource::Method => {
                let method = self
                    .virtual_method_storage_field_expr(source, target, field.name)?
                    .ok_or_else(|| {
                        EmitError::new("internal: a class answers a slot by no method")
                    })?;
                self.stored_property(method, property, target)?
            }
            PropertySource::BoundCallable(own) => {
                let bound = self.receiver_bound_field_slot_expr(source, own, field, scope)?;
                self.stored_property(bound, property, target)?
            }
            PropertySource::Value {
                field: own,
                at_slot_abi,
                is_call,
            } => {
                let held = self.copied_value(record, source, own)?;
                let read = if *at_slot_abi {
                    held
                } else {
                    self.slot_read_at_substituted_abi(held, source, own.name)?
                };
                let converted = self.rendered_at_type(&read, own.ty, field.ty, scope)?;
                // Narrowing a callable object to a callable interface that
                // declares fewer members drops the source's own data fields: in
                // JavaScript those are properties of the *function value* and
                // survive the narrowing (es-toolkit's `curry` assigns
                // `wrapper.placeholder`, and its `flow` spec reads that property
                // back off a `CurriedFunction1`). The erased callable carries a
                // property bag for exactly this.
                let value = if *is_call {
                    self.callable_object_carried_properties_expr(&converted, source, target)?
                } else {
                    converted
                };
                if *at_slot_abi {
                    self.accessor_field(target, field, value, property.has_key)?
                } else {
                    self.stored_property(value, property, target)?
                }
            }
            PropertySource::Nothing => {
                self.stored_property(RustExpr::path("None"), property, target)?
            }
            PropertySource::Absent => {
                let absent =
                    self.absent_member_value(field.name, field.ty, &scope.substitution())?;
                self.stored_property(absent, property, target)?
            }
        };
        Ok(format!(
            "{field_name}: {stored}",
            field_name = self.context.names().field_text(self.mir, field.name),
            stored = stored.delimited()
        ))
    }

    /// `value`, at the type of `property` of the record `target`, as that one
    /// stores it: a function in the form its DECLARATION gave the slot, whatever
    /// the record was instantiated at (`emitter::record_slot_abi`), and a value of
    /// an accessor as an accessor answering it (`crate::accessor_prelude`).
    fn stored_property(
        &self,
        value: RustExpr,
        property: &CopiedProperty,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let field = &property.field;
        let at_abi = self.record_field_value_at_slot_abi(value.into_string(), target, field)?;
        self.accessor_field(target, field, at_abi, property.has_key)
    }

    /// [`Self::accessor_storage`] in a record of type `target`.
    fn accessor_field(
        &self,
        target: TypeId,
        field: &MirField,
        value: RustExpr,
        has_key: bool,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(target) else {
            return Err(EmitError::new("internal: a property of no record"));
        };
        Ok(self.accessor_storage(*name, field, value, has_key))
    }

    /// Where the property `own` of `record`, the binding `smelt_struct_value` of type
    /// `source`, is stored. A reference class keeps its fields inside the shared cell.
    fn copied_place(
        &self,
        record: &RustExpr,
        source: TypeId,
        own: &MirField,
    ) -> Result<RustExpr, EmitError> {
        Ok(if self.is_reference_class_type(source) {
            RustExpr::chain(self.reference_field_read_place(
                "smelt_struct_value",
                source,
                own.name,
            )?)
        } else {
            let name = self.context.names().field_text(self.mir, own.name);
            record.part(name)
        })
    }

    /// The value of the property `own` of `record`, the binding `smelt_struct_value`
    /// of type `source`; a getter runs.
    pub(in crate::emitter) fn copied_value(
        &self,
        record: &RustExpr,
        source: TypeId,
        own: &MirField,
    ) -> Result<RustExpr, EmitError> {
        let place = self.copied_place(record, source, own)?;
        let is_accessor = self.reads_accessor(source, own.name);
        Ok(if self.is_reference_class_type(source) {
            if is_accessor {
                crate::accessor_prelude::read_shared_expr(&place)
            } else {
                place.cloned_value()
            }
        } else if crate::presence_storage::is_presence_field_of_type(self.mir, source, own.name) {
            crate::presence_storage::read_place(&place).cloned_value()
        } else if is_accessor {
            crate::accessor_prelude::read_expr(&place)
        } else {
            place.cloned_value()
        })
    }

    /// The presence storage of the property `field` taken `from` `record`, the
    /// binding `smelt_struct_value` of type `source`, for a record of type `target`.
    fn copied_presence(
        &self,
        from: &PresenceSource,
        record: &RustExpr,
        (source, target): (TypeId, TypeId),
        field: &MirField,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let storage =
            |own: &MirField| self.presence_storage_place(record, None, source, own.name, false);
        let converted = |own: &MirField, value: &RustExpr| -> Result<RustExpr, EmitError> {
            let read = self.slot_read_at_substituted_abi(value.clone(), source, own.name)?;
            let typed = self.rendered_at_type(&read, own.ty, field.ty, scope)?;
            self.record_field_value_at_slot_abi(typed.into_string(), target, field)
        };
        Ok(match from {
            PresenceSource::NoKey => RustExpr::path(crate::presence_storage::ABSENT),
            PresenceSource::Key(own) => storage(own)?.cloned_value(),
            PresenceSource::KeyConverted(own) => {
                let held = storage(own)?;
                let value = crate::presence_storage::read_place(&held).cloned_value();
                RustExpr::atom(format!(
                    "if {} {{ {} }} else {{ {} }}",
                    crate::presence_storage::is_present_expr(&held).delimited(),
                    crate::presence_storage::present_expr(&converted(own, &value)?).delimited(),
                    crate::presence_storage::ABSENT
                ))
            }
            PresenceSource::OfOption(own) => crate::presence_storage::from_option_expr(&converted(
                own,
                &storage(own)?.cloned_value(),
            )?),
            PresenceSource::Always(own) => crate::presence_storage::present_expr(&converted(
                own,
                &storage(own)?.cloned_value(),
            )?),
        })
    }

    /// The Rust type `ty` is spelled as at module level, when it is the one it is
    /// spelled as here: a type parameter has no name there.
    pub(super) fn module_spelling(&self, ty: TypeId) -> Result<Option<String>, EmitError> {
        self.without_erasure_records(|| {
            let here = self.rendered_type(ty)?;
            let _module = HoistedModuleItemScope::enter(self);
            let there = self.rendered_type(ty)?;
            Ok((here.as_str() == there.as_str()).then(|| there.into_string()))
        })
    }

    /// The copy of the record `value_text` by a function of the module, registered
    /// on first use; see `EmitContext::record_adapter_helpers`.
    ///
    /// The function is reserved BEFORE its body is written, and the body is written
    /// with the expansion stack cleared, so the cycle inside it is a call of the
    /// function itself. That recursion is finite at run time: the property that
    /// answers the record again is a function, converted when it is called.
    pub(super) fn hoisted_record_copy(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        self.hoisted_conversion(value_text, (source, target), |value, scope| {
            let step = self
                .record_step(source, target, scope)?
                .ok_or_else(|| EmitError::new("internal: a copy between no two records"))?;
            self.write_record_step(step, value, (source, target), scope)
        })
    }

    /// The conversion of `value_text` between `ends` by a function of the module,
    /// whose body `write` writes on first use.
    pub(super) fn hoisted_conversion(
        &self,
        value_text: &RustExpr,
        (source, target): (TypeId, TypeId),
        write: impl FnOnce(&RustExpr, &RenderScope) -> Result<RustExpr, EmitError>,
    ) -> Result<RustExpr, EmitError> {
        let (Some(held), Some(wanted)) =
            (self.module_spelling(source)?, self.module_spelling(target)?)
        else {
            return Err(EmitError::new(
                "internal: a function of the module names a type parameter",
            ));
        };
        let _hoisted = HoistedModuleItemScope::enter(self);
        let ordinal = self.hoisted_helper(
            &self.context.minted.record_adapter_helpers,
            (held, wanted),
            || {
                // The expansions in progress at this call are not the function's.
                let _suspended =
                    helper_reservation::suspend(&self.conversions.type_expansion_stack);
                write(&RustExpr::bound("smelt_value"), &self.render_scope())
            },
        )?;
        Ok(RustExpr::from(format!(
            "{}{ordinal}({value_text})",
            crate::RECORD_ADAPTER_HELPER_PREFIX,
            value_text = value_text.delimited()
        )))
    }

    /// The number of the function of the module that `helpers` has for `key`, its
    /// body written on first use.
    pub(in crate::emitter) fn hoisted_helper<K: Clone + Ord>(
        &self,
        helpers: &helper_reservation::HelperTable<K>,
        key: K,
        body: impl FnOnce() -> Result<RustExpr, EmitError>,
    ) -> Result<usize, EmitError> {
        if let Some((ordinal, _)) = helpers.borrow().get(&key) {
            return Ok(*ordinal);
        }
        // Released again when the body cannot be written.
        let reservation = helper_reservation::reserve(&self.context.minted, helpers, key);
        let text = body()?.into_string();
        Ok(reservation.commit(text))
    }

    /// A new record of type `target` of the members the object of the runtime
    /// `value_text`, of type `source`, has.
    ///
    /// The read is the member-read rule the ordinary `x.member` uses
    /// (`host_class_member`), so a `Response`'s `status` is the prelude
    /// struct's `status()` accessor and not a field that does not exist. An
    /// OPTIONAL property the object does not have is absent.
    pub(super) fn record_of_host_members(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (Some(Type::Class { name, args }), Some(target_fields)) = (
            self.mir.types.get(target),
            self.structural_record_fields(target),
        ) else {
            return Err(EmitError::new("internal: members at no record"));
        };
        let mut field_text = Vec::new();
        for target_field in &target_fields {
            let member = self.symbol_source_name(target_field.name)?.to_owned();
            let exposed = self.host_class_member(source, &member)?;
            let has_key = exposed.is_some();
            let value = match exposed {
                Some((read, member_ty)) => {
                    let read_expr =
                        self.write_host_member(read, &RustExpr::path("smelt_host_value"))?;
                    self.rendered_at_type(&read_expr, member_ty, target_field.ty, scope)?
                }
                None => RustExpr::path("None"),
            };
            field_text.push(format!(
                "{field_name}: {stored}",
                field_name = self.context.names().field_text(self.mir, target_field.name),
                stored = self
                    .accessor_storage(*name, target_field, value, has_key)
                    .delimited()
            ));
        }
        if !args.is_empty() {
            field_text.push("_smelt_phantom: ::std::marker::PhantomData".to_owned());
        }
        self.push_class_identity_field(&mut field_text, *name, None);
        self.push_function_identity_field(&mut field_text, *name, None);
        self.push_json_extras_field(&mut field_text, *name, None);
        // The source is read once per field, so it is bound once: `value_text`
        // may be a call, and re-evaluating it per field would both duplicate
        // its effects and move any by-value argument more than once.
        let target_name = self.type_rust_name(*name)?;
        let record = if self.context.is_reference_class(*name) {
            let inner = crate::class_polymorphism::inner_literal(
                self.mir,
                self.context,
                *name,
                &field_text,
            )?;
            format!(
                "{target_name}({})",
                cases::new_cell(self.context, *name, &inner)?
            )
        } else {
            format!("{target_name} {{ {} }}", field_text.join(", "))
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_host_value = {value_text}; {record} }}",
            value_text = value_text.delimited()
        )))
    }

    /// A record of type `target` of the entries of the dictionary `value_text`, of
    /// `source_key` and `source_value`, by [`Self::entries_record`].
    ///
    /// An object literal that was first built as a dictionary is one: a missing
    /// optional property is absent, a missing required one takes the default of its
    /// type. The view of an erased object is another
    /// ([`Self::inline_record_conversion`]).
    pub(super) fn record_of_entries(
        &self,
        value_text: &RustExpr,
        (source_key, source_value): (TypeId, TypeId),
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Class { name, args }) = self.mir.types.get(target) else {
            return Err(EmitError::new("internal: entries at no record"));
        };
        if self.is_prop_key_record_key(source_key) {
            let text = self.type_id(Type::String)?;
            let stored = value_text.read_in_place().postfix(".smelt_storage()");
            return self.record_of_entries(&stored, (text, source_value), target, scope);
        }
        let record = self.entries_record((source_key, source_value), target)?;
        let entries = Entries {
            value: source_value,
            is_erased: record.is_erased,
            lends: matches!(
                self.mir.types.get(source_value),
                Some(Type::Dict(key, _)) if self.dict_uses_smelt_record(*key)
            ),
        };
        let mut field_text = record
            .properties
            .iter()
            .map(|property| self.entry_property(property, &entries, target, scope))
            .collect::<Result<Vec<_>, _>>()?;
        self.push_phantom_field(&mut field_text, *name, args.len());
        // An erased instance names its class in its `__smelt_class` marker.
        if record.is_erased && self.context.carries_class_identity(*name) {
            field_text.push(format!(
                "{}: {}",
                crate::class_identity::CLASS_IDENTITY_FIELD,
                crate::class_identity::identity_from_marker_expr(
                    self.mir,
                    *name,
                    "smelt_record_map.get_text(\"__smelt_class\")"
                )
            ));
        } else {
            self.push_class_identity_field(&mut field_text, *name, None);
        }
        self.push_function_identity_field(&mut field_text, *name, None);
        // An erased object's own keys the record type does not declare stay
        // the record's (`crate::json_extras`).
        let erased_extras =
            (record.is_erased && self.dict_uses_smelt_record(source_key)).then(|| {
                RustExpr::atom(format!(
                    "{}::from_entries(smelt_record_map.iter(), {})",
                    crate::json_extras::EXTRAS_TYPE,
                    crate::json_extras::declared_keys(self.mir, *name)
                ))
            });
        self.push_json_extras_field(&mut field_text, *name, erased_extras.as_ref());
        let target_name = self.type_rust_name(*name)?;
        if record.object == BuiltObject::Struct {
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_record_map = {value_text}; {target_name} {{ {} }} }}",
                field_text.join(", "),
                value_text = value_text.cloned_value().tight()
            )));
        }
        let inner =
            crate::class_polymorphism::inner_literal(self.mir, self.context, *name, &field_text)?;
        let rebuild = RustExpr::atom(target_name).postfix(format!(
            "({})",
            cases::new_cell(self.context, *name, &inner)?
        ));
        let body = match record.object {
            BuiltObject::Restored => self.restored_record(target, (&rebuild, &inner))?,
            BuiltObject::Adopted => {
                self.typed_dict_adopting_rebuild(&rebuild, source_value, target, scope)?
            }
            BuiltObject::Struct | BuiltObject::NewCell => rebuild,
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_record_map = {value_text}; {body} }}",
            value_text = value_text.cloned_value().tight(),
            body = body.delimited()
        )))
    }

    /// The reference record of type `target` the erased object `smelt_record_map`
    /// is the view of, or `rebuild`, a new cell around `inner`.
    ///
    /// A record view that came from an erasure of this reference record carries the
    /// live handle, and JavaScript narrowing yields that SAME object -- so the
    /// rebuild is only the answer for a view with no origin (a literal, a JSON
    /// value, a spread copy). See `reference_origin`.
    fn restored_record(
        &self,
        target: TypeId,
        (rebuild, inner): (&RustExpr, &str),
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Class { name, args }) = self.mir.types.get(target) else {
            return Err(EmitError::new("internal: an origin of no record"));
        };
        let target_name = self.type_rust_name(*name)?;
        let self_holding = self.context.is_self_holding_record(*name);
        let kept = if self_holding {
            let record_type = self.rendered_type(target)?;
            crate::reference_origin::OpenRecord {
                context: self.context,
                class: *name,
                record_type: record_type.as_str(),
                object: "smelt_record_map",
                adopts: self.context.is_live_record(*name),
            }
            .convert_expr(self.mir, &target_name, inner)?
        } else {
            crate::reference_origin::keeping_strays(
                self.mir,
                self.context,
                *name,
                rebuild,
                "&SmeltObject::from_unknown_record(smelt_record_map.clone())",
            )
        };
        let mut subclass_origins = Vec::new();
        let polymorphic = self.context.is_polymorphic_class(*name);
        let widened = self.context.is_widened_class(*name);
        // A view target takes back every object it can view.
        if !polymorphic && self.context.structural_views().is_target(*name) {
            subclass_origins =
                crate::structural_views::implementor_origins(self.mir, self.context, *name)?;
        }
        if (polymorphic || widened)
            && let Some(class) = crate::classes::find_class(self.mir, *name)
        {
            let arg_texts = self.listed_args_here(*name, args)?;
            // A polymorphic class also takes back an erased instance of
            // a subclass, as the same object (`crate::class_polymorphism`).
            if polymorphic {
                subclass_origins = crate::class_polymorphism::subclass_origins_at(
                    self.mir,
                    self.context,
                    class,
                    &arg_texts,
                    &|index, ty| {
                        let arg = args.get(index)?;
                        let mut open = HashSet::new();
                        crate::generic_bindings::collect_type_param_occurrences(
                            self.mir, *arg, &mut open,
                        );
                        (*arg == ty || open.is_empty()).then_some(*arg == ty)
                    },
                )?;
            }
            // A widened class also takes back an instance at other
            // arguments, as the same object (`crate::class_widening`).
            if widened {
                let carried = self
                    .context
                    .type_param_elision()
                    .retain_carried(*name, arg_texts);
                let path = if carried.is_empty() {
                    target_name
                } else {
                    format!("{target_name}::<{}>", carried.join(", "))
                };
                subclass_origins.extend(crate::class_widening::instantiation_origins(
                    self.mir,
                    self.context,
                    class,
                    &path,
                )?);
            }
        }
        Ok(crate::reference_origin::restore_subclass_or_rebuild_expr(
            &RustExpr::path("smelt_record_map"),
            &kept,
            &subclass_origins,
            self.context.is_live_record(*name) && !self_holding,
        ))
    }

    /// `name: value` for `property` of a new record of type `target`, built from
    /// the `entries` of `smelt_record_map`.
    fn entry_property(
        &self,
        property: &EntryProperty,
        entries: &Entries,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(target) else {
            return Err(EmitError::new("internal: an entry of no record"));
        };
        let field = &property.field;
        let field_name = self.context.names().field_text(self.mir, field.name);
        // The record's keys are the JavaScript property names, so the
        // lookup spells the field as the source does: `isHTML`, `URL`,
        // `snake_case`. The Rust field name is a rendering of that
        // spelling and cannot be inverted back into it.
        let source_name = self.symbol_source_name(field.name)?;
        // An erased object has a `#private` field under a method-prefixed key.
        let key = if property.is_hidden {
            format!("{}{source_name}", crate::class_proto::METHOD_KEY_PREFIX)
        } else {
            source_name.to_owned()
        };
        let value = self.entry_value_text(property, entries, target, scope)?;
        // A callable slot keeps the ABI its DECLARATION gave it, whatever
        // the record was instantiated at (`emitter::record_slot_abi`).
        let at_abi = self.record_field_value_at_slot_abi(value.into_string(), target, field)?;
        // A field stored with its presence is present exactly when the
        // source carries the key as an own property, even holding
        // `undefined` (which the member read answers as missing).
        if crate::presence_storage::is_presence_field(self.mir, *name, field.name) {
            return Ok(format!(
                "{field_name}: if smelt_record_map.get_text({key:?}).is_some() {{ {} }} else {{ {} }}",
                crate::presence_storage::present_expr(&at_abi).delimited(),
                crate::presence_storage::ABSENT
            ));
        }
        // A field a subclass redeclares is stored at its declaring level's
        // type (`emitter::redeclared_field`).
        let at_storage = self.field_value_at_storage(at_abi, target, field)?;
        let plain = self.accessor_storage(*name, field, at_storage, false);
        let stored = if entries.is_erased
            && !property.is_hidden
            && crate::accessor_prelude::is_accessor_field(self.mir, *name, field.name)
        {
            let object = RustExpr::atom("&smelt_record_map.shared_object()");
            self.accessor_of_erased(*name, field, &object, &plain, scope)?
        } else {
            plain
        };
        Ok(format!(
            "{field_name}: {stored}",
            stored = stored.delimited()
        ))
    }

    /// The value of `property`, at its type, from the `entries` of
    /// `smelt_record_map`.
    fn entry_value_text(
        &self,
        property: &EntryProperty,
        entries: &Entries,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let field = &property.field;
        let key = self.symbol_source_name(field.name)?;
        let present = match self.mir.types.get(entries.value) {
            Some(Type::Optional(inner, _)) if property.is_unwrapped => *inner,
            _ => entries.value,
        };
        let entry = || {
            let read = RustExpr::atom(entries.read(key, property.is_hidden));
            if property.is_unwrapped {
                read.postfix(".flatten()")
            } else {
                read
            }
        };
        let converted = |ty: TypeId| {
            let item = RustExpr::path("smelt_value").given_up();
            self.rendered_at_type(&item, present, ty, scope)
        };
        let framed =
            |ty: TypeId| self.conversion_framed(converted(ty)?, entries.is_erased, target, key, ty);
        Ok(match property.value {
            EntryValue::BoundCallable => {
                self.erased_record_callable_slot_expr("smelt_record_map", field, scope)?
            }
            EntryValue::Payload { nullish_is_absent } => {
                let Some(Type::Optional(inner, _)) = self.mir.types.get(field.ty) else {
                    return Err(EmitError::new(
                        "internal: a payload of no optional property",
                    ));
                };
                let mapped = framed(*inner)?;
                entry().postfix(if nullish_is_absent {
                    format!(
                        ".and_then(|smelt_value| if smelt_unknown_is_nullish(&smelt_value) {{ None }} else {{ Some({}) }})",
                        mapped.delimited()
                    )
                } else {
                    format!(".map(|smelt_value| {})", mapped.delimited())
                })
            }
            // The `get` answers an `Option<Option<_>>`.
            EntryValue::Whole => entry().postfix(format!(
                ".map_or(None, |smelt_value| {})",
                converted(field.ty)?.delimited()
            )),
            EntryValue::Never => RustExpr::path("None"),
            EntryValue::Required { throws: true } => {
                let mapped = framed(field.ty)?;
                let record = json_decode::ts_type_text(self.mir, target);
                let throw = record_coercion::missing_field_throw(self.mir, &record, key, field.ty);
                entry().postfix(format!(
                    ".map_or_else(|| {throw}, |smelt_value| {})",
                    mapped.delimited()
                ))
            }
            EntryValue::Required { throws: false } => {
                let mapped = framed(field.ty)?;
                let names = self.own_type_arguments(target);
                let absent = self.absent_member_value(
                    field.name,
                    field.ty,
                    &TypeSubstitution::lexical_subset(&names),
                )?;
                entry().postfix(format!(
                    ".map_or({}, |smelt_value| {})",
                    absent.delimited(),
                    mapped.delimited()
                ))
            }
            EntryValue::Unconverted => {
                self.absent_member_value(field.name, field.ty, &TypeSubstitution::erased())?
            }
        })
    }

    /// The type parameters this function declares that are arguments of the record
    /// type `target` themselves (`CurriedFunction1<T1, _>`): the ones the default of
    /// a property may name. At a call that is not generic the same name means
    /// nothing, and is erased.
    fn own_type_arguments(&self, target: TypeId) -> HashSet<Symbol> {
        let declared = self.current_function_type_params();
        match self.mir.types.get(target) {
            Some(Type::Class { args, .. }) => args
                .iter()
                .filter_map(|arg| match self.mir.types.get(*arg) {
                    Some(Type::TypeParam { name }) if declared.contains(name) => Some(*name),
                    _ => None,
                })
                .collect(),
            _ => HashSet::new(),
        }
    }

    /// The conversion of `smelt_record_map`, a dictionary of the concrete
    /// value type `source_value`, to the live record `target` (built by
    /// `rebuild`): the record the dictionary already stands for, or a new one
    /// the dictionary ADOPTS (`SmeltRecord::smelt_adopt_typed`), becoming its
    /// live typed view ([`BuiltObject::Adopted`]).
    ///
    /// An object literal whose values share one type is kept as such a
    /// dictionary when its uses rule out a struct (`literal_record_uses`). It
    /// is still one JavaScript object: a callee that writes the record it
    /// receives (`touch(flags)` with `touch(f: Flags) { f.touched = true }`)
    /// writes the caller's object, and the caller's later writes reach the
    /// callee's alias. A copy lost both (`crate::dict_adoption::RecordFlows`
    /// lifts the record and carries the view runtime for exactly this).
    fn typed_dict_adopting_rebuild(
        &self,
        rebuild: &RustExpr,
        source_value: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let hoists = self.module_spelling(source_value)?;
        let wrap = match &hoists {
            Some(spelling) => {
                RustExpr::atom(self.hoisted_value_conversion(source_value, spelling)?)
            }
            None => self.extract_rendered(&RustExpr::bound("smelt_value"), source_value, scope)?,
        };
        let unwrap = match &hoists {
            Some(spelling) => RustExpr::atom(self.hoisted_value_erasure(source_value, spelling)?),
            None => {
                self.erase_rendered(&RustExpr::path("smelt_typed").cloned_value(), source_value)?
            }
        };
        let target_name = self.rendered_type(target)?;
        let mut admitting =
            crate::stray_storage::admitting_text(self.mir, self.context, source_value);
        if !admitting.is_empty() {
            admitting = format!("drop(smelt_record_map.clone(){admitting}); ");
        }
        Ok(RustExpr::atom(format!(
            "match smelt_record_map.smelt_origin::<{target_name}>() {{ Some(smelt_origin) => smelt_origin, None => {{ let smelt_rebuilt = {rebuild}; smelt_record_map.smelt_adopt_typed(&smelt_rebuilt, move |smelt_value: SmeltUnknown| {wrap}, |smelt_typed| {unwrap}); {admitting}smelt_rebuilt }} }}",
            rebuild = rebuild.delimited(),
            wrap = wrap.delimited(),
            unwrap = unwrap.delimited()
        )))
    }

    /// `__smelt_from_unknown_record_<n>(smelt_value)`: the hoisted conversion
    /// of an erased value to `value`, registered on first use, which every
    /// adopting conversion of a dictionary of that value type calls
    /// ([`Self::typed_dict_adopting_rebuild`]), `spelling` being the type at
    /// module level ([`Self::module_spelling`]).
    ///
    /// The table is the one `hoisted_record_conversion` fills, keyed the same
    /// way by the type's Rust spelling: every entry is "this erased value as
    /// that type". Spelled inline, the conversion of a dictionary value
    /// holding callbacks is kilobytes, repeated at every site that hands such
    /// a dictionary to the record.
    fn hoisted_value_conversion(&self, value: TypeId, spelling: &str) -> Result<String, EmitError> {
        let _hoisted = HoistedModuleItemScope::enter(self);
        let ordinal = self.hoisted_helper(
            &self.context.minted.record_conversion_helpers,
            spelling.to_owned(),
            || {
                let module_scope = self.render_scope();
                self.extract_rendered(&RustExpr::bound("smelt_value"), value, &module_scope)
            },
        )?;
        Ok(format!(
            "{}{ordinal}(smelt_value)",
            crate::RECORD_CONVERSION_HELPER_PREFIX
        ))
    }

    /// `__smelt_adapt_record_<n>(smelt_typed.clone())`: the hoisted erasure
    /// of a value of type `value`, registered on first use in the
    /// `(value, SmeltUnknown)` entry of the adapter table, for the same
    /// reason as [`Self::hoisted_value_conversion`].
    fn hoisted_value_erasure(&self, value: TypeId, spelling: &str) -> Result<String, EmitError> {
        let _hoisted = HoistedModuleItemScope::enter(self);
        let ordinal = self.hoisted_helper(
            &self.context.minted.record_adapter_helpers,
            (spelling.to_owned(), "SmeltUnknown".to_owned()),
            || self.erase_rendered(&RustExpr::bound("smelt_value"), value),
        )?;
        Ok(format!(
            "{}{ordinal}(smelt_typed.clone())",
            crate::RECORD_ADAPTER_HELPER_PREFIX
        ))
    }

    /// How many type parameters the class named `name` declares.
    ///
    /// `0` for a non-generic class and for a name that is not a generated class
    /// at all, so callers can ask without checking first.
    pub(in crate::emitter) fn class_type_param_count(&self, name: Symbol) -> usize {
        // The parameters the emitted struct DECLARES: a position
        // `generic_elision` dropped is spelled nowhere, so it must not be
        // spelled here either. Same rule as the type renderer's `retain_carried`.
        let declared =
            crate::classes::find_class(self.mir, name).map_or(0, |class| class.type_params.len());
        self.context
            .type_param_elision()
            .retain_carried(name, (0..declared).collect::<Vec<_>>())
            .len()
    }
}

impl FunctionEmitter<'_> {
    /// The undeclared properties a conversion of a `source`-typed value
    /// (bound as `smelt_struct_value`) to the record `target` carries over:
    /// `None` when the target keeps none or the source holds none
    /// (`crate::json_extras`). A key the target declares is its field's.
    fn converted_json_extras(&self, source: TypeId, target: Symbol) -> Option<RustExpr> {
        crate::json_extras::storage(self.mir, self.context, target)?;
        let held = crate::json_extras::storage_of_type(self.mir, self.context, source)?;
        let extras = crate::json_extras::extras_of(&RustExpr::path("smelt_struct_value"), held);
        Some(RustExpr::atom(format!(
            "{}::spread([{}], {})",
            crate::json_extras::EXTRAS_TYPE,
            extras.into_string(),
            crate::json_extras::declared_keys(self.mir, target)
        )))
    }
}

/// The entries a record is built from.
struct Entries {
    /// The type of one.
    value: TypeId,
    /// Whether they are the properties of an erased object.
    is_erased: bool,
    /// Whether a read answers the entry itself, a record that is shared.
    lends: bool,
}

impl Entries {
    /// The entry `key` of `smelt_record_map`, an `Option`; `is_hidden` as in
    /// [`EntryProperty`].
    ///
    /// Of an erased object it is a JavaScript member read, so it answers what
    /// `smelt_get_object_field` would: prototype members, accessors, a host
    /// object's members. No typed dictionary has a prototype.
    fn read(&self, key: &str, is_hidden: bool) -> String {
        let own = if self.is_erased && is_hidden {
            let hidden = format!("{}{key}", crate::class_proto::METHOD_KEY_PREFIX);
            format!("smelt_record_map.get_text({hidden:?})")
        } else if self.is_erased {
            format!("smelt_erased_record_member(&smelt_record_map, {key:?})")
        } else {
            format!("smelt_record_map.get_text({key:?})")
        };
        // A callable slot is not a property in JavaScript, so a non-callable
        // object asserted to a callable type is observably fine until it is
        // called, and then it throws. Remeda hands `pipe` plain
        // `{ lazy, lazyArgs }` definitions through exactly that assertion.
        let entry = if self.is_erased && key == SMELT_CALL {
            format!("{own}.or_else(|| Some(smelt_not_callable_slot()))")
        } else {
            own
        };
        if self.lends {
            entry
        } else {
            format!("{entry}.cloned()")
        }
    }
}
