//! List Mutation emission helpers.

use super::list_ordering::PySortTarget;
use super::*;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

/// Source location for a list local copied out of a mutable JavaScript property.
#[derive(Clone)]
enum ListAliasOrigin {
    /// A statically named field on an erased object.
    Field {
        /// Object local that owns the aliased field.
        base: LocalId,
        /// Static field name copied into the local list alias.
        field: Symbol,
    },
    /// A dynamic dictionary entry.
    Index {
        /// Dictionary local that owns the aliased entry.
        base: LocalId,
        /// Dynamic key operand copied into the local list alias.
        index: Box<Operand>,
    },
}

impl FunctionEmitter<'_> {
    /// Converts `dict[key].push(item)` through the entry to Rust text: the stored
    /// list is mutated through the container's entry accessor, which is what a
    /// hand-written Rust port does (`groups.entry(key).or_default().push(x)`) and
    /// which copies neither the old nor the new group. With a message in
    /// `absent`, a missing key throws that `TypeError` instead of being inserted.
    pub(super) fn dict_entry_push_expr(
        &self,
        entry: &Operand,
        item: &Operand,
        absent: Option<&str>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let (Operand::Copy(Place::Index { base, index, .. })
        | Operand::Move(Place::Index { base, index, .. })) = entry
        else {
            return Err(EmitError::new("a dict entry push reads a dict entry"));
        };
        let Some(Type::Dict(key_ty, value_ty)) = self.mir.types.get(self.local_decl(*base)?.ty)
        else {
            return Err(EmitError::new("a dict entry push needs a dict base"));
        };
        let Some(Type::List(item_ty)) = self.mir.types.get(*value_ty) else {
            return Err(EmitError::new("a dict entry push needs list entries"));
        };
        let returns_length = match self.mir.types.get(dest_ty) {
            Some(Type::Float) => true,
            Some(Type::None(_)) => false,
            _ => {
                return Err(EmitError::new(
                    "list push destination must be number or None",
                ));
            }
        };
        let entry_key_ty = *key_ty;
        let entry_ty = *value_ty;
        let base_text = self.local_mut_value(*base)?;
        let key_text = if self.mir.types.get(entry_key_ty).is_some_and(Type::is_text) {
            let source_key = self.operand_ty(index.as_ref())?;
            let index_text = self.operand_expr(index.as_ref())?;
            self.property_key_to_string_expr(&index_text, source_key)?
        } else {
            self.value_at_type(index.as_ref(), entry_key_ty)?
        };
        let default_value = match absent {
            Some(message) => RustExpr::atom(format!("smelt_throw_absent({message:?})")),
            None => self.default_value(entry_ty)?,
        };
        let item_text = self.value_at_type(item, *item_ty)?;
        let result = if returns_length {
            "smelt_slot.len() as f64"
        } else {
            "()"
        };
        // The pushed item is materialized BEFORE the entry accessor runs.
        // The item expression may read the same container (for example
        // `groups[key].push(groups[key].length)`), and an object-keyed or
        // record-backed entry handle is a live `RefCell` borrow that such a
        // read would panic on ("already borrowed"). Evaluating the item
        // first also keeps the key and default expressions outside the
        // borrow, since both are arguments of the accessor call.
        //
        // `SmeltJsMap`/`SmeltRecord` hand back a `RefMut<SmeltList<..>>`
        // guard; a plain `HashMap` entry is already a `&mut SmeltList<..>`.
        // Either way the slot derefs to the list, never to its backing
        // `Vec` — `SmeltList` owns its values behind an `Rc<RefCell<..>>`
        // and so implements no `DerefMut` — so the push goes through
        // `list_write_expr`, the same borrow every other list write uses
        // (`smelt_slot.push(..)` does not resolve: E0599).
        let accessor = if self.dict_uses_js_key_map(entry_key_ty)
            || self.dict_uses_smelt_record(entry_key_ty)
        {
            // The default is passed as a CLOSURE so it is built only when the
            // key is absent. A JavaScript accumulator loop reaches this once
            // per element with the key already present for all but the first,
            // and an eagerly built empty list is two heap allocations thrown
            // away each time. `HashMap::or_insert_with` is the same rule for
            // the plain-map backing.
            format!(
                "{base_text}.entry_or_insert({key_text}, || {default_value})",
                base_text = base_text.tight(),
                key_text = key_text.delimited(),
                default_value = default_value.delimited()
            )
        } else {
            format!(
                "{base_text}.entry({key_text}).or_insert_with(|| {default_value})",
                base_text = base_text.tight(),
                key_text = key_text.delimited(),
                default_value = default_value.delimited()
            )
        };
        // The write guard is a statement-local temporary, so it is released
        // before `{result}` reads the length back through the slot.
        let push_text = list_write_expr(&RustExpr::path("smelt_slot"));
        Ok(RustExpr::atom(format!(
            "{{ let smelt_push_item = {item_text}; let smelt_slot = {accessor}; {push_text}.push(smelt_push_item); {result} }}",
            item_text = item_text.delimited(),
            push_text = push_text.tight()
        )))
    }

    /// Converts a list push operation to Rust text.
    pub(super) fn list_push_expr(
        &self,
        list: &Operand,
        item: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list push receiver must be a list"));
        };
        let returns_length = match self.mir.types.get(dest_ty) {
            Some(Type::Float) => true,
            Some(Type::None(_)) => false,
            _ => {
                return Err(EmitError::new(
                    "list push destination must be number or None",
                ));
            }
        };
        if let Operand::Copy(Place::Field { base, field })
        | Operand::Move(Place::Field { base, field }) = list
            && matches!(
                self.mir.types.get(self.local_decl(*base)?.ty),
                Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. })
            )
        {
            let base_text = self.local_mut_value(*base)?;
            // Source property name, not the Rust-mangled symbol: this reads and
            // rewrites a field of an ERASED object, whose keys are JavaScript
            // property names. Mangling made `obj.someList.push(x)` look up
            // `"some_list"` and miss the array stored under `"someList"`.
            let field_name = self.symbol_source_name(*field)?;
            let item_text = self.value_at_type(item, *item_ty)?;
            let result = if returns_length {
                "smelt_array.len() as f64"
            } else {
                "()"
            };
            // Push THROUGH the stored array's handle, never through a snapshot
            // of its elements.
            //
            // `SmeltArray` is an `id` plus a shared
            // `Rc<RefCell<Vec<SmeltUnknown>>>`, and `smelt_get_object_field`
            // hands back a clone of that handle, which shares the buffer. So
            // `smelt_array.push(..)` is the JavaScript semantics exactly: the
            // append is observable through every other name for the array, and
            // the array keeps its identity across the push.
            //
            // A push must land in the array's own buffer: pushing into a copy costs
            // O(n) per push, and `From<Vec<SmeltUnknown>>` mints a fresh
            // `SmeltArray::new` identity, so the field would become a DIFFERENT array
            // after each push and any other live handle on the old one would be
            // orphaned.
            //
            // The write-back below is kept: the `_ =>` arms mint an array that
            // was not stored anywhere yet (absent field, non-array field,
            // non-object base), and the `other =>` arm has to create the object.
            // Storing an already-stored handle back over itself is a pointer
            // write, so there is nothing to gain from making it conditional.
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "{{ let smelt_array = match {base_text_owned} {{ SmeltUnknown::Object(smelt_map) => match smelt_get_object_field(&smelt_map, \"{field_name}\") {{ SmeltUnknown::Array(smelt_values) => smelt_values, _ => SmeltArray::new(Vec::new()) }}, _ => SmeltArray::new(Vec::new()) }}; let smelt_push_item = ({item_text}).into_smelt_unknown(); smelt_array.push(smelt_push_item); let smelt_result = {result}; let smelt_value = SmeltUnknown::Array(smelt_array); match &mut {base_text} {{ SmeltUnknown::Object(smelt_map) => {{ smelt_map.insert(\"{field_name}\".to_owned(), smelt_value); }}, other => {{ let smelt_map = SmeltObject::new(Vec::from([(\"{field_name}\".to_owned(), smelt_value)])); *other = SmeltUnknown::Object(smelt_map); }} }} smelt_result }}", base_text_owned = base_text.cloned_value().tight(), base_text = base_text.tight(), item_text = item_text.delimited()
            ))));
        }
        if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = list
            && let Some(ListAliasOrigin::Field { base, field }) = self.list_alias_origin(*local)
            && self.list_alias_base_is_erased_object(base)?
        {
            let list_text = self.local_value(*local)?;
            let base_text = self.local_mut_value(base)?;
            let field_name = self.symbol_name(field)?;
            let item_text = self.value_at_type(item, *item_ty)?;
            let result = if returns_length {
                format!("{list_text}.len() as f64", list_text = list_text.tight())
            } else {
                "()".to_owned()
            };
            let list_mut = list_write_expr(&list_text);
            // Materialize the pushed item into a temp before the push, ALWAYS.
            // The receiver's `borrow_mut()` guard must never coexist with a read
            // borrow of the same shared buffer ("already borrowed"), and since a
            // `SmeltList` clone shares its buffer, two DIFFERENT locals can name
            // one cell — `groups[k].push(groups[k][0])` reads through a second
            // handle. A syntactic "does the item mention this local" test cannot
            // see that, so there is no cheap condition to gate this on: aliasing
            // is a runtime property. One `let` removes the whole class.
            let push_expr = self.push_statement(&list_text, &list_mut, &item_text, *item_ty)?;
            let smelt_value_text = self.erased_array_writeback_value(&list_text, list_ty)?;
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "{{ {push_expr} let smelt_result = {result}; let smelt_value = {smelt_value_text}; let mut smelt_base = {base_text}; match &mut smelt_base {{ SmeltUnknown::Object(smelt_map) => {{ smelt_map.insert(\"{field_name}\".to_owned(), smelt_value); }}, other => {{ let smelt_map = SmeltObject::new(Vec::from([(\"{field_name}\".to_owned(), smelt_value)])); *other = SmeltUnknown::Object(smelt_map); }} }} smelt_result }}", smelt_value_text = smelt_value_text.delimited(), base_text = base_text.cloned_value().tight()
            ))));
        }
        if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = list
            && let Some(ListAliasOrigin::Index { base, index }) = self.list_alias_origin(*local)
            && let Some(Type::Dict(key_ty, value_ty)) =
                self.mir.types.get(self.local_decl(base)?.ty)
            && *value_ty == list_ty
        {
            let list_text = self.local_value(*local)?;
            let base_text = self.local_mut_value(base)?;
            let key_text = if self.mir.types.get(*key_ty).is_some_and(Type::is_text) {
                let source_key = self.operand_ty(index.as_ref())?;
                let index_text = self.operand_expr(index.as_ref())?;
                self.property_key_to_string_expr(&index_text, source_key)?
            } else {
                self.value_at_type(index.as_ref(), *key_ty)?
            };
            let item_text = self.value_at_type(item, *item_ty)?;
            let result = if returns_length {
                format!("{list_text}.len() as f64", list_text = list_text.tight())
            } else {
                "()".to_owned()
            };
            let list_mut = list_write_expr(&list_text);
            // Materialize the pushed item into a temp before the push, ALWAYS.
            // The receiver's `borrow_mut()` guard must never coexist with a read
            // borrow of the same shared buffer ("already borrowed"), and since a
            // `SmeltList` clone shares its buffer, two DIFFERENT locals can name
            // one cell — `groups[k].push(groups[k][0])` reads through a second
            // handle. A syntactic "does the item mention this local" test cannot
            // see that, so there is no cheap condition to gate this on: aliasing
            // is a runtime property. One `let` removes the whole class.
            let push_expr = self.push_statement(&list_text, &list_mut, &item_text, *item_ty)?;
            return Ok(RustExpr::atom(format!(
                "{{ {push_expr} let smelt_result = {result}; {base_text}.insert({key_text}, {list_text}); smelt_result }}",
                base_text = base_text.tight(),
                key_text = key_text.delimited(),
                list_text = list_text.cloned_value().tight()
            )));
        }
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = list else {
            return Err(EmitError::new(
                "list push receiver must be a mutable local for now",
            ));
        };
        let list_text = self.local_value(*local)?;
        let item_text = self.value_at_type(item, *item_ty)?;
        // Evaluate the pushed item into a temporary BEFORE taking the list's
        // mutable borrow in `.push`. Rust evaluates a method receiver before its
        // arguments, so inlining the item would hold the shared cell's
        // `borrow_mut()` guard while the item took a read borrow of that same
        // cell — a runtime "already borrowed" panic (it was an E0502 borrow
        // error back when the elements were an inline `Vec`).
        //
        // This is unconditional. A `SmeltList` clone shares its buffer, so two
        // DIFFERENT locals can name one cell (`groups[k].push(groups[k][0])`
        // reads through a second handle), and no syntactic test on the item can
        // see that. Aliasing is a runtime property; one `let` removes the whole
        // class.
        let list_mut = list_write_expr(&list_text);
        let push_expr = self.push_statement(&list_text, &list_mut, &item_text, *item_ty)?;
        if returns_length {
            Ok(RustExpr::atom(format!(
                "{{ {push_expr} {list_text}.len() as f64 }}",
                list_text = list_text.tight()
            )))
        } else {
            Ok(RustExpr::atom(format!("{{ {push_expr} () }}")))
        }
    }

    /// Renders the `SmeltUnknown::Array(..)` value stored back into an erased
    /// object's field after a typed `SmeltList` alias of that field was mutated.
    ///
    /// # Why the aliasing re-wrap is the correct value, not merely the fast one
    ///
    /// A JavaScript array is a reference value, and `SmeltList<SmeltUnknown>`
    /// and `SmeltArray` model that with the identical representation: an `id`
    /// plus a shared `Rc<RefCell<Vec<SmeltUnknown>>>`. When the list's elements
    /// already render as `SmeltUnknown`, extracting the field into the typed
    /// local was a re-wrap of the SAME array (`erased_to_list_expr`'s array arm
    /// calls `SmeltList::with_storage(values.id(), values.storage())`), so the
    /// push has ALREADY landed in the buffer the object's field points at. The
    /// value written back must therefore be another handle on that one array —
    /// `From<SmeltList<SmeltUnknown>> for SmeltArray`, an `Rc` refcount bump
    /// that carries both halves of the array's reference semantics, the stable
    /// `id` and the shared buffer.
    ///
    /// Rebuilding the element vector instead
    /// (`list.clone().into_iter().map(into_smelt_unknown).collect()`) DETACHED
    /// the field from the buffer the local still holds: the object got a fresh
    /// snapshot under a fresh identity, so every later write through the typed
    /// handle was invisible through the object, and the two names for one
    /// JavaScript array stopped being one array. It re-broke, once per push, the
    /// exact invariant the aliasing extraction established.
    ///
    /// It is also where the time went. The rebuild is an O(n) memcpy plus n
    /// `SmeltUnknown` clones and n drops on EVERY push, so appending n items to
    /// one field costs O(n^2); callgrind on remeda's `uniqueBy` benchmark
    /// attributed ~44% of all instructions to the `SmeltUnknown` clone and drop
    /// pairs this loop generated.
    ///
    /// When the elements genuinely need converting — a list of concrete `T` that
    /// is not `SmeltUnknown` — there is no shared representation to alias and the
    /// per-element conversion is unavoidable, so that case still rebuilds. The
    /// question of which case applies is asked with the same scope-aware
    /// predicate the type renderer answers it with,
    /// [`Self::list_items_render_as_unknown`]: an in-scope type parameter is a
    /// real Rust generic whose elements must be converted, while an out-of-scope
    /// one is erased to `SmeltUnknown` and aliases.
    fn erased_array_writeback_value(
        &self,
        list_text: &RustExpr,
        list_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        Ok(
            if self.list_items_render_as_unknown(list_ty, &self.render_scope()) {
                RustExpr::atom(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "SmeltUnknown::Array({list_text}.into())",
                        list_text = list_text.cloned_value().tight()
                    ),
                ))
            } else {
                RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "SmeltUnknown::Array({list_text}.into_iter().map(IntoSmeltUnknown::into_smelt_unknown).collect())", list_text = list_text.cloned_value().tight()
            )))
            },
        )
    }

    /// Find the mutable property whose array value initialized a local alias.
    fn list_alias_origin(&self, local: LocalId) -> Option<ListAliasOrigin> {
        self.list_alias_origin_inner(local, &mut HashSet::new())
    }

    /// Follow simple local copies until reaching the property read.
    fn list_alias_origin_inner(
        &self,
        local: LocalId,
        seen: &mut HashSet<LocalId>,
    ) -> Option<ListAliasOrigin> {
        if !seen.insert(local) {
            return None;
        }
        let mut origin = None;
        for source in self
            .local_write_index()
            .use_sources
            .get(&local)
            .into_iter()
            .flatten()
        {
            if origin.is_some() {
                return None;
            }
            origin = match source {
                Operand::Copy(Place::Field { base, field })
                | Operand::Move(Place::Field { base, field }) => Some(ListAliasOrigin::Field {
                    base: *base,
                    field: *field,
                }),
                Operand::Copy(Place::Index { base, index, .. })
                | Operand::Move(Place::Index { base, index, .. }) => Some(ListAliasOrigin::Index {
                    base: *base,
                    index: index.clone(),
                }),
                Operand::Copy(Place::Local(source_local))
                | Operand::Move(Place::Local(source_local)) => {
                    self.list_alias_origin_inner(*source_local, seen)
                }
                // A global-rooted place is an assignment target, never
                // a source operand, so it is not an alias origin.
                Operand::Copy(Place::Global { .. }) | Operand::Move(Place::Global { .. }) => None,
                Operand::Const(_) => None,
            };
        }
        origin
    }

    /// Return whether a local stores an erased object whose fields need writeback.
    fn list_alias_base_is_erased_object(&self, base: LocalId) -> Result<bool, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        Ok((matches!(
            self.mir.types.get(base_ty),
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. })
        ) && self.concrete_union_members(base_ty).is_none())
            || self.is_erased_class_type(base_ty))
    }

    /// Converts a list extend operation to Rust text.
    pub(super) fn list_extend_expr(
        &self,
        list: &Operand,
        other: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        if !matches!(self.mir.types.get(list_ty), Some(Type::List(_))) {
            return Err(EmitError::new("list extend receiver must be a list"));
        }
        // A mismatched argument list (e.g. a generic `SmeltList<T>` extending an
        // erased `SmeltList<SmeltUnknown>` receiver) coerces through the shared
        // `value_at_type` conversion instead of failing; genuinely unconvertible
        // shapes still produce that helper's honest error.
        let other_text = if self.operand_ty(other)? == list_ty {
            self.operand_expr(other)?
        } else {
            self.value_at_type(other, list_ty)?
        };
        let returns_length = match self.mir.types.get(dest_ty) {
            Some(Type::Float) => true,
            Some(Type::None(_)) => false,
            _ => {
                return Err(EmitError::new(
                    "list extend destination must be number or None",
                ));
            }
        };
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = list else {
            return Err(EmitError::new(
                "list extend receiver must be a mutable local for now",
            ));
        };
        let list_text = self.local_value(*local)?;
        // The extended-from items are collected before the receiver's write
        // borrow, so `a.push(...b)` with `b` sharing `a`'s buffer (the same
        // local, or two names of one array) never holds a read guard and a
        // write guard on one buffer at the same time, and appends the items `b`
        // had before the call, as JavaScript's spread does.
        let list_mut = list_write_expr(&list_text);
        let other_read = list_read_expr(&RustExpr::path("smelt_extend_list"));
        if returns_length {
            Ok(RustExpr::atom(format!(
                "{{ let smelt_extend_list = {other_text}; let smelt_extend_from: Vec<_> = {other_read}.iter().cloned().collect(); {list_mut}.extend(smelt_extend_from); {list_text}.len() as f64 }}",
                other_text = other_text.delimited(),
                list_mut = list_mut.tight(),
                other_read = other_read.tight(),
                list_text = list_text.tight()
            )))
        } else {
            Ok(RustExpr::atom(format!(
                "{{ let smelt_extend_list = {other_text}; let smelt_extend_from: Vec<_> = {other_read}.iter().cloned().collect(); {list_mut}.extend(smelt_extend_from); () }}",
                other_text = other_text.delimited(),
                list_mut = list_mut.tight(),
                other_read = other_read.tight()
            )))
        }
    }

    /// Converts a list insert operation to Rust text.
    ///
    /// Python accepts negative indexes with insertion-before-end behavior. This
    /// direct mapping intentionally rejects negative indexes at runtime until
    /// Python-compatible negative-index lowering is modeled explicitly.
    pub(super) fn list_insert_expr(
        &self,
        list: &Operand,
        index: &Operand,
        item: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list insert receiver must be a list"));
        };
        if !matches!(self.mir.types.get(self.operand_ty(index)?), Some(Type::Int)) {
            return Err(EmitError::new("list insert index must be int"));
        }
        if !matches!(self.mir.types.get(dest_ty), Some(Type::None(_))) {
            return Err(EmitError::new("list insert destination must be None"));
        }
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = list else {
            return Err(EmitError::new(
                "list insert receiver must be a mutable local for now",
            ));
        };
        let list_text = self.local_value(*local)?;
        let index_text = self.operand_expr(index)?;
        let item_text = self.value_at_type(item, *item_ty)?;
        let insert = if self.writes_through_group(&list_text, *item_ty)? {
            list_text.postfix(".insert_items(smelt_insert_index, vec![smelt_insert_item])")
        } else {
            list_write_expr(&list_text).postfix(".insert(smelt_insert_index, smelt_insert_item)")
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_len = {list_text}.len() as i64; let smelt_requested = {index_text} as i64; let smelt_insert_index = (if smelt_requested < 0 {{ (smelt_len + smelt_requested).max(0) }} else {{ smelt_requested.min(smelt_len) }}) as usize; let smelt_insert_item = {item_text}; {insert}; () }}",
            list_text = list_text.tight(),
            index_text = index_text.delimited(),
            item_text = item_text.delimited(),
            insert = insert.tight()
        )))
    }

    /// Converts a list unshift operation to Rust text.
    pub(super) fn list_unshift_expr(
        &self,
        list: &Operand,
        items: &[MirListSpliceItem],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list unshift receiver must be a list"));
        };
        if !matches!(self.mir.types.get(dest_ty), Some(Type::Float)) {
            return Err(EmitError::new("list unshift destination must be number"));
        }
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = list else {
            return Err(EmitError::new(
                "list unshift receiver must be a mutable local for now",
            ));
        };
        let list_text = self.local_value(*local)?;
        let list_mut = list_write_expr(&list_text);
        // Every item is evaluated before the first one is stored: an item may
        // read the list (`xs.unshift(xs[0], xs[1])`).
        let insertion = match items {
            [] => String::new(),
            _ if self.writes_through_group(&list_text, *item_ty)? => format!(
                "let smelt_unshift_items = {items_text}; {list_text}.insert_items(0, smelt_unshift_items.into_iter().collect()); ",
                items_text = self
                    .list_splice_replacement_expr(items, *item_ty, list_ty)?
                    .delimited(),
                list_text = list_text.tight()
            ),
            [item] if !item.spread => format!(
                "let smelt_unshift_item = {item_text}; {list_mut}.insert(0, smelt_unshift_item); ",
                item_text = self
                    .list_inserted_item_expr(item, *item_ty, list_ty)?
                    .delimited(),
                list_mut = list_mut.tight()
            ),
            _ => format!(
                "let smelt_unshift_items = {items_text}; {list_mut}.splice(0..0, smelt_unshift_items); ",
                items_text = self
                    .list_splice_replacement_expr(items, *item_ty, list_ty)?
                    .delimited(),
                list_mut = list_mut.tight()
            ),
        };
        Ok(RustExpr::atom(format!(
            "{{ {insertion}{list_text}.len() as f64 }}",
            list_text = list_text.tight()
        )))
    }

    /// Converts a list reverse operation to Rust text.
    pub(super) fn list_reverse_expr(
        &self,
        list: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(&Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list reverse receiver must be a list"));
        };
        let returns_list = if dest_ty == list_ty {
            true
        } else if matches!(self.mir.types.get(dest_ty), Some(Type::None(_))) {
            false
        } else {
            return Err(EmitError::new(
                "list reverse destination must be list or None",
            ));
        };
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = list else {
            return Err(EmitError::new(
                "list reverse receiver must be a mutable local for now",
            ));
        };
        let list_text = self.local_value(*local)?;
        let reversed = if self.writes_through_group(&list_text, item_ty)? {
            list_text.postfix(".reverse_items()")
        } else {
            list_write_expr(&list_text).postfix(".reverse()")
        };
        if returns_list {
            Ok(RustExpr::atom(format!(
                "{{ {reversed}; {list_text} }}",
                reversed = reversed.tight(),
                list_text = list_text.cloned_value().tight()
            )))
        } else {
            Ok(RustExpr::atom(format!(
                "{{ {reversed}; () }}",
                reversed = reversed.tight()
            )))
        }
    }

    /// Converts a list pop operation to Rust text.
    pub(super) fn list_pop_expr(
        &self,
        list: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list pop receiver must be a list"));
        };
        let item_ty = *item_ty;
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = list else {
            return Err(EmitError::new(
                "list pop receiver must be a mutable local for now",
            ));
        };
        let list_text = self.local_value(*local)?;
        // `Array.prototype.pop` yields `item | undefined`, so an empty list is a
        // missing value and never a panic. A destination equal to the item type
        // is an item type that already holds `undefined` (`T | undefined`,
        // `unknown`), where `item | undefined` is the item type itself. Any other
        // destination (e.g. a widened/narrowed optional whose inner differs from
        // the list item type, as when the item type is a union) coerces the popped
        // value through the standard coercion seam.
        let popped = if self.writes_through_group(&list_text, item_ty)? {
            list_text.postfix(".take_item(true)")
        } else {
            list_write_expr(&list_text).postfix(".pop()")
        };
        let or_missing = || -> Result<RustExpr, EmitError> {
            let missing = self.element_missing_value(item_ty)?;
            Ok(popped.postfix(format!(
                ".unwrap_or_else(|| {missing})",
                missing = missing.delimited()
            )))
        };
        match self.mir.types.get(dest_ty) {
            Some(Type::Optional(inner, _)) if *inner == item_ty => Ok(popped),
            _ if dest_ty == item_ty => or_missing(),
            Some(Type::Optional(..)) => {
                let pop_ty =
                    self.type_id(Type::Optional(item_ty, smelt_hir::Absence::Undefined))?;
                self.rendered_at_type(&popped, pop_ty, dest_ty, &self.render_scope())
            }
            _ => self.rendered_at_type(&or_missing()?, item_ty, dest_ty, &self.render_scope()),
        }
    }

    /// Converts a list shift operation to Rust text.
    pub(super) fn list_shift_expr(
        &self,
        list: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list shift receiver must be a list"));
        };
        let item_ty = *item;
        // An item type that already holds `undefined` is its own `item | undefined`.
        let item_absorbs_missing = dest_ty == item_ty;
        if !item_absorbs_missing
            && !matches!(self.mir.types.get(dest_ty), Some(Type::Optional(inner, _)) if *inner == item_ty)
        {
            return Err(EmitError::new(
                "list shift destination must be an optional item",
            ));
        }
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = list else {
            return Err(EmitError::new(
                "list shift receiver must be a mutable local for now",
            ));
        };
        let list_text = self.local_value(*local)?;
        let list_mut = list_write_expr(&list_text);
        if self.writes_through_group(&list_text, item_ty)? {
            let taken = list_text.postfix(".take_item(false)");
            if !item_absorbs_missing {
                return Ok(taken);
            }
            let missing = self.element_missing_value(item_ty)?;
            return Ok(taken.postfix(format!(
                ".unwrap_or_else(|| {missing})",
                missing = missing.delimited()
            )));
        }
        if item_absorbs_missing {
            let missing = self.element_missing_value(item_ty)?;
            return Ok(RustExpr::loose(format!(
                "if {list_text}.is_empty() {{ {missing} }} else {{ {list_mut}.remove(0) }}",
                list_text = list_text.tight(),
                list_mut = list_mut.tight(),
                missing = missing.delimited()
            )));
        }
        Ok(RustExpr::loose(format!(
            "if {list_text}.is_empty() {{ None }} else {{ Some({list_mut}.remove(0)) }}",
            list_text = list_text.tight(),
            list_mut = list_mut.tight()
        )))
    }

    /// Converts JavaScript iterator `next()` over a lowered list to Rust text.
    pub(super) fn list_next_expr(
        &self,
        list: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list next receiver must be a list"));
        };
        if !matches!(self.mir.types.get(dest_ty), Some(Type::GeneratorResult { yield_ty, .. }) if *yield_ty == *item_ty)
        {
            return Err(EmitError::new(
                "list next destination must be an iterator result of the item",
            ));
        }
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = list else {
            return Err(EmitError::new("list next receiver must be a mutable local"));
        };
        let list_text = self.local_value(*local)?;
        let list_mut = list_write_expr(&list_text);
        Ok(RustExpr::loose(format!(
            "if {list_text}.is_empty() {{ SmeltGeneratorResult::Complete(()) }} else {{ SmeltGeneratorResult::Yielded({list_mut}.remove(0)) }}",
            list_text = list_text.tight(),
            list_mut = list_mut.tight()
        )))
    }

    /// Converts a collection clear operation to Rust text.
    pub(super) fn collection_clear_expr(
        &self,
        collection: &Operand,
        dest_ty: TypeId,
        collection_name: &str,
    ) -> Result<RustExpr, EmitError> {
        let collection_ty = self.operand_ty(collection)?;
        let expected_collection = match collection_name {
            "list" => matches!(self.mir.types.get(collection_ty), Some(Type::List(_))),
            "dict" => matches!(
                self.mir.types.get(collection_ty),
                Some(Type::Dict(_, _) | Type::JsMap(_, _))
            ),
            "set" => matches!(self.mir.types.get(collection_ty), Some(Type::Set(_))),
            _ => false,
        };
        if !expected_collection {
            return Err(EmitError::new(format!(
                "{collection_name} clear receiver has the wrong type"
            )));
        }
        if !matches!(self.mir.types.get(dest_ty), Some(Type::None(_))) {
            return Err(EmitError::new(format!(
                "{collection_name} clear destination must be None"
            )));
        }
        // Accept a place-rooted receiver (a class field holding the collection,
        // e.g. `this.__data.clear()`) as well as a plain local, rendering the
        // assignable lvalue so the clear mutates the stored collection in place.
        let (Operand::Copy(collection_place) | Operand::Move(collection_place)) = collection else {
            return Err(EmitError::new(format!(
                "{collection_name} clear receiver must be a place operand"
            )));
        };
        let collection_text = self.assignment_place_expr(collection_place)?;
        // A list clears through its shared cell. A `SmeltRecord` has no bulk clear,
        // so its entries go key by key.
        if let Some(&Type::List(item_ty)) = self.mir.types.get(collection_ty)
            && self.writes_through_group(&collection_text, item_ty)?
        {
            let missing = self.element_missing_value(item_ty)?;
            return Ok(RustExpr::atom(format!(
                "{{ {list}.set_len(0, || {missing}); () }}",
                list = collection_text.tight(),
                missing = missing.delimited()
            )));
        }
        if collection_name == "list" {
            let list_mut = list_write_expr(&collection_text);
            return Ok(RustExpr::atom(format!(
                "{{ {list_mut}.clear(); () }}",
                list_mut = list_mut.tight()
            )));
        }
        if let Some(Type::Dict(key_ty, _)) = self.mir.types.get(collection_ty)
            && self.dict_uses_smelt_record(*key_ty)
        {
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_keys: Vec<_> = {collection_text}.keys().collect(); for smelt_key in smelt_keys {{ {collection_text}.remove(&smelt_key); }} () }}",
                collection_text = collection_text.tight()
            )));
        }
        Ok(RustExpr::atom(format!(
            "{{ {collection_text}.clear(); () }}",
            collection_text = collection_text.tight()
        )))
    }

    /// Renders `list.remove(item)` as a `Result`: a missing item is `ValueError`.
    pub(super) fn list_remove_expr(
        &self,
        list: &Operand,
        item: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list remove receiver must be a list"));
        };
        let function_search =
            self.function_member_search(&RustExpr::path("smelt_item"), *item_ty, item)?;
        if function_search.is_none() && self.operand_ty(item)? != *item_ty {
            return Err(EmitError::new(
                "list remove item must match the list element type",
            ));
        }
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = list else {
            return Err(EmitError::new(
                "list remove receiver must be a mutable local for now",
            ));
        };
        let list_text = self.local_value(*local)?;
        let item_text = self.operand_expr(item)?;
        // The search runs under a read borrow that a `let` ends before the
        // removal takes its write borrow of the same shared buffer.
        let list_read = list_read_expr(&list_text);
        let list_mut = list_write_expr(&list_text);
        if let Some((needle, matches)) = function_search {
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_needle = {needle}; let smelt_remove_index = {list_read}.iter().position(|smelt_item| {matches}); match smelt_remove_index {{ Some(smelt_found) => {{ {list_mut}.remove(smelt_found); Ok(()) }} None => Err(smelt_py_value_error(\"list.remove(x): x not in list\")) }} }}",
                list_read = list_read.tight(),
                list_mut = list_mut.tight()
            )));
        }
        if self.list_item_uses_same_value_zero(*item_ty) {
            if self.mir.types.get(*item_ty) == Some(&Type::Float) {
                return Ok(RustExpr::atom(format!(
                    "{{ let smelt_needle = {item_text}; let smelt_remove_index = {list_read}.iter().position(|smelt_item| *smelt_item == smelt_needle || (smelt_item.is_nan() && smelt_needle.is_nan())); match smelt_remove_index {{ Some(smelt_found) => {{ {list_mut}.remove(smelt_found); Ok(()) }} None => Err(smelt_py_value_error(\"list.remove(x): x not in list\")) }} }}",
                    item_text = item_text.delimited(),
                    list_read = list_read.tight(),
                    list_mut = list_mut.tight()
                )));
            }
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "{{ let smelt_needle = {item_text}; let smelt_remove_index = {list_read}.iter().position(|smelt_item| smelt_item.same_js_key(&smelt_needle)); match smelt_remove_index {{ Some(smelt_found) => {{ {list_mut}.remove(smelt_found); Ok(()) }} None => Err(smelt_py_value_error(\"list.remove(x): x not in list\")) }} }}", item_text = item_text.delimited(), list_read = list_read.tight(), list_mut = list_mut.tight()
            ))));
        }
        Ok(RustExpr::atom(format!(
            "{{ let smelt_needle = {item_text}; let smelt_remove_index = {list_read}.iter().position(|smelt_item| smelt_item == &smelt_needle); match smelt_remove_index {{ Some(smelt_found) => {{ {list_mut}.remove(smelt_found); Ok(()) }} None => Err(smelt_py_value_error(\"list.remove(x): x not in list\")) }} }}",
            item_text = item_text.delimited(),
            list_read = list_read.tight(),
            list_mut = list_mut.tight()
        )))
    }

    /// Converts a list sort operation to Rust text.
    ///
    /// Python callers use a `None` destination and get source-compatible scalar
    /// ordering for the currently supported item types. TypeScript callers use
    /// the list destination, so codegen sorts by stringified item text to match
    /// JavaScript's no-comparator `Array.prototype.sort` behavior.
    pub(super) fn list_sort_expr(
        &self,
        list: &Operand,
        comparator: Option<&Operand>,
        key: Option<&Operand>,
        reverse: bool,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list sort receiver must be a list"));
        };
        let element_ty = *item_ty;
        let returns_list = if dest_ty == list_ty {
            true
        } else if matches!(self.mir.types.get(dest_ty), Some(Type::None(_))) {
            false
        } else {
            return Err(EmitError::new("list sort destination must be list or None"));
        };
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = list else {
            return Err(EmitError::new(
                "list sort receiver must be a mutable local for now",
            ));
        };
        let list_text = self.local_value(*local)?;
        // The sort rewrites the shared buffer in place, so every alias of this
        // array sees the new order — which is what `Array.prototype.sort` does.
        let list_mut = list_write_expr(&list_text);
        let result_text = if returns_list {
            list_text.cloned_value()
        } else {
            RustExpr::unit()
        };
        if let Some(comparator_operand) = comparator {
            // JavaScript sorts a copy of the elements and stores it at the end,
            // so a comparator that reads the array sees the old order. The
            // copy is only made where one can (`keys.slice().sort(compare)`
            // sorts a list no other code reaches): the write borrow would
            // otherwise still be held when it reads.
            let reachable = !self
                .context
                .frame_owned_lists(self.mir, smelt_mir::BodyKey::Function(self.function.id))
                .is_some_and(|owned| owned.contains(local));
            if reachable
                && !list_text.is_plain_vec()
                && self.callback_may_read_lists(comparator_operand)?
            {
                let sorted = self.list_sort_comparator_expr(
                    comparator_operand,
                    element_ty,
                    returns_list,
                    &RustExpr::path("smelt_sorted"),
                    &RustExpr::unit(),
                )?;
                self.context.note_emitted_need(Need::ListWalks);
                return Ok(RustExpr::atom(format!(
                    "{{ let mut smelt_sorted = {list}.to_vec(); {sorted}; {list}.store_sorted(smelt_sorted); {result_text} }}",
                    list = list_text.tight(),
                    sorted = sorted.delimited(),
                    result_text = result_text.delimited()
                )));
            }
            return self.list_sort_comparator_expr(
                comparator_operand,
                element_ty,
                returns_list,
                &list_mut,
                &result_text,
            );
        }
        // A Python sort with a key or over partially ordered items (floats)
        // runs `CPython`'s algorithm, so a NaN lands where `CPython` puts it.
        if key.is_some()
            || (!returns_list
                && crate::runtime_demand::py_order_is_partial(&self.mir.types, element_ty))
        {
            if let Some(key_operand) = key
                && !list_text.is_plain_vec()
                && self.callback_may_read_lists(key_operand)?
            {
                // The key can look at the list being sorted: `CPython` shows
                // it an empty list and refuses one it changed.
                let target = PySortTarget::List(format!("&{}", list_text.tight()));
                let (prefix, call) = self.py_sort_call(&target, key, reverse, element_ty)?;
                self.context.note_emitted_need(Need::PyListSort);
                return Ok(RustExpr::atom(format!(
                    "{{ {prefix}if {call} {{ smelt_panic_throw(smelt_py_value_error(\"list modified during sort\")) }} {result_text} }}",
                    result_text = result_text.delimited()
                )));
            }
            let target = PySortTarget::Items(format!("&mut {}", list_mut.tight()));
            let (prefix, call) = self.py_sort_call(&target, key, reverse, element_ty)?;
            return Ok(RustExpr::atom(format!(
                "{{ {prefix}{call}; {result_text} }}",
                result_text = result_text.delimited()
            )));
        }
        if reverse {
            let closure = self.list_sort_by_reversed(element_ty)?;
            return Ok(RustExpr::atom(format!(
                "{{ {list_mut}.sort_by({closure}); {result_text} }}",
                list_mut = list_mut.tight(),
                result_text = result_text.delimited()
            )));
        }
        // A TypeScript receiver (`returns_list`) follows JavaScript's default
        // ordering for every element surface it supports; a Python receiver
        // (`sort()` with no key, `returns_list == false`) keeps source-native
        // scalar ordering and only borrows the JS coercion for erased items.
        if let Some(sort_call) = self.js_default_sort_call_expr(element_ty, &list_mut)?
            && (returns_list || !self.element_sorts_natively(element_ty))
        {
            return Ok(RustExpr::atom(format!(
                "{{ {sort_call}; {result_text} }}",
                sort_call = sort_call.delimited(),
                result_text = result_text.delimited()
            )));
        }
        match self.mir.types.get(*item_ty) {
            Some(Type::Bool | Type::Int | Type::PyInt | Type::String | Type::PyStr) => {
                Ok(RustExpr::atom(format!(
                    "{{ {list_mut}.sort(); {result_text} }}",
                    list_mut = list_mut.tight(),
                    result_text = result_text.delimited()
                )))
            }
            _ => Err(EmitError::new(
                "list sort supports bool, int, float, string, and erased items",
            )),
        }
    }

    /// True when the element type has a native Rust ordering usable directly by
    /// a Python-style `list.sort()` (booleans, integers, floats, strings).
    fn element_sorts_natively(&self, element_ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(element_ty),
            Some(Type::Bool | Type::Int | Type::PyInt | Type::Float | Type::String | Type::PyStr)
        )
    }

    /// Emit the `sort_by(..)` CALL (no surrounding block, no trailing `;`) that
    /// implements JavaScript's comparator-less `Array.prototype.sort` for
    /// `element_ty`, or `None` when the element type has no modeled `ToString`.
    ///
    /// JavaScript's default sort compares elements by their `ToString`
    /// coercion, never numerically. Scalars stringify directly; the erased
    /// surfaces (`unknown`, concrete unions, `never`, and a leaked non-scoped
    /// type parameter, all of which render as `SmeltUnknown`) go through the
    /// shared string-coercion match, with concrete unions projected via
    /// `into_smelt_unknown` first so the match sees the erased shape.
    ///
    /// A type parameter that IS in scope renders as a real generic (`T`) with no
    /// `into_smelt_unknown`, so it is deliberately excluded. Structured concrete
    /// shapes (nested lists, records) are excluded for the same reason: their JS
    /// `ToString` is not modeled yet.
    ///
    /// `sort_by` is stable, so equal-key values keep their original order, which
    /// is what the JS default sort does for values sharing a `ToString`.
    ///
    /// Factored out of the comparator-less path so the optional-comparator path
    /// (`array.sort(maybeCompare)`) can reuse the exact same ordering in its
    /// `None` arm.
    fn js_default_sort_call_expr(
        &self,
        element_ty: TypeId,
        list_text: &RustExpr,
    ) -> Result<Option<RustExpr>, EmitError> {
        match self.mir.types.get(element_ty) {
            // JavaScript's default order compares strings by code unit, which
            // is `JsString`'s own order.
            Some(Type::String) => Ok(Some(
                list_text.postfix(".sort_by(|left, right| left.cmp(right))"),
            )),
            Some(Type::Bool | Type::Int | Type::Float | Type::PyStr) => Ok(Some(
                list_text
                    .postfix(".sort_by(|left, right| left.to_string().cmp(&right.to_string()))"),
            )),
            Some(Type::TypeParam { name }) if self.current_function_has_type_param(*name) => {
                Ok(None)
            }
            Some(Type::Unknown | Type::Union(_) | Type::Never | Type::TypeParam { .. }) => {
                let left_key = self.js_string_coercion_match_expr(
                    &self.erase_concrete_union_expr(
                        &RustExpr::path("smelt_left").cloned_value(),
                        element_ty,
                    )?,
                    self.absent_spelling(),
                    self.indexes_utf16(),
                )?;
                let right_key = self.js_string_coercion_match_expr(
                    &self.erase_concrete_union_expr(
                        &RustExpr::path("smelt_right").cloned_value(),
                        element_ty,
                    )?,
                    self.absent_spelling(),
                    self.indexes_utf16(),
                )?;
                Ok(Some(list_text.postfix(format!(
                    ".sort_by(|smelt_left, smelt_right| ({left_key}).cmp(&({right_key})))",
                    left_key = left_key.delimited(),
                    right_key = right_key.delimited()
                ))))
            }
            _ => Ok(None),
        }
    }

    /// Converts a JavaScript `Array.prototype.sort` comparator closure to Rust.
    ///
    /// The comparator is a normal closure operand taking two list items and
    /// returning a number, like other list callbacks. The closure is bound once
    /// and invoked per comparison; its numeric result maps to `Ordering` with
    /// JavaScript semantics (negative -> `Less`, positive -> `Greater`, zero and
    /// `NaN` -> `Equal`).
    ///
    /// A named or optional comparator (`array.sort(compareFn)` where `compareFn`
    /// is `((a, b) => number) | undefined`) is lowered through a synthesized
    /// wrapper closure whose call of the erased/optional inner callback yields a
    /// `SmeltUnknown` result, so the wrapper's declared return type is erased to
    /// `unknown` even though the source comparator is typed `=> number`. The
    /// frontend deliberately admits that erased return (see the `array sort`
    /// comparator check in `stdlib::list_sort_call`) and relies on this emitter
    /// to coerce the comparison result numerically. A `SmeltUnknown` here is a
    /// genuine dynamic boundary (the callback may be absent at runtime), so the
    /// result is coerced through the `SmeltIntoF64` boundary adapter rather than
    /// routed as an ordinary typed value; a concrete `number` return skips the
    /// adapter and compares directly.
    fn list_sort_comparator_expr(
        &self,
        comparator: &Operand,
        element_ty: TypeId,
        returns_list: bool,
        list_text: &RustExpr,
        result_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        if !returns_list {
            return Err(EmitError::new(
                "comparator sort is only supported for array sort",
            ));
        }
        let comparator_ty = self.operand_ty(comparator)?;
        // `array.sort(maybeCompare)` where `maybeCompare` may be absent at
        // runtime. ECMA-262 `SortCompare` step 1 makes an `undefined`
        // comparator identical to no comparator at all, so the `None` arm must
        // run the DEFAULT `ToString` ordering, not "every comparison is Equal".
        // The optional stays a real `Option<Rc<dyn Fn..>>` all the way down and
        // is matched here, exactly as hand-written Rust would; it is not erased
        // to `SmeltUnknown`.
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(comparator_ty).cloned() {
            let Some(default_sort) = self.js_default_sort_call_expr(element_ty, list_text)? else {
                return Err(EmitError::new(
                    "array sort with an optional comparator needs a default ordering for its element type",
                ));
            };
            let some_arm = self.list_sort_comparator_call_expr(
                inner,
                element_ty,
                "smelt_comparator",
                list_text,
            )?;
            let comparator_text = self.operand_expr(comparator)?;
            return Ok(RustExpr::atom(format!(
                "{{ match {comparator_text} {{ Some(smelt_comparator) => {{ {some_arm}; }} None => {{ {default_sort}; }} }}; {result_text} }}",
                comparator_text = comparator_text.delimited(),
                some_arm = some_arm.delimited(),
                default_sort = default_sort.delimited(),
                result_text = result_text.delimited()
            )));
        }
        let closure_expr = self.called_callback_expr(comparator)?;
        let sort_call = self.list_sort_comparator_call_expr(
            comparator_ty,
            element_ty,
            "smelt_comparator",
            list_text,
        )?;
        Ok(RustExpr::atom(format!(
            "{{ let mut smelt_comparator = {closure_expr}; {sort_call}; {result_text} }}",
            closure_expr = closure_expr.delimited(),
            sort_call = sort_call.delimited(),
            result_text = result_text.delimited()
        )))
    }

    /// Emit the `sort_by(..)` call for an already-bound comparator binding.
    ///
    /// `comparator_ty` must be the comparator's function type and
    /// `comparator_ident` the name of an in-scope binding holding it. Split out
    /// of `list_sort_comparator_expr` so the optional-comparator `Some(..)` arm
    /// can reuse the identical comparison, argument adaptation and
    /// number-to-`Ordering` mapping as the always-present case.
    fn list_sort_comparator_call_expr(
        &self,
        comparator_ty: TypeId,
        element_ty: TypeId,
        comparator_ident: &str,
        list_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Function(function_ty)) = self.mir.types.get(comparator_ty) else {
            return Err(EmitError::new("array sort comparator must be a closure"));
        };
        // A `number` return compares directly; an erased return (`unknown`,
        // concrete union, `never`, or a leaked non-scoped type parameter, all of
        // which render as `SmeltUnknown`) is coerced through `SmeltIntoF64`.
        let coerce_result = match self.mir.types.get(function_ty.return_ty) {
            Some(Type::Float) => false,
            Some(Type::Unknown | Type::Union(_) | Type::Never | Type::TypeParam { .. }) => true,
            _ => {
                return Err(EmitError::new("array sort comparator must return a number"));
            }
        };
        let left_param_ty = function_ty.params.first().copied().unwrap_or(element_ty);
        let right_param_ty = function_ty.params.get(1).copied().unwrap_or(left_param_ty);
        let left_arg = self.callback_call_arg_expr(
            function_ty,
            0,
            left_param_ty,
            self.rendered_at_type(
                &RustExpr::path("smelt_left").cloned_value(),
                element_ty,
                left_param_ty,
                &self.render_scope(),
            )?
            .into_string(),
        );
        let right_arg = self.callback_call_arg_expr(
            function_ty,
            1,
            right_param_ty,
            self.rendered_at_type(
                &RustExpr::path("smelt_right").cloned_value(),
                element_ty,
                right_param_ty,
                &self.render_scope(),
            )?
            .into_string(),
        );
        let ordering_coercion = if coerce_result {
            ".smelt_into_f64()"
        } else {
            ""
        };
        // `sort_by`'s closure has no error channel: a throw leaves as a panic.
        let thrown = if function_ty.may_throw {
            ".unwrap_or_else(|error: Box<dyn ::std::error::Error>| smelt_panic_throw(error))"
        } else {
            ""
        };
        Ok(list_text.postfix(format!(
            ".sort_by(|smelt_left, smelt_right| {{ let smelt_ordering = ({comparator_ident})({left_arg}, {right_arg}){thrown}{ordering_coercion}; if smelt_ordering < 0.0 {{ std::cmp::Ordering::Less }} else if smelt_ordering > 0.0 {{ std::cmp::Ordering::Greater }} else {{ std::cmp::Ordering::Equal }} }})", left_arg = left_arg.delimited(), right_arg = right_arg.delimited()
        )))
    }
}
