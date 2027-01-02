//! Aggregate literals: lists, sets, dicts, tuples and class records built from
//! their element operands at a destination type.

use super::*;
use crate::rust::{FieldInit, RustExpr};

impl FunctionEmitter<'_> {
    /// Add the phantom field to a record literal's `fields` when `class`, carrying
    /// `type_arg_count` arguments, declares one for type parameters no field spells.
    pub(super) fn push_phantom_field(
        &self,
        fields: &mut Vec<FieldInit>,
        class: Symbol,
        type_arg_count: usize,
    ) {
        if self
            .context
            .type_param_elision()
            .emits_phantom(class, type_arg_count)
        {
            fields.push(FieldInit::new(
                "_smelt_phantom",
                "::std::marker::PhantomData",
            ));
        }
    }

    /// Add the runtime class tag to a record literal of `class` when the class
    /// carries one ([`crate::class_identity`]).
    ///
    /// `copied_from` is the record the literal converts, when there is one:
    /// a conversion between two classes of one hierarchy (an upcast) keeps the
    /// class the instance was constructed as, so the tag is copied from a
    /// source that carries one. Everything else (an allocation, a source of
    /// another shape) is an instance of `class` itself.
    pub(super) fn push_class_identity_field(
        &self,
        fields: &mut Vec<FieldInit>,
        class: Symbol,
        copied_from: Option<(TypeId, &str)>,
    ) {
        if !self.context.carries_class_identity(class) {
            return;
        }
        let field = crate::class_identity::CLASS_IDENTITY_FIELD;
        let copied =
            copied_from.and_then(|(source_ty, source)| match self.mir.types.get(source_ty) {
                Some(Type::Class { name, .. }) if self.context.carries_class_identity(*name) => {
                    Some(format!("{source}.{field}"))
                }
                _ => None,
            });
        let value =
            copied.unwrap_or_else(|| crate::class_identity::identity_literal(self.mir, class));
        fields.push(FieldInit::new(field, value));
    }

    /// Add the function-identity token to a record literal of `record` when
    /// the record carries one ([`crate::function_identity`]) and `fields`
    /// does not already supply it (`function_record_expr` does).
    ///
    /// `copied_from` is the record the literal converts, when there is one:
    /// a record converted from another record that carries a token stands for
    /// the same function. Everything else was built from no function.
    pub(super) fn push_function_identity_field(
        &self,
        fields: &mut Vec<FieldInit>,
        record: Symbol,
        copied_from: Option<(TypeId, &str)>,
    ) {
        let field = crate::function_identity::FUNCTION_IDENTITY_FIELD;
        if !self.context.carries_function_identity(record)
            || fields.iter().any(|part| part.name == field)
        {
            return;
        }
        let copied =
            copied_from.and_then(|(source_ty, source)| match self.mir.types.get(source_ty) {
                Some(Type::Class { name, .. }) if self.context.carries_function_identity(*name) => {
                    Some(format!("{source}.{field}.clone()"))
                }
                _ => None,
            });
        let value = copied.unwrap_or_else(|| "::std::default::Default::default()".to_owned());
        fields.push(FieldInit::new(field, value));
    }

    /// Add the hidden undeclared-properties field (`crate::json_extras`) to a
    /// literal of the by-value record `record` that has one: `extras` when
    /// the literal copies some (a spread, a conversion), else empty.
    pub(super) fn push_json_extras_field(
        &self,
        fields: &mut Vec<FieldInit>,
        record: Symbol,
        extras: Option<&RustExpr>,
    ) {
        if !crate::json_extras::has_field(self.mir, self.context, record)
            || fields
                .iter()
                .any(|part| part.name == crate::json_extras::EXTRAS_FIELD)
        {
            return;
        }
        fields.push(extras.map_or_else(
            crate::json_extras::empty_field_init,
            crate::json_extras::field_init,
        ));
    }

    /// A list literal at its destination.
    pub(super) fn list_literal_expr(
        &self,
        value: &Rvalue,
        items: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // A contextual tuple assertion keeps the literal as a `List`
        // rvalue while changing its destination storage to a Rust tuple.
        // Render its heterogeneous elements directly into that tuple.
        if let Some(Type::Tuple(target_items)) = self.mir.types.get(dest_ty)
            && target_items.len() == items.len()
        {
            let items_text = RustExpr::from(
                items
                    .iter()
                    .zip(target_items)
                    .map(|(item, target_ty)| self.value_at_type(item, *target_ty))
                    .collect::<Result<Vec<_>, _>>()?
                    .join(", "),
            );
            return if target_items.len() == 1 {
                Ok(RustExpr::atom(format!(
                    "({items_text},)",
                    items_text = items_text.delimited()
                )))
            } else {
                Ok(RustExpr::atom(format!(
                    "({items_text})",
                    items_text = items_text.delimited()
                )))
            };
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(dest_ty) {
            // `Type::Tuple` belongs here for the same reason as the
            // others: the arm above renders a literal into a Rust tuple
            // when the destination IS one, and an optional destination
            // has to reach it through this recursion. Without the tuple
            // in this list an `Option<(A, B, C)>` destination fell
            // through to the homogeneous `vec![..]` fallback, which
            // infers its element type from the first element and then
            // rejects the rest -- hono's `Matcher<T>` (a
            // `[RegExp, HandlerData<T>[][], StaticMap<T>]` returned as
            // `Matcher<T> | null`) reported it as "expected SmeltRegExp,
            // found SmeltList<SmeltUnknown>" on element 2.
            if matches!(
                self.mir.types.get(*inner),
                Some(
                    Type::List(_)
                        | Type::Tuple(_)
                        | Type::Unknown
                        | Type::TypeParam { .. }
                        | Type::Union(_)
                        // `T | null | undefined`: present in both layers.
                        | Type::Optional(..)
                )
            ) || self.is_erased_class_type(*inner)
                || self.is_record_of_builtin_members(*inner)
            {
                let inner_text = self.rvalue_expr_for_dest(value, *inner)?;
                return Ok(RustExpr::chain(format!(
                    "Some({inner_text})",
                    inner_text = inner_text.delimited()
                )));
            }
        }
        // A list literal whose destination is a UNION belongs in the
        // arm that holds a collection, built at that arm's element
        // type. Falling through to the erasure below turned
        // `f([["a", "b"]])` — where the parameter is
        // `[string, string][] | Record<string, string> | Headers`, the
        // shape WHATWG spells `HeadersInit` — into an erased array the
        // union then reconstructed at runtime
        // (`SmeltUnion5::from_smelt_unknown(SmeltUnknown::Array(..))`),
        // which is two conversions and a lost type for a value whose
        // arm the compiler knows. TypeScript infers `string[][]` for a
        // bare nested literal, so the arm's own tuple spelling is
        // reached by coercing the elements, not by erasing them.
        //
        // Only a UNIQUE collection arm is claimed, the same rule
        // `inject_union_value` uses: with two list arms the
        // literal's own element types cannot say which was meant, and
        // erasure is the honest answer.
        if let Some((index, arm_ty)) =
            self.union_collection_arm_for_list_literal(dest_ty, items.len())
        {
            let inner = self.rvalue_expr_for_dest(value, arm_ty)?;
            return Ok(RustExpr::opaque(format!(
                "{}::M{index}({inner})",
                self.union_name(dest_ty),
                inner = inner.delimited()
            )));
        }
        // An array at a record type (`count([1, 2])` with `value: { length:
        // number }`) is read member by member, as a bound array is
        // (`builtin_value_at_record`).
        let at_record = self.is_record_of_builtin_members(dest_ty);
        if at_record || self.has_dynamic_shape(dest_ty) {
            let items_text = RustExpr::from(
                items
                    .iter()
                    .map(|item| self.erase(item))
                    .collect::<Result<Vec<_>, _>>()?
                    .join(", "),
            );
            let erased = self.erase_array_expr(&items_text)?;
            if at_record {
                return self.extract_rendered(&erased, dest_ty, &self.render_scope());
            }
            // A concrete-union destination rebuilds the tagged union from
            // the erased array.
            if self.concrete_union_members(dest_ty).is_some() {
                return Ok({
                    let receiver = self.union_name(dest_ty);
                    RustExpr::atom_on(
                        &receiver,
                        format!(
                            "{receiver}::from_smelt_unknown({erased})",
                            erased = erased.delimited()
                        ),
                    )
                });
            }
            return Ok(erased);
        }
        if let Some(&Type::List(item_ty)) = self.mir.types.get(dest_ty) {
            if let Some(entries) = self.constant_items(items, item_ty)? {
                return Ok(RustExpr::atom(format!(
                    "{}::from_iter({entries})",
                    self.list_container(item_ty),
                    entries = entries.delimited()
                ))
                .smelt_list());
            }
            let items_text = self.list_literal_items_expr(items, item_ty)?;
            // Annotate the backing Vec with the element type so heterogeneous
            // closures coerce to the shared `Rc<dyn Fn>` element.
            let elem_text = self.rendered_type(item_ty)?;
            return Ok(RustExpr::atom(format!(
                "{container}::from({{ let smelt_list_items: Vec<{elem_text}> = vec![{items_text}]; smelt_list_items }})",
                container = self.list_container(item_ty),
                items_text = items_text.delimited()
            ))
            .smelt_list());
        }
        let items_text = RustExpr::from(
            items
                .iter()
                .map(|item| self.operand_expr(item))
                .collect::<Result<Vec<_>, _>>()?
                .join(", "),
        );
        Ok(RustExpr::atom(format!(
            "vec![{items_text}]",
            items_text = items_text.delimited()
        )))
    }

    /// The items of a large constant literal of a list or a set
    /// ([`Self::constant_entries`]).
    fn constant_items(
        &self,
        items: &[Operand],
        item_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let entries: Vec<_> = items.iter().map(|item| [item]).collect();
        self.constant_entries(&entries, [item_ty])
    }

    /// The comma-separated elements of a list literal, each at `item_ty`.
    fn list_literal_items_expr(
        &self,
        items: &[Operand],
        item_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::from(
            items
                .iter()
                .map(|item| self.value_at_type(item, item_ty))
                .collect::<Result<Vec<_>, _>>()?
                .join(", "),
        ))
    }

    /// The value an assignment of `value` to `dest` renders: the ordinary
    /// rendering at the destination type, unless `dest` is held in a plain
    /// `Vec<T>` (`emitter::vec_list_locals`) or takes a callable off a record
    /// slot ([`Self::slot_copy_at_local_abi`]). Every path that writes a whole
    /// local goes through here, so a `Vec` local never receives a
    /// `SmeltList` value.
    pub(super) fn local_value_expr(
        &self,
        dest: LocalId,
        value: &Rvalue,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if self.local_is_vec_list(dest) {
            self.vec_list_assignment_expr(value, dest_ty)
        } else {
            let rendered = self.rvalue_expr_for_dest(value, dest_ty)?;
            self.slot_copy_at_local_abi(rendered, dest, value)
        }
    }

    /// The value assigned to a list local held in a plain `Vec<T>`: a list
    /// literal is built as a `Vec`, a move from another such local passes the
    /// `Vec` itself, and any other fresh list takes the elements of the list
    /// the operation builds.
    fn vec_list_assignment_expr(
        &self,
        value: &Rvalue,
        list_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Rvalue::List(items) = value {
            return self.vec_list_literal_expr(items, list_ty);
        }
        if let Rvalue::Use(Operand::Move(Place::Local(source))) = value
            && self.local_is_vec_list(*source)
        {
            return Ok(RustExpr::path(self.local_name(*source)?.into_owned()));
        }
        if smelt_mir::rvalue_mints_fresh_list(value) {
            return self.fresh_vec_list_expr(value, list_ty);
        }
        Err(EmitError::new(
            "internal: a Vec list local is assigned a value vec_list_locals does not admit",
        ))
    }

    /// A list literal assigned to a local held in a plain `Vec<T>`
    /// (`emitter::vec_list_locals`): `Vec::new()`, or `vec![..]` with each
    /// element at the list's element type. The local's declaration spells
    /// `Vec<T>`, which is what heterogeneous closures coerce to.
    pub(super) fn vec_list_literal_expr(
        &self,
        items: &[Operand],
        list_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(&Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("a Vec list local must have a list type"));
        };
        if items.is_empty() {
            return Ok(RustExpr::chain("Vec::new()"));
        }
        if let Some(entries) = self.constant_items(items, item_ty)? {
            return Ok(RustExpr::atom(format!(
                "Vec::from_iter({entries})",
                entries = entries.delimited()
            )));
        }
        let items_text = self.list_literal_items_expr(items, item_ty)?;
        Ok(RustExpr::atom(format!(
            "vec![{items_text}]",
            items_text = items_text.delimited()
        )))
    }

    /// A set literal at its destination.
    pub(super) fn set_literal_expr(
        &self,
        items: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Some(&Type::Optional(present, _)) = self.mir.types.get(dest_ty)
            && matches!(self.mir.types.get(present), Some(Type::Set(_)))
        {
            let literal = self.set_literal_expr(items, present)?;
            return Ok(RustExpr::chain(format!("Some({})", literal.delimited())));
        }
        let item_ty = match self.mir.types.get(dest_ty) {
            Some(Type::Set(item_ty)) => Some(*item_ty),
            _ => None,
        };
        // A destination that is not a `Set` keeps the hashed
        // container, as it always has.
        let container = item_ty.map_or("SmeltPrimSet", |set_item_ty| {
            self.set_container_name(set_item_ty)
        });
        if items.is_empty() {
            return Ok(RustExpr::atom_on(&container, format!("{container}::new()")));
        }
        if let Some(set_item_ty) = item_ty
            && let Some(entries) = self.constant_items(items, set_item_ty)?
        {
            return Ok(RustExpr::atom_on(
                &container,
                format!(
                    "{container}::from_iter({entries})",
                    entries = entries.delimited()
                ),
            ));
        }
        let items_text = RustExpr::from(
            items
                .iter()
                .map(|item| {
                    if let Some(set_item_ty) = item_ty {
                        if self.holds_function(set_item_ty) {
                            return self.function_value_at_slot(item, set_item_ty);
                        }
                        self.value_at_type(item, set_item_ty)
                    } else {
                        self.operand_expr(item)
                    }
                })
                .collect::<Result<Vec<_>, _>>()?
                .join(", "),
        );
        Ok(RustExpr::atom_on(
            &container,
            format!(
                "{container}::from([{items_text}])",
                items_text = items_text.delimited()
            ),
        ))
    }

    /// A dict literal at its destination.
    pub(super) fn dict_literal_expr(
        &self,
        entries: &[(Operand, Operand)],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Some(&Type::Optional(present, _)) = self.mir.types.get(dest_ty)
            && matches!(
                self.mir.types.get(present),
                Some(Type::Dict(..) | Type::JsMap(..))
            )
        {
            let literal = self.dict_literal_expr(entries, present)?;
            return Ok(RustExpr::chain(format!("Some({})", literal.delimited())));
        }
        if let Some(record_text) = self.record_literal_expr_for_dest(entries, dest_ty)? {
            return Ok(record_text);
        }
        if self.has_dynamic_shape(dest_ty) {
            let entries_text = RustExpr::from(
                entries
                    .iter()
                    .map(|(key, entry_value)| {
                        Ok(format!(
                            "({}, {})",
                            self.value_at_type(key, self.type_id(self.text_type())?)?
                                .delimited(),
                            self.erase(entry_value)?.delimited()
                        ))
                    })
                    .collect::<Result<Vec<_>, EmitError>>()?
                    .join(", "),
            );
            return Ok(self.erase_object_expr(&entries_text)?);
        }
        // A source-spelled `Map` dest and a plain `Dict`/record dest share
        // the same `Rvalue::Dict` literal; `dest_is_js_map` selects the
        // `SmeltJsMap` backing (whose erasure stamps `__smelt_map`) for
        // the former, even when string-keyed.
        let dest_is_js_map = matches!(self.mir.types.get(dest_ty), Some(Type::JsMap(_, _)));
        let dict_types = match self.mir.types.get(dest_ty) {
            Some(Type::Dict(key_ty, value_ty) | Type::JsMap(key_ty, value_ty)) => {
                Some((*key_ty, *value_ty))
            }
            _ => None,
        };
        // What builds the container: a call on its type.
        let constants = match dict_types {
            Some(types) => {
                let pairs: Vec<_> = entries.iter().map(|(key, held)| [key, held]).collect();
                self.constant_entries(&pairs, types.into())?
            }
            None => None,
        };
        let is_constant = constants.is_some();
        let build = match constants {
            Some(constant_entries) => format!("from_iter({})", constant_entries.delimited()),
            None => format!(
                "from([{}])",
                self.dict_literal_entries_expr(entries, dict_types)?
                    .delimited()
            ),
        };
        if dest_is_js_map {
            // The destination type accounts for erased keys and values.
            return Ok(RustExpr::atom(format!("SmeltJsMap::{build}")).owned());
        }
        if let Some((key_ty, _)) = dict_types {
            if self.dict_uses_smelt_record(key_ty) {
                return Ok(RustExpr::atom(format!("SmeltRecord::{build}")).owned());
            }
            if self.is_prop_key_record_key(key_ty) {
                return Ok(RustExpr::atom(self.carrier_format(
                    self.carrier()?,
                    format_args!("SmeltPropKeyRecord::{build}"),
                ))
                .owned());
            }
            if self.dict_uses_js_key_map(key_ty) {
                return Ok(RustExpr::atom(
                    self.keyed_text(key_ty, format_args!("SmeltJsMap::{build}"))?,
                )
                .owned());
            }
        }
        // `from_iter` works for every hasher, so the type says which: the usual one.
        let map = if is_constant {
            "<::indexmap::IndexMap<_, _>>"
        } else {
            "::indexmap::IndexMap"
        };
        Ok(RustExpr::loose(format!("{map}::{build}")).owned())
    }

    /// The comma-separated entries of a dict literal, each a pair at `dict_types`.
    fn dict_literal_entries_expr(
        &self,
        entries: &[(Operand, Operand)],
        dict_types: Option<(TypeId, TypeId)>,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::from(
            entries
                .iter()
                .map(|(key, entry_value)| {
                    let key_text = if let Some((key_ty, _)) = dict_types {
                        if self.mir.types.get(key_ty).is_some_and(Type::is_text)
                            && self
                                .mir
                                .types
                                .get(self.operand_ty(key)?)
                                .is_none_or(|candidate| !candidate.is_text())
                        {
                            self.property_key_to_string_expr(
                                &self.operand_expr(key)?,
                                self.operand_ty(key)?,
                            )?
                        } else if self.holds_function(key_ty) {
                            self.function_value_at_slot(key, key_ty)?
                        } else {
                            self.value_at_type(key, key_ty)?
                        }
                    } else {
                        self.operand_expr(key)?
                    };
                    let value_text = if let Some((_, value_ty)) = dict_types {
                        if self.holds_function(value_ty) {
                            self.function_value_at_slot(entry_value, value_ty)?
                                .into_string()
                        } else {
                            self.value_at_type(entry_value, value_ty)?.into_string()
                        }
                    } else {
                        self.operand_expr(entry_value)?.into_string()
                    };
                    Ok(format!(
                        "({key_text}, {value_text})",
                        key_text = key_text.delimited()
                    ))
                })
                .collect::<Result<Vec<_>, EmitError>>()?
                .join(", "),
        ))
    }

    /// A tuple literal at its destination.
    pub(super) fn tuple_literal_expr(
        &self,
        items: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Some(Type::Tuple(target_items)) = self.mir.types.get(dest_ty) {
            if target_items.is_empty() {
                return Ok(RustExpr::atom(crate::stdlib::empty_tuple(self.mir)));
            }
            let offset = items.len().saturating_sub(target_items.len());
            let items_text = RustExpr::from(
                target_items
                    .iter()
                    .enumerate()
                    .map(|(index, target_item)| {
                        let item_index = index
                            .checked_add(offset)
                            .ok_or_else(|| EmitError::new("tuple item index overflowed"))?;
                        // An optional element (`[r: number, a?: number]`) the
                        // literal leaves off is absent.
                        let Some(item) = items.get(item_index) else {
                            if matches!(self.mir.types.get(*target_item), Some(Type::Optional(..)))
                            {
                                return self.default_value(*target_item);
                            }
                            return Err(EmitError::new(
                                "tuple destination has more items than literal",
                            ));
                        };
                        self.value_at_type(item, *target_item)
                    })
                    .collect::<Result<Vec<_>, _>>()?
                    .join(", "),
            );
            return if target_items.len() == 1 {
                Ok(RustExpr::atom(format!(
                    "({items_text},)",
                    items_text = items_text.delimited()
                )))
            } else {
                Ok(RustExpr::atom(format!(
                    "({items_text})",
                    items_text = items_text.delimited()
                )))
            };
        }
        let items_text = RustExpr::from(
            items
                .iter()
                .map(|item| self.operand_expr(item))
                .collect::<Result<Vec<_>, _>>()?
                .join(", "),
        );
        if items.is_empty() {
            Ok(RustExpr::unit())
        } else if items.len() == 1 {
            Ok(RustExpr::atom(format!(
                "({items_text},)",
                items_text = items_text.delimited()
            )))
        } else {
            Ok(RustExpr::atom(format!(
                "({items_text})",
                items_text = items_text.delimited()
            )))
        }
    }

    /// The storage of `field` of a new instance of `class` holding `value`: an
    /// instance owns every field it declares, one without a value too, so one
    /// stored with its presence starts present. The `cause` of its built-in base it
    /// does not declare.
    fn constructed_field(&self, class: Symbol, field: &MirField, value: RustExpr) -> RustExpr {
        if !crate::presence_storage::is_presence_field(self.mir, class, field.name) {
            value
        } else if crate::presence_storage::omits_empty(self.mir, class, field) {
            crate::presence_storage::from_option_expr(&value)
        } else {
            crate::presence_storage::present_expr(&value)
        }
    }

    /// A class instance built from its field initializers.
    pub(super) fn struct_literal_expr(
        &self,
        class: Symbol,
        fields: &[(Symbol, Operand)],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let class_name = self.type_rust_name(class)?;
        let mir_class = crate::classes::find_class(self.mir, class)
            .ok_or_else(|| EmitError::new("struct rvalue references an unknown class"))?;
        let effective_fields = self
            .structural_record_fields(dest_ty)
            .unwrap_or_else(|| self.class_fields(mir_class));
        let scoped_type_params = mir_class
            .type_params
            .iter()
            .map(|param| param.name)
            .collect::<HashSet<_>>();
        let mut parts = Vec::new();
        for field in effective_fields {
            let name = self.context.names().field_text(self.mir, field.name);
            if let Some((_, field_value)) = fields
                .iter()
                .find(|(field_name, _)| *field_name == field.name)
            {
                let at_slot_abi = self.record_field_value_at_slot_abi(
                    self.operand_expr(field_value)?.into_string(),
                    dest_ty,
                    &field,
                )?;
                let stored = self.field_value_at_storage(at_slot_abi, dest_ty, &field)?;
                let value = self.constructed_field(class, &field, stored);
                parts.push(FieldInit::new(name, value.delimited()));
            } else {
                // A default callback is spelled at the substituted field type;
                // a slot a nested base level stores keeps that level's
                // declared ABI (`record_slot_abi`).
                let default_ty = self.default_field_type(dest_ty, &field);
                let is_absent = matches!(self.mir.types.get(default_ty), Some(Type::Optional(..)));
                if is_absent
                    && crate::presence_storage::is_presence_field(self.mir, class, field.name)
                    && crate::presence_storage::omits_empty(self.mir, class, &field)
                {
                    parts.push(FieldInit::new(name, crate::presence_storage::ABSENT));
                    continue;
                }
                let default =
                    if matches!(self.mir.types.get(field.ty), Some(Type::Generator { .. })) {
                        // The constructor stores the generator; until then the slot
                        // holds one that is done, as its type's `Default` says.
                        "Default::default()".to_owned()
                    } else {
                        self.absent_member_value(
                            field.name,
                            default_ty,
                            &TypeSubstitution::lexical(&scoped_type_params),
                        )?
                        .into_string()
                    };
                let at_slot_abi =
                    self.record_field_value_at_slot_abi(default.clone(), dest_ty, &field)?;
                let stored = if default_ty == field.ty {
                    self.field_value_at_storage(at_slot_abi, dest_ty, &field)?
                } else {
                    at_slot_abi
                };
                // The field says what an absent value would be of.
                let written = if is_absent && stored.as_str() == default {
                    RustExpr::path("None")
                } else {
                    stored
                };
                let value = self.constructed_field(class, &field, written);
                parts.push(FieldInit::new(name, value.delimited()));
            }
        }
        self.push_phantom_field(&mut parts, mir_class.name, mir_class.type_params.len());
        self.push_class_identity_field(&mut parts, mir_class.name, None);
        self.push_function_identity_field(&mut parts, mir_class.name, None);
        // A reference class wraps its inner record in a fresh shared cell.
        // Identity lives in the `Rc`, so the constructor mints one cell;
        // aliasing later clones the handle (`Rc::clone`), sharing it.
        if self.context.is_reference_class(class) {
            let inner =
                crate::class_polymorphism::inner_literal(self.mir, self.context, class, &parts)?;
            let allocated = RustExpr::atom(class_name)
                .postfix(format!("({})", crate::record_cell::new_shared_cell(&inner)));
            // The class's own constructor allocates its instance here;
            // bind its virtual method slots before any statement of the
            // body can dispatch through them.
            if matches!(
                self.function.origin,
                HirOrigin::ClassConstructor { class: owner, .. } if owner == class
            ) && !self.is_base_initializer_copy()
                && let Some(bindings) =
                    self.bind_own_virtual_slots_expr(mir_class, dest_ty, "smelt_instance")?
            {
                return Ok(RustExpr::atom(format!(
                    "{{ let smelt_instance = {allocated}; {bindings} smelt_instance }}",
                    allocated = allocated.delimited(),
                    bindings = bindings.delimited()
                )));
            }
            return Ok(allocated);
        }
        Ok(RustExpr::loose(format!(
            "{class_name} {{ {} }}",
            FieldInit::list(&parts)
        )))
    }

    /// A record of type `dest_ty` with a text, a Rust `String` of the runtime, in each property of `values`.
    pub(super) fn text_record_expr(
        &self,
        dest_ty: TypeId,
        values: &[(&str, RustExpr)],
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new("a record of texts has a record type"));
        };
        let fields = self
            .structural_record_fields(dest_ty)
            .ok_or_else(|| EmitError::new("a record of texts has declared properties"))?;
        let mut parts = Vec::new();
        for field in fields {
            let property = self.mir.symbols.source(field.name).unwrap_or_default();
            let (_, text) = values
                .iter()
                .find(|(known, _)| *known == property)
                .ok_or_else(|| EmitError::new("a record of texts has a property without one"))?;
            let at_slot_abi = self.record_field_value_at_slot_abi(
                self.host_text_at_type(text.clone(), field.ty).into_string(),
                dest_ty,
                &field,
            )?;
            let stored = self.field_value_at_storage(at_slot_abi, dest_ty, &field)?;
            parts.push(FieldInit::new(
                self.context.names().field_text(self.mir, field.name),
                self.constructed_field(*name, &field, stored).delimited(),
            ));
        }
        self.finish_record_literal(*name, 0, dest_ty, parts)
    }

    /// An imported class instance at its destination.
    pub(super) fn external_class_instance_at_dest_expr(
        &self,
        class: Symbol,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let text = self.external_class_instance_expr(class, args)?;
        if self.is_regexp_class_symbol(class)?
            && matches!(
                self.mir.types.get(dest_ty),
                Some(Type::String | Type::PyStr)
            )
        {
            Ok(Self::regexp_literal_expr(&text))
        } else {
            Ok(text)
        }
    }

    /// The place a compiler temporary copies from, when it is assigned exactly
    /// once by a forwarding copy or a receiver bind.
    ///
    /// `depth` bounds the walks built on this so a malformed (cyclic) assignment
    /// chain cannot loop; real chains are a handful of steps.
    pub(super) fn single_assigned_source(&self, local: LocalId, depth: usize) -> Option<&Place> {
        pub(super) const MAX_DEPTH: usize = 8;
        if depth >= MAX_DEPTH || !matches!(self.local_decl(local).ok()?.kind, LocalKind::Temp) {
            return None;
        }
        let mut assigned = self.temp_assigned_values(local);
        let value = assigned.next()?;
        if assigned.next().is_some() {
            return None;
        }
        let (Rvalue::Use(Operand::Copy(place) | Operand::Move(place))
        | Rvalue::BindThis {
            callee: Operand::Copy(place) | Operand::Move(place),
            ..
        }
        | Rvalue::BindOwnThis {
            callee: Operand::Copy(place) | Operand::Move(place),
        }) = value
        else {
            return None;
        };
        Some(place)
    }

    /// Render a dictionary literal as a generated record when the destination
    /// type is a known class/interface storage shape.
    ///
    /// TypeScript object literals are structural, but generated Rust records
    /// are nominal. This path uses the destination type already known at the
    /// assignment/call site to construct the nominal Rust record directly
    /// instead of first materializing an unrelated `HashMap`.
    pub(super) fn record_literal_expr_for_dest(
        &self,
        entries: &[(Operand, Operand)],
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(Type::Class { name, args }) = self.mir.types.get(dest_ty) else {
            return Ok(None);
        };
        if !self.is_interface_record_type(dest_ty) && !self.mir.has_class(*name) {
            return Ok(None);
        }
        let Some(fields) = self.structural_record_fields(dest_ty) else {
            return Ok(None);
        };
        // A record with no field is built only by the empty literal (`{}` a
        // literal binding took the empty record for); any key would be one
        // the record does not declare.
        if fields.is_empty() && !entries.is_empty() {
            return Ok(None);
        }

        // Keyed by the literal's EXACT key text, because that is a JavaScript
        // property name: case-sensitive, and never case-folded. Keying by
        // the escaped field name instead silently dropped every camelCase field --
        // `{ plain: 1, camelCase: "a" }` against `interface Shape { plain?:
        // number; camelCase?: string }` emitted `Shape { plain: Some(1.0),
        // camel_case: None }`, so the program printed `undefined` where Node
        // prints `a`. The field side is what has two spellings (see
        // `symbol_source_name`), and it is the side that must be translated.
        let mut literal_entries = HashMap::new();
        for (entry_key, value) in entries {
            let Operand::Const(Constant::String(key_text)) = entry_key else {
                return Ok(None);
            };
            literal_entries.insert(key_text.as_str(), value);
        }

        let mut field_text = Vec::new();
        for field in fields {
            // Two spellings of one field: the source name matches the literal
            // key, the rendered name is the Rust struct field.
            let source_name = self.symbol_source_name(field.name)?;
            let field_name = self.context.names().field_text(self.mir, field.name);
            let accessor = crate::accessor_prelude::is_accessor_field(self.mir, *name, field.name);
            // A presence field records whether the literal writes the key:
            // `{ type: undefined }` holds a present `undefined`, `{}` none.
            if crate::presence_storage::is_presence_field(self.mir, *name, field.name) {
                let value = match literal_entries.get(source_name) {
                    Some(entry_value) => crate::presence_storage::present_expr(
                        &self.record_field_value_at_slot_abi(
                            self.value_at_type(entry_value, field.ty)?.into_string(),
                            dest_ty,
                            &field,
                        )?,
                    ),
                    None => RustExpr::path(crate::presence_storage::ABSENT),
                };
                field_text.push(FieldInit::new(field_name, value.delimited()));
                continue;
            }
            let value = if let Some(entry_value) = literal_entries.get(source_name) {
                // The literal's getter becomes the field's accessor; a plain
                // value at an accessor field, also a function value, answers
                // itself on every read.
                if accessor && self.is_literal_getter(entry_value) {
                    crate::accessor_prelude::getter_expr(&self.operand_expr(entry_value)?)
                } else if accessor {
                    crate::accessor_prelude::constant_expr(
                        &self.value_at_type(entry_value, field.ty)?,
                    )
                } else {
                    // A callable at a generic record's field takes the slot's
                    // DECLARED ABI (`&T` for a type parameter), which the
                    // substituted field type renders by value; see
                    // `record_slot_abi`. Inert where the ABI did not move.
                    self.record_field_value_at_slot_abi(
                        self.value_at_type(entry_value, field.ty)?.into_string(),
                        dest_ty,
                        &field,
                    )?
                }
            } else if matches!(self.mir.types.get(field.ty), Some(Type::Optional(..))) {
                let default = self.default_value(field.ty)?;
                if accessor {
                    crate::accessor_prelude::stored_expr(self.mir, &field, &default)
                } else if self
                    .record_slot_abi_adapter(&default, dest_ty, &field)?
                    .is_some()
                {
                    // The slot's own type is not the one `default` spells.
                    RustExpr::path("None")
                } else {
                    default
                }
            } else if self.mir.is_index_store(&field) {
                self.default_value(field.ty)?
            } else {
                return Ok(None);
            };
            field_text.push(FieldInit::new(field_name, value.delimited()));
        }
        let extras = self.undeclared_literal_properties(*name, entries)?;
        self.finish_record_literal_with_extras(
            *name,
            args.len(),
            dest_ty,
            field_text,
            extras.as_ref(),
        )
        .map(Some)
    }

    /// The properties of the literal `entries` that the record `name` it is built as
    /// does not declare (a `SmeltJsonExtras` expression, `crate::json_extras`).
    fn undeclared_literal_properties(
        &self,
        name: Symbol,
        entries: &[(Operand, Operand)],
    ) -> Result<Option<RustExpr>, EmitError> {
        let undeclared = crate::json_extras::undeclared(self.mir, name, entries);
        if undeclared.is_empty()
            || crate::json_extras::storage(self.mir, self.context, name).is_none()
        {
            return Ok(None);
        }
        let mut properties = Vec::new();
        for (key, value) in undeclared {
            properties.push(format!(
                "({}, {})",
                RustExpr::js_string_literal(key).delimited(),
                self.erase(value)?.delimited()
            ));
        }
        Ok(Some(crate::json_extras::of_entries(&properties)))
    }

    /// The nominal record `name` (with `type_args` type arguments) at
    /// `dest_ty`, from its rendered `field: value` parts.
    pub(super) fn finish_record_literal(
        &self,
        name: Symbol,
        type_args: usize,
        dest_ty: TypeId,
        field_text: Vec<FieldInit>,
    ) -> Result<RustExpr, EmitError> {
        self.finish_record_literal_with_extras(name, type_args, dest_ty, field_text, None)
    }

    /// [`Self::finish_record_literal`] for a record that also receives the
    /// undeclared properties `extras` (a `SmeltJsonExtras` expression,
    /// `crate::json_extras`): its hidden field holds them, or a live record's
    /// open shape adopts them once it is built.
    pub(super) fn finish_record_literal_with_extras(
        &self,
        name: Symbol,
        type_args: usize,
        dest_ty: TypeId,
        mut field_text: Vec<FieldInit>,
        extras: Option<&RustExpr>,
    ) -> Result<RustExpr, EmitError> {
        self.push_phantom_field(&mut field_text, name, type_args);
        self.push_class_identity_field(&mut field_text, name, None);
        self.push_function_identity_field(&mut field_text, name, None);
        self.push_json_extras_field(&mut field_text, name, extras);

        let type_name = self.type_rust_name(name)?;
        // A reference-class record is a handle newtype over its `Inner`
        // struct (it is mutated through somewhere), so the literal builds the
        // inner record inside a fresh shared cell, exactly as the structural
        // adapter does; a bare `Name { .. }` against the newtype is E0560.
        if self.is_reference_class_type(dest_ty) {
            let inner = crate::class_polymorphism::inner_literal(
                self.mir,
                self.context,
                name,
                &field_text,
            )?;
            let cell = crate::structural_views::cases::new_cell(self.context, name, &inner)?;
            let built = RustExpr::atom(type_name).postfix(format!("({cell})"));
            return Ok(match extras {
                Some(carried)
                    if crate::json_extras::storage(self.mir, self.context, name)
                        == Some(crate::json_extras::ExtrasStorage::OpenShape) =>
                {
                    crate::json_extras::adopt_into_live(&built, carried)
                }
                _ => built,
            });
        }
        Ok(RustExpr::loose(format!(
            "{type_name} {{ {} }}",
            FieldInit::list(&field_text)
        )))
    }
}
