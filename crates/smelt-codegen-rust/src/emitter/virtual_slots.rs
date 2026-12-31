//! Virtual method slots: the storage fields that carry a class method through a
//! record, and the closures that dispatch them on a receiver.

use std::borrow::Cow;

use super::*;
use crate::rust::RustExpr;
use crate::structural_views::cases::Method;

impl FunctionEmitter<'_> {
    /// Attach a callable object's dropped own properties to its erased slot.
    ///
    /// `call_field_text` is the adapted `__smelt_call` value for a narrowing
    /// record conversion. Every data field the SOURCE record declares that the
    /// TARGET does not is a JavaScript property of the underlying function
    /// value, so it is erased and merged into the erased callable's property
    /// bag; a later undeclared-member read (`place_expr`) finds it there. When
    /// the source drops nothing, the value is returned unchanged so ordinary
    /// conversions emit exactly what they did before.
    pub(super) fn callable_object_carried_properties_expr(
        &self,
        call_field_text: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let (Some(source_fields), Some(target_fields)) = (
            self.structural_record_fields(source),
            self.structural_record_fields(target),
        ) else {
            return Ok(call_field_text.to_owned());
        };
        let dropped = source_fields.into_iter().filter(|source_field| {
            !target_fields.iter().any(|target_field| {
                self.symbol_source_name(target_field.name).ok()
                    == self.symbol_source_name(source_field.name).ok()
            })
        });
        self.function_with_properties(call_field_text, source, dropped)
    }

    /// The erased function `value` of a callable object of type `source`, where
    /// only a function is asked for: the object is that function, so its own
    /// members go with it (`toSingle(lazy)` given as an `(...args: any) =>
    /// unknown` still has its `single`).
    pub(super) fn function_of_callable_object(
        &self,
        object: &RustExpr,
        source: TypeId,
        value: &dyn Fn(&RustExpr) -> Result<RustExpr, EmitError>,
    ) -> Result<RustExpr, EmitError> {
        let fields = self.structural_record_fields(source).unwrap_or_default();
        if fields.len() < 2 {
            return value(object);
        }
        let held = RustExpr::path("smelt_struct_value");
        let function = value(&held)?;
        let carried = self.function_with_properties(&function, source, fields.into_iter())?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_struct_value = {}; {} }}",
            object.cloned_value().tight(),
            carried.delimited()
        )))
    }

    /// `function` with `fields` of the callable object `smelt_struct_value`, of
    /// type `source`, as its own properties.
    fn function_with_properties(
        &self,
        function: &RustExpr,
        source: TypeId,
        fields: impl Iterator<Item = MirField>,
    ) -> Result<RustExpr, EmitError> {
        let mut entries = Vec::new();
        for field in fields {
            let name = self.symbol_source_name(field.name)?;
            if name == SMELT_CALL {
                continue;
            }
            let value = self.erase_rendered(
                &self.copied_value(&RustExpr::path("smelt_struct_value"), source, &field)?,
                field.ty,
            )?;
            entries.push(format!(
                "({name:?}.to_owned(), {value})",
                value = value.delimited()
            ));
        }
        if entries.is_empty() {
            return Ok(function.to_owned());
        }
        Ok(RustExpr::atom(format!(
            "({function}).smelt_with_properties(vec![{}])",
            entries.join(", "),
            function = function.delimited()
        )))
    }

    /// Returns true when `field` is a callable slot that represents a class method.
    ///
    /// Abstract/base classes store virtual method members as function fields so
    /// structurally adapted subclass values can keep overriding behavior after
    /// they are viewed through the base class type.
    pub(super) fn is_virtual_method_storage_field(&self, ty: TypeId, field: Symbol) -> bool {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return false;
        };
        // A slot a class inherits is still a slot: `class L extends B {}`
        // stores `B`'s `check` slot in its flattened layout.
        let mut current = Some(*name);
        let mut seen = HashSet::new();
        while let Some(class_name) = current
            && seen.insert(class_name)
        {
            let Some(class) = crate::classes::find_class(self.mir, class_name) else {
                return false;
            };
            let declares = class
                .abstract_methods
                .iter()
                .any(|method| method.name == field)
                || class.methods.iter().any(|method_id| {
                    self.function_by_id(*method_id).is_some_and(|function| {
                        matches!(
                            function.origin,
                            HirOrigin::ClassMethod { method, .. } if method == field
                        )
                    })
                });
            if declares {
                return true;
            }
            current = class.base;
        }
        false
    }

    /// Instantiate a type declared on `source_function` at the receiver
    /// `source`: first through the inheritance chain, then at `source`'s own
    /// class arguments.
    ///
    /// A method `source` inherits (`WordParser extends Parser<string>`
    /// answering `Parser`'s `validate(value: V)`) is spelled in its DECLARING
    /// class's scope, so its `V` names a parameter `source` does not have. The
    /// copy emitted into `source`'s `impl` takes `String` there
    /// (`classes::inherited_type_substitution`, the same map the copy and the
    /// inherited field layout use). Adapting a slot argument to the bare `V`
    /// rendered no conversion (`expected JsString, found SmeltUnknown`).
    pub(super) fn source_method_substituted_ty(
        &self,
        source: TypeId,
        source_function: &MirFunction,
        declared: TypeId,
    ) -> TypeId {
        let inherited = match (&source_function.origin, self.class_for_type(source)) {
            (
                HirOrigin::ClassMethod {
                    class: declaring, ..
                },
                Some(receiver),
            ) if *declaring != receiver.name => {
                let substitution = crate::classes::inherited_type_substitution(
                    self.mir,
                    receiver.name,
                    *declaring,
                );
                crate::generic_bindings::substitute_existing_type(self.mir, declared, &substitution)
            }
            _ => declared,
        };
        self.source_class_substituted_ty(source, inherited)
    }

    /// What the method `source_function` answers when it is called on `source`:
    /// its declared return there, or `source` itself for the inherited copy of a
    /// method that answers its receiver.
    pub(super) fn source_method_return_ty(
        &self,
        source: TypeId,
        source_function: &MirFunction,
    ) -> TypeId {
        let own_copy = self.class_for_type(source).is_some_and(|class| {
            crate::classes::inherited_copy_answers_its_class(self.mir, source_function, class.name)
        });
        if own_copy {
            source
        } else {
            self.source_method_substituted_ty(source, source_function, source_function.return_ty)
        }
    }

    /// Instantiate a type declared inside `source`'s class at `source`'s own
    /// class arguments.
    ///
    /// A method bound into a record slot is called on a receiver of type
    /// `source` (`ListRouter<string>`), so its declared `handler: T` really
    /// takes a `String` there. Adapting a slot argument to the bare declared `T`
    /// instead rendered it as the erased carrier (`expected String, found
    /// SmeltUnknown`). An argument that is a type parameter in scope is that
    /// parameter: inside `impl<K> Defaults<K>` the method of a `Registry<K>`
    /// takes a `K`. A non-class source keeps the declared type.
    fn source_class_substituted_ty(&self, source: TypeId, declared: TypeId) -> TypeId {
        let Some(class) = self.class_for_type(source) else {
            return declared;
        };
        let names = class
            .type_params
            .iter()
            .map(|param| param.name)
            .collect::<Vec<_>>();
        if names.is_empty() {
            return declared;
        }
        let bindings = crate::generic_bindings::bind_record_instantiation(self.mir, &names, source);
        crate::generic_bindings::substituted_type_id(self.mir, declared, &bindings)
            .unwrap_or(declared)
    }

    /// Returns whether an interface record's callable slot is filled by one of
    /// the SOURCE class's methods.
    ///
    /// `interface Router { add(m: string): void }` is emitted as a record whose
    /// `add` is a function-typed field, while `class ListRouter implements
    /// Router` carries `add` as a method, not a field. Structural assignability
    /// (`const r: Router = new ListRouter()`) is about members, so the slot is
    /// filled by binding the source's method to the source value — the same
    /// bound closure [`Self::virtual_method_storage_field_expr`] already emits
    /// for a base-class slot. Without this the field pairing found no source for
    /// `add` and the adapter declined (`expected Router, found ListRouter`).
    pub(super) fn is_interface_method_slot_bound_by_source(
        &self,
        source: TypeId,
        target: TypeId,
        field: Symbol,
    ) -> bool {
        if !self.is_interface_record_type(target) {
            return false;
        }
        let slot_is_callable = self
            .structural_record_fields(target)
            .and_then(|fields| fields.into_iter().find(|candidate| candidate.name == field))
            .is_some_and(|slot| self.optional_callable(slot.ty).1.is_some());
        slot_is_callable
            && self
                .class_for_type(source)
                .and_then(|class| self.find_class_method_function(class.name, field))
                .is_some()
    }

    /// Emits a bound closure for a virtual method storage field when possible.
    ///
    /// The closure captures the concrete source value and dispatches to the
    /// source class implementation. This preserves JavaScript/TypeScript
    /// overridable method behavior for base-typed structural storage such as
    /// `Record<string, Parser<any>>`.
    pub(super) fn virtual_method_storage_field_expr(
        &self,
        source: TypeId,
        target: TypeId,
        method: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let bound =
            self.virtual_method_slot_closure(source, target, method, &SlotReceiver::SourceValue)?;
        let optional = self
            .structural_record_fields(target)
            .and_then(|fields| fields.into_iter().find(|field| field.name == method))
            .is_some_and(|slot| self.optional_callable(slot.ty).0);
        Ok(bound.map(|closure| {
            if optional {
                RustExpr::atom(format!("Some({})", closure.delimited()))
            } else {
                closure
            }
        }))
    }

    /// Whether the slot type `ty` is optional, and the function it then holds, if
    /// it is one: a class's method is the `reset` of an interface with `reset?():
    /// void`.
    pub(super) fn optional_callable(&self, ty: TypeId) -> (bool, Option<&smelt_hir::FunctionType>) {
        let (held, optional) = match self.mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => (*inner, true),
            _ => (ty, false),
        };
        let function = match self.mir.types.get(held) {
            Some(Type::Function(function)) => Some(function),
            _ => None,
        };
        (optional, function)
    }

    /// Bind every virtual method slot of a freshly allocated instance to the
    /// instance's own method.
    ///
    /// `instance` names the new handle (a reference class; see
    /// `classify::collect_virtual_slot_triggers`). Each slot gets a closure
    /// over a `Weak` handle on the instance's cell that calls `Self`'s method,
    /// which is the most-derived one: an inherited method is emitted into
    /// `Self`'s `impl`. JavaScript resolves `this.g()` on the prototype from
    /// the first statement of the constructor on, so the binding happens right
    /// after allocation. `Weak` keeps the instance from owning itself through
    /// its own slots. A slot whose method is abstract on this class is left at
    /// its default (the class cannot be instantiated). Answers `None` when the
    /// class has no slot to bind.
    pub(super) fn bind_own_virtual_slots_expr(
        &self,
        class: &MirClass,
        instance_ty: TypeId,
        instance: &str,
    ) -> Result<Option<RustExpr>, EmitError> {
        let mut bindings = Vec::new();
        for slot in crate::classes::own_virtual_slot_names(self.mir, class) {
            if self.find_class_method_function(class.name, slot).is_none() {
                continue;
            }
            let receiver = SlotReceiver::WeakSelf {
                handle: instance.to_owned(),
            };
            if let Some(closure) = self.own_virtual_slot(instance_ty, slot, &receiver)? {
                let name = self.context.names().field_text(self.mir, slot);
                bindings.push(format!(
                    "{instance}.0.borrow_mut().{name} = {closure};",
                    closure = closure.delimited()
                ));
            }
        }
        if bindings.is_empty() {
            return Ok(None);
        }
        Ok(Some(RustExpr::from(bindings.join(" "))))
    }

    /// The method slot `slot` of an instance of type `instance_ty`, in its class's `impl`:
    /// the class's own method on `receiver`, as the slot is stored.
    fn own_virtual_slot(
        &self,
        instance_ty: TypeId,
        slot: Symbol,
        receiver: &SlotReceiver,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(substituted_closure) =
            self.virtual_method_slot_closure(instance_ty, instance_ty, slot, receiver)?
        else {
            return Ok(None);
        };
        // A slot a nested base level stores keeps that level's declared ABI
        // (`record_slot_abi`); the closure is spelled at the substituted type.
        let field = self
            .structural_record_fields(instance_ty)
            .and_then(|fields| fields.into_iter().find(|field| field.name == slot));
        let bound = match field {
            // Bound at the type the slot is stored at.
            Some(_) if self.redeclared_field_storage(instance_ty, slot).is_some() => {
                substituted_closure
            }
            Some(stored) => self
                .record_slot_abi_adapter(&substituted_closure, instance_ty, &stored)?
                .unwrap_or(substituted_closure),
            None => substituted_closure,
        };
        Ok(Some(match receiver {
            SlotReceiver::WeakSelf { .. } => self.known_as_method(bound, instance_ty, slot)?,
            SlotReceiver::SourceValue | SlotReceiver::View => bound,
        }))
    }

    /// `bound`, what the slot of the method `slot` holds in a new instance, known as that
    /// method where the program may put another function there: a view asks
    /// ([`ViewedMethod::Asked`]).
    fn known_as_method(
        &self,
        bound: RustExpr,
        instance_ty: TypeId,
        slot: Symbol,
    ) -> Result<RustExpr, EmitError> {
        let method = self
            .class_for_type(instance_ty)
            .filter(|_| self.context.strays().replaces_method(slot))
            .and_then(|class| self.find_class_method_function(class.name, slot));
        let identity = match method {
            // One with rest parameters may be stored erased, which has no such name.
            Some(own) if own.rest.is_none() => {
                crate::class_proto::method_identity_expr(self.mir, own)?
            }
            Some(_) | None => None,
        };
        Ok(match identity {
            Some(own) => RustExpr::atom(format!(
                "{{ let smelt_slot_method = {}; smelt_link_function_identity_key(&smelt_slot_method, {}); smelt_slot_method }}",
                bound.delimited(),
                own.delimited()
            )),
            None => bound,
        })
    }

    /// What a view of `class` answers for the method slot `slot`, in the class's `impl`:
    /// the method on the view, where it runs on one ([`Self::runs_on_views`]) and the
    /// slot holds the method. The slot of the object would convert the arguments to
    /// the object's own types.
    pub(crate) fn viewed_slot(
        &self,
        class: &MirClass,
        slot: Symbol,
    ) -> Result<Option<ViewedMethod>, EmitError> {
        let is_replaced = self.context.strays().replaces_method(slot);
        let (Some(function), Some(own)) = (
            self.find_class_method_function(class.name, slot)
                .filter(|method| {
                    self.runs_on_views(class.name, method)
                        && !(is_replaced && method.rest.is_some())
                }),
            crate::classes::class_self_type(self.mir, class.name),
        ) else {
            return Ok(None);
        };
        let Some(method) = self.own_virtual_slot(own, slot, &SlotReceiver::View)? else {
            return Ok(None);
        };
        if !is_replaced {
            return Ok(Some(ViewedMethod::Held(method)));
        }
        Ok(
            crate::class_proto::method_identity_expr(self.mir, function)?
                .map(|identity| ViewedMethod::Asked { method, identity }),
        )
    }

    /// How the parameters of a slot closure are spelled in `scope`. The
    /// struct the slot belongs to is written at the type parameters in scope
    /// (`Tree<T>` inside `impl<T> Tree<T>`), so a slot that takes one of them
    /// takes it as declared; every other parameter erases, as the field does.
    fn slot_parameter_substitution<'scope>(
        &self,
        slot: &smelt_hir::FunctionType,
        scope: &'scope RenderScope,
    ) -> TypeSubstitution<'scope> {
        let spelled = slot.params.iter().any(|param| {
            crate::generic_bindings::visit_type_params(self.mir, *param, &mut |name| {
                scope.spells(name)
            })
        });
        if spelled {
            scope.substitution()
        } else {
            TypeSubstitution::erased()
        }
    }

    /// The method `function` of an instance of `source` as a function of its
    /// parameters after the receiver.
    fn method_callable_type(
        &self,
        source: TypeId,
        function: &MirFunction,
    ) -> Result<smelt_hir::FunctionType, EmitError> {
        let params = function
            .params
            .iter()
            .skip(1)
            .map(|param| {
                let declared = self.function_local_decl(function, *param)?.ty;
                Ok(self.source_method_substituted_ty(source, function, declared))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        Ok(smelt_hir::FunctionType {
            rest: function.rest.and_then(|index| index.checked_sub(1)),
            is_async: function.is_async,
            ..smelt_hir::FunctionType::new(params, function.return_ty)
        })
    }

    /// The values that cross when the slot `field` of the record `target`
    /// is a method of an instance of `source`: each argument, and the answer.
    /// `None` when the slot and the method do not take the same arguments.
    pub(super) fn method_slot_moves(
        &self,
        source: TypeId,
        field: &MirField,
    ) -> Result<Option<Vec<(TypeId, TypeId)>>, EmitError> {
        let (Some(slot), Some(function)) = (
            self.optional_callable(field.ty).1,
            self.class_for_type(source)
                .and_then(|class| self.find_class_method_function(class.name, field.name)),
        ) else {
            return Ok(None);
        };
        let method = self.method_callable_type(source, function)?;
        if slot.rest.is_some() || method.rest.is_some() || slot.params.len() != method.params.len()
        {
            return Ok(None);
        }
        let answered = self.source_method_substituted_ty(source, function, function.return_ty);
        let mut moves: Vec<_> = slot.params.iter().copied().zip(method.params).collect();
        moves.push((answered, slot.return_ty));
        Ok(Some(moves))
    }

    /// The slot closure behind [`Self::virtual_method_storage_field_expr`],
    /// with the receiver it dispatches on chosen by `receiver`.
    fn virtual_method_slot_closure(
        &self,
        source: TypeId,
        target: TypeId,
        method: Symbol,
        receiver: &SlotReceiver,
    ) -> Result<Option<RustExpr>, EmitError> {
        Ok(self
            .virtual_method_slot(source, target, method, receiver)?
            .map(|slot| match slot {
                VirtualSlot::Bound(bound) => bound.closure(),
                VirtualSlot::Default(value) => value,
            }))
    }

    /// The method `method` of the record `target`, answered by the class `source`,
    /// as a function that runs it on `receiver` at once instead of answering a
    /// closure: `fn <name>(self: Rc<Self>, ..)`, `receiver` being what makes a
    /// handle of `self`. `None` when the class does not answer it.
    pub(super) fn virtual_method_direct(
        &self,
        (source, target): (TypeId, TypeId),
        method: Symbol,
        (name, receiver): (&str, &str),
    ) -> Result<Option<Method>, EmitError> {
        let slot = self.virtual_method_slot(source, target, method, &SlotReceiver::SourceValue)?;
        Ok(match slot {
            Some(VirtualSlot::Bound(bound)) => Some(bound.method(name, receiver)),
            Some(VirtualSlot::Default(_)) | None => None,
        })
    }

    /// The function `name` a view's trait has for the method `method` of its target,
    /// which calls the function its accessor `get` answers. An object that holds the
    /// method as a property keeps it.
    pub(crate) fn viewed_method_text(
        &self,
        slot: &smelt_hir::FunctionType,
        name: &str,
        get: &str,
    ) -> Result<Method, EmitError> {
        let mut params = vec!["self: ::std::rc::Rc<Self>".to_owned()];
        params.extend(self.callback_arg_decls(
            slot,
            &TypeSubstitution::erased(),
            MutablePrefix::Apply,
        )?);
        let args = (0..slot.params.len())
            .map(|index| format!("smelt_arg{index}"))
            .collect::<Vec<_>>()
            .join(", ");
        Ok(Method::new(
            format!(
                "fn {name}({}) -> {}",
                params.join(", "),
                self.slot_return_text(slot)?
            ),
            format!("let smelt_callable = (*self.{get}()).clone(); smelt_callable({args})"),
        ))
    }

    /// The type a slot's function answers.
    fn slot_return_text(&self, slot: &smelt_hir::FunctionType) -> Result<String, EmitError> {
        let answered = self.rendered_type(slot.return_ty)?;
        Ok(if self.function_value_call_is_fallible(slot) {
            format!("Result<{answered}, {ERROR_BOX}>")
        } else {
            answered.into_string()
        })
    }

    /// Whether the property `method` of the record `target` is a method that a
    /// `source` answers.
    pub(super) fn is_method_slot(&self, source: TypeId, target: TypeId, method: Symbol) -> bool {
        self.method_slot_type(source, target, method).is_some()
    }

    /// The type of the function in the method slot `method` of `target`, when a
    /// `source` answers it.
    fn method_slot_type(
        &self,
        source: TypeId,
        target: TypeId,
        method: Symbol,
    ) -> Option<&smelt_hir::FunctionType> {
        if !self.is_virtual_method_storage_field(target, method)
            && !self.is_interface_method_slot_bound_by_source(source, target, method)
        {
            return None;
        }
        let field = self
            .structural_record_fields(target)?
            .into_iter()
            .find(|field| field.name == method)?;
        // A subclass that narrows what the method returns shares the slot of the
        // class that stores it, at that class's type.
        let stored = self.redeclared_field_storage(target, method);
        self.optional_callable(stored.unwrap_or(field.ty)).1
    }

    /// What answers the method slot `method` of `target` for a `source`.
    fn virtual_method_slot(
        &self,
        source: TypeId,
        target: TypeId,
        method: Symbol,
        receiver: &SlotReceiver,
    ) -> Result<Option<VirtualSlot>, EmitError> {
        let Some(function_ty) = self.method_slot_type(source, target, method) else {
            return Ok(None);
        };
        self.virtual_method_at((source, target), method, receiver, function_ty)
    }

    /// What answers the method `method` of `target` for a `source`, as a function
    /// of the type `function_ty`.
    fn virtual_method_at(
        &self,
        (source, target): (TypeId, TypeId),
        method: Symbol,
        receiver: &SlotReceiver,
        function_ty: &smelt_hir::FunctionType,
    ) -> Result<Option<VirtualSlot>, EmitError> {
        let direct_source_function = self
            .class_for_type(source)
            .and_then(|class| self.find_direct_class_method_function(class.name, method));
        let inherited_source_function = self
            .class_for_type(source)
            .and_then(|class| self.find_class_method_function(class.name, method));
        let dispatches_to_source_field =
            inherited_source_function.is_none() && self.storage_field_is_function(source, method);
        // A reference-class source keeps its fields inside the shared cell, so
        // its stored callable is read through it (the `Ref` guard ends with the
        // `.clone()`, before the call runs).
        let source_field_base = if self.is_reference_class_type(source) {
            "smelt_method_receiver.0.borrow()"
        } else {
            "smelt_method_receiver"
        };
        if dispatches_to_source_field {
            let lexical = self.render_scope();
            let field_substitution = self.slot_parameter_substitution(function_ty, &lexical);
            let params = self
                .callback_arg_decls(function_ty, &field_substitution, MutablePrefix::Apply)?
                .join(", ");
            let param_types = function_ty
                .params
                .iter()
                .enumerate()
                .map(|(index, param)| {
                    self.callback_param_type(
                        function_ty,
                        index,
                        *param,
                        &field_substitution,
                        MutablePrefix::Apply,
                    )
                })
                .collect::<Result<Vec<_>, EmitError>>()?
                .join(", ");
            let args = function_ty
                .params
                .iter()
                .enumerate()
                .map(|(index, param)| {
                    // The stored callable and this adapter are rendered from
                    // the same slot type, so a parameter the adapter takes by
                    // reference (a bare type parameter, `&T`) is handed on as
                    // that reference.
                    if self.param_passed_by_mut_ref(function_ty, index)
                        || self.callback_param_is_shared_reference(function_ty, index, *param)
                    {
                        Ok(RustExpr::path(format!("smelt_arg{index}")))
                    } else if self.slot_takes_by_reference(source, method, index) {
                        // A slot declared over a base's type parameter takes the
                        // argument by reference at whatever type it is bound to.
                        Ok(RustExpr::path(format!("&smelt_arg{index}")))
                    } else {
                        self.rendered_at_type(
                            &RustExpr::path(format!("smelt_arg{index}")).cloned_value(),
                            *param,
                            *param,
                            &self.render_scope(),
                        )
                    }
                })
                .collect::<Result<Vec<_>, EmitError>>()?
                .join(", ");
            let method_name = self.context.names().field(self.mir, method);
            let call = if args.is_empty() {
                RustExpr::atom(format!(
                    "{{ let smelt_callable = {source_field_base}.{method_name}.clone(); smelt_callable() }}"
                ))
            } else {
                RustExpr::atom(format!(
                    "{{ let smelt_callable = {source_field_base}.{method_name}.clone(); smelt_callable({args}) }}"
                ))
            };
            let body = self.rendered_at_type(
                &call,
                function_ty.return_ty,
                function_ty.return_ty,
                &self.render_scope(),
            )?;
            let return_ty = self.slot_return_text(function_ty)?;
            let wrapped_body = if self.function_value_call_is_fallible(function_ty) {
                format!("Ok::<_, {ERROR_BOX}>({body})", body = body.delimited())
            } else {
                body.into_string()
            };
            return Ok(Some(VirtualSlot::Bound(BoundMethod {
                whole: None,
                receiver: "smelt_struct_value.clone()".to_owned(),
                erased: None,
                rebound: Cow::Borrowed("smelt_virtual_receiver.clone()"),
                receiver_mut: "",
                params,
                param_types,
                return_ty,
                body: wrapped_body,
            })));
        }
        let Some(source_function) = direct_source_function
            .or(inherited_source_function)
            .or_else(|| {
                self.class_for_type(target)
                    .and_then(|class| self.find_class_method_function(class.name, method))
            })
        else {
            return Ok(Some(VirtualSlot::Default(
                self.default_value(
                    self.mir
                        .types
                        .all()
                        .iter()
                        .position(|ty| *ty == Type::Function(function_ty.clone()))
                        .and_then(|index| u32::try_from(index).ok())
                        .map(TypeId)
                        .ok_or_else(|| EmitError::new("virtual method field type is missing"))?,
                )?,
            )));
        };
        // A class binding its OWN slots in its constructor stores them in fields
        // declared at its own parameters (`Rc<dyn Fn(&T) -> ..>` inside
        // `impl<T> Base<T>`), so the closure takes them as declared.
        let lexical = self.render_scope();
        let field_substitution = match receiver {
            SlotReceiver::WeakSelf { .. } | SlotReceiver::View => lexical.substitution(),
            SlotReceiver::SourceValue => self.slot_parameter_substitution(function_ty, &lexical),
        };
        let params = self
            .callback_arg_decls(function_ty, &field_substitution, MutablePrefix::Apply)?
            .join(", ");
        let param_types = function_ty
            .params
            .iter()
            .enumerate()
            .map(|(index, param)| {
                self.callback_param_type(
                    function_ty,
                    index,
                    *param,
                    &field_substitution,
                    MutablePrefix::Apply,
                )
            })
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        let source_arity = if dispatches_to_source_field {
            function_ty.params.len()
        } else {
            source_function.params.len().saturating_sub(1)
        };
        // The method as its own parameters take the slot's arguments, where the
        // two do not match one by one: an override may collect in a rest
        // parameter what the base names, name what the base collects, or take more.
        let regrouped = (!dispatches_to_source_field)
            .then(|| self.method_callable_type(source, source_function))
            .transpose()?
            .filter(|own| {
                own.rest != function_ty.rest || own.params.len() > function_ty.params.len()
            });
        let is_regrouped = |index: usize| {
            regrouped.as_ref().filter(|own| {
                own.rest == Some(index)
                    || function_ty.rest.is_some_and(|rest| index >= rest)
                    || index >= function_ty.params.len()
            })
        };
        let mut arg_preludes = Vec::new();
        let args = (0..source_arity)
            .map(|index| {
                if let Some(own) = is_regrouped(index)
                    && let Some(param) = own.params.get(index)
                {
                    let wrapped = coercion::Wrapped {
                        abi: own,
                        params: &own.params,
                        held: coercion::Held::Shared,
                    };
                    let slot = coercion::Wanted {
                        abi: function_ty,
                        params: function_ty.params.clone(),
                        result: function_ty.return_ty,
                        answered_union: None,
                        lasts_one_call: false,
                        takes_vector: false,
                    };
                    let argument = self.adapter_argument(wrapped, &slot, index, *param)?;
                    return self
                        .write_adapter_argument(&argument, &slot, &self.render_scope())
                        .map(RustExpr::opaque);
                }
                let Some(target_param) = function_ty.params.get(index) else {
                    return Err(EmitError::new("a virtual method slot lacks a parameter"));
                };
                let source_param = if dispatches_to_source_field {
                    *target_param
                } else {
                    source_function
                        .params
                        .get(index.saturating_add(1))
                        .and_then(|param| self.function_local_decl(source_function, *param).ok())
                        .map_or(*target_param, |decl| {
                            self.source_method_substituted_ty(source, source_function, decl.ty)
                        })
                };
                let arg_source_text = if self.param_passed_by_mut_ref(function_ty, index) {
                    RustExpr::loose(format!("*smelt_arg{index}")).cloned_value()
                } else {
                    RustExpr::path(format!("smelt_arg{index}")).cloned_value()
                };
                let arg_text = self.rendered_at_type(
                    &arg_source_text,
                    *target_param,
                    source_param,
                    &self.render_scope(),
                )?;
                if !dispatches_to_source_field
                    && let Some(source_local) =
                        source_function.params.get(index.saturating_add(1)).copied()
                    && self.parameter_needs_mutable_reference_in(source_function, source_local)
                {
                    if self.param_passed_by_mut_ref(function_ty, index) {
                        Ok(RustExpr::path(format!("smelt_arg{index}")))
                    } else {
                        let local_name = format!("smelt_arg_{index}");
                        arg_preludes.push(format!(
                            "let mut {local_name} = {arg_text};",
                            arg_text = arg_text.delimited()
                        ));
                        Ok(RustExpr::loose(format!("&mut {local_name}")))
                    }
                } else if !dispatches_to_source_field
                    && let Some(source_local) =
                        source_function.params.get(index.saturating_add(1)).copied()
                    && matches!(self.mir.types.get(source_param), Some(Type::Function(_)))
                    && !self.function_parameter_requires_owned_in(source_function, source_local)?
                {
                    // The method only borrows this callback.
                    self.lent_function(&arg_text, source_param, &self.render_scope())
                } else {
                    Ok(arg_text)
                }
            })
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        // The slot of an instance holds the method of its class, whichever
        // instance the call names.
        let own_body = if matches!(receiver, SlotReceiver::WeakSelf { .. }) {
            self.class_for_type(target)
                .filter(|class| self.method_takes_receiver(class.name, method, target))
                .and_then(|class| self.own_body_name(class.name, method))
        } else {
            None
        };
        let method_name = match own_body {
            Some(name) => name,
            None => self.method_rust_name(method)?,
        };
        let receiver_mut = if method_mutates_this(source_function) {
            "mut "
        } else {
            ""
        };
        let receiver_value = if let SlotReceiver::WeakSelf { handle } = receiver {
            format!("::std::rc::Rc::downgrade(&{handle}.0)")
        } else if matches!(receiver, SlotReceiver::View) {
            "self.clone()".to_owned()
        } else if direct_source_function.is_some()
            || inherited_source_function.is_some()
            || dispatches_to_source_field
        {
            // An inherited method is emitted into the source class's own `impl`
            // (`classes::effective_class_methods`), so the source value answers
            // it too. Dispatching it on a default TARGET instance instead called
            // the base's method on a fresh object, or an abstract one that does
            // not exist (`StrictYear` converted to `Parser<number>` called
            // `Parser::parse`, E0599).
            "smelt_struct_value.clone()".to_owned()
        } else {
            let target_ty = self.rendered_type(target)?;
            format!("<{target_ty} as Default>::default()")
        };
        let receiver_rebind = match receiver {
            SlotReceiver::WeakSelf { .. } => {
                let own = "Self(smelt_virtual_receiver.upgrade().expect(\"a virtual method slot outlived its instance\"))";
                if let Some(class) = self
                    .class_for_type(target)
                    .filter(|class| self.method_takes_receiver(class.name, method, target))
                {
                    let named = self.called_instance_expr(class.name, target)?;
                    Cow::Owned(format!("{named}.unwrap_or_else(|| {own})"))
                } else {
                    Cow::Borrowed(own)
                }
            }
            SlotReceiver::SourceValue | SlotReceiver::View => {
                Cow::Borrowed("smelt_virtual_receiver.clone()")
            }
        };
        let call = if dispatches_to_source_field {
            if args.is_empty() {
                RustExpr::atom(format!(
                    "{{ let smelt_callable = {source_field_base}.{method_name}.clone(); smelt_callable() }}"
                ))
            } else {
                RustExpr::atom(format!(
                    "{{ let smelt_callable = {source_field_base}.{method_name}.clone(); smelt_callable({args}) }}"
                ))
            }
        } else if args.is_empty() {
            RustExpr::chain(format!("smelt_method_receiver.{method_name}()"))
        } else {
            // The slot hands on erased values: each says which absent value it is.
            let turbofish =
                self.absence_turbofish(source_function, &[], source_function.params.len())?;
            RustExpr::chain(format!(
                "smelt_method_receiver.{method_name}{turbofish}({args})"
            ))
        };
        let source_can_throw = if dispatches_to_source_field {
            self.storage_field_function(source, method)
                .is_some_and(|stored| self.function_value_call_is_fallible(stored))
        } else {
            self.call_is_throwing(source_function)
        };
        let slot_is_fallible = self.function_value_call_is_fallible(function_ty);
        let source_return_ty = if dispatches_to_source_field {
            function_ty.return_ty
        } else {
            let settled = self.source_method_return_ty(source, source_function);
            // An async method declares what its promise settles with, and
            // answers the promise.
            if source_function.is_async && !source_function.is_generator {
                self.mir.types.intern_late(Type::Future(settled))
            } else {
                settled
            }
        };
        // An error leaves through the slot's `Result`, or as the panic a `try`
        // around the slot's call catches.
        let adjusted_call = if source_can_throw && slot_is_fallible {
            call.postfix("?")
        } else if source_can_throw {
            call.postfix(".unwrap_or_else(|error| smelt_panic_throw(error))")
        } else {
            call
        };
        let scope = self.render_scope();
        // A slot declared over its class's parameters renders them erased
        // here when the target instantiates them at `any`/`unknown`
        // (`Parser<number>` stored as a `Parser<any>`): the source method's
        // concrete answer (`Result<number>`) crosses that erased boundary,
        // so it is erased and recovered at the slot's own spelling.
        let mut mentioned = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(
            self.mir,
            function_ty.return_ty,
            &mut mentioned,
        );
        // A method answering a value at a `void` slot (`set(k, v): this`
        // bound into `set(k, v): void`) is called for its effect; the slot
        // answers `()`.
        let body = if matches!(
            self.mir.types.get(function_ty.return_ty),
            Some(Type::None(_))
        ) && !matches!(
            self.mir.types.get(source_return_ty),
            Some(Type::None(_) | Type::Never)
        ) {
            RustExpr::atom(format!(
                "{{ let _ = {call}; }}",
                call = adjusted_call.delimited()
            ))
        } else if source_return_ty != function_ty.return_ty
            && !mentioned.is_empty()
            && mentioned.iter().any(|name| !scope.spells(*name))
        {
            let erased = self.erase_rendered(&adjusted_call, source_return_ty)?;
            self.extract_rendered(&erased, function_ty.return_ty, &scope)?
        } else {
            self.rendered_at_type(
                &adjusted_call,
                source_return_ty,
                function_ty.return_ty,
                &scope,
            )?
        };
        let return_ty = self.slot_return_text(function_ty)?;
        let wrapped_body = if slot_is_fallible {
            format!("Ok::<_, {ERROR_BOX}>({body})", body = body.delimited())
        } else {
            body.into_string()
        };
        let prelude = if arg_preludes.is_empty() {
            String::new()
        } else {
            format!("{} ", arg_preludes.join(" "))
        };
        let erased = if self.is_erased_unknown_rest_function(function_ty) && !function_ty.may_throw
        {
            let answer = self.erase_rendered(
                &RustExpr::atom("(smelt_virtual_method)(SmeltList::from(smelt_args))"),
                function_ty.return_ty,
            )?;
            Some((
                answer.into_string(),
                crate::class_proto::method_length(source_function),
            ))
        } else {
            None
        };
        let whole = self.whole_method((source, target), source_function, receiver, function_ty)?;
        Ok(Some(VirtualSlot::Bound(BoundMethod {
            whole,
            erased,
            receiver: receiver_value,
            rebound: receiver_rebind,
            receiver_mut,
            params,
            param_types,
            return_ty,
            body: format!("{prelude}{wrapped_body}"),
        })))
    }

    /// The method `function` of a `source` as an erased function of its own
    /// parameters, where a call at the slot's type `slot` can omit an argument the
    /// method counts (`super::counted_calls`).
    fn whole_method(
        &self,
        (source, target): (TypeId, TypeId),
        function: &MirFunction,
        receiver: &SlotReceiver,
        slot: &smelt_hir::FunctionType,
    ) -> Result<Option<String>, EmitError> {
        let HirOrigin::ClassMethod { method, .. } = function.origin else {
            return Ok(None);
        };
        if !self.context.demand().has(Need::CountedCalls)
            || slot.rest.is_some()
            || !counted_calls::counts_arguments(function)
            || !self
                .context
                .counted_calls()
                .reach(self.mir, &slot.params, slot.return_ty)
        {
            return Ok(None);
        }
        let mut own = self.method_callable_type(source, function)?;
        own.return_ty = slot.return_ty;
        own.may_throw = slot.may_throw;
        let Some(VirtualSlot::Bound(bound)) =
            self.virtual_method_at((source, target), method, receiver, &own)?
        else {
            return Ok(None);
        };
        let ty = self.mir.types.intern_late(Type::Function(own));
        let erased = self.erase_rendered(&bound.closure(), ty)?;
        Ok(Some(erased.into_string()))
    }

    /// Return the MIR class described by a class type.
    pub(super) fn class_for_type(&self, ty: TypeId) -> Option<&MirClass> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return None;
        };
        crate::classes::find_class(self.mir, *name)
    }

    /// Find a concrete method implementation on a class or its base chain.
    pub(super) fn find_class_method_function(
        &self,
        class_name: Symbol,
        method: Symbol,
    ) -> Option<&MirFunction> {
        let class = crate::classes::find_class(self.mir, class_name)?;
        for method_id in &class.methods {
            let Some(function) = self.function_by_id(*method_id) else {
                continue;
            };
            if matches!(
                function.origin,
                HirOrigin::ClassMethod { method: function_method, .. }
                    if function_method == method
            ) {
                return Some(function);
            }
        }
        class
            .base
            .and_then(|base| self.find_class_method_function(base, method))
    }

    /// Find a concrete method implementation declared directly on a class.
    fn find_direct_class_method_function(
        &self,
        class_name: Symbol,
        method: Symbol,
    ) -> Option<&MirFunction> {
        let class = crate::classes::find_class(self.mir, class_name)?;
        class.methods.iter().find_map(|method_id| {
            let function = self.function_by_id(*method_id)?;
            matches!(
                function.origin,
                HirOrigin::ClassMethod { method: function_method, .. }
                    if function_method == method
            )
            .then_some(function)
        })
    }
}

