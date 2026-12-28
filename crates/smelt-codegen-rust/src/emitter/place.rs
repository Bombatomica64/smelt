//! Place emission helpers.

use super::*;
use crate::emitter::local_binding::PlaceTarget;
use crate::rust::RustExpr;

/// `Number.MAX_SAFE_INTEGER` (2^53 - 1): the largest magnitude below which every
/// integral `f64` converts to `i64` exactly; [`FunctionEmitter::js_element_position`]'s
/// bound, and the literal its emitted test spells.
const JS_MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

impl<'mir> FunctionEmitter<'mir> {
    /// Render a dotted property name as the concrete key type of a dictionary.
    ///
    /// JavaScript permits dotted writes on records whose key domain widened to
    /// `unknown` (for example after adding a symbol-keyed property). Reads and
    /// writes share this conversion so `record.loop` addresses the same entry.
    pub(super) fn dict_field_key_expr(
        &self,
        key: TypeId,
        field: Symbol,
    ) -> Result<RustExpr, EmitError> {
        let field_name = self.symbol_source_name(field)?;
        if self.mir.types.get(key) == Some(&Type::String) {
            return Ok(RustExpr::js_string_literal(field_name));
        }
        if self.mir.types.get(key).is_some_and(Type::is_text) {
            return Ok(RustExpr::string_literal(field_name));
        }
        // A dotted member of a property-key record is the string key it names.
        if self.mir.types.get(key) == Some(&Type::PropKey) {
            let string_ty = self.type_id(Type::String)?;
            return self.rendered_at_type(
                &RustExpr::js_string_literal(field_name),
                string_ty,
                key,
                &self.render_scope(),
            );
        }
        if self.has_dynamic_shape(key) {
            return self.erase_rendered(
                &RustExpr::string_literal(field_name),
                self.type_id(Type::String)?,
            );
        }
        self.default_value(key)
    }

