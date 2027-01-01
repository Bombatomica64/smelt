//! Passing a list to a callee that mutates it: the adapter that writes the
//! element back through the caller's place, whatever storage holds it.

use super::call_decision::StaticCall;
use super::call_generics::CallMonomorphization;
use super::static_call_args::StaticArgumentKind;
use super::*;
use crate::rust::{RustExpr, RustShape};

impl FunctionEmitter<'_> {
    /// Builds a convert-in-place adapter block for a static call that forwards
    /// a `&mut` list argument whose element type differs from the callee's
    /// emitted parameter element type.
    ///
    /// A generic caller such as `pull<T>(arr: &mut SmeltList<T>)` may delegate
    /// to an erased monomorphization `pull_127(arr: &mut SmeltList<SmeltUnknown>)`.
    /// Rust `&mut` references are invariant in their element type, so
    /// `&mut SmeltList<T>` cannot be passed where `&mut SmeltList<SmeltUnknown>`
    /// is expected. This emits a block that:
    ///   1. builds an erased temporary list from the argument's current
    ///      contents (each element coerced to the callee's element type),
    ///   2. passes `&mut temp` to the callee,
    ///   3. writes the (possibly mutated) temp elements back through the
    ///      original `&mut` argument, converting each element back to the
    ///      caller's element type, and
    ///   4. converts the callee's returned value to the destination type.
    ///
    /// Returns `None` when the call has no writable local list argument passed
    /// to a `&mut` parameter of the callee that needs element conversion,
    /// leaving the ordinary call path untouched.
    pub(super) fn static_call_mut_list_adapter(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(call) = self.static_call_of(callee, args, Some(dest_ty))? else {
            return Ok(None);
        };
        let function = call.function;
        // Throwing calls are emitted through a dedicated terminator path; keep
        // this adapter to the ordinary (non-throwing) statement path.
        if function.can_throw && !function.is_generator {
            return Ok(None);
        }
        if matches!(
            function.origin,
            HirOrigin::ClassMethod { .. } | HirOrigin::ClassStaticMethod { .. }
        ) {
            return self.member_mut_list_adapter(callee, call, dest_ty);
        }
        let rust_function_name = self.function_rust_name(function)?;
        let Some(WrittenLists {
            target_tys,
            generics: callee_generics,
            pinned,
            lists,
        }) = self.written_lists(call)?
        else {
            return Ok(None);
        };
        let caller_scope = self.current_function_type_params();
        let mut conversions = ListConversions::default();
        let mut rendered_args = Vec::with_capacity(args.len());
        for (index, ((arg, written), target_ty)) in
            args.iter().zip(lists).zip(target_tys).enumerate()
        {
            let param = function.params.get(index).copied();
            if let Some((place, kind)) = written {
                let access = self.mut_list_place_access(&place)?;
                let place_ty = self.place_ty(&place)?;
                let temp = format!("smelt_mut_arg_{index}");
                match kind {
                    MutListArgKind::Monomorphized => {
                        // The callee's parameter is its own generic list shape, so
                        // Rust binds the callee's type parameter from the caller's
                        // list and no element conversion happens in either
                        // direction. Borrow the place itself where that is safe —
                        // the callee then mutates the caller's list directly, with
                        // no copy and no write-back. A shared capture cannot hold
                        // its borrow guard across the call, so it goes through a
                        // temporary at the caller's own list type instead.
                        if let Some(handle) =
                            self.container_handle_argument(args, index, place_ty, None)?
                        {
                            rendered_args.push(handle.into_string());
                        } else if let Some(borrow) = access.mut_borrow {
                            rendered_args.push(format!("&mut {borrow}"));
                        } else {
                            let temp_ty = self.rust_type(
                                place_ty,
                                false,
                                &TypeSubstitution::lexical(&caller_scope),
                            )?;
                            conversions.prelude.push_str(&format!(
                                "let mut {temp}: {temp_ty} = {}; ",
                                access.read
                            ));
                            rendered_args.push(format!("&mut {temp}"));
                            conversions
                                .writebacks
                                .push_str(&format!("{} = {temp}; ", access.assign_target));
                        }
                    }
                    MutListArgKind::Erased | MutListArgKind::UnionInjected => {
                        self.convert_list_argument(
                            (function, target_ty),
                            (&place, kind),
                            &temp,
                            &mut conversions,
                        )?;
                        rendered_args.push(format!("&mut {temp}"));
                    }
                }
            } else if function
                .params
                .get(index)
                .is_some_and(|local| self.parameter_needs_mutable_reference_in(function, *local))
            {
                // A dict, an object, or a list of the callee's own element
                // type: borrowed, as a call without the adapter borrows it.
                let bindings = pinned.as_ref().map(|instance| &instance.bindings);
                let at_erased = match bindings {
                    Some(_) => None,
                    None => self.kept_at_erased_params(function, arg, target_ty)?,
                };
                let kind = self.mutable_reference_kind(at_erased.unwrap_or(target_ty), bindings);
                rendered_args.extend(
                    self.render_static_call_argument(&kind, function, arg, bindings)?
                        .map(RustExpr::into_string),
                );
            } else if matches!(self.mir.types.get(target_ty), Some(Type::Function(_))) {
                // The guard above declined the adapter for a callee whose
                // callback parameter mentions a type parameter it emits, so the
                // declared type has nothing to substitute and is rendered in
                // the caller's own lexical scope.
                rendered_args.push(
                    self.borrowed_function_argument_expr(arg, target_ty, None)?
                        .into_string(),
                );
            } else if let Some(instance) = &pinned
                && let Some(substituted_target_ty) =
                    self.instantiated_callback_slot(target_ty, &callee_generics, &instance.bindings)
            {
                // Callbacks behind an absence or in a list, given the parameters
                // the declaration borrows, as a call without the adapter does.
                let kind = StaticArgumentKind::OwnedGenericCallback {
                    declared_target_ty: target_ty,
                    substituted_target_ty,
                };
                let held = self.render_static_call_argument(
                    &kind,
                    function,
                    arg,
                    Some(&instance.bindings),
                )?;
                rendered_args
                    .extend(held.map(|value| self.given_to(function, param, value).into_string()));
            } else if self.type_mentions_any(target_ty, &callee_generics) {
                // A position spelling the callee's generics takes the type the
                // call pins them to, or the erased value.
                let bound = match &pinned {
                    Some(instance) => crate::generic_bindings::substituted_type_id_interning(
                        self.mir,
                        target_ty,
                        &instance.bindings,
                    ),
                    None => None,
                };
                let value = match (bound, self.mir.types.get(target_ty)) {
                    (Some(ty), _) => self.value_at_type(arg, ty)?,
                    (None, Some(Type::TypeParam { name }))
                        if !self.argument_binds_itself(
                            function,
                            (index, *name),
                            self.operand_ty(arg)?,
                        )? =>
                    {
                        self.erase(arg)?
                    }
                    (None, Some(Type::TypeParam { .. })) => self.operand_expr(arg)?,
                    (None, _) => self.value_at_erased_params(function, arg, target_ty)?,
                };
                rendered_args.push(self.given_to(function, param, value).into_string());
            } else if let Some(value) = self.present_argument((function, param), arg, target_ty)? {
                rendered_args.push(value.into_string());
            } else {
                let value = self.value_at_erased_params(function, arg, target_ty)?;
                rendered_args.push(self.given_to(function, param, value).into_string());
            }
        }
        let arg_values = rendered_args.join(", ");
        let turbofish = self.call_turbofish(call, self.call_monomorphization(call)?.as_ref())?;
        // The callee's returned value converts to the destination as the result
        // of any other call does.
        let return_ty = self
            .emitted_function_return_type(&self.emitted_signature_key(function)?)
            .unwrap_or(function.return_ty);
        let result = RustExpr::path("smelt_mut_call_result");
        let result_expr = match &pinned {
            // A discarded (void) call has nothing to convert.
            Some(_)
                if self.type_mentions_any(return_ty, &callee_generics)
                    && self
                        .mir
                        .types
                        .get(dest_ty)
                        .is_some_and(Type::is_bare_absent) =>
            {
                result
            }
            // A return spelling the callee's generics is already the call's own
            // instance of it.
            Some(_) if self.type_mentions_any(return_ty, &callee_generics) => {
                self.call_result_at(&result, callee, args, dest_ty)?
            }
            Some(_) => self.rendered_at_type(&result, return_ty, dest_ty, &self.render_scope())?,
            None => self.call_result_at(&result, callee, args, dest_ty)?,
        };
        Ok(Some(conversions.around(
            &format!("{rust_function_name}{turbofish}({arg_values})"),
            &result_expr,
        )))
    }

    /// `arg` for a parameter of `function` of type `target`, none of whose type parameters
    /// this call gives a type. A record that cannot be seen in place there would be copied,
    /// and what the function writes would be lost without a word, unless nobody else has it.
    fn value_at_erased_params(
        &self,
        function: &MirFunction,
        arg: &Operand,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let erased = self.kept_at_erased_params(function, arg, target)?;
        self.value_at_type(arg, erased.unwrap_or(target))
    }

    /// The type of a parameter of `function`, declared as `target`, where the function's
    /// type parameters are erased and `arg` is the same record or object there.
    fn kept_at_erased_params(
        &self,
        function: &MirFunction,
        arg: &Operand,
        target: TypeId,
    ) -> Result<Option<TypeId>, EmitError> {
        let source = self.operand_ty(arg)?;
        Ok(self
            .record_at_erased_params(function, (source, target))?
            .filter(|at| self.keeps_the_record(arg, source, *at)))
    }

    /// Whether `arg`, a record of type `source` or a list of them, is the same objects at
    /// the type `at`, or nobody else has them.
    pub(super) fn keeps_the_record(&self, arg: &Operand, source: TypeId, at: TypeId) -> bool {
        let (held, seen) = (self.record_in(source), self.record_in(at));
        self.is_fresh_record(arg)
            || self.sees_in_place(held, seen)
            || self.sees_class_whole(held, seen)
    }

    /// Whether a list item of type `held` is that very one at the type `wanted`, and back:
    /// a record or an object of a generic class at other type arguments, an optional one,
    /// or a list of such.
    pub(super) fn is_same_object(&self, held: TypeId, wanted: TypeId) -> bool {
        crate::list_links::one_record_at_two(self.mir, held, wanted).is_some_and(|(own, seen)| {
            self.sees_in_place(own, seen) || self.sees_class_whole(own, seen)
        })
    }

    /// Whether an object of class type `source` is that object at the type `target`, the
    /// class at other type arguments, and all it holds is. An object that nobody writes to
    /// is a plain value, and is that value with its fields converted.
    fn sees_class_whole(&self, source: TypeId, target: TypeId) -> bool {
        matches!(
            (self.mir.types.get(source), self.mir.types.get(target)),
            (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. }))
                if from == to
                    && self.context.structural_views().sees_class_whole(*to)
                    && (self.context.is_widened_class(*to)
                        || !self.context.is_reference_class(*to)
                            && crate::view_retarget::holds_bare_parameters(self.mir, *to))
        )
    }

    /// The record that `ty` is, or the items of the list that it is.
    pub(super) fn record_in(&self, ty: TypeId) -> TypeId {
        let held = self.flatten_optional_inner(ty);
        match self.mir.types.get(held) {
            Some(Type::List(item)) => self.record_in(*item),
            _ => held,
        }
    }

    /// The list arguments of `call`, a call of a free function, that the callee
    /// writes with another element type than the caller stores; `None` when it
    /// has none or its callbacks spell its own generics.
    fn written_lists(&self, call: StaticCall<'_>) -> Result<Option<WrittenLists>, EmitError> {
        let StaticCall { function, args, .. } = call;
        if args.len() != function.params.len() {
            return Ok(None);
        }
        let emitted_params =
            self.emitted_function_param_types(&self.emitted_signature_key(function)?)?;
        // Resolve each argument's effective (emitted) target parameter type.
        let target_tys = function
            .params
            .iter()
            .enumerate()
            .map(|(index, param)| {
                let emitted = emitted_params
                    .as_ref()
                    .and_then(|params| params.get(index).copied());
                match emitted {
                    Some(ty) => Ok(ty),
                    None => Ok(self.function_local_decl(function, *param)?.ty),
                }
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        // Detect which arguments need the convert-in-place mutable-list adapter.
        // `callee_generics` is the set of type parameters the callee actually emits
        // as real Rust generics; it is empty for an erased monomorphization, so
        // the same set both renders the callee's parameter types and decides
        // whether an argument monomorphizes them. It is an *emission scope*, not
        // a call-site binding: `crate::generic_bindings` cannot express it, and
        // the post-AST increment must not conflate the two.
        let callee_generics = self.callee_free_function_type_params(function);
        // This adapter renders callback arguments without a call-site binding map
        // (see the `Type::Function` arm of the render loop below), so it can only
        // handle callees whose callback parameters mention none of the type
        // parameters the callee actually emits. When one does, decline the
        // adapter and let the ordinary call path — which computes
        // `decide_call_monomorphization` and threads those bindings into every
        // callback renderer — emit the call instead.
        if !callee_generics.is_empty()
            && target_tys.iter().any(|&target_ty| {
                matches!(self.mir.types.get(target_ty), Some(Type::Function(_)))
                    && self.type_mentions_any(target_ty, &callee_generics)
            })
        {
            return Ok(None);
        }
        // The call's one instantiation. A call that pins none passes erased
        // values, to a callee with Rust generics as to one without.
        let pinned = self.call_monomorphization(call)?;
        let nothing_spelled = HashSet::new();
        let site = MutListSite {
            function,
            generics: &callee_generics,
            emission: if pinned.is_some() {
                &callee_generics
            } else {
                &nothing_spelled
            },
            pinned: pinned.as_ref(),
        };
        let written = args
            .iter()
            .zip(&target_tys)
            .enumerate()
            .map(|(index, (arg, target_ty))| {
                self.mut_list_adapter_arg(&site, index, arg, *target_ty)
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        if written.iter().all(Option::is_none) {
            return Ok(None);
        }
        Ok(Some(WrittenLists {
            target_tys,
            lists: written,
            pinned,
            generics: callee_generics,
        }))
    }

    /// The arguments of `call` that go through a list of the callee's element
    /// type and are written back when it returns, by position. Everything the
    /// callee did to that list is done to the caller's.
    pub(super) fn written_back_arguments(
        &self,
        call: StaticCall<'_>,
    ) -> Result<HashSet<usize>, EmitError> {
        let function = call.function;
        // A call that may throw is emitted without the adapter.
        if function.can_throw && !function.is_generator {
            return Ok(HashSet::new());
        }
        match function.origin {
            HirOrigin::ClassMethod { .. } | HirOrigin::ClassStaticMethod { .. } => Ok(self
                .member_written_lists(call)?
                .into_iter()
                .map(|(position, ..)| position.saturating_add(receivers_of(function)))
                .collect()),
            HirOrigin::Body(_) | HirOrigin::ClassConstructor { .. } => {
                Ok(self.written_lists(call)?.map_or_default(|written| {
                    written
                        .lists
                        .iter()
                        .enumerate()
                        .filter_map(|(index, list)| list.is_some().then_some(index))
                        .collect()
                }))
            }
        }
    }

    /// [`Self::static_call_mut_list_adapter`] for `call`, a call of a method or a
    /// static method.
    ///
    /// The arguments cross as [`Self::call_arguments`] decided; only a list
    /// whose elements the method stores at another type is converted here.
    fn member_mut_list_adapter(
        &self,
        callee: &Callee,
        call: StaticCall<'_>,
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let lists = self.member_written_lists(call)?;
        if lists.is_empty() {
            return Ok(None);
        }
        // A method held in a field takes its arguments as a function value does.
        if let HirOrigin::ClassMethod { method, .. } = call.function.origin
            && let Some((receiver, rest)) = call.args.split_first()
            && self
                .call_virtual_function_field_expr(receiver, method, rest)?
                .is_some()
        {
            return Ok(None);
        }
        let mut conversions = ListConversions::default();
        let mut converted = Vec::with_capacity(lists.len());
        for (position, target_ty, place, conversion) in &lists {
            let temp = format!("smelt_mut_arg_{position}");
            self.convert_list_argument(
                (call.function, *target_ty),
                (place, *conversion),
                &temp,
                &mut conversions,
            )?;
            converted.push((*position, RustExpr::loose(format!("&mut {temp}"))));
        }
        let invoked = self.member_call(call, converted)?.into_expression();
        let result = RustExpr::path("smelt_mut_call_result");
        let result_expr = self.call_result_at(&result, callee, call.args, dest_ty)?;
        Ok(Some(
            conversions.around(&invoked.into_string(), &result_expr),
        ))
    }

    /// The list arguments of `call`, a call of a member, that it writes with
    /// another element type than the caller stores: the position after the
    /// receiver, the parameter's type, the caller's list and how it converts.
    fn member_written_lists(
        &self,
        call: StaticCall<'_>,
    ) -> Result<Vec<(usize, TypeId, Place, MutListArgKind)>, EmitError> {
        let receivers = receivers_of(call.function);
        let own = HashSet::new();
        let mut lists = Vec::new();
        let kinds = self.call_arguments(call)?.kinds;
        let written = kinds.iter().zip(call.args.iter().skip(receivers));
        for (position, (kind, arg)) in written.enumerate() {
            let StaticArgumentKind::MutableReference {
                substituted_target_ty,
                caller_side,
            } = kind
            else {
                continue;
            };
            let emission = self.mutable_target_scope(call.function, *caller_side);
            let site = MutListSite {
                function: call.function,
                generics: &own,
                emission: &emission,
                pinned: None,
            };
            if let Some((place, conversion)) = self.mut_list_adapter_arg(
                &site,
                position.saturating_add(receivers),
                arg,
                *substituted_target_ty,
            )? {
                lists.push((position, *substituted_target_ty, place, conversion));
            }
        }
        Ok(lists)
    }

    /// Binds `temp` to the list at `place` with its elements as `target_ty`, the
    /// parameter of `function`, holds them, and writes them back after the call.
    fn convert_list_argument(
        &self,
        (function, target_ty): (&MirFunction, TypeId),
        (place, kind): (&Place, MutListArgKind),
        temp: &str,
        conversions: &mut ListConversions,
    ) -> Result<(), EmitError> {
        let read = self.mut_list_place_access(place)?.read;
        let place_ty = self.place_ty(place)?;
        let caller_scope = self.current_function_type_params();
        if kind == MutListArgKind::UnionInjected {
            let arg_item = self.list_element_ty(place_ty)?;
            let target_item = self.list_element_ty(target_ty)?;
            let scope = TypeSubstitution::lexical(&caller_scope);
            let temp_ty = self.rust_type(target_ty, false, &scope)?;
            let render_scope = self.render_scope();
            let inject = self.rendered_at_type(
                &RustExpr::path("smelt_element"),
                arg_item,
                target_item,
                &render_scope,
            )?;
            let project = self.rendered_at_type(
                &RustExpr::path("smelt_element"),
                target_item,
                arg_item,
                &render_scope,
            )?;
            conversions.prelude.push_str(&format!(
                "let mut {temp}: {temp_ty} = {read}.into_iter().map(|smelt_element| {inject}).collect::<{temp_ty}>(); ",
                inject = inject.delimited()
            ));
            conversions.writebacks.push_str(&format!(
                "{read}.replace_all({temp}.into_iter().map(|smelt_element| {project}).collect::<Vec<_>>()); ",
                project = project.delimited()
            ));
            return Ok(());
        }
        let arg_item = self.list_element_ty(place_ty)?;
        let caller_elem =
            self.rust_type(arg_item, false, &TypeSubstitution::lexical(&caller_scope))?;
        // The callee renders its erased element as `SmeltUnknown`;
        // build the temporary at the callee's rendered parameter
        // type so the `&mut` reborrow is type-correct.
        // Rendered in the CALLEE's emission scope, which is
        // empty here precisely because the callee erased this
        // element. The emptiness is the callee's, not the
        // caller's; naming it keeps that deliberate.
        let temp_ty = self.rust_type(target_ty, false, &TypeSubstitution::erased())?;
        // A list the program links is handed over as its
        // linked erased view: the callee writes the caller's
        // array, so nothing is written back, and a callee that
        // keeps the list sees the caller's later writes. A
        // plain `Vec` local is shared with nothing, so its
        // converted copy is written back as before.
        let Place::Local(local) = &place else {
            return Err(EmitError::new("mutable-list adapter place must be a local"));
        };
        if !self.local_is_vec_list(*local)
            && self.links_list_to_unknown(
                arg_item,
                target_ty,
                &self.callee_parameter_render_scope(function),
            )
        {
            let erase = self.rendered_at_type(
                &RustExpr::bound("smelt_value"),
                arg_item,
                self.list_element_ty(target_ty)?,
                &self.callee_parameter_render_scope(function),
            )?;
            let linked = self.linked_list(&RustExpr::atom(read), arg_item, &erase);
            conversions.prelude.push_str(&format!(
                "let mut {temp} = {linked}; ",
                linked = linked.delimited()
            ));
            return Ok(());
        }
        let erase = self
            .element_erasure_closure(arg_item, "smelt_element")?
            .unwrap_or_else(|| "IntoSmeltUnknown::into_smelt_unknown".to_owned());
        conversions.prelude.push_str(&self.carrier_format(
            self.carrier()?,
            format_args!(
                "let mut {temp}: {temp_ty} = {read}.into_iter().map({erase}).collect::<{temp_ty}>(); "
            ),
        ));
        // The temporary is a converted copy, so the callee's
        // writes come back through the caller's own buffer:
        // every alias of this JS array must observe them, which
        // rebinding the place to a new list would not do.
        conversions.writebacks.push_str(&self.carrier_format(self.carrier()?, format_args!(
            "{read}.replace_all({temp}.into_iter().map(|smelt_element| <{caller_elem} as SmeltFromUnknown>::smelt_from_unknown(smelt_element)).collect::<Vec<_>>()); "
        )));
        Ok(())
    }

    /// Returns the place of the `index`-th argument, and how its elements must be
    /// treated, when it needs the convert-in-place mutable-list adapter.
    ///
    /// The adapter applies when the callee needs a mutable reference to a list
    /// parameter, the argument is a writable local list place, and the caller
    /// renders the list element type differently from the callee. Because `&mut`
    /// references are invariant such a call cannot be emitted as a plain
    /// reborrow, and emitting it as `&mut <converted temporary>` would silently
    /// discard the callee's mutation.
    ///
    /// The two rendered-difference shapes need opposite treatment, so the result
    /// carries a [`MutListArgKind`]: a callee that emits real Rust generics binds
    /// its type parameter from the argument and must see the elements unchanged
    /// (`Monomorphized`), while an erased monomorphization needs each element
    /// converted in and back out (`Erased`).
    fn mut_list_adapter_arg(
        &self,
        site: &MutListSite<'_>,
        index: usize,
        arg: &Operand,
        target_ty: TypeId,
    ) -> Result<Option<(Place, MutListArgKind)>, EmitError> {
        let function = site.function;
        let Some(param) = function.params.get(index).copied() else {
            return Ok(None);
        };
        if !self.parameter_needs_mutable_reference_in(function, param) {
            return Ok(None);
        }
        let Some(local) = arg.local() else {
            return Ok(None);
        };
        let place = Place::Local(local);
        if !self.mut_list_place_is_writable(local)? {
            return Ok(None);
        }
        let arg_ty = self.place_ty(&place)?;
        let (Some(Type::List(arg_item)), Some(Type::List(target_item))) =
            (self.mir.types.get(arg_ty), self.mir.types.get(target_ty))
        else {
            return Ok(None);
        };
        // Compare rendered element types: the MIR element types can be identical
        // (a shared `TypeParam`) while the caller keeps it generic and the callee
        // erases it. The callee renders its element with generics only when it
        // emits real Rust generics and this call pins them: one that does not
        // instantiates the callee at the erased value.
        let spelled = self.type_mentions_any(target_ty, site.generics);
        let caller_scope = self.current_function_type_params();
        let arg_element =
            self.rust_type(*arg_item, false, &TypeSubstitution::lexical(&caller_scope))?;
        if spelled && site.pinned.is_none() && arg_element.shape() == RustShape::Erased {
            // An erased list is what such a callee takes: borrowed as it is.
            // The ordinary call path compares the callee's own spelling, which
            // names the generic.
            return Ok(Some((place, MutListArgKind::Monomorphized)));
        }
        let param_element = self.rust_type(
            *target_item,
            false,
            &TypeSubstitution::callee_emission(site.emission),
        )?;
        if arg_element.as_str() == param_element.as_str() {
            // Already invariance-compatible: the ordinary call path passes the
            // place (or the forwarded reference) straight through.
            return Ok(None);
        }
        // The callee emits real generics and this argument is exactly its generic
        // list shape instantiated, so Rust infers the type parameter from the
        // caller's concrete list and no element conversion is possible *or*
        // wanted.
        if spelled
            && site.pinned.is_some_and(|instance| {
                crate::generic_bindings::substitution_matches(
                    self.mir,
                    target_ty,
                    arg_ty,
                    &instance.bindings,
                )
            })
        {
            return Ok(Some((place, MutListArgKind::Monomorphized)));
        }
        // The erasing adapter converts elements with `IntoSmeltUnknown` on the way
        // in and `SmeltFromUnknown` on the way out, so it can only target a
        // parameter whose element really is the erased `SmeltUnknown`. Any other
        // rendered difference (a callee element that is itself a narrower generated
        // type, such as `SmeltErasedFunction`) has no such element bridge; leave
        // those on the ordinary call path rather than emit conversions that cannot
        // type-check.
        if param_element.shape() == RustShape::Erased {
            return Ok(Some((place, MutListArgKind::Erased)));
        }
        if self
            .concrete_union_members(*target_item)
            .is_some_and(|members| members.contains(arg_item))
        {
            return Ok(Some((place, MutListArgKind::UnionInjected)));
        }
        Ok(None)
    }

    /// Returns how a mutable-list argument's local place is stored in Rust.
    ///
    /// See [`MutListPlaceStorage`]; the classification drives both the writable
    /// check and the read/assign spellings.
    fn mut_list_place_storage(&self, local: LocalId) -> Result<MutListPlaceStorage, EmitError> {
        if self.function.id.0 != u32::MAX
            && self.function.params.contains(&local)
            && self.parameter_needs_mutable_reference(local)
        {
            return Ok(MutListPlaceStorage::Reference);
        }
        if self.local_shared_cell(local)?.is_some() {
            return Ok(MutListPlaceStorage::SharedCapture);
        }
        Ok(MutListPlaceStorage::Owned)
    }

    /// Returns whether the adapter may write a new list back through `local`.
    ///
    /// A `&mut` parameter and a shared closure capture are always writable (the
    /// first through its reference, the second through the cell's `borrow_mut()`,
    /// neither of which needs a `mut` binding). An owned local is only writable
    /// when its `let` is actually rendered `mut`; `local_binding_needs_mut` is the
    /// single source of truth for that, and it already forces `mut` for any local
    /// passed to a mutable-reference parameter of a static call — exactly this
    /// shape — so the check is a self-consistency guard rather than a
    /// restriction. Inside a closure body the emitter runs on a synthetic
    /// function whose mutability analysis does not cover the enclosing binding,
    /// so only the shared-capture storage is accepted there.
    fn mut_list_place_is_writable(&self, local: LocalId) -> Result<bool, EmitError> {
        match self.mut_list_place_storage(local)? {
            MutListPlaceStorage::Reference | MutListPlaceStorage::SharedCapture => Ok(true),
            MutListPlaceStorage::Owned => {
                Ok(self.function.id.0 != u32::MAX && self.local_binding_needs_mut(local))
            }
        }
    }

    /// Returns the read expression and assignment target for a mutable-list
    /// argument place.
    ///
    /// `place_expr` renders a read whose shape depends on the storage, so the
    /// adapter cannot assume a reference: `(*array).clone()` on an owned
    /// `SmeltList` would deref to a slice and clone that instead of the list, and
    /// `*array = ..` does not compile on a non-reference at all.
    fn mut_list_place_access(&self, place: &Place) -> Result<MutListPlaceAccess, EmitError> {
        let Place::Local(local) = place else {
            return Err(EmitError::new("mutable-list adapter place must be a local"));
        };
        let text = self.place_expr(place)?;
        match self.mut_list_place_storage(*local)? {
            MutListPlaceStorage::Reference => Ok(MutListPlaceAccess {
                read: format!("(*{text}).clone()", text = text.tight()),
                assign_target: format!("*{text}", text = text.tight()),
                mut_borrow: Some(format!("*{text}", text = text.tight())),
            }),
            MutListPlaceStorage::SharedCapture => {
                let cell = self
                    .local_shared_cell(*local)?
                    .ok_or_else(|| EmitError::new("shared-capture place lost its cell binding"))?
                    .cell;
                Ok(MutListPlaceAccess {
                    // `text` is already `(*smelt_capture_x.borrow())`, so the read
                    // clones through the shared borrow; the write needs its own
                    // short-lived `borrow_mut()` of the same cell.
                    read: format!("{text}", text = text.cloned_value().tight()),
                    assign_target: format!("*{cell}.borrow_mut()"),
                    mut_borrow: None,
                })
            }
            MutListPlaceStorage::Owned => Ok(MutListPlaceAccess {
                read: format!("{text}", text = text.cloned_value().tight()),
                assign_target: text.clone().into_string(),
                mut_borrow: Some(text.into_string()),
            }),
        }
    }

    /// Returns the element type of a list type, or an error when the type is
    /// not a list.
    pub(super) fn list_element_ty(&self, list_ty: TypeId) -> Result<TypeId, EmitError> {
        match self.mir.types.get(list_ty) {
            Some(Type::List(item)) => Ok(*item),
            _ => Err(EmitError::new("expected a list type")),
        }
    }
}

/// What stands around a call that takes converted lists.
#[derive(Default)]
struct ListConversions {
    /// The statements binding the converted lists.
    prelude: String,
    /// The statements writing their elements back.
    writebacks: String,
}

impl ListConversions {
    /// The block that makes `call` between them and answers `result`, an
    /// expression of `smelt_mut_call_result`.
    fn around(&self, call: &str, result: &RustExpr) -> RustExpr {
        RustExpr::atom(format!(
            "{{ {prelude}let smelt_mut_call_result = {call}; {writebacks}{result} }}",
            prelude = self.prelude,
            writebacks = self.writebacks,
            result = result.delimited()
        ))
    }
}

/// How many leading arguments of a call of `function` are its receiver, which
/// crosses on its own.
fn receivers_of(function: &MirFunction) -> usize {
    usize::from(matches!(function.origin, HirOrigin::ClassMethod { .. }))
}

/// The list arguments a call of a free function writes through a conversion.
struct WrittenLists {
    /// The type of each parameter in the emitted signature.
    target_tys: Vec<TypeId>,
    /// For each argument, the caller's list and how it converts, if it does.
    lists: Vec<Option<(Place, MutListArgKind)>>,
    /// What the call pins the callee's type parameters to.
    pinned: Option<CallMonomorphization>,
    /// The type parameters the callee emits as Rust generics.
    generics: HashSet<Symbol>,
}

/// The call whose mutable-list arguments are being adapted.
struct MutListSite<'call> {
    /// The callee.
    function: &'call MirFunction,
    /// The type parameters it emits as Rust generics.
    generics: &'call HashSet<Symbol>,
    /// The type parameters the callee's parameter types are spelled with here.
    emission: &'call HashSet<Symbol>,
    /// What this call pins them to; `None` for a call that passes erased values.
    pinned: Option<&'call CallMonomorphization>,
}

/// How a mutable-list argument needs its elements treated at a call site.
///
/// A `&mut SmeltList<..>` argument only type-checks when the caller's rendered
/// element type matches the callee's, because Rust `&mut` references are
/// invariant. There are two ways to reach that state and they are opposites, so
/// the convert-in-place adapter classifies every mutable-list argument into one
/// of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MutListArgKind {
    /// The callee emits real Rust generics and its parameter is that generic
    /// list shape instantiated by this argument (`arr: &mut SmeltList<T>`
    /// receiving a `SmeltList<f64>`). Rust binds the callee's type parameter
    /// from the argument, so the elements must pass through *unconverted*:
    /// erasing them would monomorphize the callee at `SmeltUnknown` and clash
    /// with the concrete destination.
    Monomorphized,
    /// The callee renders its element at a different concrete type (typically an
    /// erased `SmeltUnknown` monomorphization). `&mut` invariance rules out a
    /// direct reborrow, so each element is converted on the way in and back out.
    Erased,
    /// The callee's element is a concrete generated UNION the caller's element
    /// injects into (`&mut SmeltList<SmeltUnion>` — `(string | Promise<string>)[]`
    /// — receiving a `string[]`, Hono's `escapeToBuffer(str, buf)`). Each element
    /// is injected on the way in and projected back to the caller's element on
    /// the way out, so the callee's writes reach the caller's list.
    UnionInjected,
}

/// How a mutable-list argument's caller-side place is spelled in Rust.
///
/// The adapter both *reads* the place's current contents into a temporary and
/// *writes* the mutated contents back, and `place_expr` renders only a read
/// expression whose shape depends on how the binding is stored. The three
/// storages need three different spellings, so mixing them up is a silent
/// miscompile rather than a type error.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MutListPlaceStorage {
    /// A forwarded `&mut` parameter of the current function: `place_expr` is the
    /// reference itself (`arr`), so the value lives behind a deref.
    Reference,
    /// A shared closure capture: `place_expr` is `(*smelt_capture_x.borrow())`,
    /// and the write needs a fresh `borrow_mut()` of the same cell.
    SharedCapture,
    /// An ordinary owned local: `place_expr` is already the value.
    Owned,
}

/// The read expression and assignment target for a mutable-list argument place.
struct MutListPlaceAccess {
    /// Expression producing an owned clone of the list currently in the place.
    read: String,
    /// Place expression the mutated list is assigned back to.
    assign_target: String,
    /// Place expression that may be borrowed mutably *for the whole call*, when
    /// that is safe. `None` for a shared capture, whose `RefCell` guard must not
    /// stay alive across the callee (a callback could re-enter the same cell and
    /// panic with "already borrowed"), so those must go through a temporary.
    mut_borrow: Option<String>,
}