/// The method that a view answers for a slot of its object.
pub(crate) enum ViewedMethod {
    /// Of a slot that holds it in every object.
    Held(RustExpr),
    /// Of one that the program assigns too: it is the answer while the slot of the object
    /// holds the method the object was built with.
    Asked {
        /// The method, on the view.
        method: RustExpr,
        /// The identity of the class's method, which an instance of a subclass may
        /// override.
        identity: RustExpr,
    },
}

/// What answers a method slot of a record.
enum VirtualSlot {
    /// A method, bound to its receiver.
    Bound(BoundMethod),
    /// No method: the slot's default.
    Default(RustExpr),
}

/// A method of a class at the signature of a slot, in parts of Rust text.
struct BoundMethod {
    /// The method with all its parameters, erased, for a call that omits one.
    whole: Option<String>,
    /// What the closure captures.
    receiver: String,
    /// The receiver of one call, made of the captured one.
    rebound: Cow<'static, str>,
    /// `mut ` when the method changes the receiver's handle.
    receiver_mut: &'static str,
    /// The parameters, each with its type.
    params: String,
    /// Their types.
    param_types: String,
    /// The type answered.
    return_ty: String,
    /// The call on `smelt_method_receiver`.
    body: String,
    /// For a slot held as an erased function (a method that reads its
    /// `arguments`), its length and the erased answer of a call with `smelt_args`.
    erased: Option<(String, usize)>,
}