    /// Whether `ty` is an optional whose payload is a union or erased value, so
    /// that only a runtime read can reach the arm a narrowing proved.
    pub(super) fn is_optional_of_dynamic_shape(&self, ty: TypeId) -> bool {
        // Every optional layer, so a `T | null | undefined` asks about `T`.
        matches!(self.mir.types.get(ty), Some(Type::Optional(..)))
            && matches!(
                self.mir
                    .types
                    .get(smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            )
    }

    /// Converts a place to its Rust text representation.
    pub(super) fn place_expr(&self, place: &Place) -> Result<RustExpr, EmitError> {
        match place {
            Place::Local(local) => self.local_value(*local),
            // A read of a mutable global lowers to `ExprKind::GlobalGet`, not
            // to a place, so `Place::Global` never appears in a read position.
            Place::Global { .. } => Err(EmitError::new(
                "internal: a mutable-global place was read as a value;                  reads lower to GlobalGet",
            )),
            // A field a subclass redeclares narrower is stored at its
            // declaring level's type; reading it is a checked downcast to the
            // subclass's type (`redeclared_field`). Writes build their target
            // in `assignment_place_target`, never here.
            Place::Field { base, field } => {
                if self.union_projection(*base).is_some() {
                    return self.local_value(*base);
                }
                let stored_read = self.field_place_expr(*base, *field)?;
                let (read, _) =
                    self.settled_read(stored_read, self.field_place_ty(*base, *field)?)?;
                let value = match self.redeclared_field_storage(self.local_decl(*base)?.ty, *field)
                {
                    Some(stored) => {
                        let narrow = self.place_ty(place)?;
                        self.rendered_at_type(&read, stored, narrow, &self.render_scope())?
                    }
                    None => read,
                };
                // Code in this statement may store into the object, as below.
                Ok(if self.read_is_released(place) {
                    Self::released_field_read(&value)
                } else {
                    value
                })
            }
            Place::Index {
                base,
                index,
                negative,
                bounds,
            } => {
                let read = match self.proven_in_bounds_read_expr(*base, index, bounds)? {
                    Some(read) => read,
                    None => self.index_place_expr(*base, index, *negative, bounds)?,
                };
                // Code in this statement may write the list: the copy ends
                // its borrow before that code runs (`element_ref`).
                if self.element_read_releases(*base)? {
                    Ok(Self::released_element_read(&read))
                } else {
                    Ok(read)
                }
            }
        }
    }

    /// Emits a descriptor getter invocation for one statically known class field.
    pub(super) fn descriptor_getter_expr(
        &self,
        base: LocalId,
        field: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let base_ty = self.descriptor_receiver_ty(base, field)?;
        let base_text = self.local_value(base)?;
        let propagate = self.function.can_throw;
        let Some(read) = self.descriptor_getter_on(&base_text, base_ty, field, propagate)? else {
            return Ok(None);
        };
        // An override may answer a narrower type (`string` for `string |
        // undefined`) than the one the copied body reads the property at.
        let read_at = self.getter_read_ty(self.local_decl(base)?.ty, field);
        match (self.entered_getter_ty(base, base_ty, field), read_at) {
            (Some(answered), Some(wanted)) if answered != wanted => self
                .rendered_at_type(&read, answered, wanted, &self.render_scope())
                .map(Some),
            _ => Ok(Some(read)),
        }
    }

    /// The type answered by the getter that a read of `field` enters on
    /// `base`, the receiver of a body copied into a subclass: the subclass's
    /// own getter where it has one. `None` on any other local.
    fn entered_getter_ty(&self, base: LocalId, base_ty: TypeId, field: Symbol) -> Option<TypeId> {
        let class = self.copied_receiver_class(base)?;
        let (_, descriptor) = self.descriptor_for_field(base_ty, field)?;
        let HirOrigin::ClassMethod { method, .. } = self.function_by_id(descriptor.getter?)?.origin
        else {
            return None;
        };
        let entered = self.function_by_id(crate::class_polymorphism::implementing_method(
            self.mir, class, method,
        )?)?;
        let class_ty = crate::classes::class_self_type(self.mir, class)?;
        Some(self.source_method_return_ty(class_ty, entered))
    }

    /// [`Self::descriptor_getter_expr`] on the receiver `base_text` of class
    /// type `base_ty`. A throwing getter's error propagates with `?` when
    /// `propagate` (the enclosing Rust body returns `Result`), and takes the
    /// panic route of a non-fallible seam otherwise.
    pub(super) fn descriptor_getter_on(
        &self,
        base_text: &RustExpr,
        base_ty: TypeId,
        field: Symbol,
        propagate: bool,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some((owner, descriptor)) = self.descriptor_for_field(base_ty, field) else {
            return Ok(None);
        };
        let Some(getter_id) = descriptor.getter else {
            return Err(EmitError::new(
                "materialized descriptor read has no source getter",
            ));
        };
        let getter = self
            .mir
            .functions
            .get(usize::try_from(getter_id.0).unwrap_or(usize::MAX))
            .ok_or_else(|| EmitError::new("descriptor getter function is missing"))?;
        let HirOrigin::ClassMethod {
            class: getter_class,
            method: method_symbol,
            ..
        } = getter.origin
        else {
            return Err(EmitError::new(
                "descriptor getter did not lower as a class method",
            ));
        };
        let method_name = self.method_rust_name(method_symbol)?;
        // A getter that can throw is emitted returning
        // `Result<_, Box<dyn Error>>`, so the READ has to propagate like any
        // other fallible call. Without the `?` the caller gets the `Result`
        // itself where the property's value is expected, and the first thing
        // done to a read value is usually `.clone()` -- which is how this
        // surfaced: `Box<dyn Error>` is not `Clone`, so a spread of a throwing
        // getter failed with `E0599` on the `Result` rather than with a type
        // mismatch naming the property. Every consumer of a property read wants
        // the value, never the `Result`, so the propagation belongs here rather
        // than in each consumer.
        //
        // `?` only travels where the ENCLOSING function returns `Result`. A
        // closure whose contextual callback type is not fallible is emitted as
        // a plain `Fn(..) -> T`, so a `?` in its body is `E0277` ("the `?`
        // operator can only be used in a closure that returns `Result`"). The
        // throw is not dropped there: it takes the same panic path every other
        // non-fallible callback seam uses (`hono-fallible-ops.md`, in git history;
        // the round-6 floor), so the program still stops at the throw instead
        // of continuing with a fabricated value.
        let fallible_read = |read: RustExpr| -> RustExpr {
            if !getter.can_throw {
                return read;
            }
            if propagate {
                return RustExpr::atom(format!("{read}?", read = read.tight()));
            }
            read.postfix(".unwrap_or_else(|error| smelt_panic_throw(error))")
        };
        if getter_class == owner.name {
            return Ok(Some(fallible_read(
                base_text.postfix(format!(".{method_name}()")),
            )));
        }
        let descriptor_value = self.descriptor_value(getter_class, descriptor)?;
        let arguments = getter
            .params
            .iter()
            .skip(1)
            .enumerate()
            .map(|(index, _)| {
                if index == 0 {
                    base_text.cloned_value()
                } else {
                    RustExpr::atom("Default::default()")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        Ok(Some(fallible_read(
            descriptor_value.postfix(format!(".{method_name}({arguments})")),
        )))
    }

    /// Emits a descriptor setter statement for one statically known class field.
    pub(super) fn descriptor_setter_statement(
        &self,
        base: LocalId,
        field: Symbol,
        value: &Rvalue,
    ) -> Result<Option<String>, EmitError> {
        let base_ty = self.descriptor_receiver_ty(base, field)?;
        if self.descriptor_for_field(base_ty, field).is_none() {
            return Ok(None);
        }
        self.descriptor_write(&self.local_mut_value(base)?, base_ty, field, value)
    }

    /// The statement that writes `value` through the setter the class type
    /// `receiver_ty` declares for `field`, on the instance `base_text`. `None`
    /// when `field` is no accessor of it.
    pub(super) fn descriptor_write(
        &self,
        base_text: &RustExpr,
        receiver_ty: TypeId,
        field: Symbol,
        value: &Rvalue,
    ) -> Result<Option<String>, EmitError> {
        let Some((owner, descriptor)) = self.descriptor_for_field(receiver_ty, field) else {
            return Ok(None);
        };
        if descriptor.setter.is_none() {
            // An accessor that declares only a getter cannot be the target of a
            // SOURCE assignment -- `tsc` rejects `c.req = x` for a getter-only
            // `get req()` before Smelt ever sees it. So a write reaching here is
            // always the store MIR synthesizes after a write through a copy of
            // a plain value the getter returned (`PlaceWritebacks`), and there
            // is no setter to commit it through. Emitting the note keeps the
            // reason in the generated source instead of failing the whole crate.
            return Ok(Some(format!(
                "// `{}.{}` is a getter-only accessor: the write above reached only the copy it returned.",
                self.symbol_name(owner.name).unwrap_or("<class>"),
                self.symbol_name(field).unwrap_or("<field>"),
            )));
        }
        let declared_ty = descriptor
            .write_ty
            .ok_or_else(|| EmitError::new("read-only descriptor cannot be assigned"))?;
        // `set only(value: T)` takes the receiver's own `T`: a number on a
        // `Some<number>`.
        let write_ty = match descriptor.setter.and_then(|id| self.function_by_id(id)) {
            Some(setter) => self.member_type_at_receiver(setter, receiver_ty, declared_ty),
            None => declared_ty,
        };
        let rendered = self.rvalue_expr_for_dest(value, write_ty)?;
        self.descriptor_setter_on(
            base_text,
            (owner, descriptor),
            &rendered,
            self.function.can_throw,
        )
        .map(Some)
    }

    /// The statement that calls the setter of `descriptor`, a property of the
    /// class `owner`, on the instance `base_text` with the value `rendered` of
    /// the property's written type. A throwing setter's error propagates with
    /// `?` when `propagate`, and takes the panic route otherwise.
    pub(super) fn descriptor_setter_on(
        &self,
        base_text: &RustExpr,
        (owner, descriptor): (&MirClass, &MirDescriptor),
        rendered: &RustExpr,
        propagate: bool,
    ) -> Result<String, EmitError> {
        let setter_id = descriptor
            .setter
            .ok_or_else(|| EmitError::new("descriptor write has no source setter"))?;
        let setter = self
            .mir
            .functions
            .get(usize::try_from(setter_id.0).unwrap_or(usize::MAX))
            .ok_or_else(|| EmitError::new("descriptor setter function is missing"))?;
        let HirOrigin::ClassMethod {
            class: setter_class,
            method: method_symbol,
            ..
        } = setter.origin
        else {
            return Err(EmitError::new(
                "descriptor setter did not lower as a class method",
            ));
        };
        let method_name = self.method_rust_name(method_symbol)?;
        // A setter that can throw answers `Result`: its error propagates as a
        // getter's does (a `try` around the store sees it through the call
        // MIR lowers it to), never dropped with the unused `Result`.
        let propagated = if !setter.can_throw {
            ""
        } else if propagate {
            "?"
        } else {
            ".unwrap_or_else(|error| smelt_panic_throw(error))"
        };
        if setter_class == owner.name {
            return Ok(format!(
                "{base_text}.{method_name}({rendered}){propagated};",
                base_text = base_text.tight(),
                rendered = rendered.delimited()
            ));
        }
        let descriptor_value = self.descriptor_value(setter_class, descriptor)?;
        let mut arguments = setter
            .params
            .iter()
            .skip(1)
            .enumerate()
            .map(|(index, parameter)| {
                if index == 0 {
                    if self.parameter_needs_mutable_reference_in(setter, *parameter) {
                        format!("&mut {base_text}", base_text = base_text.tight())
                    } else {
                        base_text.cloned_value().into_string()
                    }
                } else {
                    "Default::default()".to_owned()
                }
            })
            .collect::<Vec<_>>();
        if let Some(last) = arguments.last_mut() {
            rendered.as_str().clone_into(last);
        }
        Ok(format!(
            "{descriptor_value}.{method_name}({}){propagated};",
            arguments.join(", "),
            descriptor_value = descriptor_value.tight()
        ))
    }

    /// The class type a descriptor of `field` is looked up on for a place
    /// based at `base`.
    ///
    /// That is `base`'s declared type, except for the receiver of an
    /// inherited method copy, also as a closure in it captures it: MIR types it at the DECLARING base, but in the
    /// copy it is the class whose `impl` receives it, and JavaScript resolves
    /// `this.x` on that class first. So when that class has its own accessor
    /// for `field` (an override, or a statics frame's inherited-static
    /// accessor), the copy calls it rather than reading the base's storage.
    fn descriptor_receiver_ty(&self, base: LocalId, field: Symbol) -> Result<TypeId, EmitError> {
        let declared = self.local_decl(base)?.ty;
        let Some(owner) = self.copied_receiver_class(base) else {
            return Ok(declared);
        };
        let Some(owner_ty) = crate::classes::class_self_type(self.mir, owner) else {
            return Ok(declared);
        };
        Ok(
            if self
                .descriptor_for_field(owner_ty, field)
                .is_some_and(|(found, _)| found.name == owner)
            {
                owner_ty
            } else {
                declared
            },
        )
    }

    /// The handle an in-place mutation of `base.field` goes through when the
    /// field is an inherited static of a subclass statics frame
    /// (`crate::classes::inherited_static_slots`) holding a shared handle
    /// (a list, map, set or reference record): the accessor's read, as a
    /// parenthesized temporary the mutation borrows. `None` for any other
    /// field.
    fn inherited_static_handle(
        &self,
        base: LocalId,
        field: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let base_ty = self.descriptor_receiver_ty(base, field)?;
        let Some((owner, descriptor)) = self.descriptor_for_field(base_ty, field) else {
            return Ok(None);
        };
        if owner.statics_of.is_none() {
            return Ok(None);
        }
        let shared = match self.mir.types.get(descriptor.read_ty) {
            Some(Type::List(_) | Type::JsMap(_, _) | Type::Set(_) | Type::Dict(_, _)) => true,
            Some(Type::Class { name, .. }) => self.context.is_reference_class(*name),
            _ => false,
        };
        if !shared {
            return Ok(None);
        }
        Ok(self
            .descriptor_getter_expr(base, field)?
            .map(|read| RustExpr::atom(format!("({})", read.delimited()))))
    }

    /// Finds a descriptor through the concrete class inheritance chain.
    pub(super) fn descriptor_for_field(
        &self,
        ty: TypeId,
        field: Symbol,
    ) -> Option<(&'mir MirClass, &'mir MirDescriptor)> {
        let Type::Class { name, .. } = self.mir.types.get(ty)? else {
            return None;
        };
        self.class_descriptor_for_field(*name, field)
    }

    /// [`Self::descriptor_for_field`] on the class `class_name`.
    fn class_descriptor_for_field(
        &self,
        class_name: Symbol,
        field: Symbol,
    ) -> Option<(&'mir MirClass, &'mir MirDescriptor)> {
        let (owner_name, index) = self.descriptor_slot(class_name, field)?;
        let owner = crate::classes::find_class(self.mir, owner_name)?;
        Some((owner, owner.descriptors.get(index)?))
    }

    /// The class (by name) and index of the descriptor `field` resolves to on
    /// `class_name`, memoized per class and field for the crate
    /// (`EmitContext::field_descriptor`): every field access asks, and the
    /// search walks the whole base chain, which made a long `extends` chain a
    /// further O(n) per access (#571).
    fn descriptor_slot(&self, class_name: Symbol, field: Symbol) -> Option<(Symbol, usize)> {
        self.context.field_descriptor(class_name, field, || {
            self.search_descriptor_for_field(class_name, field)
        })
    }

    /// [`Self::descriptor_slot`], searched: the class's own descriptor unless
    /// an instance field shadows it, else the first base's that has one.
    fn search_descriptor_for_field(
        &self,
        class_name: Symbol,
        field: Symbol,
    ) -> Option<(Symbol, usize)> {
        let class = crate::classes::find_class(self.mir, class_name)?;
        if let Some((index, descriptor)) = class
            .descriptors
            .iter()
            .enumerate()
            .find(|(_, descriptor)| descriptor.name == field)
        {
            // An instance DATA property shadows a prototype accessor of the same
            // name, which is why a matching field wins here. A `Visibility::
            // Hidden` field is not an own property at all — a JavaScript `#name`
            // private field lives in a separate private-name namespace, and a
            // synthesized storage slot has no source name — so it cannot shadow
            // anything. Counting it did: `#res` and `get res()/set res()` on the
            // same class (Hono's `context.ts`) intern the same symbol, so the
            // accessor pair was ignored and `ctx.res = r` wrote the private slot
            // directly, skipping the setter's body.
            //
            // A statics frame is the exception that proves the rule: a
            // subclass frame flattens its base frame's static fields, but
            // those are the BASE's properties, reached through the frame's
            // inherited-static accessor (`decls::evaluation_statics`), so only
            // the frame's own fields shadow its accessors.
            let shadows = |candidate: &MirField| {
                candidate.name == field && candidate.visibility != smelt_hir::Visibility::Hidden
            };
            let instance_storage_shadows = !descriptor.data_descriptor
                && if class.statics_of.is_some() {
                    class.fields.iter().any(shadows)
                } else {
                    self.class_layout(class).field(field).is_some_and(shadows)
                };
            // The field is the nearest property then, whatever a base declares.
            return (!instance_storage_shadows).then_some((class.name, index));
        }
        // The bases in order (the base chain under single inheritance). A
        // base no interned type names is not searched, as when the search
        // went through the base's type.
        class.program_bases().into_iter().find_map(|base| {
            if !self.context.is_class_type_name(self.mir, base) {
                return None;
            }
            self.descriptor_slot(base, field)
        })
    }

    /// Constructs concrete static descriptor state as a Rust value.
    fn descriptor_value(
        &self,
        class_symbol: Symbol,
        descriptor: &MirDescriptor,
    ) -> Result<RustExpr, EmitError> {
        let descriptor_class = crate::classes::find_class(self.mir, class_symbol)
            .ok_or_else(|| EmitError::new("descriptor class is not materialized"))?;
        let class_name = crate::classes::class_name_text(self.context, descriptor_class)?;
        let fields = descriptor
            .value_fields
            .iter()
            .map(|field| {
                Ok(format!(
                    "{}: {}",
                    self.context.names().field_text(self.mir, field.name),
                    descriptor_literal_expr(&field.value).delimited()
                ))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        if fields.is_empty() {
            Ok(RustExpr::atom(format!("{class_name}::default()")))
        } else {
            Ok(RustExpr::loose(format!(
                "{class_name} {{ {}, ..Default::default() }}",
                fields.join(", ")
            )))
        }
    }

    /// Converts a place to its Rust text representation for assignment.
    pub(super) fn assignment_place_expr(&self, place: &Place) -> Result<RustExpr, EmitError> {
        match self.assignment_place_target(place)? {
            PlaceTarget::Direct(text) | PlaceTarget::SharedCell { text, .. } => Ok(text),
        }
    }

    /// `text`, which writes through `base`, as a target behind `base`'s cell guard
    /// when `base` lives in a shared cell.
    fn place_target_through(
        &self,
        base: LocalId,
        text: impl Into<RustExpr>,
    ) -> Result<PlaceTarget, EmitError> {
        Ok(match self.local_shared_cell(base)? {
            Some(cell) => PlaceTarget::SharedCell {
                cell,
                text: text.into(),
            },
            None => PlaceTarget::Direct(text.into()),
        })
    }

    /// The left-hand side an assignment to `place` writes.
    pub(super) fn assignment_place_target(&self, place: &Place) -> Result<PlaceTarget, EmitError> {
        match place {
            Place::Local(local) => {
                let text = self.local_mut_value(*local)?;
                self.place_target_through(*local, text)
            }
            // A write through a mutable global is emitted as one whole
            // statement (`global_place_assign_expr`) because the cell borrow
            // has to scope the mutation. There is no lvalue FRAGMENT that
            // callers could compose, so this is an error rather than a
            // best-effort spelling that would borrow twice.
            Place::Global { .. } => Err(EmitError::new(
                "write through a mutable global has no lvalue fragment;                  it is emitted as a whole statement",
            )),
            Place::Index {
                base,
                index,
                negative,
                ..
            } => {
                let base_ty = self.local_decl(*base)?.ty;
                match self.mir.types.get(base_ty) {
                    Some(Type::List(_)) => {
                        // The indexed lvalue is written through `IndexMut`, which
                        // needs a mutable borrow, but the length used to normalize
                        // the index only needs `&self`. Reading the length through
                        // the mutable form put two `borrow_mut()` of the same
                        // shared-capture `RefCell` in one expression. The primary
                        // list-index write (`emit_assign_place_statement`) never
                        // reaches this arm — it binds the index to a temp first;
                        // this lvalue is only consumed directly by block-wrapped
                        // callers such as `collection_clear_expr`.
                        let base_mut = self.local_mut_value(*base)?;
                        let base_read = self.local_value(*base)?;
                        let index_text = self.normalized_index_expr(
                            &base_read.postfix(".len()"),
                            index,
                            *negative,
                        )?;
                        // Python's index counts from the end, so it reads the
                        // length while the list is held, and the list can only
                        // be held shared: the element, a handle on its
                        // collection, is taken out.
                        let held_shared =
                            *negative == NegativeIndex::FromEnd && !base_mut.is_plain_vec();
                        let held = if held_shared {
                            list_read_expr(&base_read)
                        } else {
                            list_write_expr(&base_mut)
                        };
                        let element = held.postfix(format!("[{}]", index_text.delimited()));
                        self.place_target_through(
                            *base,
                            if held_shared {
                                element.cloned_value()
                            } else {
                                element
                            },
                        )
                    }
                    Some(Type::Dict(key_ty, _)) => {
                        let key_text = if self.mir.types.get(*key_ty).is_some_and(Type::is_text) {
                            let source_key = self.operand_ty(index)?;
                            let index_text = self.operand_expr(index)?;
                            self.property_key_to_string_expr(&index_text, source_key)?
                        } else {
                            self.value_at_type(index, *key_ty)?
                        };
                        Ok(PlaceTarget::Direct(RustExpr::from(format!(
                            "*{}.get_mut({key_text}).expect(\"index out of bounds\")",
                            self.local_mut_value(*base)?.tight(),
                            key_text = key_text.looked_at().delimited()
                        ))))
                    }
                    Some(Type::Tuple(items)) => {
                        let tuple_index = self.tuple_index(index, items.len())?;
                        let text =
                            format!("{}.{tuple_index}", self.local_mut_value(*base)?.tight());
                        self.place_target_through(*base, text)
                    }
                    _ => Err(EmitError::new(
                        "index assignment codegen is only implemented for lists, dicts, and tuples",
                    )),
                }
            }
            Place::Field { base, field } => {
                // An inherited static of a subclass statics frame is the
                // BASE's property until the subclass writes its own, so an
                // in-place mutation of it (`this.counts.set(k, v)` in a static
                // method run on the subclass) mutates the container the
                // accessor answers, never the frame's flattened copy. The
                // container is a shared handle, so mutating the handle the
                // getter returns is mutating the base's value.
                if let Some(handle) = self.inherited_static_handle(*base, *field)? {
                    return Ok(PlaceTarget::Direct(handle));
                }
                let declared_ty = self.local_decl(*base)?.ty;
                // A receiver whose type is still optional at the WRITE. `tsc`
                // proved it present (the source either narrowed it or asserted
                // it), so the lvalue unwraps in place: `as_mut()` keeps the
                // write inside the value the binding holds, where a copy would
                // silently drop it. Without this the lvalue fell through to the
                // READ expression below (`base.as_ref().and_then(..)`), which is
                // not an lvalue at all (E0070).
                let (base_ty, base_read_text, base_write_text) =
                    if let Some(Type::Optional(inner, _)) = self.mir.types.get(declared_ty) {
                        (
                            *inner,
                            format!(
                                "{}.as_ref().expect(\"optional value was absent after narrowing\")",
                                self.local_value(*base)?.tight()
                            ),
                            format!(
                                "{}.as_mut().expect(\"optional value was absent after narrowing\")",
                                self.local_mut_value(*base)?.tight()
                            ),
                        )
                    } else {
                        (
                            declared_ty,
                            self.local_value(*base)?.into_string(),
                            self.local_mut_value(*base)?.into_string(),
                        )
                    };
                // A declared field of a reference class is written through a
                // narrow `borrow_mut()`. The statement's right-hand side has
                // already been reduced to an operand by MIR temping, so the
                // mutable borrow never spans a re-entrant call. Checked before
                // the structural-record path because a reference class is still
                // record-shaped structurally.
                if self.is_reference_class_type(base_ty)
                    && self.class_has_named_field(base_ty, *field)
                {
                    return Ok(PlaceTarget::Direct(RustExpr::from(
                        self.reference_field_write_place_at(
                            &base_read_text,
                            *base,
                            base_ty,
                            *field,
                        )?,
                    )));
                }
                if self.structural_record_fields(base_ty).is_some() {
                    let text = format!(
                        "{base_write_text}.{}",
                        self.context.names().field_text(self.mir, *field)
                    );
                    // A write makes a presence field's key present.
                    if crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, *field)
                    {
                        let presence_place =
                            crate::presence_storage::write_place(&RustExpr::chain(text));
                        return self.place_target_through(*base, presence_place);
                    }
                    return self.place_target_through(*base, text);
                }
                Ok(PlaceTarget::Direct(self.place_expr(place)?))
            }
        }
    }

    /// A typed dictionary read `base[index]`.
    ///
    /// Shared by a dictionary-typed place and a dictionary arm of a concrete
    /// union (`concrete_union_index_reads`), so both answer a missing key the
    /// same way.
    pub(super) fn dict_index_read_expr(
        &self,
        base: &RustExpr,
        key_ty: TypeId,
        value_ty: TypeId,
        index: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let base_text = &base.read_in_place();
        let key_text = if self.mir.types.get(key_ty).is_some_and(Type::is_text) {
            let source_key = self.operand_ty(index)?;
            let index_text = self.operand_expr(index)?;
            self.property_key_to_string_expr(&index_text, source_key)?
        } else {
            self.value_at_type(index, key_ty)?
        };
        let default_value = self.default_value(value_ty)?;
        // A missing key answers `undefined`, which only a value
        // type that RENDERS as `SmeltUnknown` can hold. A union
        // with a generated enum (`SmeltUnionNNNN`) does not: the
        // record's Rust value type is that enum, so answering
        // `SmeltUnknown::Undefined` was `expected SmeltUnion127,
        // found SmeltUnknown` (9 of the router slice's errors).
        // It falls to the same `unwrap_or(default)` every other
        // concrete value type uses, whose union arm
        // `default_value` already emits. A union WITHOUT a
        // generated enum still renders as `SmeltUnknown` and
        // still answers `undefined`.
        // A type parameter the enclosing item declares as a real Rust generic
        // is not erased: its miss is the generic's default, as a list read
        // at `T` answers, never the erased `undefined` a `T` cannot hold.
        let generic_in_scope = matches!(
            self.mir.types.get(value_ty),
            Some(Type::TypeParam { name }) if self.current_function_type_params().contains(name)
        );
        let value_is_unknownish = !generic_in_scope
            && matches!(
                self.mir.types.get(value_ty),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            )
            && self.concrete_union_members(value_ty).is_none();
        if self.dict_uses_smelt_record(key_ty) && value_is_unknownish {
            // A keyed read is a property read like a dotted one: a stored
            // accessor (an object literal's `get`) is called, and a miss
            // consults the prototype entries before answering `undefined`.
            Ok(RustExpr::chain(format!(
                "smelt_record_property({base_text}, {key_text})",
                base_text = base_text.looked_at().delimited(),
                key_text = key_text.looked_at().delimited()
            ))
            .owned())
        } else if self.dict_uses_js_key_map(key_ty) && value_is_unknownish {
            let entry = base_text.postfix(format!(".get(&{}).cloned()", key_text.tight()));
            let read = self.stored_getter_run(entry, base_text, (key_ty, value_ty))?;
            Ok(read
                .postfix(self.carrier_format(
                    self.carrier()?,
                    format_args!(".unwrap_or(SmeltUnknown::Undefined)"),
                ))
                .owned())
        } else if self.dict_uses_smelt_record(key_ty) || self.dict_uses_js_key_map(key_ty) {
            Ok(base_text
                .postfix(format!(
                    ".get({key_text}).unwrap_or({default_value})",
                    key_text = key_text.looked_at().delimited(),
                    default_value = default_value.delimited()
                ))
                .owned())
        } else if value_is_unknownish {
            Ok(base_text
                .postfix(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        ".get({key_text}).cloned().unwrap_or(SmeltUnknown::Undefined)",
                        key_text = key_text.looked_at().delimited()
                    ),
                ))
                .owned())
        } else {
            Ok(base_text
                .postfix(format!(
                    ".get({key_text}).cloned().unwrap_or({default_value})",
                    key_text = key_text.looked_at().delimited(),
                    default_value = default_value.delimited()
                ))
                .owned())
        }
    }

    /// Resolves a statically known tuple index for Rust field access.
    pub(super) fn tuple_index(&self, index: &Operand, len: usize) -> Result<usize, EmitError> {
        let value = if let Operand::Const(Constant::Int(value)) = index {
            usize::try_from(*value).ok()
        } else {
            None
        }
        .ok_or_else(|| EmitError::new("tuple index must be a non-negative constant integer"))?;
        if value >= len {
            return Err(EmitError::new("tuple index is out of bounds"));
        }
        Ok(value)
    }

    /// Converts an element index into a Rust `usize` expression for a WRITE.
    ///
    /// Negative indexes are offset from the collection length. An index that is
    /// still negative after normalization cannot address a slot, so the write
    /// form keeps the panic: silently redirecting the store to some other slot
    /// would corrupt the collection.
    pub(super) fn normalized_index_expr(
        &self,
        len_expr: &RustExpr,
        index: &Operand,
        negative: NegativeIndex,
    ) -> Result<RustExpr, EmitError> {
        self.normalized_index_expr_with_fallback(
            len_expr,
            index,
            negative,
            match negative {
                NegativeIndex::FromEnd => {
                    "usize::try_from(smelt_normalized).expect(\"negative index out of bounds\")"
                }
                // A JavaScript key that is not an array index (`-1`, `1.5`,
                // `NaN`, `Infinity`) names an ordinary property. A `Vec`
                // element store has no slot for a property, and redirecting
                // the write to some element (what `1.5 as i64` did) would
                // silently corrupt the array, so the write stops loudly.
                NegativeIndex::OutOfRange => {
                    "usize::try_from(smelt_normalized).expect(\"array write to a key that is not an array index\")"
                }
            },
        )
    }

    /// What a read of a list's element of type `item_ty` does when there is
    /// none: throw, or answer the missing value ([`smelt_mir::IndexBounds`]).
    pub(super) fn missing_element(
        &self,
        bounds: &smelt_mir::IndexBounds,
        item_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let smelt_mir::IndexBounds::Required(message) = bounds {
            self.context.note_emitted_need(Need::AbsentRead);
            return Ok(RustExpr::chain(format!("smelt_throw_absent({message:?})")));
        }
        self.element_missing_value(item_ty)
    }

    /// The value a list slot holds when JavaScript would answer `undefined`.
    ///
    /// This is the one "missing element" notion the emitter has, and every place
    /// that needs one must agree on it: an out-of-range element READ (`arr[99]`),
    /// the holes `Array(n)` allocates, and those a store past the end or a
    /// larger `length` leaves. If they disagreed, `Array(3)[0]` and `[][0]`
    /// would answer differently for the same element type.
    ///
    /// JS out-of-bounds element access is `undefined`, not `null`. A type
    /// parameter that is in scope for the current generic function is a real
    /// Rust generic, so its missing value is a `T`, not the erased
    /// `SmeltUnknown::Undefined` used for genuinely erased element types: the
    /// runtime's `smelt_missing::<T>()`, which is the number hole when `T` is
    /// instantiated at `number` (as the typed read below), never `0`. A concrete generated union element is likewise a tagged
    /// `SmeltUnion…`, so its missing value must be a union value
    /// rather than an erased tag: [`Self::stored_union_missing_value`]'s, or
    /// else `default_value`'s.
    pub(super) fn element_missing_value(&self, item_ty: TypeId) -> Result<RustExpr, EmitError> {
        let item_is_in_scope_type_param = matches!(
            self.mir.types.get(item_ty),
            Some(Type::TypeParam { name })
                if self.current_function_has_type_param(*name)
        );
        if item_is_in_scope_type_param {
            return self.generic_missing_value(item_ty);
        }
        if self.missing_element_is_carried(item_ty)? {
            return Ok(self.carrier_expr(self.carrier()?, &RustExpr::undefined()));
        }
        // A JavaScript `number` slot JavaScript leaves empty is the number
        // hole (`smelt_number_hole`): it reads as `undefined` (text, `console.log`,
        // `=== undefined` through an erased view), is `NaN` in arithmetic as
        // `undefined` is, and `null` in JSON. `0`, the type's default, read
        // as a number that was never there (`[1, 2, 3][5]` printed `0`).
        if self.indexes_utf16() && matches!(self.mir.types.get(item_ty), Some(Type::Float)) {
            return Ok(RustExpr::chain("smelt_number_hole()"));
        }
        if let Some(missing) = self.stored_union_missing_value(item_ty)? {
            return Ok(missing);
        }
        self.default_value(item_ty)
    }

    /// The missing value of a union that has an enum only because a generic
    /// record's field is stored in it (`crate::union_instances`): `undefined` in
    /// the arm of a type parameter that is the erased carrier here. Such a union
    /// is erased anywhere else and reads `undefined` there; one that a missing
    /// value may reach where no arm holds it has no enum
    /// (`FieldUnions::settle`).
    fn stored_union_missing_value(&self, ty: TypeId) -> Result<Option<RustExpr>, EmitError> {
        if self.context.has_own_enum(self.mir, ty) {
            return Ok(None);
        }
        let Some(index) = self.concrete_union_members(ty).and_then(|arms| {
            arms.iter().position(|arm| {
                matches!(self.mir.types.get(*arm), Some(Type::TypeParam { name })
                    if !self.current_function_has_type_param(*name))
            })
        }) else {
            return Ok(None);
        };
        let missing = self.carrier_expr(self.carrier()?, &RustExpr::undefined());
        Ok(Some(RustExpr::atom(format!(
            "{}::M{index}({})",
            self.union_name(ty),
            missing.delimited()
        ))))
    }

    /// Whether the crate stores an element of type `item_ty` as the erased
    /// carrier, whose `undefined` stands for a missing one.
    pub(super) fn missing_element_is_carried(&self, item_ty: TypeId) -> Result<bool, EmitError> {
        Ok(match self.mir.types.get(item_ty) {
            Some(Type::Unknown | Type::TypeParam { .. }) => true,
            Some(Type::Union(_)) if self.concrete_union_members(item_ty).is_none() => true,
            // The crate may still store these as the carrier, whose default
            // would be `null`.
            Some(Type::Union(_) | Type::IndexedAccess { .. } | Type::Never) => {
                self.indexes_utf16() && self.renders_erased(item_ty)?
            }
            _ => false,
        })
    }

    /// Converts an element index into a Rust `usize` expression for a READ.
    ///
    /// Element reads are total in both source languages: an out-of-range index
    /// answers `undefined`/the missing value, never an error. A positive
    /// out-of-range index already reaches that behavior through `Vec::get`
    /// returning `None`, so a negative index that addresses no slot must reach
    /// it too. Converting the miss to `usize::MAX` (never a valid slot of a live
    /// `Vec`, whose capacity is bounded by `isize::MAX` bytes) makes the
    /// subsequent `get` miss instead of panicking, so both directions of
    /// out-of-range agree.
    ///
    /// Which negative indexes address a slot is `negative`'s question, not this
    /// one's; see [`Self::normalized_index_expr_with_fallback`].
    pub(super) fn normalized_read_index_expr(
        &self,
        len_expr: &RustExpr,
        index: &Operand,
        negative: NegativeIndex,
    ) -> Result<RustExpr, EmitError> {
        self.normalized_index_expr_with_fallback(
            len_expr,
            index,
            negative,
            "usize::try_from(smelt_normalized).unwrap_or(usize::MAX)",
        )
    }

    /// Shared body of the read/write index normalizers.
    ///
    /// `usize_conversion` is the trailing expression that turns the normalized
    /// `i64` (bound as `normalized`) into a `usize`; it is the only part that
    /// differs between a read (miss) and a write (panic).
    ///
    /// `negative` decides whether a negative subscript is normalized at all.
    /// Python counts back from the end, so `xs[-1]` becomes `len - 1` and names
    /// the last element. JavaScript does not: a negative subscript is a PROPERTY
    /// KEY, so `xs[-1]` addresses no element and reads `undefined` even when the
    /// array is non-empty. Wrapping unconditionally silently answered `xs[-1]`
    /// with `xs[len - 1]` in generated TypeScript — a wrong value, not a crash.
    /// Leaving the index alone lets the same out-of-range machinery below turn
    /// it into the miss both languages already agree on for `xs[len]`.
    /// The `smelt_`-prefixed binding names are load-bearing. This snippet is
    /// emitted INTO a user function body, and a shared capture is rewritten
    /// through that body textually (`replace_shared_capture_uses`), which cannot
    /// tell an emitter-authored binding from a use of the captured local. Hono's
    /// `compose` captures a mutable `index`, so plain `let index = ..` here came
    /// back as `let (*smelt_capture_index.borrow_mut()) = ..`, which is not a
    /// pattern and does not parse. `smelt_` is reserved and no source identifier
    /// reaches it, so the collision cannot recur.
    fn normalized_index_expr_with_fallback(
        &self,
        len_expr: &RustExpr,
        index: &Operand,
        negative: NegativeIndex,
        usize_conversion: &str,
    ) -> Result<RustExpr, EmitError> {
        if let Some(text) = in_bounds::constant_index_text(index) {
            return Ok(RustExpr::atom(text));
        }
        if let Some(text) = self.fixed_int_index_expr(index, usize_conversion)? {
            return Ok(text);
        }
        let index_ty = self.operand_ty(index)?;
        // A symbol is a property key, never an element index: `xs[Symbol.iterator]`
        // addresses no element (the read misses, as `NaN` did when the symbol
        // was erased).
        if matches!(self.mir.types.get(index_ty), Some(Type::Symbol)) {
            return Ok(RustExpr::atom("usize::MAX"));
        }
        let index_text = if matches!(self.mir.types.get(index_ty), Some(Type::Int | Type::Float)) {
            self.operand_expr(index)?
        } else {
            self.value_at_type(index, self.type_id(Type::Float)?)?
        };
        let normalize = match negative {
            NegativeIndex::FromEnd => {
                format!(
                    "let smelt_len = {len_expr} as i64; let smelt_index = {index_text} as i64; let smelt_normalized = if smelt_index < 0 {{ smelt_len + smelt_index }} else {{ smelt_index }};",
                    len_expr = len_expr.as_cast_operand(),
                    index_text = index_text.as_cast_operand()
                )
            }
            // No `len` binding: nothing consults the length when a negative
            // index cannot reach a slot, and emitting it anyway would take a
            // second borrow of the receiver inside its own `get(..)` argument.
            NegativeIndex::OutOfRange => format!(
                "let smelt_normalized = {};",
                self.js_element_position(index, &index_text, index_ty)
                    .delimited()
            ),
        };
        Ok(RustExpr::atom(format!(
            "{{ {normalize} {usize_conversion} }}"
        )))
    }

    /// The element position a JavaScript subscript key names, as an `i64`
    /// that is negative when the key names no element.
    ///
    /// In JavaScript `xs[k]` is a property access: `k` becomes the property
    /// key `ToString(k)`, and only a canonical array index (an integral number
    /// in range) is an element. `xs[1.5]`, `xs[-0.5]`, `xs[NaN]` and
    /// `xs[Infinity]` name properties an array (or string) does not have, so
    /// they read `undefined`; `xs[-0]` is `xs["0"]`, element 0. Rust's
    /// `as i64` is the wrong conversion for this: it truncates toward zero
    /// (`1.5` and `-0.5` read elements 1 and 0), maps `NaN` to 0 and saturates
    /// infinities, turning each property miss into an element hit.
    ///
    /// An integral key at or below 2^53 - 1 in magnitude converts exactly, so
    /// a real index keeps its slot and a negative one stays negative (the
    /// miss). Every other key (fractional, `NaN`, infinite, or an integer too
    /// large to be exact) becomes `-1`. No array has 2^53 elements, so mapping
    /// the huge integers to a miss loses no hit, and none can saturate into
    /// one. An integer-typed key is already an exact integer and converts as
    /// it is. A constant key folds here, by the same rule, to the position
    /// it names (`xs[1]` stays `1_i64` rather than a runtime test).
    ///
    /// This is a SUBSCRIPT rule only. `at`, `charAt` and `charCodeAt` take
    /// their argument through `ToIntegerOrInfinity`, which does truncate, so
    /// they keep their own conversion. Python subscripts
    /// ([`NegativeIndex::FromEnd`]) reject a float key at the source and never
    /// come here.
    pub(super) fn js_element_position(
        &self,
        index: &Operand,
        index_text: &RustExpr,
        index_ty: TypeId,
    ) -> RustExpr {
        if let Operand::Const(Constant::Float(key)) = index {
            // `+ 0.0` turns `-0` into `0`: `xs[-0]` is element 0.
            let position = if key.fract() == 0.0_f64 && key.abs() <= JS_MAX_SAFE_INTEGER {
                format!("{:.0}_i64", key + 0.0_f64)
            } else {
                "-1_i64".to_owned()
            };
            // A negative literal is a unary minus, which binds as a cast does.
            return if position.starts_with('-') {
                RustExpr::cast(position)
            } else {
                RustExpr::atom(position)
            };
        }
        if matches!(self.mir.types.get(index_ty), Some(Type::Int)) {
            return RustExpr::cast(format!(
                "{index_text} as i64",
                index_text = index_text.as_cast_operand()
            ));
        }
        RustExpr::atom(format!(
            "{{ let smelt_key: f64 = {index_text}; if smelt_key.fract() == 0.0 && smelt_key.abs() <= 9_007_199_254_740_991.0 {{ smelt_key as i64 }} else {{ -1 }} }}",
            index_text = index_text.delimited()
        ))
    }

    /// Whether `operand` reads an element that may be missing, of a kind
    /// [`Self::optional_element_read_expr`] gives as an `Option` of `inner`.
    pub(super) fn element_read_may_miss(
        &self,
        operand: &Operand,
        inner: TypeId,
    ) -> Result<bool, EmitError> {
        let Some(Place::Index { base, .. }) = operand.place() else {
            return Ok(false);
        };
        let base_ty = self.local_decl(*base)?.ty;
        if self.is_typed_array_view_class_type(base_ty)? {
            let element = if self.is_bigint_view_class_type(base_ty)? {
                Type::BigInt
            } else {
                Type::Float
            };
            return Ok(self.mir.types.get(inner) == Some(&element));
        }
        Ok(match self.mir.types.get(base_ty) {
            Some(Type::List(_) | Type::Dict(..)) => true,
            Some(Type::String | Type::PyStr) => {
                self.mir.types.get(inner).is_some_and(Type::is_text)
            }
            _ => false,
        })
    }

    /// A JS element read that flows into an optional slot keeps its fallibility.
    ///
    /// `arr[i]` has TypeScript type `T` (without `noUncheckedIndexedAccess`),
    /// so a source function such as `last<T>(arr: T[]): T | undefined` lowers to
    /// an infallible read coerced into `Option<T>` — which produced
    /// `Some(Default::default())` for an out-of-range index instead of `None`.
    /// When the coercion target is `Option<..>` the read itself is the natural
    /// `Option` producer, so emit `get(..).cloned()` and let the miss stay a
    /// miss. Returns `None` when the operand is not an element read this rule
    /// applies to, leaving the caller's ordinary coercion in place.
    pub(super) fn optional_element_read_expr(
        &self,
        operand: &Operand,
        inner: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (Operand::Copy(Place::Index {
            base,
            index,
            negative,
            ..
        })
        | Operand::Move(Place::Index {
            base,
            index,
            negative,
            ..
        })) = operand
        else {
            return Ok(None);
        };
        let base_ty = self.local_decl(*base)?.ty;
        // A `Match` receiver has its own keyed-read lowering; leave it alone.
        if let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty)
            && self.is_match_class_symbol(*name)?
        {
            return Ok(None);
        }
        // A typed-array view's element read misses like a list's: `u8[5]` on
        // a two-byte view is `undefined` where the reader can see it.
        if self.is_typed_array_view_class_type(base_ty)? {
            let base_text = self.local_value(*base)?;
            let index_text = self.numeric_operand_expr(index)?;
            let element_ty = if self.is_bigint_view_class_type(base_ty)? {
                Type::BigInt
            } else {
                Type::Float
            };
            if self.mir.types.get(inner) == Some(&element_ty) {
                let method = if element_ty == Type::BigInt {
                    "get_bigint"
                } else {
                    "get"
                };
                return Ok(Some(base_text.postfix(format!(
                    ".{method}({index_text})",
                    index_text = index_text.delimited()
                ))));
            }
            return Ok(None);
        }
        match self.mir.types.get(base_ty).cloned() {
            Some(Type::List(item_ty)) => {
                let base_text = self.local_value(*base)?;
                let index_text = self.normalized_read_index_expr(
                    &base_text.postfix(".len()"),
                    index,
                    *negative,
                )?;
                // Read borrow, as in the total list index read above: the
                // `.len()` in the index argument borrows the same shared cell.
                let read = {
                    let receiver = list_read_expr(&base_text);
                    receiver.postfix(format!(
                        ".get({index_text}).cloned()",
                        index_text = index_text.delimited()
                    ))
                };
                if item_ty == inner {
                    // A TypeScript `number[]` slot holding the hole
                    // (`smelt_number_hole`) is `undefined` too: `xs[i] ===
                    // undefined` and `const v: number | undefined = xs[i]`
                    // see an empty slot as absent, as a miss.
                    if self.indexes_utf16()
                        && matches!(self.mir.types.get(item_ty), Some(Type::Float))
                    {
                        return Ok(Some(read.postfix(
                            ".filter(|smelt_value| !smelt_is_number_hole(*smelt_value))",
                        )));
                    }
                    return Ok(Some(read));
                }
                // `T[][i]` where the element is itself optional collapses the
                // two layers the same way JS does: a missing slot and a present
                // `undefined` are both `undefined`.
                if self.mir.types.get(item_ty)
                    == Some(&Type::Optional(inner, smelt_hir::Absence::Undefined))
                {
                    return Ok(Some(read.postfix(".flatten()")));
                }
                // A missing slot and a present erased `null`/`undefined` are
                // both the absent case (`optional_value_map_expr`).
                let Ok(mapped) =
                    self.optional_value_map_expr(&read, item_ty, inner, &self.render_scope())
                else {
                    return Ok(None);
                };
                Ok(Some(mapped))
            }
            Some(Type::String | Type::PyStr)
                if self.mir.types.get(inner).is_some_and(Type::is_text) =>
            {
                let base_text = self.local_value(*base)?;
                let index_text = self.normalized_read_index_expr(
                    &self.string_len_expr(&base_text),
                    index,
                    *negative,
                )?;
                Ok(Some(RustExpr::chain(self.string_char_at_text(
                    &base_text.parenthesized_if_needed(),
                    index_text.as_str(),
                ))))
            }
            // A keyed RECORD read (`rec[key]`) misses exactly like an element
            // read: a missing key is `undefined`, which the store's own `get`
            // already answers as `None`.
            Some(Type::Dict(key_ty, value_ty)) => {
                let base_text = self.local_value(*base)?;
                let key_text = self.dict_key_reference_expr(index, key_ty)?;
                Ok(self
                    .dict_entry_option_expr(&base_text, &key_text, (key_ty, value_ty), inner)
                    .ok())
            }
            _ => Ok(None),
        }
    }

    /// A JS element read that flows into an ERASED slot keeps its fallibility.
    ///
    /// The erased twin of [`Self::optional_element_read_expr`], and the two must
    /// agree: an out-of-range element read is `undefined` in JavaScript, so the
    /// optional target answers `None` and the erased target must answer
    /// `SmeltUnknown::Undefined`.
    ///
    /// Without this the read was made TOTAL first and erased afterwards, so the
    /// miss became the element type's own missing value
    /// ([`Self::element_missing_value`]) and erased as that value: for
    /// `b: string[]`, `row[i] = b[99]` into an erased `row` stored `''`, and for
    /// `number[]` it stored `0`, where JavaScript stores `undefined`. Emitting
    /// `get(..).cloned().map(erase).unwrap_or(SmeltUnknown::Undefined)` keeps the
    /// miss a miss and erases only the values that were really there.
    ///
    /// This adds no new erasure: the caller has already decided the destination
    /// is `SmeltUnknown`, and the rule only changes WHICH tag a miss produces.
    ///
    /// Returns `None` — leaving the caller's ordinary erase-after-read in place —
    /// when the operand is not an element read this rule applies to, or when the
    /// total read already erases its miss to `SmeltUnknown::Undefined` (an
    /// already-erased element type), so those emissions stay byte-identical.
    pub(super) fn erased_element_read_expr(
        &self,
        operand: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (Operand::Copy(Place::Index {
            base,
            index,
            negative,
            ..
        })
        | Operand::Move(Place::Index {
            base,
            index,
            negative,
            ..
        })) = operand
        else {
            return Ok(None);
        };
        let base_ty = self.local_decl(*base)?.ty;
        // A `Match` receiver has its own keyed-read lowering; leave it alone.
        if let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty)
            && self.is_match_class_symbol(*name)?
        {
            return Ok(None);
        }
        // A typed-array view's miss erases to `undefined`, its values to numbers.
        if self.is_typed_array_view_class_type(base_ty)? {
            let base_text = self.local_value(*base)?;
            let index_text = self.numeric_operand_expr(index)?;
            let (method, element) = if self.is_bigint_view_class_type(base_ty)? {
                ("get_bigint", Type::BigInt)
            } else {
                ("get", Type::Float)
            };
            let erased =
                self.erase_rendered(&RustExpr::path("smelt_element"), self.type_id(element)?)?;
            return Ok(Some(base_text.postfix(self.carrier_format(self.carrier()?, format_args!(
                ".{method}({index_text}).map(|smelt_element| {erased}).unwrap_or(SmeltUnknown::Undefined)", index_text = index_text.delimited(), erased = erased.delimited()
            )))));
        }
        match self.mir.types.get(base_ty).cloned() {
            Some(Type::List(item_ty)) => {
                // The existing total read is already correct whenever erasing
                // its missing value yields `Undefined` (element types that are
                // themselves erased). Skipping those keeps their output stable.
                let missing = self.element_missing_value(item_ty)?;
                if self.erase_rendered(&missing, item_ty)?.is_undefined() {
                    return Ok(None);
                }
                let base_text = self.local_value(*base)?;
                let index_text = self.normalized_read_index_expr(
                    &base_text.postfix(".len()"),
                    index,
                    *negative,
                )?;
                let erased_value = self.erase_rendered(&RustExpr::bound("smelt_value"), item_ty)?;
                let read_expr = list_read_expr(&base_text);
                Ok(Some(read_expr.postfix(self.carrier_format(self.carrier()?, format_args!(
                    ".get({index_text}).cloned().map(|smelt_value| {erased_value}).unwrap_or(SmeltUnknown::Undefined)", index_text = index_text.delimited(), erased_value = erased_value.delimited()
                )))))
            }
            Some(Type::String | Type::PyStr) => {
                let base_text = self.local_value(*base)?;
                let index_text = self.normalized_read_index_expr(
                    &self.string_len_expr(&base_text),
                    index,
                    *negative,
                )?;
                let char_at = self
                    .string_char_at_text(&base_text.parenthesized_if_needed(), index_text.as_str());
                Ok(Some(RustExpr::postfix_on(&RustExpr::chain(char_at.clone()), self.carrier_format(self.carrier()?, format_args!(
                    "{char_at}.map(|smelt_ch| SmeltUnknown::String(smelt_ch.into())).unwrap_or(SmeltUnknown::Undefined)"
                )))))
            }
            // A keyed RECORD read misses like an element read (a missing key
            // is `undefined`), and `SmeltRecord::get` already answers the miss
            // as `None`, so only the present value is erased. Same scope as
            // the optional twin's record arm: string-keyed `SmeltRecord`s only,
            // and element types whose total miss would not already erase to
            // `Undefined`.
            Some(Type::Dict(key_ty, value_ty)) if self.dict_uses_smelt_record(key_ty) => {
                let missing = self.element_missing_value(value_ty)?;
                if self.erase_rendered(&missing, value_ty)?.is_undefined() {
                    return Ok(None);
                }
                let base_text = self.local_value(*base)?;
                let key_text = self.dict_key_reference_expr(index, key_ty)?;
                let erased_value = self.erase_rendered(&RustExpr::path("smelt_value"), value_ty)?;
                Ok(Some(base_text.postfix(self.carrier_format(self.carrier()?, format_args!(
                    ".get({key_text}).map(|smelt_value| {erased_value}).unwrap_or(SmeltUnknown::Undefined)", key_text = key_text.delimited(), erased_value = erased_value.delimited()
                )))))
            }
            _ => Ok(None),
        }
    }

    /// Emit a runtime index read for values whose concrete shape is erased.
    ///
    /// TypeScript generic and unknown receivers may still be strings, arrays,
    /// or objects at runtime. Returning `Null` here hides lowering bugs and
    /// breaks later casts, so the generated Rust dispatches on `SmeltUnknown`
    /// and answers `SmeltUnknown::Undefined` when the runtime value is not indexable.
    ///
    /// An out-of-range ELEMENT read on a string or array runtime value answers
    /// `SmeltUnknown::Undefined`, not `Null` — the same rule the typed reads use
    /// ([`Self::element_missing_value`],
    /// [`Self::erased_element_read_expr`]), and the reason `zipWith` on ragged
    /// inputs produced `"3null"` where JavaScript produces `"3undefined"`.
    /// Whether a missing OBJECT PROPERTY should likewise be `Undefined` is a
    /// separate question about property access and is deliberately left alone.
    ///
    /// The OBJECT arm reads through `smelt_get_object_field`, the same helper
    /// the erased STATIC field read uses. In JavaScript `o[k]` and `o.k` are one
    /// operation, so the two spellings have to answer identically; when this
    /// arm carried its own inlined `byte_buffer_element(..).unwrap_or_else(||
    /// values.get(..))` they diverged, and every marker-record rule the static
    /// read grew (`err.name` off `__smelt_error`, `x.constructor`, a `Map`'s
    /// `size` and iteration methods, the global object's builtin constructors)
    /// was invisible to the computed spelling.
    pub(super) fn unknown_index_expr(
        &self,
        base_text: &RustExpr,
        index: &Operand,
    ) -> Result<RustExpr, EmitError> {
        // `base_text` is usually already an owned temporary (an operand render
        // clones the local it reads), so take an owned copy rather than
        // deep-copying the erased base a second time on every index read.
        // The JavaScript read borrows its receiver, so it takes the original.
        let borrowed_base = base_text;
        let base_text = &base_text.cloned_value();
        let index_ty = self.operand_ty(index)?;
        let index_text = self.operand_expr(index)?;
        let key_text = self.property_key_to_string_expr(&index_text, index_ty)?;
        // A function holds properties too, and a proxy can be behind an object
        // or function receiver, so those arms read through the one property
        // chain, which runs the `get` trap.
        let object_arm = if self.context.demand().has(Need::Construct) {
            format!(
                "smelt_receiver @ (SmeltUnknown::Object(_) | SmeltUnknown::Function(_)) => smelt_get_unknown_field(&smelt_receiver, {key_text}),",
                key_text = key_text.looked_at().delimited()
            )
        } else {
            format!(
                "SmeltUnknown::Object(smelt_values) => smelt_get_object_field(&smelt_values, {key_text}),\n                    smelt_receiver @ SmeltUnknown::Function(_) => smelt_get_unknown_field(&smelt_receiver, {key_text}),",
                key_text = key_text.looked_at().delimited()
            )
        };
        // A symbol (or a property key) names a property, never an element:
        // it reads through its storage key like a string key does.
        if matches!(
            self.mir.types.get(index_ty),
            Some(Type::String | Type::PyStr | Type::Symbol | Type::PropKey)
        ) {
            // A string, number or boolean receiver answers through the one
            // property chain too: `s["length"]`, `s["0"]`, and its prototype's
            // methods (`s["slice"]`, `n["toFixed"]`), as `s.slice` does.
            // So does every receiver where the program gave a prototype a member.
            if self.context.demand().has(Need::PrototypeMembers) {
                return Ok(RustExpr::atom(format!(
                    "smelt_get_unknown_field(&{}, &{})",
                    borrowed_base.tight(),
                    key_text.tight()
                ))
                .owned());
            }
            // The property chain runs a proxy's trap where an object has one.
            let own_object = if self.context.demand().has(Need::Construct) {
                String::new()
            } else {
                format!(
                    "SmeltUnknown::Object(smelt_values) => smelt_get_object_field(smelt_values, {}), ",
                    key_text.looked_at().delimited()
                )
            };
            return Ok(RustExpr::atom(format!(
                "match {base} {{ SmeltUnknown::Array(smelt_values) => smelt_get_array_field(smelt_values, {key_text}), {own_object}smelt_receiver => smelt_get_unknown_field(smelt_receiver, {key_text}) }}",
                base = borrowed_base.looked_at().delimited(),
                key_text = key_text.looked_at().delimited(),
            )).owned());
        }
        if self.indexes_utf16() {
            return self.js_erased_index_expr(borrowed_base, index);
        }
        let numeric_index_text = match self.mir.types.get(index_ty) {
            Some(Type::Int | Type::Float) => index_text,
            Some(Type::Bool) => RustExpr::loose(format!(
                "if {index_text} {{ 1.0 }} else {{ 0.0 }}",
                index_text = index_text.delimited()
            )),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            | Some(Type::Class { .. })
                if self.is_erased_class_type(index_ty)
                    || matches!(
                        self.mir.types.get(index_ty),
                        Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
                    ) =>
            {
                let scrutinee =
                    self.erase_concrete_union_expr(&index_text.cloned_value(), index_ty)?;
                RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {scrutinee} {{ {smelt_boxed_arm}SmeltUnknown::Number(smelt_value) => smelt_value, SmeltUnknown::String(smelt_value) => smelt_js_string_to_number(&smelt_value), SmeltUnknown::Bool(smelt_value) => if smelt_value {{ 1.0 }} else {{ 0.0 }}, {smelt_bigint_arm}SmeltUnknown::Null | SmeltUnknown::Undefined | SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => f64::NAN }}", smelt_boxed_arm = self.boxed_primitive_arm(bigint::TagReading::Number), smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Number), scrutinee = scrutinee.delimited()
                )))
            }
            _ => RustExpr::atom("f64::NAN"),
        };

        // An ERASED key that turns out to be a string naming no array index
        // (`k = "map"`) is a property name: `a[k]` is `a.map`. Converting it to
        // a number made it `NaN`, then index 0, and read the first element.
        let erased_key = matches!(
            self.mir.types.get(index_ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) || self.is_erased_class_type(index_ty);
        let element_base = if erased_key {
            RustExpr::path("smelt_index_base")
        } else {
            base_text.clone()
        };
        // Python's subscript rule: a negative index counts back from the end.
        // (A JavaScript read returned above, through `js_erased_index_expr`.)
        let normalize = |len: &str| {
            format!(
                "let smelt_len = {len} as i64; let smelt_index = {numeric_index_text} as i64; let smelt_normalized = if smelt_index < 0 {{ smelt_len + smelt_index }} else {{ smelt_index }};",
                numeric_index_text = numeric_index_text.as_cast_operand(),
            )
        };
        let element_read = RustExpr::atom(format!(
            r"match {base_text} {{
                    SmeltUnknown::String(smelt_value) => {{
                        {normalize_string}
                        usize::try_from(smelt_normalized).ok().and_then(|smelt_position| {char_at}.map(|smelt_ch| SmeltUnknown::String(smelt_ch.into()))).unwrap_or(SmeltUnknown::Undefined)
                    }}
                    SmeltUnknown::Array(smelt_values) => {{
                        {normalize_array}
                        usize::try_from(smelt_normalized).ok().and_then(|smelt_position| smelt_values.get(smelt_position).cloned()).unwrap_or(SmeltUnknown::Undefined)
                    }}
                {object_arm}
                _ => SmeltUnknown::Undefined,
            }}",
            normalize_string = normalize(&self.string_len_text("smelt_value")),
            normalize_array = normalize("smelt_values.len()"),
            char_at = self.string_char_at_text("smelt_value", "smelt_position"),
            base_text = element_base.delimited(),
        ));
        if !erased_key {
            return Ok(element_read);
        }
        let key_value =
            self.erase_concrete_union_expr(&self.operand_expr(index)?.cloned_value(), index_ty)?;
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let smelt_index_base = {base_text}; match {key_value} {{ SmeltUnknown::String(smelt_name) if smelt_name.to_string().parse::<usize>().map_or(true, |smelt_position| smelt_position.to_string() != smelt_name.to_string()) => smelt_get_unknown_field(&smelt_index_base, &smelt_name), _ => {element_read} }} }}",
            base_text = base_text.delimited(),
            key_value = key_value.delimited(),
            element_read = element_read.delimited()
        ))))
    }
}

