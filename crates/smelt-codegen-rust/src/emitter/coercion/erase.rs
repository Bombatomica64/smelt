//! The `erase` verbs: boxing a typed value into `SmeltUnknown`, per type, and the
//! identity keys and object forms a boxed value keeps.

use super::*;

impl FunctionEmitter<'_> {
    /// The adapter method that erases a `Map` or `Set` whose element types
    /// (key and value, or member) are `elements`.
    ///
    /// A JavaScript `Map`/`Set` is one object, so its erased form must stay the
    /// typed container, not a snapshot of it: `.into_live_smelt_unknown()`
    /// (`smelt_live_container`) stamps a hook that answers erased reads and
    /// writes from the typed store. That hook rebuilds erased keys and values
    /// through `SmeltFromUnknown`, so it is chosen only when every element type
    /// has that impl in this scope: a type the program generates, and no type
    /// parameter (a generic body does not carry the bound, a record's live view
    /// does: `recovers_type_params`). Anything else keeps the snapshot adapter,
    /// `.into_smelt_unknown()`.
    pub(super) fn container_erasure_method(
        &self,
        elements: &[TypeId],
    ) -> Result<String, EmitError> {
        let live = self.container_erases_live(elements);
        if live {
            self.note_shared_elements(elements);
        }
        Ok(if live {
            ".into_live_smelt_unknown()"
        } else {
            ".into_smelt_unknown()"
        }
        .to_owned())
    }

    /// Whether a `Map`/`Set` (or list) of `elements` erases to a live view:
    /// every element type rebuilds through `SmeltFromUnknown` in this scope
    /// (see [`Self::container_erasure_method`]).
    fn container_erases_live(&self, elements: &[TypeId]) -> bool {
        elements.iter().all(|element| {
            let mut params = HashSet::new();
            crate::generic_bindings::collect_type_param_occurrences(
                self.mir,
                *element,
                &mut params,
            );
            (params.is_empty() || self.recovers_type_params.get())
                && record::type_round_trips_unknown(self.mir, self.context, *element)
        })
    }

    /// Whether a typed list of `item`s erases to a LIVE view of itself
    /// (`SmeltList::into_live_smelt_unknown`, the runtime's `SmeltLiveList`).
    ///
    /// A JavaScript array is one object: `C.items.push(1)` through an erased
    /// class value must be seen by `Box.items`, and a typed push after the
    /// erasure by the erased handle. The view converts each element it touches
    /// through `SmeltFromUnknown`, so it is chosen under the same rule as a live
    /// `Map`/`Set` ([`Self::container_erasure_method`]); otherwise the erasure
    /// copies, as it did before.
    pub(in crate::emitter) fn list_erases_live(&self, item: TypeId) -> bool {
        self.context.demand().has(Need::LiveArrays)
            && self.context.demand().has(Need::Unknown)
            && self.container_erases_live(&[item])
    }

    /// Whether a nested list (an element of type `ty` of another list) must be
    /// erased by [`Self::erase_rendered`] rather than by its storage type's
    /// `IntoSmeltUnknown`, which copies it: the inner list is typed and has a
    /// live view, so `rows[0].push(5)` through the erased handle is the caller's
    /// `rows[0]`, or it holds functions, whose erasure is an adapter and not an
    /// impl, or it crosses as the Python list it is.
    pub(super) fn nested_list_has_its_own_erasure(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::List(item))
            if !self.list_items_render_as_unknown(ty, &self.render_scope())
                && self.list_erases_live(*item))
            || self.holds_bare_function(ty)
            || self.keeps_python_kind(ty)
    }

    /// The erasure of `smelt_value`, a nested list of type `ty` that
    /// [`Self::nested_list_has_its_own_erasure`] leaves to its storage type. A
    /// list that already stores erased elements is the erased array: it is
    /// shared where lists are linked, so `rows[0].push(5)` through either
    /// handle of `rows` is one write.
    pub(super) fn nested_list_boxed(&self, ty: TypeId) -> Result<RustExpr, EmitError> {
        let shares = self.context.demand().has(Need::ListLinks)
            && self.list_items_render_as_unknown(ty, &self.render_scope());
        Ok(self.carrier_expr(
            self.carrier()?,
            &RustExpr::chain(if shares {
                "smelt_value.into_shared_unknown()"
            } else {
                "smelt_value.into_smelt_unknown()"
            }),
        ))
    }

    /// The method that erases a typed list of `item`s to its live view:
    /// `.into_live_smelt_unknown()`, or its `_with` twin handed the element
    /// erasure when `item` erases differently from its Rust storage type's impl
    /// (`emitter::absent_value`).
    pub(super) fn list_live_erasure(&self, item: TypeId) -> Result<String, EmitError> {
        if let Some(erase) = self.element_erasure_closure(item, "smelt_value")? {
            return Ok(format!(".into_live_smelt_unknown_with({erase})"));
        }
        self.note_shared_elements(&[item]);
        Ok(".into_live_smelt_unknown()".to_owned())
    }

    /// Record that a container of `elements` is erased to its live view, which
    /// shows the containers among them as live views too.
    fn note_shared_elements(&self, elements: &[TypeId]) {
        if elements
            .iter()
            .any(|element| crate::runtime_demand::can_be_a_container(self.mir, *element))
        {
            self.context.note_emitted_need(Need::SharedContainers);
        }
    }

    /// Whether a JavaScript dictionary (`Record<string, V>`, or a property-key
    /// record) of `item`s erases to a LIVE view of itself (`SmeltLiveDict` in
    /// the runtime's `live_view.rs`) rather than a copy.
    ///
    /// A dictionary is one JavaScript object: `assignValue(result, k, v)`
    /// through an `any` parameter writes the caller's `result`, and a value the
    /// caller writes after the call is read through the erased handle. The
    /// view converts each value it touches back through `SmeltFromUnknown`, so
    /// it is chosen for the value types that have that impl in this scope
    /// (`record::type_round_trips_unknown`; a type parameter carries it as a
    /// lifted bound, or renders as the carrier). Anything else keeps the copy.
    pub(in crate::emitter) fn dict_erases_live(&self, item: TypeId) -> bool {
        self.context.demand().has(Need::LiveDicts)
            && crate::runtime_prelude::flag(self.context, "live_views") == Some(true)
            && !matches!(self.mir.types.get(item), Some(Type::Unknown))
            && record::type_round_trips_unknown(self.mir, self.context, item)
    }

    /// [`Self::dict_erases_live`] for the dictionary `operand` holds: `false`
    /// when that operand is a dictionary built fresh for this one use (a
    /// literal `{ id: i }` in a compiler temporary assigned once and read
    /// once, by this erasure). Nothing else can reach such a dictionary, so
    /// the erased copy IS the one object, and a copy keeps it an ordinary
    /// erased object whose properties the cycle collector traces (a live view
    /// is opaque to it: `a.b = b; b.a = a` through two `any` literals would
    /// leak through the view's open shape).
    pub(in crate::emitter) fn dict_erases_live_at(&self, operand: &Operand, item: TypeId) -> bool {
        self.fresh_dict_entries(operand).is_none() && self.dict_erases_live(item)
    }

    /// How many entries the dictionary literal `operand` is was written with,
    /// when that literal is built for this one use; `None` for any other operand.
    pub(super) fn fresh_dict_entries(&self, operand: &Operand) -> Option<usize> {
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand
        else {
            return None;
        };
        match self.single_assigned_temp_value(*local) {
            Some(Rvalue::Dict(entries)) if self.function.is_single_use_temp(*local) => {
                Some(entries.len())
            }
            _ => None,
        }
    }

    /// Whether `operand` is an empty dictionary literal built for this one use
    /// (`memoize({}, ..)`). It stores no getter and is no `Proxy`, so a typed
    /// read of it has nothing to view.
    pub(super) fn is_fresh_empty_dict(&self, operand: &Operand) -> bool {
        self.fresh_dict_entries(operand) == Some(0)
    }

    /// The erase closure a live dictionary view takes (`Fn(&V) -> SmeltUnknown`),
    /// from `value_wrap`, the erasure of one owned value named `smelt_value`.
    pub(in crate::emitter) fn dict_live_erase_closure(value_wrap: &RustExpr) -> String {
        format!(
            "move |smelt_value| {{ let smelt_value = ::std::clone::Clone::clone(smelt_value); {value_wrap} }}",
            value_wrap = value_wrap.delimited()
        )
    }

    /// The view of the erased object `object` as a typed dictionary of `item`s,
    /// when it stores a getter (`SmeltObject::smelt_accessor_view`): an `Option`,
    /// `None` for an object that stores none. `item_text` converts one erased
    /// `smelt_value`. Answers `None` in a program where no such object is read
    /// as a typed dictionary.
    pub(super) fn accessor_view_text(
        &self,
        object: &str,
        item_text: &str,
        item: TypeId,
    ) -> Result<Option<String>, EmitError> {
        if !self.context.demand().has(Need::AccessorDicts)
            || self.mir.types.get(item) == Some(&Type::Unknown)
        {
            return Ok(None);
        }
        let erased = self.erase_rendered(&RustExpr::path("smelt_typed").cloned_value(), item)?;
        Ok(Some(self.carrier_format(
            self.carrier()?,
            format_args!(
                "{object}.smelt_accessor_view(move |smelt_value: SmeltUnknown| {item_text}, |smelt_typed| {erased})",
                erased = erased.delimited()
            ),
        )))
    }

    /// The explicit boundary adapter that erases a typed list or string-keyed
    /// record of `item`s, as a method suffix on the container: its own
    /// `.into_smelt_unknown()` when `item` erases by its storage type's
    /// `IntoSmeltUnknown`, else `.into_smelt_unknown_with(|smelt_value| ..)`
    /// handed `value_wrap`, the element erasure this emitter chose.
    ///
    /// Either way the crossing is spelled by the runtime's adapter family
    /// (`SmeltIntoUnknownWith` beside `IntoSmeltUnknown`), never rebuilt
    /// inline, and the erased value keeps the container's JavaScript id: the
    /// adapter body is the inline rebuild it replaced, byte for byte, except
    /// that a `number[]` hole erases as the `undefined` it stands for (the
    /// `f64` impl), as the live list view already erases it.
    ///
    /// The plain form is taken for the scalars whose impl is the element
    /// erasure (`boolean`, `number` and `string`: `bool`, `f64`, `JsString`),
    /// and wherever the element erasure the emitter chose is that impl call.
    /// Anything else (a class record, a `null`-absent optional, a type
    /// parameter, a nested container) is erased element by element by the
    /// emitter, which may differ from its storage type's impl.
    pub(super) fn typed_container_adapter(&self, item: TypeId, value_wrap: &RustExpr) -> String {
        let erases_by_own_impl = matches!(
            self.mir.types.get(item),
            Some(Type::Bool | Type::Float | Type::String)
        );
        // The element erasure the emitter chose may itself be the impl
        // (a type parameter's bound, a symbol): the closure would only repeat it.
        let wrap_is_the_impl = matches!(
            value_wrap.delimited(),
            "smelt_value.into_smelt_unknown()" | "(smelt_value).into_smelt_unknown()"
        );
        if erases_by_own_impl || wrap_is_the_impl {
            ".into_smelt_unknown()".to_owned()
        } else {
            format!(
                ".into_smelt_unknown_with(|smelt_value| {value_wrap})",
                value_wrap = value_wrap.delimited()
            )
        }
    }

    /// Erase a function-typed operand to its `SmeltUnknown::Function` value.
    pub(super) fn erase_function_operand(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        // A bare function-item-as-value wrapper has a stable item key.
        // Every reference to the same named function value lowers to its
        // own closure, so erasing each one inline would build a distinct
        // `SmeltUnknown::Function` wrapper that compares unequal under
        // JavaScript reference identity (`===`). Route the erased value
        // through a per-item accessor so all references share ONE cached
        // erased value. User arrows have no key and fall through to the
        // ordinary fresh-erasure logic below.
        if let Some((key, accessor_body)) = self.function_item_erased_accessor(operand)? {
            self.context
                .minted
                .function_item_accessors
                .borrow_mut()
                .entry(key)
                .or_insert(accessor_body);
            return Ok(RustExpr::chain(format!("__smelt_fn_value_{key}()")));
        }
        if let Some(erased_call) = self.erased_call_assignment_expr(operand)? {
            return Ok(erased_call);
        }
        if let Some(Type::Function(function)) = self.mir.types.get(self.operand_ty(operand)?)
            && self.is_erased_unknown_rest_function(function)
            && !function.may_throw
        {
            let function_text = self.operand_expr(operand)?;
            return Ok(function_text.cloned_value().postfix(
                self.carrier_format(self.carrier()?, format_args!(".into_smelt_unknown()")),
            ));
        }
        let adapter = match self.rest_vector_unknown_adapter(operand)? {
            Some(adapter) => adapter,
            None => RustExpr::loose(self.carrier_format(self.carrier()?, format_args!("::std::rc::Rc::new(move |_smelt_args: Vec<SmeltUnknown>| Ok::<SmeltUnknown, {ERROR_BOX}>(SmeltUnknown::Null))"))),
        };
        Ok(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "SmeltUnknown::Function({adapter})",
                adapter = adapter.delimited()
            ),
        )))
    }

    /// Preserve constructibility when erasing an inline function expression.
    pub(in crate::emitter) fn mark_erased_inline_constructor(
        &self,
        operand: &Operand,
        erased: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        if !self.operand_is_inline_function_expression(operand)? {
            return Ok(erased);
        }
        Ok(RustExpr::atom(format!(
            "{{ let smelt_value = {erased}; if let SmeltUnknown::Function(smelt_function) = &smelt_value {{ smelt_mark_constructor(smelt_function); }} smelt_value }}",
            erased = erased.delimited()
        )))
    }

    /// Whether `operand` is an inline `function` expression's closure (its own
    /// `this`), as opposed to an arrow or a function item's value wrapper.
    pub(super) fn operand_is_inline_function_expression(
        &self,
        operand: &Operand,
    ) -> Result<bool, EmitError> {
        let Some(local) = operand.local() else {
            return Ok(false);
        };
        let Some(closure_id) = self.closure_definitions().get(&local).copied() else {
            return Ok(false);
        };
        Ok(self
            .mir
            .closures
            .get(usize::try_from(closure_id.0).unwrap_or(usize::MAX))
            .is_some_and(|closure| {
                closure.this_binding == smelt_hir::ClosureThis::Own
                    && closure.function_item_key.is_none()
                    && !closure.is_generator
                    && !matches!(self.mir.types.get(closure.return_ty), Some(Type::Future(_)))
            }))
    }

    /// The erased value an absent `Option<inner>` stands for.
    ///
    /// `undefined`, except for a regular-expression match: `match`/`exec`
    /// answer `null` when nothing matches (ECMA-262), never `undefined`, so an
    /// absent match erases to `null` (`JSON.stringify("zz".match(/\d/))` is
    /// `"null"`, and `m === null` holds through erased dataflow).
    ///
    /// Likewise a type the source writes `T | null` (`optional` is a
    /// `type_normalize::optional_with(.., Absence::Null)` id): `null` is the only absent
    /// value it holds, so at this dynamic boundary its `None` is `null`
    /// (ts-pattern's `.otherwise(() => null)` answer compared with
    /// `toEqual(null)`). `T | undefined` and optional fields stay `undefined`.
    pub(super) fn optional_absent_value(&self, optional: TypeId, inner: TypeId) -> &'static str {
        if self.mir.types.absent_is_null(optional) {
            return "SmeltUnknown::Null";
        }
        match self.mir.types.get(inner) {
            Some(Type::Class { name, .. })
                if matches!(
                    self.match_class_kind(*name),
                    Ok(Some(smelt_stdlib::StdlibClass::Match))
                ) =>
            {
                "SmeltUnknown::Null"
            }
            _ => "SmeltUnknown::Undefined",
        }
    }

    /// The erased value of the owned `value`, a `T | null | undefined` of type
    /// `ty`: each absence is the tag it stands for. `None` when `ty` holds
    /// fewer.
    pub(super) fn erased_absences(
        &self,
        value: &RustExpr,
        ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(&Type::Optional(inner, smelt_hir::Absence::Undefined)) = self.mir.types.get(ty)
        else {
            return Ok(None);
        };
        let Some(&Type::Optional(base, smelt_hir::Absence::Null)) = self.mir.types.get(inner)
        else {
            return Ok(None);
        };
        let held = RustExpr::path("smelt_value").given_up();
        let erased = self.erase_rendered(&held, base)?;
        let layers = if erased.delimited() == held.delimited() {
            value.clone()
        } else {
            value.postfix(format!(
                ".map(|smelt_held| smelt_held.map(|smelt_value| {}))",
                erased.delimited()
            ))
        };
        let call = self.carrier_format(
            self.carrier()?,
            format_args!("smelt_absences_unknown({})", layers.delimited()),
        );
        Ok(Some(RustExpr::atom(call)))
    }

    /// Re-render a typed callback local from its erased callable source when it
    /// is immediately being boxed back into `SmeltUnknown`.
    ///
    /// Generic JavaScript helpers such as Remeda's purry utilities return
    /// first-class callable values through an erased `unknown` ABI. If codegen
    /// first adapts such a value to a concrete Rust callback and then wraps that
    /// adapter back into `SmeltUnknown::Function`, the adapter's static return
    /// type can erase real dynamic shapes. Reusing the original erased call
    /// preserves the runtime callable and its result.
    pub(in crate::emitter) fn erased_call_assignment_expr(
        &self,
        operand: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand
        else {
            return Ok(None);
        };
        // Re-inlining the defining call here is only sound when its typed-callback
        // binding is *also* suppressed (see
        // `emit_call_terminator_statement`/`emit_statement`). Otherwise the binding
        // is emitted *and* the call is re-rendered at this erase site, evaluating
        // the call twice and double-moving its arguments (E0382). Pair the two
        // decisions: when the binding survives, fall through so the erase reads the
        // existing binding instead of re-inlining.
        if !self.function_call_result_dead_when_erased(*local)? {
            return Ok(None);
        }
        let mut found = None;
        for block in &self.function.blocks {
            for statement in &block.statements {
                let Statement::Assign { dest, value } = statement else {
                    continue;
                };
                if dest != local {
                    continue;
                }
                let Rvalue::ClosureCall { .. } = value else {
                    return Ok(None);
                };
                found = Some(value);
            }
        }
        let Some(value) = found else {
            for block in &self.function.blocks {
                if let Some(Terminator::Call {
                    callee, args, dest, ..
                }) = &block.terminator
                    && dest == local
                {
                    let unknown_ty = self.type_id(Type::Unknown)?;
                    return Ok(Some(self.call_expr_for_dest(callee, args, unknown_ty)?));
                }
            }
            return Ok(None);
        };
        let unknown_ty = self.type_id(Type::Unknown)?;
        Ok(Some(self.rvalue_expr_for_dest(value, unknown_ty)?))
    }

    /// Box a typed [`RenderedValue`] into the erased `SmeltUnknown` runtime form.
    ///
    /// This is the real per-`Type` mechanics behind the `erase` verb. The rendered
    /// value knows its own precedence, so erase wraps the operand itself wherever
    /// it inlines the value as a cast operand (`… as f64`) or a method receiver
    /// (`.into()`, `.into_iter()`, `.clone()`, `.into_smelt_unknown()`). For an
    /// [`Precedence::Atom`] those wraps are no-ops.
    pub(in crate::emitter) fn erase_value(
        &self,
        value: &RenderedValue,
    ) -> Result<RustExpr, EmitError> {
        let ty = value.ty();
        let value_text = value.expr();
        // `value_text` is usually already an owned temporary (an operand render clones the local
        // it reads), so take an owned copy rather than deep-copying it a second time.
        let smelt_owned_value = value_text.cloned_value();
        if self.keeps_python_kind(ty) {
            return self.python_value_crossing(
                &Self::owned_python_value(&smelt_owned_value),
                python_value::PythonCrossing::IntoErased,
            );
        }
        match self.mir.types.get(ty) {
            Some(Type::Unknown | Type::IndexedAccess { .. }) => Ok(value_text.to_owned()),
            // A mapped type is stored and rendered as its base.
            Some(Type::Mapped(base)) => {
                self.erase_value(&RenderedValue::new(value_text.to_owned(), *base))
            }
            // Unconditional, and correct for both spellings of a type
            // parameter: a monomorphized `T` converts through the
            // `IntoSmeltUnknown` bound its signature declares, and an erased one
            // is a `SmeltUnknown` whose `IntoSmeltUnknown` impl is the identity.
            // The operand twin (`erase`) has to gate the same conversion on
            // scope because it must not perturb the erased spelling's bytes.
            //
            // A lifted `T` takes the twin's bound conversion
            // (`EmitContext::bound_conversion`): the two entries must agree
            // about every `Type`, and which one a whole `T` reaches depends
            // only on whether its caller had it rendered already. The same
            // arm erases a `T` element inside a container rebuild; the
            // boundary records the conversion, and the generic decision then
            // requires every erased seam to keep identity, which is what
            // rejects such a rebuild.
            Some(Type::TypeParam { name }) => {
                self.context.note_emitted_need(Need::SharedContainers);
                let _bound_conversion = self
                    .current_function_has_type_param(*name)
                    .then(|| self.context.bound_conversion());
                if let Some(erased) = self.erased_by_policy(*name, value_text)? {
                    return Ok(erased);
                }
                // Through `smelt_into_shared_unknown`, not the plain impl: a
                // `T` bound to a mutable object (a string-keyed record) must
                // stay that one object behind the erased handle. Every
                // spelling of `T` here carries `SmeltFromUnknown` (a lifted
                // bound, or the carrier itself).
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!("({value_text}).smelt_into_shared_unknown()", value_text = value_text.delimited()))))
            }
            // As in `rendered_at_type`: erase the `void` value, but run the
            // expression that produced it.
            // A bare `null` or `undefined` erases to its own tag; `never` and
            // a missing type have no value and keep `null`.
            Some(Type::None(absence)) if !value_text.is_unit() => {
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!("{{ let _ = {value_text}; {tag} }}", value_text = value_text.delimited(), tag = Self::absent_tag(*absence)))))
            }
            Some(Type::None(absence)) => Ok(self.carrier_expr(self.carrier()?, &RustExpr::atom(Self::absent_tag(*absence)))),
            Some(Type::Never) | None if !value_text.is_unit() => {
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!("{{ let _ = {value_text}; SmeltUnknown::Null }}", value_text = value_text.delimited()))))
            }
            Some(Type::Never) | None => Ok(self.carrier_expr(self.carrier()?, &RustExpr::atom("SmeltUnknown::Null"))),
            Some(Type::Bool) => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!("SmeltUnknown::Bool({value_text})", value_text = value_text.delimited())))),
            Some(Type::BigInt) => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!("SmeltUnknown::BigInt({smelt_owned_value})", smelt_owned_value = smelt_owned_value.delimited())))),
            // A symbol erases to the carrier's `Symbol` tag with its spelling,
            // a property key to the string or symbol it names: both through the
            // runtime's own `IntoSmeltUnknown` adapter.
            Some(Type::Symbol) => Ok(smelt_owned_value.postfix(self.carrier_format(self.carrier()?, format_args!(".into_smelt_unknown()")))),
            Some(Type::PropKey) => Ok(smelt_owned_value.postfix(self.carrier_format(self.carrier()?, format_args!(".to_unknown()")))),
            Some(Type::PyValue) => {
                self.python_value_crossing(value_text, python_value::PythonCrossing::IntoErased)
            }
            Some(Type::PyInt) => Ok(smelt_owned_value.postfix(self.carrier_format(self.carrier()?, format_args!(".into_smelt_unknown()")))),
            Some(Type::Int | Type::FixedInt(_) | Type::Float) => {
                // Cast operand: a loose top-level operator must be parenthesized
                // so `as f64` does not reassociate across it.
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "SmeltUnknown::Number({} as f64)",
                    value.expr().as_cast_operand()
                ))))
            }
            Some(Type::String | Type::PyStr) => Ok(crate::rust::erased_string(value_text)),
            Some(Type::List(item)) if self.list_items_render_as_unknown(ty, &self.render_scope()) => {
                // Keep the rendered-value and operand erasure paths in agreement:
                // an already-erased generic array aliases the same backing buffer.
                // Boundary, split as in `erase`: see `crate::erased_list_alias`.
                // The helper takes the value as a call argument, so only the
                // direct wrap's method receiver needs a loose operand wrapped.
                if erased_list_alias::leaves_erased_generic(self.mir.types.get(*item)) {
                    Ok(erased_list_alias::array_alias_expr(value_text))
                } else {
                    Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                        "SmeltUnknown::Array({}.into())",
                        value.parenthesized_if_needed()
                    ))))
                }
            }
            Some(Type::List(item)) if self.list_erases_live(*item) => {
                // Genuine dynamic boundary: the live view IS the erased array
                // (see the operand-based erasure above).
                let method = self.list_live_erasure(*item)?;
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "SmeltList::clone(&{}){method}",
                    value.parenthesized_if_needed()
                ))))
            }
            Some(Type::List(item)) => {
                let value_wrap = self.erase_rendered(&RustExpr::path("smelt_value"), *item)?;
                // The list's adapter carries its own JS reference id across
                // erasure (so an erase/extract round-trip stays identity-stable,
                // e.g. the array a forEach/reduce callback receives `===` the
                // input array). The value can be a `&SmeltList<_>` (a
                // by-reference callback parameter); the adapter is implemented
                // for both.
                let adapter = self.typed_container_adapter(*item, &value_wrap);
                Ok(value.expr().postfix(self.carrier_format(self.carrier()?, format_args!("{adapter}"))))
            }
            // A source-spelled `Map` erases through its `SmeltJsMap`
            // `IntoSmeltUnknown` adapter, stamping the `__smelt_map` marker so
            // the erased value stays observable as a Map (see the operand-based
            // erasure above).
            Some(Type::JsMap(key, item)) => {
                let method = self.container_erasure_with(
                    &self.container_erasure_method(&[*key, *item])?,
                    &[*key, *item],
                )?;
                Ok(smelt_owned_value.postfix(self.carrier_format(self.carrier()?, format_args!("{method}"))))
            }
            Some(Type::Dict(key, item))
                if self.mir.types.get(*key).is_some_and(Type::is_text)
                    && self.mir.types.get(*item) == Some(&Type::Unknown) =>
            {
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "SmeltUnknown::Object(SmeltObject::from_unknown_record({smelt_owned_value}))", smelt_owned_value = smelt_owned_value.delimited()
                ))))
            }
            Some(Type::Dict(key, item))
                if self.mir.types.get(*key) == Some(&Type::String) && self.dict_erases_live(*item) =>
            {
                let value_wrap = self.erase_rendered(&RustExpr::path("smelt_value"), *item)?;
                Ok(smelt_owned_value.postfix(self.carrier_format(
                    self.carrier()?,
                    format_args!(".into_live_smelt_unknown_with({})", Self::dict_live_erase_closure(&value_wrap)),
                )))
            }
            Some(Type::Dict(key, item)) if self.mir.types.get(*key).is_some_and(Type::is_text) => {
                let value_wrap = self.erase_rendered(&RustExpr::path("smelt_value"), *item)?;
                let adapter = self.typed_container_adapter(*item, &value_wrap);
                Ok(smelt_owned_value.postfix(self.carrier_format(self.carrier()?, format_args!("{adapter}"))))
            }
            Some(Type::Dict(key, item)) if self.is_prop_key_record_key(*key) => {
                if self.mir.types.get(*item) == Some(&Type::Unknown) {
                    return Ok(value_text.postfix(".share_unknown()"));
                }
                let value_wrap = self.erase_rendered(&RustExpr::path("smelt_value"), *item)?;
                if self.dict_erases_live(*item) {
                    return Ok(value_text.postfix(self.carrier_format(
                        self.carrier()?,
                        format_args!(".into_live_smelt_unknown_with({})", Self::dict_live_erase_closure(&value_wrap)),
                    )));
                }
                Ok(value_text.postfix(format!(".to_unknown_with(|smelt_value| {value_wrap})", value_wrap = value_wrap.delimited())))
            }
            Some(Type::Dict(key, item)) => {
                let key_wrap = self.property_key_to_string_expr(&RustExpr::path("smelt_key"), *key)?;
                let value_wrap = self.erase_rendered(&RustExpr::path("smelt_value"), *item)?;
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "SmeltUnknown::Object(SmeltObject::new({}.into_iter().map(|(smelt_key, smelt_value)| ({key_wrap}, {value_wrap})).collect()))",
                    value.parenthesized_if_needed(), key_wrap = key_wrap.delimited(), value_wrap = value_wrap.delimited()
                ))))
            }
            Some(Type::Class { name, .. }) if self.is_regexp_class_symbol(*name)? => {
                Ok(smelt_owned_value.postfix(self.carrier_format(self.carrier()?, format_args!(".into_smelt_unknown()"))))
            }
            // A concrete match value crossing into a dynamic `unknown` boundary
            // is erased through the single explicit `IntoSmeltUnknown` adapter,
            // reproducing the JavaScript match-array-with-properties shape.
            Some(Type::Class { name, .. }) if self.is_match_class_symbol(*name)? => {
                Ok(smelt_owned_value.postfix(self.carrier_format(self.carrier()?, format_args!(".into_smelt_unknown()"))))
            }
            // See the operand-form arm: the fetch types erase through their own
            // adapter rather than through the declared-field record builder.
            Some(Type::Class { .. }) if self.is_fetch_runtime_class_type(ty)? => {
                Ok(smelt_owned_value.postfix(self.carrier_format(self.carrier()?, format_args!(".into_smelt_unknown()"))))
            }
            Some(Type::Class { name, .. })
                if self.is_erased_class_type(ty) && self.stdlib_class_of_symbol(*name)? == Some(smelt_stdlib::StdlibClass::Date) =>
            {
                Ok(self.date_unknown_identity_expr(value_text)?)
            }
            Some(Type::Class { .. }) if self.is_erased_class_type(ty) => Ok(value_text.to_owned()),
            Some(Type::Class { .. }) => self.class_unknown_object_expr(value_text, ty),
            Some(Type::Set(item)) => {
                // See the sibling `Type::Set` arm above.
                let method =
                    self.container_erasure_with(&self.container_erasure_method(&[*item])?, &[*item])?;
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "{}{method}",
                    value.expr().cloned_value().tight()
                ))))
            }
            Some(Type::Tuple(items)) => {
                let values = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        self.erase_rendered(
                            &value.expr().postfix(format!(".{index}")).cloned_value(),
                            *item,
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?
                    .join(", ");
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!("SmeltUnknown::Array(vec![{values}].into())"))))
            }
            Some(Type::Optional(inner, _)) => {
                let owned = value.expr().cloned_value();
                if let Some(erased) = self.erased_absences(&owned, ty)? {
                    return Ok(erased);
                }
                let value_wrap =
                    self.erase_rendered(&RustExpr::path("smelt_value").given_up(), *inner)?;
                let absent = self.optional_absent_value(ty, *inner);
                Ok(RustExpr::postfix_on(value.expr(), self.carrier_format(self.carrier()?, format_args!(
                    "{}.map_or({absent}, |smelt_value| {value_wrap})",
                    value.expr().cloned_value().tight(), value_wrap = value_wrap.delimited()
                ))))
            }
            Some(Type::Function(function)) => self.erase_function_value(value_text, function, value),
            Some(Type::Union(_)) if self.concrete_union_members(ty).is_some() => {
                self.erased_union(ty, value_text)
            }
            Some(Type::Union(_)) => Ok(value_text.to_owned()),
            Some(Type::Future(item)) => self.promise_future_unknown_expr(value_text, *item),
            // Genuine dynamic boundary: a generator crossing into source
            // `unknown` is a live resumable state machine that no concrete
            // type, generated union, or scoped generic can represent on the
            // erased side. The runtime's `into_erased` reproduces the
            // JavaScript iterator protocol (`next` → `{ value, done }` steps)
            // over the same shared state machine.
            Some(Type::Generator { .. }) => {
                self.erased_generator(&value.expr().cloned_value(), ty)
            }
            Some(Type::GeneratorResult { yield_ty, return_ty }) => {
                self.erased_iterator_result_expr(&RustExpr::opaque(value.parenthesized_if_needed()), *yield_ty, *return_ty)
            }
        }
    }

    /// An iterator result as the `{ value, done }` object JavaScript hands out.
    fn erased_iterator_result_expr(
        &self,
        result_text: &RustExpr,
        yield_ty: TypeId,
        return_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let yielded = self.erase_rendered(&RustExpr::path("smelt_value"), yield_ty)?;
        let returned = if return_ty == self.none_ty {
            self.carrier_expr(self.carrier()?, &RustExpr::undefined())
        } else {
            self.erase_rendered(&RustExpr::path("smelt_value"), return_ty)?
        };
        let object = |value: &RustExpr, done: bool| {
            format!(
                "SmeltUnknown::Object(SmeltObject::new(Vec::from([(\"value\".to_owned(), {value}), (\"done\".to_owned(), SmeltUnknown::Bool({done}))])))",
                value = value.delimited()
            )
        };
        let (yielded, returned) = (object(&yielded, false), object(&returned, true));
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "match {} {{ SmeltGeneratorResult::Yielded(smelt_value) => {yielded}, SmeltGeneratorResult::Complete(smelt_value) => {returned} }}",
            result_text.cloned_value().delimited()
        ))))
    }

    /// The erased tag of the absent value `absence`.
    pub(in crate::emitter) const fn absent_tag(absence: smelt_hir::Absence) -> &'static str {
        match absence {
            smelt_hir::Absence::Undefined => "SmeltUnknown::Undefined",
            smelt_hir::Absence::Null => "SmeltUnknown::Null",
        }
    }

    /// The erased `null` tag of `SmeltUnknown`.
    ///
    /// This is the canonical boxed *value* `null`: a bare `null` value the
    /// source spelled, the default of an erased target. It is
    /// NOT the answer for a property that does not exist — JavaScript
    /// distinguishes the two, and `===`/`Object.is` see the difference, so an
    /// absent property asks for [`Self::absent_value`] instead. Keeping
    /// the variant text here means callers outside the seam never spell
    /// `SmeltUnknown::Null` by hand; they ask for the null tag by intent.
    pub(in crate::emitter) fn null_value(&self) -> Result<RustExpr, EmitError> {
        Ok(self.carrier_expr(self.carrier()?, &RustExpr::atom("SmeltUnknown::Null")))
    }

    /// The erased tag for a property that is ABSENT.
    ///
    /// Reading a property an object does not have evaluates to `undefined` in
    /// JavaScript, never to `null`: `instance['nope']` must compare `!== null`
    /// and `=== undefined`. Absence and the `null` value are different values, so
    /// they get different helpers and callers state which one they mean.
    pub(in crate::emitter) fn absent_value(&self) -> Result<RustExpr, EmitError> {
        Ok(self.carrier_expr(self.carrier()?, &RustExpr::undefined()))
    }

    /// Wrap a live concrete future in an erased, cloneable promise handle.
    ///
    /// The source future remains the only owner of the async computation; the
    /// `SmeltPromise` stores it behind shared state so erased identity and later
    /// awaits observe the same resolved value. The concrete future expression is
    /// evaluated before the `async move` block so callback captures owned by an
    /// outer `Fn` closure are not moved into the returned promise task.
    pub(in crate::emitter) fn promise_future_unknown_expr(
        &self,
        future_text: &RustExpr,
        item_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let value_text = self.erase_rendered(&RustExpr::path("smelt_value"), item_ty)?;
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let smelt_future = {future_text}; SmeltUnknown::Promise(smelt_future.smelt_promise_with(move |smelt_value| {value_text})) }}", future_text = future_text.delimited(), value_text = value_text.delimited()
        ))))
    }

    /// Box an iterator of already-rendered `String` values into a `SmeltUnknown`
    /// string array, owning the per-element `SmeltUnknown::String` construction.
    ///
    /// `value_iter_text` must evaluate to something iterable yielding owned
    /// `String`s (e.g. a `Vec<String>` or a chained iterator). Callers that have
    /// produced a list of strings and need the erased array form route through
    /// here instead of writing the `SmeltUnknown::Array(..)` / `SmeltUnknown::String`
    /// variants themselves.
    pub(in crate::emitter) fn erase_string_array_expr(
        &self,
        value_iter_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "SmeltUnknown::Array({value_iter_text}.into_iter().map(|smelt_value| SmeltUnknown::String(smelt_value.into())).collect())", value_iter_text = value_iter_text.tight()
        ))))
    }

    /// Box an already-`f64` numeric expression into a `SmeltUnknown` number,
    /// owning the `SmeltUnknown::Number` construction.
    ///
    /// Unlike [`erase_rendered`](Self::erase_rendered) for `Int`/`Float`,
    /// this assumes `value_text` already evaluates to an `f64` and so adds no
    /// `as f64` cast. Use it where the numeric value was already coerced to
    /// `f64` before crossing the seam.
    pub(in crate::emitter) fn erase_f64_expr(
        &self,
        value_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "SmeltUnknown::Number({value_text})",
                value_text = value_text.delimited()
            ),
        )))
    }

    /// Box a fixed list of already-erased element expressions into a
    /// `SmeltUnknown` array.
    ///
    /// `elements_text` is the comma-joined Rust text of elements that have each
    /// already crossed the seam (e.g. via [`erase`](Self::erase)). This owns the
    /// outer `SmeltUnknown::Array(vec![..].into())` construction so literal-array
    /// erase paths need not spell the variant.
    pub(in crate::emitter) fn erase_array_expr(
        &self,
        elements_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "SmeltUnknown::Array(vec![{elements_text}].into())",
                elements_text = elements_text.delimited()
            ),
        )))
    }

    /// Box a fixed set of already-erased `(key, value)` entry expressions into a
    /// `SmeltUnknown` object.
    ///
    /// `entries_text` is the comma-joined Rust text of `(K, SmeltUnknown)`
    /// tuples, `K` being this body's string type, whose values have already crossed the seam. This owns the outer
    /// `SmeltUnknown::Object(SmeltObject::new(..))` construction so literal-object
    /// erase paths need not spell the variant.
    pub(in crate::emitter) fn erase_object_expr(
        &self,
        entries_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "SmeltUnknown::Object(SmeltObject::new(Vec::<({}, _)>::from([{entries_text}])))",
                self.text_type_name(),
                entries_text = entries_text.delimited(),
            ),
        )))
    }

    /// Mark a timestamp-backed `Date` only when it crosses an erased value boundary.
    ///
    /// Internally dates stay as numeric timestamps for compact date arithmetic. The
    /// marker preserves JavaScript object identity for later dynamic `instanceof Date`
    /// checks without changing ordinary typed Date storage or comparisons.
    fn date_unknown_identity_expr(&self, value_text: &RustExpr) -> Result<RustExpr, EmitError> {
        // `value_text` is usually already an owned temporary (an operand render clones the local
        // it reads), so take an owned copy rather than deep-copying it a second time.
        let smelt_owned_value = value_text.cloned_value();
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "match {smelt_owned_value} {{ SmeltUnknown::Object(smelt_value) if smelt_value.contains_key(\"{SMELT_DATE}\") => SmeltUnknown::Object(smelt_value), SmeltUnknown::Number(smelt_value) => SmeltUnknown::Object(SmeltObject::new(Vec::from([(\"{SMELT_DATE}\".to_owned(), SmeltUnknown::Number(smelt_value))]))), smelt_value => smelt_value }}", smelt_owned_value = smelt_owned_value.delimited()
        ))))
    }

    /// Whether an interface field is declared `p: T | null`: it admits `null`
    /// and can never be absent, so its empty `Option` is `null`.
    ///
    /// Read from the interface's `FieldDecodeFacts`; a class records none, and
    /// its field says so through its type instead (a `T | null` type id,
    /// `TypeInterner::absent_is_null`).
    pub(in crate::emitter) fn field_absent_is_null(&self, owner: Symbol, field: Symbol) -> bool {
        self.mir
            .interfaces
            .iter()
            .find(|interface| interface.name == owner)
            .is_some_and(|interface| {
                interface
                    .decode_facts
                    .iter()
                    .any(|facts| facts.name == field && facts.admits_null && !facts.may_be_absent)
            })
    }

    /// The effective fields of the class or interface named `name`, at their
    /// declared types (empty when `name` is neither).
    pub(in crate::emitter) fn class_or_interface_fields(&self, name: Symbol) -> Vec<MirField> {
        crate::classes::find_class(self.mir, name)
            .map(|class| self.class_fields(class))
            .or_else(|| {
                self.mir
                    .interfaces
                    .iter()
                    .find(|interface| interface.name == name)
                    .map(|interface| {
                        crate::classes::effective_interface_fields(self.mir, interface)
                    })
            })
            .unwrap_or_default()
    }

    /// One statement per own-property field of the record `target` (named
    /// `record`), each pushing that field's erased entry onto
    /// `smelt_object_entries` from the value bound as `smelt_object_value`,
    /// paired with the property's source spelling.
    ///
    /// A statement may push nothing: an optional property that is absent has
    /// no key. Both erasures of a record are built from these statements, so
    /// they agree field by field: the snapshot view
    /// ([`Self::class_unknown_object_expr`]) runs them all, and a live record
    /// (`emitter::live_view`) runs the one a key names.
    pub(in crate::emitter) fn record_view_field_statements(
        &self,
        target: TypeId,
        record: Symbol,
    ) -> Result<Vec<(String, String)>, EmitError> {
        let name = &record;
        // Field types at the value's own type arguments: `LazyMany<R>` stores
        // `next: SmeltList<R>`, not the declaration's `SmeltList<T>`, and each
        // field erases by what it holds here. Judging the declared `T` against
        // this render scope mistook an in-scope `R` list for an erased one
        // (E0277 `SmeltArray: From<SmeltList<R>>`).
        //
        // A callable field keeps its DECLARED type: which of its parameters
        // the stored `Rc<dyn Fn>` takes by shared reference is decided on the
        // declaration (`&T`), and the erasure adapter must call it with that
        // ABI whatever `T` is bound to here.
        let declared_fields = self.class_or_interface_fields(*name);
        let mut fields = match self.structural_record_fields(target) {
            Some(substituted) if substituted.len() == declared_fields.len() => substituted
                .into_iter()
                .zip(&declared_fields)
                .map(|(mut field, declared)| {
                    if matches!(self.mir.types.get(declared.ty), Some(Type::Function(_))) {
                        field.ty = declared.ty;
                    }
                    field
                })
                .collect(),
            _ => declared_fields,
        };

        // A reference class stores its fields inside the shared `Rc<RefCell<Inner>>`
        // cell, so erasing one to a plain object must read each field through
        // `.0.borrow()` rather than a direct named-field access against the
        // newtype.
        let field_base = if self.is_reference_class_type(target) {
            RustExpr::chain("smelt_object_value.0.borrow()")
        } else {
            RustExpr::path("smelt_object_value")
        };
        // The place of one stored field: through the cell borrow, or through
        // the accessor of a view target (`crate::structural_views`), whose
        // handle has no cell of its own type to borrow.
        let field_place = |field: Symbol, field_name: &str| -> Result<RustExpr, EmitError> {
            if self.is_view_target_type(target)
                || self.field_view_accessors(target, field).is_some()
            {
                return Ok(RustExpr::atom(self.reference_field_read_place(
                    "smelt_object_value",
                    target,
                    field,
                )?));
            }
            Ok(field_base.postfix(format!(".{field_name}")))
        };
        // A statics frame's fields are its class's static fields, read and
        // written live through the class value's hooks
        // (`emitter::statics_frame`), never copied into the object.
        let frame = self.is_statics_frame_class(*name);
        let error_base = self.error_base_name(*name);
        if error_base.is_some()
            && let Some(class) = crate::classes::find_class(self.mir, *name)
        {
            crate::classes::place_error_name(self.mir, class, &mut fields);
        }
        // A method's virtual slot (the stored closure a polymorphic class
        // dispatches through, `virtual_slots`) is not an own property in
        // JavaScript: the method lives on the prototype, and the erased
        // object answers it from its `__smelt_method:` prototype entries
        // with the class-wide identity (`a.bark === b.bark`). A slot listed
        // here shadowed them with a closure minted per instance. A method
        // with no bridged prototype entry keeps its slot.
        let proto_entries_present =
            crate::classes::find_class(self.mir, *name).is_some_and(|class| {
                crate::class_proto::class_has_proto_entries(self.mir, self.context, class)
            });
        let method_on_prototype = |field: Symbol| {
            proto_entries_present
                && self.is_virtual_method_storage_field(target, field)
                && self
                    .find_class_method_function(*name, field)
                    .is_some_and(|function| {
                        crate::class_proto::method_is_proto_eligible(
                            self.mir,
                            self.context,
                            *name,
                            function,
                        )
                    })
        };
        fields
            .iter()
            .filter(|field| !frame && field.visibility.is_own_property())
            .filter(|field| !method_on_prototype(field.name))
            .map(|declared_field| {
                // A redeclared field is read at the type its level stores
                // it at (`redeclared_field`).
                let mut stored_field = declared_field.clone();
                if let Some(stored) = self.redeclared_field_storage(target, declared_field.name) {
                    stored_field.ty = stored;
                }
                let field = &stored_field;
                let source_name = self.symbol_source_name(field.name)?;
                let statement: Result<String, EmitError> = (|| {
                    let field_name = self.context.names().field_text(self.mir, field.name);
                    // An error's `name` is inherited from its built-in base's
                    // prototype unless a constructor assigned one: own, and
                    // enumerable, only then. The erased record answers an absent
                    // `name` from its `__smelt_error` marker, so a `name` still
                    // equal to the base's is left to it rather than listed by
                    // `Object.keys`, a spread or `Object.assign` (which copied it
                    // onto es-toolkit's cloned error).
                    if let Some(base) = &error_base
                        && source_name == "name"
                        && matches!(self.mir.types.get(field.ty), Some(Type::String))
                    {
                        let read = field_place(field.name, &field_name)?.cloned_value();
                        let field_value = self.erase_rendered(&read, field.ty)?;
                        return Ok(format!(
                            "if {read} != {base:?} {{ smelt_object_entries.push(({source_name:?}.to_owned(), {field_value})); }}",
                            read = read.delimited(),
                            field_value = field_value.delimited()
                        ));
                    }
                    if self.reads_accessor(target, field.name) {
                        let slot = RustExpr::field_on(&field_base, format!("{field_base}.{field_name}", field_base = field_base.tight()));
                        return self.accessor_property_statement(*name, field, &slot);
                    }
                    let stored = field_place(field.name, &field_name)?.cloned_value();
                    // A callable field is erased at the ABI its class declares
                    // (above). One a generic base stores is bridged to it.
                    let optional_read = if matches!(self.mir.types.get(field.ty), Some(Type::Function(_))) {
                        self.record_slot_read_at_substituted_abi(&stored, target, field)?
                            .unwrap_or(stored)
                    } else {
                        self.slot_read_at_substituted_abi(stored, target, field.name)?
                    };
                    // A field stored with its presence keeps exactly the keys
                    // the record carries: an absent one is omitted, a present
                    // `undefined` erases to `undefined`.
                    if crate::presence_storage::is_presence_field(self.mir, *name, field.name) {
                        let storage = if self.is_view_target_type(target) {
                            self.presence_storage_place(
                                &RustExpr::path("smelt_object_value"),
                                target,
                                field.name,
                                false,
                            )?
                        } else {
                            field_place(field.name, &field_name)?
                        };
                        let present_ty = crate::presence_storage::stored_value_type(self.mir, field.ty);
                        let field_value = self.erase_rendered(&RustExpr::path("smelt_value"), present_ty)?;
                        return Ok(format!(
                            "if {present} {{ smelt_object_entries.push(({source_name:?}.to_owned(), match {read} {{ Some(smelt_value) => {field_value}, None => SmeltUnknown::Undefined }})); }}",
                            present = crate::presence_storage::is_present_expr(&storage).delimited(),
                            read = crate::presence_storage::read_place(&storage).cloned_value().delimited(),
                            field_value = field_value.delimited()
                        ));
                    }
                    if let Some(&Type::Optional(inner, _)) = self.mir.types.get(field.ty) {
                        let field_value = self.erase_rendered(&RustExpr::path("smelt_value"), inner)?;
                        // A `p: T | null` field holds `null` when its `Option` is
                        // empty, so its key is present with a `null` value; an
                        // absent `undefined` is omitted, as JavaScript omits it.
                        if self.field_absent_is_null(*name, field.name)
                            || self.mir.types.absent_is_null(field.ty)
                        {
                            return Ok(self.carrier_format(self.carrier()?, format_args!(
                                "smelt_object_entries.push(({source_name:?}.to_owned(), match {optional_read} {{ Some(smelt_value) => {field_value}, None => SmeltUnknown::Null }}));", optional_read = optional_read.delimited(), field_value = field_value.delimited()
                            )));
                        }
                        if !crate::presence_storage::omits_empty(self.mir, *name, field) {
                            return Ok(self.carrier_format(self.carrier()?, format_args!(
                                "smelt_object_entries.push(({source_name:?}.to_owned(), {optional_read}.map(|smelt_value| {field_value}).unwrap_or_default()));", optional_read = optional_read.tight(), field_value = field_value.delimited()
                            )));
                        }
                        return Ok(format!(
                            "if let Some(smelt_value) = {optional_read} {{ smelt_object_entries.push(({source_name:?}.to_owned(), {field_value})); }}", optional_read = optional_read.delimited(), field_value = field_value.delimited()
                        ));
                    }
                    let field_value = if let Some(value) =
                        self.virtual_method_storage_field_expr(target, target, field.name)?
                    {
                        self.erase_rendered(&value, field.ty)?
                    } else if self.is_reference_class_type(target) {
                        // Reading through `.0.borrow()` yields a `Ref` guard; the value
                        // must be cloned out rather than moved.
                        self.erase_rendered(&optional_read, field.ty)?
                    } else {
                        self.erase_rendered(
                            &RustExpr::field_on(&field_base, format!("{field_base}.{field_name}", field_base = field_base.tight())),
                            field.ty,
                        )?
                    };
                    Ok(format!(
                        "smelt_object_entries.push(({source_name:?}.to_owned(), {field_value}));", field_value = field_value.delimited()
                    ))
                })();
                Ok((source_name.to_owned(), statement?))
            })
            .collect()
    }

    /// Wrap a generated class or interface value into an erased object.
    ///
    /// TypeScript structural objects often reach erased helper surfaces through
    /// callbacks. Preserving their known fields keeps those values observable
    /// after the type is widened to `unknown` instead of silently replacing the
    /// object with an empty map.
    fn class_unknown_object_expr(
        &self,
        value_text: &RustExpr,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // Re-entering the same record (`friends?: P[]`) cannot expand inline
        // forever, and the value must not vanish: a function of its own erases
        // the nested value, the struct's generated `IntoSmeltUnknown` impl
        // unless its Rust type misreads an absent value it holds.
        if self
            .conversions
            .record_conversion_stack
            .borrow()
            .contains(&target)
        {
            if let Some(erased) = self.hoisted_erasure(target, value_text)? {
                return Ok(erased);
            }
            return Ok(RustExpr::chain(format!(
                "IntoSmeltUnknown::into_smelt_unknown({})",
                value_text.delimited()
            )));
        }
        let Some(Type::Class { name, .. }) = self.mir.types.get(target) else {
            return Ok(self.carrier_expr(self.carrier()?, &RustExpr::atom("SmeltUnknown::Null")));
        };
        // A live record is erased by its own impl: the view it hands out reads
        // and writes the record itself (`emitter::live_view`).
        if self.is_live_record_type(target) || self.is_view_target_type(target) {
            return Ok(RustExpr::chain(format!(
                "IntoSmeltUnknown::into_smelt_unknown({})",
                value_text.delimited()
            )));
        }
        // A polymorphic handle may hold an instance of a subclass, which erases
        // as that subclass: its generated `IntoSmeltUnknown` dispatches to the
        // concrete cell (`crate::class_polymorphism`).
        if self.context.is_polymorphic_class(*name) {
            return Ok(RustExpr::chain(format!(
                "IntoSmeltUnknown::into_smelt_unknown({})",
                value_text.cloned_value().delimited()
            )));
        }
        // A handle of a widened class may be a view, whose own cell is empty: it
        // erases as the object it stands for (`crate::class_widening`).
        if crate::class_widening::handle_may_be_view(self.mir, self.context, target) {
            let handle = RustExpr::path("smelt_object_handle");
            let own = self.concrete_class_unknown_object_expr(&handle, target)?;
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_object_handle = {value}; match smelt_object_handle.smelt_view() {{ Some(smelt_view) => smelt_view.smelt_erase(), None => {own} }} }}",
                value = value_text.delimited(),
                own = own.delimited(),
            )));
        }
        self.concrete_class_unknown_object_expr(value_text, target)
    }

    /// The erased object of the class instance `value_text` of type `target`
    /// projected as an instance of exactly that class (the field-wise
    /// projection [`Self::class_unknown_object_expr`] answers for every class
    /// but a polymorphic handle, and the one a polymorphic hierarchy's
    /// concrete cell erases through, see `crate::class_polymorphism`).
    pub(in crate::emitter) fn concrete_class_unknown_object_expr(
        &self,
        value_text: &RustExpr,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(target) else {
            return Ok(self.carrier_expr(self.carrier()?, &RustExpr::atom("SmeltUnknown::Null")));
        };
        // A live class is erased by its own impl, as a live record is
        // (`emitter::live_view::live_classes`).
        if self.context.is_live_class(*name) {
            return Ok(if self.context.is_polymorphic_class(*name) {
                value_text.postfix(format!(
                    ".{}()",
                    crate::class_polymorphism::PROJECTED_ERASURE_METHOD
                ))
            } else {
                RustExpr::chain(format!(
                    "IntoSmeltUnknown::into_smelt_unknown({})",
                    value_text.delimited()
                ))
            });
        }
        let conversion_entry =
            helper_reservation::push_entry(&self.conversions.record_conversion_stack, target);
        let entries_result = self.record_view_field_statements(target, *name);
        drop(conversion_entry);
        let mut statements: Vec<String> = entries_result?
            .into_iter()
            .map(|(_, statement)| statement)
            .collect();
        // What the object keeps in place of a field's value, as the record's
        // `IntoSmeltUnknown` lists it (`crate::stray_storage`).
        if self.context.strays().stores_any(*name) && self.is_reference_class_type(target) {
            statements.push(
                "smelt_stray_overlay(::std::rc::Rc::as_ptr(&smelt_struct_value.0).cast::<()>() as usize, &mut smelt_object_entries);"
                    .to_owned(),
            );
        }
        let entries = statements.join(" ");

        let host_markers = self.identity_markers(target, *name)?;
        self.unknown_object_with_markers(value_text, target, *name, &entries, &host_markers)
    }

    /// The statements that push what identifies an erased instance of `name`
    /// beside its class: its host bases' markers and its statics frames.
    fn identity_markers(&self, target: TypeId, name: Symbol) -> Result<String, EmitError> {
        // Inject a hidden provenance marker so an erased class instance is
        // distinguishable from a plain object of the same shape. The marker is
        // VISIBLE to structural equality (so a class instance is not `==` to an
        // equal-shape plain object) but INVISIBLE to key enumeration / JSON via the
        // `__smelt_class` filters, and drives the `"__smelt_proto:class"` sentinel in
        // `smelt_prototype_sentinel`.
        // A user class whose base chain reaches a modeled host object (e.g.
        // `class File extends Blob`) IS an instance of that host in JavaScript, so
        // its erased record carries the host base's identity marker(s). This keeps
        // `value instanceof Blob` (a marker check on the erased value) honest for
        // host subclasses — including override classes assigned into a
        // `globalThis.<Name>` slot — without any globalThis special-casing.
        let mut host_markers = String::new();
        for (marker, value_text) in self.host_base_markers(name)? {
            use std::fmt::Write as _;
            // `marker` is a fixed `__smelt_*` identifier, so wrap it in explicit
            // quotes rather than Debug-formatting it into a Rust string literal.
            let _ = write!(
                host_markers,
                "smelt_object_entries.push((\"{marker}\".to_owned(), {value_text})); "
            );
        }
        // A per-evaluation class's statics frame erases to its class value,
        // and an instance of one carries the identity of its frame
        // (`emitter::statics_frame`).
        host_markers
            .push_str(&self.statics_frame_markers(name, self.is_reference_class_type(target))?);
        Ok(host_markers)
    }

    /// The statement that pushes the class marker of an erased instance of
    /// `name`; empty for a record and a class value.
    fn class_marker(&self, target: TypeId, name: Symbol) -> Result<String, EmitError> {
        // The marker VALUE is the class name, not a bare `true`. JavaScript exposes
        // `instance.constructor`, and es-toolkit `isEqualWith` gates instance
        // comparison on `areObjectsEqual(a.constructor, b.constructor)` — with no
        // name recorded, two instances of DIFFERENT classes both answered
        // `undefined` for `.constructor`, `Object.is(undefined, undefined)` held,
        // and they compared equal. `smelt_get_object_field` reads the name back to
        // intern one constructor value per class.
        //
        // An INTERFACE-backed record is not a class instance: in JavaScript it is
        // an ordinary object literal, with no constructor and no prototype to
        // report. Stamping it would make `{ a: 1 }` typed as `{ a: number }`
        // unequal to the same plain object and give it a bogus `.constructor`.
        // The interface's own generated `IntoSmeltUnknown` (see
        // `emit_record_into_smelt_unknown_impl`) already omits the marker; this
        // inline adapter must agree, or the same value erases two different ways
        // depending on which path the emitter took.
        Ok(
            if self.is_interface_record_type(target) || self.is_statics_frame_class(name) {
                String::new()
            } else if self.context.carries_class_identity(name) {
                // The instance names the class it was constructed as, which an
                // upcast keeps (`crate::class_identity`).
                let tag_base = if self.is_reference_class_type(target) {
                    "smelt_struct_value.0.borrow()"
                } else {
                    "smelt_struct_value"
                };
                self.carrier_format(self.carrier()?, format_args!(
                "smelt_object_entries.push((\"{SMELT_CLASS}\".to_owned(), SmeltUnknown::String({tag_base}.{field}.into()))); ",
                field = crate::class_identity::CLASS_IDENTITY_FIELD
            ))
            } else {
                let class_name = self.symbol_source_name(name)?;
                self.carrier_format(self.carrier()?, format_args!(
                "smelt_object_entries.push((\"{SMELT_CLASS}\".to_owned(), SmeltUnknown::String({class_name:?}.into()))); "
            ))
            },
        )
    }

    /// The statement that pushes the prototype members of an instance of
    /// `name`; empty when it has none.
    fn prototype_entries(&self, name: Symbol) -> String {
        match crate::classes::find_class(self.mir, name) {
            Some(class)
                if crate::class_proto::class_has_proto_entries(self.mir, self.context, class) =>
            {
                format!(
                    "smelt_object_entries.extend(smelt_struct_value.{method}()); ",
                    method = crate::class_proto::PROTO_ENTRIES_METHOD,
                )
            }
            _ => String::new(),
        }
    }

    /// The erased view of `self`, an instance of the live class `name`
    /// (`emitter::live_view::live_classes`): the data is read from the
    /// instance, and the store fills on first use with what the runtime keeps
    /// about the object.
    pub(crate) fn live_class_erasure_text(&self, name: Symbol) -> Result<String, EmitError> {
        let args = crate::structural_views::record_type_params(self.mir, name)
            .into_iter()
            .map(|param| self.type_id(Type::TypeParam { name: param }))
            .collect::<Result<Vec<_>, _>>()?;
        let target = self.mir.types.intern_late(Type::Class { name, args });
        Ok(self.carrier_format(self.carrier()?, format_args!(
            "SmeltUnknown::Object(SmeltObject::lazy_with_id({id}, {{ let smelt_struct_value = self.clone(); move || {{ let mut smelt_object_entries = Vec::<(String, SmeltUnknown)>::new(); {identity}{class}{proto}smelt_object_entries }} }}).smelt_with_live(self))",
            id = crate::function_identity::reference_object_id(self.context, name, "self"),
            identity = self.identity_markers(target, name)?,
            class = self.class_marker(target, name)?,
            proto = self.prototype_entries(name),
        )))
    }

    /// The erased object itself, once its field entries and host markers are rendered.
    fn unknown_object_with_markers(
        &self,
        value_text: &RustExpr,
        target: TypeId,
        name: Symbol,
        entries: &str,
        host_markers: &str,
    ) -> Result<RustExpr, EmitError> {
        let class_marker = self.class_marker(target, name)?;
        // A reference record's JS identity is its shared cell, so every erasure
        // of any handle on that cell must produce the same object id — otherwise
        // `const b = a; erase(a) === erase(b)` (and `expect(x).toBe(obj)` after a
        // mutation) is false for what is one object. A by-value record has no
        // identity to preserve and keeps minting a fresh id per erasure.
        //
        // The reference view also holds the live handle, so narrowing it back
        // yields this instance rather than a rebuilt copy (`reference_origin`).
        let object_id =
            crate::function_identity::reference_object_id(self.context, name, "smelt_struct_value");
        let object_ctor = if self.is_reference_class_type(target) {
            crate::reference_origin::with_origin_expr(
                &format!("SmeltObject::with_id({object_id}, smelt_object_entries)"),
                "smelt_struct_value",
            )
        } else if crate::json_extras::has_field(self.mir, self.context, name) {
            // The record's undeclared properties follow its declared ones
            // (`crate::json_extras`), as its `IntoSmeltUnknown` lists them.
            self.carrier_expr(
                self.carrier()?,
                &RustExpr::atom(format!(
                    "{{ let smelt_object = SmeltObject::new(smelt_object_entries); for (smelt_key, smelt_value) in smelt_struct_value.{}.clone().into_entries() {{ smelt_object.insert(smelt_key, smelt_value); }} smelt_object }}",
                    crate::json_extras::EXTRAS_FIELD
                )),
            )
        } else {
            self.carrier_expr(
                self.carrier()?,
                &RustExpr::atom("SmeltObject::new(smelt_object_entries)"),
            )
        };
        // A class instance keeps its methods across the erasure seam, as
        // prototype-carried members (`__smelt_proto:<name>`). Without them an
        // erased instance answered `undefined` for every method read and the
        // erased call site substituted a fabricated default. Interfaces have no
        // method bodies to bind, so they contribute nothing here — which is why
        // this consults `mir.classes` rather than the record type.
        let proto_entries = self.prototype_entries(name);
        // Own-property methods take their field's place among the own keys
        // (`class_proto::class_own_methods_method`).
        let own_and_proto_entries = match crate::classes::find_class(self.mir, name) {
            Some(class) if crate::class_proto::class_has_own_methods(self.mir, class) => format!(
                "smelt_insert_own_methods(&mut smelt_object_entries, smelt_struct_value.{method}()); {proto_entries}",
                method = crate::class_proto::OWN_METHODS_METHOD,
            ),
            _ => proto_entries,
        };
        // A reference-class view forwards property writes to the instance
        // (see `view_write_through`); the generated `into_smelt_unknown`
        // installs the same hook.
        let write_through = match crate::classes::find_class(self.mir, name) {
            Some(class)
                if crate::reference_storage::field_setter_host(self.mir, self.context, class)
                    .is_some() =>
            {
                view_write_through::erased_view_entry_expr(
                    &RustExpr::path("smelt_struct_value"),
                    "smelt_object_entries",
                    view_write_through::has_live_callable_fields(
                        self.mir,
                        self.context.program_reads_this(),
                        &self.class_fields(class),
                    ),
                )
            }
            _ => RustExpr::opaque(""),
        };
        // A NON-GENERIC reference record builds its snapshot on first use: the
        // view already holds the live handle, and a value carried across an
        // erased ABI and narrowed straight back never reads the snapshot at
        // all (`lazy_view`). A generic one stays eager, because the `'static`
        // boxed builder could not name its type parameters.
        if self.is_reference_class_type(target)
            && self.rust_shape(target)? != RustShape::GenericClass
        {
            let lazy = crate::lazy_view::lazy_reference_object_expr(
                &RustExpr::chain(object_id),
                &format!(
                    "{entries} {host_markers}{class_marker}{own_and_proto_entries}{write_through}",
                    write_through = write_through.delimited()
                ),
                "smelt_struct_value",
            );
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "{{ let smelt_object_value = {value_text}; let smelt_struct_value = smelt_object_value.clone(); SmeltUnknown::Object({lazy}) }}", value_text = value_text.delimited(), lazy = lazy.delimited()
            ))));
        }
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let smelt_object_value = {value_text}; let smelt_struct_value = smelt_object_value.clone(); let mut smelt_object_entries = Vec::<(String, _)>::new(); {entries} {host_markers}{class_marker}{own_and_proto_entries}{write_through}SmeltUnknown::Object({object_ctor}) }}", value_text = value_text.delimited(), write_through = write_through.delimited(), object_ctor = object_ctor.delimited()
        ))))
    }

    /// A function value boxed into the erased carrier.
    fn erase_function_value(
        &self,
        value_text: &RustExpr,
        function: &FunctionType,
        value: &RenderedValue,
    ) -> Result<RustExpr, EmitError> {
        if self.is_erased_unknown_rest_function(function) && !function.may_throw {
            return Ok(RustExpr::postfix_on(
                value.expr(),
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "{}.into_smelt_unknown()",
                        value.expr().cloned_value().tight()
                    ),
                ),
            ));
        }
        let args =
            self.function_args_from_smelt_args_text(function, ErasedCallTargetAbi::Declared)?;
        let call_text = RustExpr::atom(format!("(smelt_function_value)({args})"));
        let return_text = if let Some(&Type::None(absence)) = self.mir.types.get(function.return_ty)
        {
            // A callback answering a bare absent value erased to a callable
            // value returns that value's tag (`undefined` for `void`, not
            // `null`), so `!== undefined` guards on the result behave as in JS.
            let tag = Self::absent_tag(absence);
            if function.may_throw {
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "{{ {call_text}?; Ok::<SmeltUnknown, {ERROR_BOX}>({tag}) }}",
                        call_text = call_text.tight()
                    ),
                )
            } else {
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "{{ {call_text}; Ok::<SmeltUnknown, {ERROR_BOX}>({tag}) }}",
                        call_text = call_text.delimited()
                    ),
                )
            }
        } else if matches!(
            self.mir.types.get(function.return_ty),
            Some(Type::Future(_))
        ) {
            // A SYNC function that returns a promise and can throw
            // before it does yields `Result<Future, _>`, so the fallible
            // call is unwrapped with `?` to recover the bare future
            // before it is erased into a promise; erasing the `Result`
            // directly would double-wrap it (the promise task would then
            // await a `Result<Future, _>`).
            //
            // An ASYNC function carries its throw INSIDE the future
            // (`Future<Output = Result<..>>`) and its call yields the
            // future itself, so there is nothing to unwrap: a `?` there
            // is applied to a `SmeltFuture`, which does not implement
            // `Try` (radash's `async_test.rs`, whose callback became
            // future-typed once a block-bodied callback's return type
            // came from its own returns). This is the same rule
            // `throwing_call_suffix` applies to a direct call.
            let future_call = if function.may_throw && !function.is_async {
                RustExpr::atom(format!("{call_text}?", call_text = call_text.tight()))
            } else {
                call_text
            };
            let erased_return = self.erase_rendered(&future_call, function.return_ty)?;
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "Ok::<SmeltUnknown, {ERROR_BOX}>({erased_return})",
                    erased_return = erased_return.delimited()
                ),
            )
        // A returned value skips the erasure step only when its Rust
        // representation ALREADY IS `SmeltUnknown`. That is what
        // `is_erased_class_type` answers. `class_has_no_known_fields` is a
        // different question: it is true of every MODELED host class too,
        // because a modeled class is not in `mir.classes`, yet a `Request`
        // or an `ArrayBuffer` is a concrete `SmeltRequest` /
        // `SmeltArrayBuffer` that must not reach `Ok::<SmeltUnknown, _>(..)`.
        // The general arms below know how each class erases — a fetch
        // runtime class through `into_smelt_unknown`, a `Date` through its
        // identity, any other through its fields — and an erased class's
        // own arm returns the text unchanged.
        } else if self.is_erased_class_type(function.return_ty) {
            if function.may_throw {
                call_text.into_string()
            } else {
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "Ok::<SmeltUnknown, {ERROR_BOX}>({call_text})",
                        call_text = call_text.delimited()
                    ),
                )
            }
        } else if function.may_throw {
            let erased_return = self.erase_rendered(
                &RustExpr::atom(format!("{call_text}?", call_text = call_text.tight())),
                function.return_ty,
            )?;
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "Ok::<SmeltUnknown, {ERROR_BOX}>({erased_return})",
                    erased_return = erased_return.delimited()
                ),
            )
        } else {
            let erased_return = self.erase_rendered(&call_text, function.return_ty)?;
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "Ok::<SmeltUnknown, {ERROR_BOX}>({erased_return})",
                    erased_return = erased_return.delimited()
                ),
            )
        };
        // Erasing a function value builds a fresh forwarding closure, so
        // the allocation address JavaScript `===` would compare is a new
        // one every time. The adapter and the typed callable it wraps are
        // ONE JavaScript function, so both must resolve to one canonical
        // identity: that is what keeps two erasures of the same closure —
        // a field read through an erased view and the same closure erased
        // into an object literal — `===` to each other, what lets
        // `smelt_same_erased_function` see through both wrappers, and what
        // makes an own property of the function (`f.prototype`) the same
        // object whichever spelling reads it. The rest-vector adapter in
        // `coercion/function_adapter.rs` links itself the same way. The identity is taken
        // before the callable is moved into the adapter.
        //
        // An `Rc<dyn Fn>` has nowhere to keep `Function.prototype.length`, so
        // the adapter records the arity of the type it is erased at, unless
        // the callable's identity already carries one (a function item's
        // erased accessor records its declared arity). Without it a
        // `(first: T, ...rest: any) => T` value read `f.length` as `0` once
        // erased, and remeda's `isProjection` (`f.length === 1`) took
        // `firstBy(identity())` for data.
        let length = function
            .required_params
            .unwrap_or_else(|| function.rest.unwrap_or(function.params.len()));
        let register = smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE;
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let smelt_function_value = {value_text}; if let Some(smelt_callable_object) = smelt_lookup_callable_object(&smelt_function_value) {{ smelt_callable_object }} else {{ let smelt_origin_identity = smelt_canonical_function_identity(&smelt_function_value); let smelt_function_origin = smelt_function_value.clone(); let smelt_erased_function: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, {ERROR_BOX}>> = ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {return_text}); smelt_register_function_origin(&smelt_erased_function, smelt_function_origin); smelt_link_function_identity_key(&smelt_erased_function, smelt_origin_identity); {register}(&smelt_erased_function, {length}.0); SmeltUnknown::Function(smelt_erased_function) }} }}", value_text = value_text.delimited()
        ))))
    }
}