impl BoundMethod {
    /// A function value that holds the receiver.
    fn closure(&self) -> RustExpr {
        let Self {
            receiver,
            rebound,
            receiver_mut,
            params,
            param_types,
            return_ty,
            body,
            erased,
            whole,
        } = self;
        let value = match erased {
            Some((answer, length)) => format!(
                "SmeltErasedFunction {{ callback: ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {answer}), length: {length}.0, object: None }}"
            ),
            None => "smelt_virtual_method".to_owned(),
        };
        let kept = whole.as_ref().map_or_default(|function| {
            format!("smelt_register_narrowed_callable(&smelt_virtual_method, {function}); ")
        });
        RustExpr::atom(format!(
            "{{ let smelt_virtual_receiver = {receiver}; let smelt_virtual_method: ::std::rc::Rc<dyn Fn({param_types}) -> {return_ty}> = ::std::rc::Rc::new(move |{params}| -> {return_ty} {{ let {receiver_mut}smelt_method_receiver = {rebound}; {body} }}); {kept}{value} }}"
        ))
    }

    /// The method `name` that runs it on `receiver`.
    fn method(&self, name: &str, receiver: &str) -> Method {
        let Self {
            receiver_mut,
            params,
            return_ty,
            body,
            ..
        } = self;
        let separator = if params.is_empty() { "" } else { ", " };
        Method::new(
            format!("fn {name}(self: ::std::rc::Rc<Self>{separator}{params}) -> {return_ty}"),
            format!("let {receiver_mut}smelt_method_receiver = {receiver}; {body}"),
        )
    }
}

/// Which value a virtual method slot closure dispatches on.
pub(super) enum SlotReceiver {
    /// A strong copy of the value being converted (`smelt_struct_value`): the
    /// slot of a base-typed record built from a subclass instance.
    SourceValue,
    /// A `Weak` handle on a freshly allocated reference-class instance, named
    /// `handle`; see `FunctionEmitter::bind_own_virtual_slots_expr`.
    WeakSelf {
        /// The Rust name of the new instance handle.
        handle: String,
    },
    /// The view `self`; see `FunctionEmitter::viewed_slot`.
    View,
}