/// Converts a statically materialized descriptor literal to Rust source.
fn descriptor_literal_expr(literal: &smelt_hir::Literal) -> RustExpr {
    match literal {
        smelt_hir::Literal::Bool(boolean) => RustExpr::path(boolean.to_string()),
        smelt_hir::Literal::Int(integer) => RustExpr::opaque(integer.to_string()),
        smelt_hir::Literal::BigInt(digits) => crate::bigint_prelude::literal_expr(digits),
        smelt_hir::Literal::Float(number) => {
            if number.is_nan() {
                RustExpr::atom("f64::NAN")
            } else if number.is_infinite() && number.is_sign_positive() {
                RustExpr::atom("f64::INFINITY")
            } else if number.is_infinite() {
                RustExpr::atom("f64::NEG_INFINITY")
            } else {
                RustExpr::chain(format!("{number:?}"))
            }
        }
        smelt_hir::Literal::String(text) => RustExpr::string_literal(text),
        smelt_hir::Literal::StringUnits(units) => RustExpr::js_string_units_literal(units),
        smelt_hir::Literal::Symbol(_)
        | smelt_hir::Literal::Undefined
        | smelt_hir::Literal::None => RustExpr::atom("Default::default()"),
    }
}

impl FunctionEmitter<'_> {
    /// A field read.
    fn field_place_expr(&self, base: LocalId, field: Symbol) -> Result<RustExpr, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        if let Some(Type::Dict(key, value)) = self.mir.types.get(base_ty) {
            let key_text = self.dict_field_key_expr(*key, field)?;
            let base_text = self.local_value(base)?;
            if matches!(self.mir.types.get(*value), Some(Type::Optional(..))) {
                if self.dict_uses_smelt_record(*key) || self.dict_uses_js_key_map(*key) {
                    return Ok(base_text.postfix(format!(
                        ".get({key_text}).flatten()",
                        key_text = key_text.looked_at().delimited()
                    )));
                }
                return Ok(base_text.postfix(format!(
                    ".get({key_text}).cloned().flatten()",
                    key_text = key_text.looked_at().delimited()
                )));
            }
            if self.mir.types.get(*key).is_some_and(Type::is_text) && self.renders_erased(*value)? {
                // A property the record does not hold reads as
                // `undefined` in JavaScript, never `null`. The two are
                // distinguishable under `===`, so answering `Null` here
                // silently defeats every `value === undefined` guard the
                // source writes over a dynamic record. A DOTTED read is a
                // property read, so a miss consults the prototype entries
                // an erased class instance carries before answering
                // `undefined` (`err.getResponse` after `'getResponse' in
                // err` narrowed an erased error to a record arm). A stored
                // accessor (an object literal's `get`) is called.
                return Ok(RustExpr::chain(format!(
                    "smelt_record_property({base_text}, {key_text})",
                    base_text = base_text.looked_at().delimited(),
                    key_text = key_text.looked_at().delimited()
                )));
            }
            if self.dict_uses_smelt_record(*key) || self.dict_uses_js_key_map(*key) {
                let entry = base_text.postfix(format!(".get(&{})", key_text.tight()));
                let read = self.stored_getter_run(entry, &base_text, (*key, *value))?;
                return Ok(read.postfix(".expect(\"missing field\")"));
            }
            return Ok(base_text.postfix(format!(
                ".get({key_text}).cloned().expect(\"missing field\")",
                key_text = key_text.looked_at().delimited()
            )));
        }
        // A `.length` read on a CONCRETE collection (typed list or set)
        // projects to the backing `Vec`/`HashSet` length as an `f64`,
        // matching how list mutation helpers surface `.len() as f64`.
        // Without this arm the read falls through to the raw struct-field
        // fallback (`base.length`), which no collection type has. This
        // mirrors the erased-receiver `TsLength` arm below but stays on
        // the concrete representation instead of erasing.
        if matches!(
            self.mir.types.get(base_ty),
            Some(Type::List(_) | Type::Set(_))
        ) && smelt_stdlib::typescript_field_rule(self.symbol_source_name(field)?)
            == Some(smelt_stdlib::FieldRule::TsLength)
        {
            return Ok(RustExpr::atom(format!(
                "({}.len() as f64)",
                self.local_value(base)?.tight()
            )));
        }
        // A tuple's `.length` is its arity, fixed by its type: Rust
        // tuples have no `length` field for the raw fallback below.
        if let Some(Type::Tuple(items)) = self.mir.types.get(base_ty)
            && smelt_stdlib::typescript_field_rule(self.symbol_source_name(field)?)
                == Some(smelt_stdlib::FieldRule::TsLength)
        {
            return Ok(RustExpr::chain(format!("{}.0", items.len())));
        }
        // A value whose static type is a GENERATED union is dispatched
        // through its own enum arms: when every arm declares the
        // property at one type, the read is that type and each arm
        // projects its own struct field. Erasing first would throw away
        // a type the source already fixed, and in a crate that interns
        // no `unknown` there is no erased carrier to answer with at all.
        if smelt_stdlib::typescript_field_rule(self.symbol_source_name(field)?)
            == Some(smelt_stdlib::FieldRule::TsLength)
            && let Some(text) = self.concrete_union_length_read_expr(base)?
        {
            return Ok(text);
        }
        if let Some(text) = self.concrete_union_field_read_expr(base, field)? {
            return Ok(text);
        }
        // A `never` receiver (a callback parameter typed `T[keyof T]`
        // over `{}`) has no value of its own and is stored erased, so
        // a read through it is the erased read too. Falling through to
        // the struct-field fallback named whichever generated struct
        // happens to declare the field.
        if matches!(
            self.mir.types.get(base_ty),
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. } | Type::Never)
        ) || self.is_erased_class_type(base_ty)
        {
            let field_name = self.symbol_source_name(field)?;
            let base_text = self.local_value(base)?;
            // A concrete-union receiver stores a tagged enum, and one of a type
            // parameter this scope spells as a Rust generic is opaque: the
            // erased-object field match reads the erased copy of either.
            let receiver = Operand::Copy(Place::Local(base));
            let scrutinee = match self.lifted_param_copy(&receiver)? {
                Some(copy) => copy,
                None => self.erase_concrete_union_expr(&base_text.cloned_value(), base_ty)?,
            };
            if let Some(read) = self.erased_member_field_read_expr(&scrutinee, field_name)? {
                return Ok(read);
            }
            if let Some(read) = self.concrete_union_plain_field_read_expr(base, field)? {
                return Ok(read);
            }
            return Ok(Self::erased_own_field_read_expr(&scrutinee, field_name));
        }
        self.optional_or_host_field_place_expr(base, field, base_ty)
    }

    /// The read of property `field_name` off the erased value `scrutinee`
    /// (Rust text of a `SmeltUnknown`), as JavaScript reads it: a callable's
    /// `length` is its arity, `call`/`apply` are `Function.prototype`'s,
    /// `valueOf` exists on every value, an abort record's methods are bound
    /// to it, and anything else is the own (or array, or prototype) property.
    ///
    /// Both an erased receiver and an `undefined`-able one (whose `scrutinee`
    /// is its payload, or `undefined`) read through here, so the two cannot
    /// answer differently: the optional one once had its own `length` arm
    /// with no callable case, and a destructured `[when] = ..` element's
    /// `when.length` read `NaN` (remeda's `conditional`).
    fn erased_field_read_expr(
        &self,
        scrutinee: &RustExpr,
        field_name: &str,
    ) -> Result<RustExpr, EmitError> {
        Ok(
            match self.erased_member_field_read_expr(scrutinee, field_name)? {
                Some(read) => read.owned(),
                None => Self::erased_own_field_read_expr(scrutinee, field_name),
            },
        )
    }

    /// The erased reads of [`Self::erased_field_read_expr`] that a value's
    /// own entries do not answer (`length`, the abort methods, `call` and
    /// `apply`, `valueOf`); `None` for an own-property read.
    pub(super) fn erased_member_field_read_expr(
        &self,
        scrutinee: &RustExpr,
        field_name: &str,
    ) -> Result<Option<RustExpr>, EmitError> {
        let field_rule = smelt_stdlib::typescript_field_rule(field_name);
        if field_rule == Some(smelt_stdlib::FieldRule::TsLength) {
            // A callable's `.length` is its declared arity, which the
            // erasure boundary parks in the function-length registry
            // (an `Rc<dyn Fn>` has nowhere to carry it). Without this
            // arm an erased callable answered `null`, and es-toolkit
            // `rest(func)` — whose default split point is
            // `func.length - 1` — reshaped every call wrongly.
            return Ok(Some(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match {scrutinee} {{ SmeltUnknown::String(smelt_value) => SmeltUnknown::Number({string_len} as f64), SmeltUnknown::Array(smelt_value) => SmeltUnknown::Number(smelt_value.len() as f64), smelt_value @ SmeltUnknown::Function(_) => SmeltUnknown::Number({function_length}(smelt_value)), SmeltUnknown::Object(smelt_map) => match smelt_get_object_field(smelt_map, \"length\") {{ SmeltUnknown::Undefined | SmeltUnknown::Null if smelt_map.contains_key(\"{SMELT_CALL}\") => SmeltUnknown::Number({function_length}(&SmeltUnknown::Object(smelt_map.clone()))), smelt_value => smelt_value }}, smelt_value => smelt_get_unknown_field(smelt_value, \"length\") }}",
                function_length =
                    smelt_stdlib::runtime_symbols::function_length::READ,
                string_len = self.string_len_text("smelt_value"),
                scrutinee = scrutinee.looked_at().delimited(),
            ))).owned()));
        }
        // `AbortController`/`AbortSignal` methods are surfaced as
        // runtime-helper-bound closures that mutate the shared abort
        // record (see `smelt_abort_method`). Plain data fields
        // (`signal`, `aborted`, ...) keep the ordinary erased-object
        // read; the helper only intercepts a method read when the
        // receiver actually carries an abort marker.
        if matches!(
            field_name,
            "abort"
                | "addEventListener"
                | "removeEventListener"
                | "dispatchEvent"
                | "throwIfAborted"
        ) {
            return Ok(Some(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match {scrutinee} {{ SmeltUnknown::Object(smelt_map) => smelt_host_method(smelt_map, {field_name:?}).unwrap_or_else(|| smelt_get_object_field(smelt_map, {field_name:?})), smelt_value => smelt_get_unknown_field(smelt_value, {field_name:?}) }}",
                scrutinee = scrutinee.looked_at().delimited()
            ))).owned()));
        }
        // `Function.prototype.apply`/`call` must resolve when the
        // erased receiver is a `SmeltUnknown::Function` (not just an
        // object). The plain object field match below returns
        // `Undefined` for a function receiver, collapsing every
        // invocation to a null callback (see `partial`/`partialRight`).
        // The runtime helper binds the callable with the correct
        // this-dropping/argument-spreading semantics and falls back to
        // the ordinary field read for object receivers.
        if matches!(field_name, "apply" | "call") {
            return Ok(Some(
                RustExpr::chain(format!(
                    "smelt_function_method({scrutinee}, {field_name:?})",
                    scrutinee = scrutinee.delimited()
                ))
                .owned(),
            ));
        }
        // `Object.prototype.valueOf` exists on EVERY value, so it can
        // never resolve through the own-field read: a boxed primitive
        // (`Object(1)`, `new Number(1)`) is a marker object with no own
        // `valueOf`, and an erased primitive is not an object at all.
        // The runtime helper unwraps the wrapper and prefers a
        // user-defined own `valueOf` when the receiver has one.
        if field_name == "valueOf" {
            return Ok(Some(
                RustExpr::chain(format!(
                    "smelt_value_of_method({scrutinee})",
                    scrutinee = scrutinee.delimited()
                ))
                .owned(),
            ));
        }
        Ok(None)
    }

    /// An erased read of `field_name` answered by the value's own (or array,
    /// or prototype) property.
    fn erased_own_field_read_expr(scrutinee: &RustExpr, field_name: &str) -> RustExpr {
        // Every receiver shape through one prelude helper: an object
        // record, an erased ARRAY (whose `length`, indices and named
        // side-table properties are all readable), and the
        // `Object.prototype` sentinel. Inlining an object-only `match`
        // here answered `undefined` for `arr.x` and for
        // `Object.prototype.toString`.
        RustExpr::chain(format!(
            "smelt_get_unknown_field({scrutinee}, {field_name:?})",
            scrutinee = scrutinee.looked_at().delimited()
        ))
        .owned()
    }

    /// A field read through an optional receiver or a host class.
    fn optional_or_host_field_place_expr(
        &self,
        base: LocalId,
        field: Symbol,
        base_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(base_ty)
            && (matches!(
                self.mir.types.get(*inner),
                Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. })
            ) || self.is_erased_class_type(*inner))
        {
            let field_name = self.symbol_source_name(field)?;
            let base_text = self.local_value(base)?;
            let scrutinee = RustExpr::chain(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "{base_text}.unwrap_or(SmeltUnknown::Undefined)",
                    base_text = base_text.cloned_value().tight()
                ),
            ));
            return self.erased_field_read_expr(&scrutinee, field_name);
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(base_ty)
            && let Some(Type::Dict(key_ty, _)) = self.mir.types.get(*inner)
            && self.mir.types.get(*key_ty).is_some_and(Type::is_text)
        {
            let field_name = self.symbol_source_name(field)?;
            let base_text = self.local_value(base)?;
            return Ok(base_text.postfix(format!(
                ".as_ref().and_then(|_smelt_value| _smelt_value.get({field_name:?}))"
            )));
        }
        if let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty)
            && self.is_regexp_class_symbol(*name)?
        {
            return self.regexp_field_expr(&self.local_value(base)?, field);
        }
        if self.is_url_search_params_class_type(base_ty)? {
            return self.url_search_params_field_expr(&self.local_value(base)?, field);
        }
        if let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty)
            && let Some(kind) = self.match_class_kind(*name)?
        {
            return self.match_field_expr(&self.local_value(base)?, kind, field);
        }
        // A REFERENCE class reached through an optional receiver keeps
        // its handle: its fields live behind `Rc<RefCell<Inner>>`, so
        // the read is `.0.borrow().field`, never a field of the handle
        // itself. Checked before the structural-record arm below because
        // a reference class is still record-shaped structurally — that
        // arm emitted `_smelt_value.field` and the generated crate did
        // not compile (E0609).
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(base_ty)
            && self.is_reference_class_type(*inner)
            && self.class_has_named_field(*inner, field)
            && let Some(field_ty) = self.structural_record_fields(*inner).and_then(|fields| {
                fields
                    .iter()
                    .find(|candidate| candidate.name == field)
                    .map(|candidate| candidate.ty)
            })
        {
            let base_text = self.local_value(base)?;
            let place = self.reference_field_read_place_at("_smelt_value", base, *inner, field)?;
            // An accessor field runs its getter (`crate::accessor_prelude`).
            let stored_read = if self.reads_accessor(*inner, field) {
                crate::accessor_prelude::read_shared_expr(&RustExpr::path(place))
                    .tight()
                    .to_string()
            } else {
                format!("{place}.clone()")
            };
            // Stored at the type of the base that declares it, as in `place_expr`.
            let read = match self.redeclared_field_storage(*inner, field) {
                Some(stored) => self
                    .rendered_at_type(
                        &RustExpr::path(stored_read),
                        stored,
                        field_ty,
                        &self.render_scope(),
                    )?
                    .into_string(),
                None => stored_read,
            };
            return if matches!(self.mir.types.get(field_ty), Some(Type::Optional(..))) {
                Ok(base_text.postfix(format!(".as_ref().and_then(|_smelt_value| {read})")))
            } else {
                Ok(base_text.postfix(format!(".as_ref().map(|_smelt_value| {read})")))
            };
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(base_ty)
            && let Some(fields) = self.structural_record_fields(*inner)
            && let Some(field_ty) = fields
                .iter()
                .find(|candidate| candidate.name == field)
                .map(|candidate| candidate.ty)
        {
            let base_text = self.local_value(base)?;
            let field_name = self.context.names().field_text(self.mir, field);
            let read = if self.reads_accessor(*inner, field) {
                crate::accessor_prelude::read_expr(&RustExpr::path(format!(
                    "_smelt_value.{field_name}"
                )))
            } else if crate::presence_storage::is_presence_field_of_type(self.mir, *inner, field) {
                crate::presence_storage::read_place(&RustExpr::path(format!(
                    "_smelt_value.{field_name}"
                )))
                .cloned_value()
            } else {
                RustExpr::path(format!("_smelt_value.{field_name}")).cloned_value()
            };
            return if matches!(self.mir.types.get(field_ty), Some(Type::Optional(..))) {
                Ok(base_text.postfix(format!(
                    ".as_ref().and_then(|_smelt_value| {read})",
                    read = read.delimited()
                )))
            } else {
                Ok(base_text.postfix(format!(
                    ".as_ref().map(|_smelt_value| {read})",
                    read = read.delimited()
                )))
            };
        }
        self.named_field_place_expr(base, field, base_ty)
    }

    /// A field read by name, on function values, strings and classes.
    fn named_field_place_expr(
        &self,
        base: LocalId,
        field: Symbol,
        base_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // A JavaScript function is an object: a property read on one
        // answers its own-property bag, where `prototype` is
        // materialised on first read and where a source-written member
        // (`wrapper.placeholder`, `partialed.prototype`) lands. The
        // receiver is erased first so the read shares the one bag every
        // representation of that function reads through, and so
        // `prototype.constructor` can be the function itself.
        //
        // `Function.prototype`'s own members keep their existing
        // answers: `apply`/`call`/`bind` are resolved by the
        // callable-interface and erased-receiver paths, and `length` /
        // `name` by the arity registry, so routing them here would
        // change which helper answers them.
        if matches!(self.mir.types.get(base_ty), Some(Type::Function(_))) {
            let field_name = self.symbol_source_name(field)?;
            if matches!(field_name, "apply" | "call" | "bind" | "length" | "name") {
                return Ok(self.null_value()?);
            }
            let base_text = self.local_value(base)?;
            let erased = self.erase_rendered(&base_text.cloned_value(), base_ty)?;
            return Ok(RustExpr::chain(format!(
                "smelt_get_unknown_field({erased}, {field_name:?})",
                erased = erased.looked_at().delimited()
            )));
        }
        // `value.constructor` is the class that built the value, which a
        // static type does not fix (a `Blob` may be a `File`), and no struct
        // stores: the value's erased view carries it (a program class's
        // class value, a host class's constructor), as it does for a value
        // erased from the start. Answering `null` made a typed
        // `cloned.constructor === Blob` false.
        if smelt_stdlib::typescript_field_rule(self.symbol_source_name(field)?)
            == Some(smelt_stdlib::FieldRule::TsConstructor)
        {
            let base_text = self.local_value(base)?;
            let erased = self.erase_rendered(&base_text.cloned_value(), base_ty)?;
            return Ok(RustExpr::chain(format!(
                "smelt_get_unknown_field({erased}, \"constructor\")",
                erased = erased.looked_at().delimited()
            )));
        }
        // `.apply` / `.call` / `.bind` on a callable-interface value are
        // Function.prototype methods on the *underlying callable*, not
        // named struct fields. The interface struct has no such field
        // (reading `receiver.apply` is an `E0609`), so read the synthetic
        // `__smelt_call` storage slot and erase that callable to a
        // `SmeltUnknown::Function`. The erased-call coercion the caller
        // wraps this read in extracts and invokes it; `.bind` routes the
        // same way and yields a closure over the erased callable. Erasing
        // only the `__smelt_call` field (rather than the whole struct)
        // keeps the callable live — a whole-struct `into_smelt_unknown`
        // erases every function field to `Null`.
        if matches!(self.symbol_source_name(field)?, "apply" | "call" | "bind")
            && let Some(call_ty) = self.callable_interface_call_field_ty(base_ty)
        {
            let call_field = self.callable_slot(&self.local_value(base)?, base_ty);
            return self.erase_rendered(&call_field, call_ty);
        }
        if let Some(property) = self.host_data_property(base_ty, field)? {
            return Ok(field_access::host_data_property_read(
                &self.local_value(base)?,
                &property,
            ));
        }
        if matches!(
            self.mir.types.get(base_ty),
            Some(Type::String | Type::PyStr)
        ) {
            return self.string_field_expr(&self.local_value(base)?, field);
        }
        if let Some(getter) = self.descriptor_getter_expr(base, field)? {
            return Ok(getter);
        }
        if self.storage_field_is_function(base_ty, field) {
            // A function-typed field of a REFERENCE class lives inside
            // the shared cell like every other declared field, so it is
            // read through `.0.borrow()`. Without this the arm below
            // named a field the handle newtype does not have (E0609);
            // it is reached before the general reference-class field arm
            // further down, so the projection has to be repeated here.
            let read = if self.is_reference_class_type(base_ty)
                && self.class_has_named_field(base_ty, field)
            {
                self.reference_field_read_expr_at(&self.local_value(base)?, base, base_ty, field)?
            } else {
                self.local_value(base)?.postfix(format!(
                    ".{}",
                    self.context.names().field_text(self.mir, field)
                ))
            };
            // An accessor field answers the function its getter returns.
            if self.reads_accessor(base_ty, field) {
                return Ok(if self.is_reference_class_type(base_ty) {
                    crate::accessor_prelude::read_shared_expr(&read)
                } else {
                    crate::accessor_prelude::read_expr(&read)
                });
            }
            return Ok(read.cloned_value());
        }
        if matches!(self.mir.types.get(base_ty), Some(Type::Class { .. }))
            && let Some(method_text) =
                self.class_method_reference_expr(&self.local_value(base)?, base_ty, field)?
        {
            return Ok(method_text);
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(base_ty)
            && matches!(self.mir.types.get(*inner), Some(Type::Function(_)))
        {
            return Ok(self.null_value()?);
        }
        // A dotted read of an UNDECLARED member on an index-signature
        // class (`bag.name` where `name` is not a struct field) is a
        // keyed lookup into the runtime store. Declared
        // fields keep their concrete struct access via the fallback
        // below; only names with no matching field route to the store.
        if let Some((key_ty, value_ty)) = self.class_index_store_types(base_ty)
            && !self.class_has_named_field(base_ty, field)
        {
            let base_text = self.local_value(base)?;
            let key = self.dict_field_key_expr(key_ty, field)?;
            let store_text = base_text.postfix(format!(".{}", smelt_hir::CLASS_INDEX_STORE_FIELD));
            let default_value = self.default_value(value_ty)?;
            let string_key_ty = self.type_id(Type::String)?;
            let getter = if self.dict_uses_smelt_record(string_key_ty)
                || self.dict_uses_js_key_map(string_key_ty)
            {
                store_text.postfix(format!(".get({key})", key = key.looked_at().delimited()))
            } else {
                store_text.postfix(format!(
                    ".get({key}).cloned()",
                    key = key.looked_at().delimited()
                ))
            };
            return Ok(getter.postfix(format!(
                ".unwrap_or({default_value})",
                default_value = default_value.delimited()
            )));
        }
        // A dotted read of a member a CALLABLE-OBJECT record does not
        // declare. JavaScript lets a function own arbitrary properties,
        // and TypeScript accepts such a read wherever the receiver's
        // static shape is widened (or the author suppressed the check —
        // es-toolkit's `flow` spec reads `curried.placeholder` off a
        // `CurriedFunction1`). The struct has no such Rust field, so the
        // plain fallback below emitted `receiver.placeholder`, an E0609
        // in the generated crate. The value's own properties live in the
        // erased callable's property bag, so read the source-spelled key
        // from there and answer `undefined` when it carries none —
        // exactly what JavaScript answers for an absent property.
        if !self.class_has_named_field(base_ty, field)
            && self.callable_interface_call_field_ty(base_ty).is_some()
        {
            let base_text = self.local_value(base)?;
            let key = self.symbol_source_name(field)?;
            let slot = if self.is_reference_class_type(base_ty) {
                self.callable_slot(&base_text, base_ty)
            } else {
                base_text.postfix(format!(".{SMELT_CALL}"))
            };
            return Ok(slot.postfix(format!(".smelt_property({key:?})")));
        }
        // A declared field of a reference class lives inside the shared
        // cell. Read it through a narrow `borrow()` and clone the value
        // out so the borrow guard is a short-lived temporary that ends
        // with the statement — never held across a re-entrant call.
        if self.is_reference_class_type(base_ty) && self.class_has_named_field(base_ty, field) {
            let read =
                self.reference_field_read_expr_at(&self.local_value(base)?, base, base_ty, field)?;
            // An accessor field runs its getter (`crate::accessor_prelude`).
            if self.reads_accessor(base_ty, field) {
                return Ok(crate::accessor_prelude::read_shared_expr(&read));
            }
            return Ok(read.cloned_value());
        }
        if crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, field) {
            let receiver = self.local_value(base)?;
            return Ok(crate::presence_storage::read_place(&receiver.postfix(
                format!(".{}", self.context.names().field_text(self.mir, field)),
            )));
        }
        let field_text = {
            let receiver = self.local_value(base)?;
            receiver.postfix(format!(
                ".{}",
                self.context.names().field_text(self.mir, field)
            ))
        };
        // An accessor field runs its getter on every read; see
        // `crate::accessor_prelude`.
        if self.reads_accessor(base_ty, field) {
            return Ok(crate::accessor_prelude::read_expr(&field_text));
        }
        Ok(field_text)
    }

    /// An index read.
    fn index_place_expr(
        &self,
        base: LocalId,
        index: &Operand,
        negative: NegativeIndex,
        bounds: &smelt_mir::IndexBounds,
    ) -> Result<RustExpr, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        if let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty)
            && self.is_match_class_symbol(*name)?
        {
            return self.match_index_expr(&self.local_value(base)?, index);
        }
        // An indexed read on a typed-array view decodes ONE element at
        // the view's own width and signedness. A negative or fractional
        // index is a named property in JavaScript, not an element, and
        // `get` answers `None` for it — the same "no such element"
        // answer an out-of-range read gets.
        if let Some(text) = self.typed_array_index_read_expr(base_ty, base, index)? {
            return Ok(text);
        }
        // A generated union of tuples/lists reads each arm at its own
        // type instead of erasing (see `concrete_union_index_reads`).
        if let Some(text) = self.concrete_union_index_read_expr(base, index, negative)? {
            return Ok(text);
        }
        // A `keyof` read of a declared record dispatches on the key over its
        // fields (`class_keyed_read`).
        if let Some(read) = self.class_keyed_read(base_ty, index)? {
            return self.class_keyed_read_expr(&read, base, index);
        }
        match self.mir.types.get(base_ty) {
            Some(Type::List(item_ty)) => {
                // A list index READ only ever calls `.get(..).cloned()`
                // and `.len()` — both take `&self`, so the receiver must
                // borrow the backing `Vec` immutably. Using the mutable
                // form here (`borrow_mut()`) is not just unnecessary: when
                // `base` is a shared closure capture (`Rc<RefCell<Vec<_>>>`)
                // the `.len()` inside the normalized-index argument expands
                // to a SECOND `borrow_mut()` of the same cell, so the single
                // `arr.get({ ... arr.len() ... })` expression holds two
                // simultaneous mutable borrows and panics at runtime with
                // "already borrowed". Two simultaneous shared `borrow()`s
                // are allowed, matching the sibling string/optional-list
                // read arms below. The same argument is why the list's own
                // shared buffer is read through `list_read_expr`: the
                // `.len()` in the index argument takes a second borrow of
                // that cell while this one is live.
                let base_text = self.local_value(base)?;
                let index_text =
                    self.normalized_read_index_expr(&base_text.postfix(".len()"), index, negative)?;
                let missing = self.missing_element(bounds, *item_ty)?;
                // One element of a Python list that holds a value of another
                // type is read alone: `borrow()` asks for all of them.
                if self.context.demand().has(Need::PyWide) && !base_text.is_plain_vec() {
                    if let Some(at) = crate::missing_elements::whole_local(index)
                        && self.flow.is_walked_item(base, at)
                    {
                        return Ok(RustExpr::path("smelt_item"));
                    }
                    return Ok(base_text.postfix(format!(
                        ".get_index({}).unwrap_or_else(|| {})",
                        index_text.delimited(),
                        missing.delimited()
                    )));
                }
                let read_expr = list_read_expr(&base_text);
                // `unwrap_or` takes its argument BY VALUE, so the
                // out-of-range value is constructed on every read and then
                // dropped unused on the overwhelmingly common in-range one.
                // A JavaScript index read is in range almost always, and in
                // a loop this is per element: `sumBy` built and dropped a
                // `Default::default()` ten thousand times per call to
                // answer a question that never came up. `unwrap_or_else`
                // costs nothing when the element is present.
                // `element_missing_value` is a pure value expression,
                // so moving it into a closure cannot change what it means.
                Ok(read_expr
                    .postfix(format!(
                        ".get({index_text}).cloned().unwrap_or_else(|| {missing})",
                        index_text = index_text.delimited(),
                        missing = missing.delimited()
                    ))
                    .owned())
            }
            Some(Type::Optional(inner_ty, _))
                if matches!(self.mir.types.get(*inner_ty), Some(Type::List(_))) =>
            {
                let Some(Type::List(item_ty)) = self.mir.types.get(*inner_ty) else {
                    return Ok(self.null_value()?);
                };
                let base_text = self.local_value(base)?;
                let index_text = self.normalized_read_index_expr(
                    &base_text.postfix(".as_ref().map_or(0, SmeltList::len)"),
                    index,
                    negative,
                )?;
                let flatten = if matches!(self.mir.types.get(*item_ty), Some(Type::Optional(..))) {
                    ".flatten()"
                } else {
                    ""
                };
                Ok(base_text.postfix(format!(
                    ".as_ref().and_then(|smelt_values| smelt_values.borrow().get({index_text}).cloned(){flatten})", index_text = index_text.delimited()
                )))
            }
            Some(Type::Dict(key_ty, value_ty)) => {
                let base_text = self.local_value(base)?;
                self.dict_index_read_expr(&base_text, *key_ty, *value_ty, index)
            }
            Some(Type::String | Type::PyStr) => {
                let base_text = self.local_value(base)?;
                let index_text = self.normalized_read_index_expr(
                    &self.string_len_expr(&base_text),
                    index,
                    negative,
                )?;
                // A string index read is TOTAL, like the list read
                // above: `''[0]` is `undefined`, never a throw, so an
                // out-of-range index answers the element type's missing
                // value (`""`) instead of panicking. A caller that must
                // see the miss (`s[i] === undefined`, `s[i] ?? f`, an
                // optional slot) reads through
                // `optional_element_read_expr` instead.
                let char_at = self
                    .string_char_at_text(&base_text.parenthesized_if_needed(), index_text.as_str());
                Ok(RustExpr::postfix_on(
                    &RustExpr::chain(char_at.clone()),
                    format!("{char_at}.unwrap_or_default()"),
                ))
            }
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_)) => {
                // A concrete generated union is not a `SmeltUnknown`, so
                // the runtime-narrowing `match` below cannot scrutinise
                // it directly: it goes through the union's
                // `IntoSmeltUnknown` boundary adapter first, exactly as
                // the INDEX operand of the same read already does.
                // Without it the arms read `expected SmeltUnion127,
                // found SmeltUnknown` (6 of the router slice's errors).
                let base_text =
                    self.erase_concrete_union_expr(&self.local_value(base)?, base_ty)?;
                self.unknown_index_expr(&base_text, index)
            }
            // A narrowed optional union or `unknown` holds the value
            // the narrowing proved, whichever arm that is.
            Some(Type::Optional(..)) if self.is_optional_of_dynamic_shape(base_ty) => {
                let erased = self.erase_rendered(&self.local_value(base)?, base_ty)?;
                self.unknown_index_expr(&erased, index)
            }
            // A run-time index into a tuple whose items share one type
            // (`for (const r of await Promise.allSettled([a, b]))`) reads the
            // array of those items, as JavaScript does; a miss is the element's
            // missing value, as a list read's is.
            Some(Type::Tuple(items))
                if !matches!(index, Operand::Const(Constant::Int(_)))
                    && homogeneous_tuple_item(items).is_some() =>
            {
                let item_ty = homogeneous_tuple_item(items)
                    .ok_or_else(|| EmitError::new("tuple items share no type"))?;
                let tuple = self.local_value(base)?;
                let elements = (0..items.len())
                    .map(|position| {
                        RustExpr::tuple_field(&tuple, position)
                            .cloned_value()
                            .into_string()
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let index_text = self.normalized_read_index_expr(
                    &RustExpr::atom(items.len().to_string()),
                    index,
                    negative,
                )?;
                let missing = self.element_missing_value(item_ty)?;
                Ok(RustExpr::atom(format!(
                    "[{elements}].get({index_text}).cloned().unwrap_or_else(|| {missing})",
                    index_text = index_text.delimited(),
                    missing = missing.delimited()
                ))
                .owned())
            }
            Some(Type::Tuple(items)) => {
                let tuple_index = self.tuple_index(index, items.len())?;
                Ok(RustExpr::tuple_field(&self.local_value(base)?, tuple_index))
            }
            // A class with an index signature backs keyed reads with a
            // real store field. A non-optional keyed read
            // (declared value type has no `undefined`) reads the store by
            // key, defaulting a missing key to the value type's default.
            Some(Type::Class { .. }) if self.class_index_store_types(base_ty).is_some() => {
                let (key_ty, value_ty) = self
                    .class_index_store_types(base_ty)
                    .ok_or_else(|| EmitError::new("class index store types missing"))?;
                let base_text = self.local_value(base)?;
                let store_text =
                    base_text.postfix(format!(".{}", smelt_hir::CLASS_INDEX_STORE_FIELD));
                let result_ty = match self.mir.types.get(value_ty) {
                    Some(Type::Optional(inner, _)) => *inner,
                    _ => value_ty,
                };
                let optional_read = self.dict_index_optional_read_expr(
                    &store_text,
                    (key_ty, value_ty),
                    index,
                    result_ty,
                )?;
                // An optional store value has already been flattened by
                // the read, so the result IS the value type — a missing
                // key and a stored `undefined` are the same `None`. Its
                // default is that `None`, so defaulting again would try
                // to `unwrap_or` an `Option<inner>` with an `Option`.
                if matches!(self.mir.types.get(value_ty), Some(Type::Optional(..))) {
                    return Ok(optional_read);
                }
                let default_value = self.default_value(value_ty)?;
                Ok(optional_read.postfix(format!(
                    ".unwrap_or({default_value})",
                    default_value = default_value.delimited()
                )))
            }
            // A class receiver read with a RUN-TIME key. The key can
            // name any declared member (a field, a method, a host
            // body reader), so it is looked up on the value's erased
            // view, which carries the fields and prototype members of
            // a program class and resolves a host class's modeled
            // members (`smelt_host_method`). Answering `undefined`
            // unconditionally made `raw[key]()` (Hono's request body
            // cache) call nothing.
            Some(Type::Class { .. })
                if self
                    .mir
                    .types
                    .get(self.operand_ty(index)?)
                    .is_some_and(Type::is_text)
                    && self.context.demand().has(Need::Unknown) =>
            {
                let base_text = self.erase(&Operand::Copy(Place::Local(base)))?;
                let index_ty = self.operand_ty(index)?;
                let key_text =
                    self.property_key_to_string_expr(&self.operand_expr(index)?, index_ty)?;
                Ok(RustExpr::chain(format!(
                    "smelt_get_unknown_field({base_text}, {key_text})",
                    base_text = base_text.looked_at().delimited(),
                    key_text = key_text.looked_at().delimited()
                )))
            }
            // No modelled keyed storage on this receiver, so the key
            // is not a property of it: JavaScript answers `undefined`
            // for a missing property, which is a DIFFERENT value from
            // `null` under `===` (see `absent_value`).
            _ => Ok(self.absent_value()?),
        }
    }
}

/// The one type every item of a tuple has, or `None` for an empty tuple or one
/// whose items differ: only then is a run-time index into it an element read.
pub(super) fn homogeneous_tuple_item(items: &[TypeId]) -> Option<TypeId> {
    let (first, rest) = items.split_first()?;
    rest.iter().all(|item| item == first).then_some(*first)
}
