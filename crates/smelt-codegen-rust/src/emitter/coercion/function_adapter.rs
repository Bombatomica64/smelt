//! A function wrapped to be called through another function type, and one
//! erased: the writer of [`super::adapter_plan`], and the erased forms.

use super::adapter_plan::{
    AdapterPlan, Answer, Argument, ArgumentSource, CallErrors, Held, Passing, Tie, Wanted, Wrapped,
};
use super::*;

/// The binding of an adapter that holds the function it calls.
const HELD_FUNCTION: &str = "_smelt_adapted_callback";
/// The binding of the function an adapter is tied to.
const TIED_FUNCTION: &str = "smelt_identity_source";

/// Where an adapter is written.
struct AdapterSite<'a> {
    /// The wrapped function.
    function: &'a RustExpr,
    /// Its type.
    source: TypeId,
    /// Its `length`.
    length: usize,
    /// What spells the types of the adapter's parameters.
    substitution: &'a TypeSubstitution<'a>,
    /// The scope the arguments and the result are converted in.
    scope: &'a RenderScope,
    /// The type of the adapter's result, where inference has nothing to find it by.
    result: Option<String>,
    /// The type of the adapter, where nothing around it says it.
    slot: Option<String>,
}

/// The adapter's binding that keeps the list converted for parameter `index`.
fn view_name(index: usize) -> String {
    format!("smelt_kept_list{index}")
}

impl FunctionEmitter<'_> {
    /// The function `value` of type `source`, a value inside another one, as one
    /// of the function type `target`.
    ///
    /// # Errors
    /// When an argument or the result cannot be written.
    pub(super) fn adapted_function(
        &self,
        value: &RustExpr,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (Some(Type::Function(from)), Some(Type::Function(to))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Err(EmitError::new("internal: only a function is adapted"));
        };
        let wrapped = Wrapped {
            abi: from,
            params: &from.params,
            held: self.held(from, value.is_borrowed_callback()),
        };
        let wanted = Wanted {
            abi: to,
            params: to.params.clone(),
            result: to.return_ty,
            lasts_one_call: false,
        };
        let plan = self.adapter_plan(wrapped, &wanted)?;
        let caller_scope = self.current_function_type_params();
        self.write_adapter(
            &plan,
            wrapped,
            &wanted,
            &AdapterSite {
                function: value,
                source,
                length: function_name::signature_length(from),
                substitution: &TypeSubstitution::lexical(&caller_scope),
                scope,
                result: None,
                slot: Some(self.rendered_type(target)?.into_string()),
            },
        )
    }

    /// How a function of type `function` is held; `is_borrowed` when a
    /// parameter borrows it.
    fn held(&self, function: &FunctionType, is_borrowed: bool) -> Held {
        if is_borrowed {
            Held::Borrowed
        } else if self.is_erased_unknown_rest_function(function) && !function.may_throw {
            Held::Erased
        } else {
            Held::Shared
        }
    }

    /// The function `operand` as one of the function type `target`, whose type
    /// parameters `callee_bindings` fills where this call instantiates them;
    /// `None` when it is one already.
    ///
    /// The adapter is `lent` to one call, or else a value of its own.
    ///
    /// # Errors
    /// When an argument or the result cannot be written.
    pub(in crate::emitter) fn function_shape_adapter(
        &self,
        operand: &Operand,
        target: TypeId,
        lent: bool,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<Option<RustExpr>, EmitError> {
        let source = self.operand_ty(operand)?;
        let (Some(Type::Function(at_site)), Some(Type::Function(to)), Some(place)) = (
            self.mir.types.get(source),
            self.mir.types.get(target),
            operand.place(),
        ) else {
            return Ok(None);
        };
        // A slot a nested base level stores holds its callable at that level's
        // DECLARED ABI (`record_slot_abi`), not at the substituted type MIR
        // hands this read.
        let declared = self.nested_slot_declaration(operand)?;
        let _declared_abi = self.enter_declared_slot_abi(declared.is_some());
        let from = declared.as_ref().unwrap_or(at_site);
        let place_text = self.place_expr(place)?;
        let is_parameter = self.is_function_parameter_place(place)?;
        let wrapped = Wrapped {
            abi: from,
            params: &at_site.params,
            held: self.held(from, is_parameter || place_text.is_borrowed_callback()),
        };
        let wanted = Wanted {
            abi: to,
            params: to
                .params
                .iter()
                .map(|param| self.substituted_param_ty(*param, callee_bindings))
                .collect(),
            result: self.substituted_param_ty(to.return_ty, callee_bindings),
            lasts_one_call: lent,
        };
        // The adapter's declarations spell the callee's types at what this call
        // fills them with, else at the caller's own parameters, which is how
        // the arguments beside it are converted.
        let caller_scope = self.current_function_type_params();
        let substitution = callee_substitution(&caller_scope, callee_bindings);
        if self.is_already_wanted(wrapped, &wanted, &substitution)? {
            return Ok(None);
        }
        // Seams 1 and 1b (`emitter::seam_assertions`).
        #[cfg(debug_assertions)]
        {
            for (index, (param, filled)) in to.params.iter().zip(&wanted.params).enumerate() {
                self.debug_assert_adapter_param_agrees(index, *param, *filled, &substitution);
            }
            self.debug_assert_adapter_return_agrees(to.return_ty, wanted.result, &substitution);
        }
        let plan = self.adapter_plan(wrapped, &wanted)?;
        let function = if is_parameter {
            RustExpr::loose(format!("&*{}", place_text.tight()))
        } else {
            place_text
        };
        let site = AdapterSite {
            function: &function,
            source,
            length: self.operand_function_length(operand)?,
            substitution: &substitution,
            scope: &self.render_scope(),
            result: self.callback_return_annotation(to, callee_bindings)?,
            slot: None,
        };
        self.write_adapter(&plan, wrapped, &wanted, &site).map(Some)
    }

    /// The function type a nested base level declares for the slot `operand`
    /// reads ([`Self::nested_slot_level`]). Only a class field has one.
    fn nested_slot_declaration(
        &self,
        operand: &Operand,
    ) -> Result<Option<FunctionType>, EmitError> {
        let Some(Place::Field { base, field }) = operand.place() else {
            return Ok(None);
        };
        let is_nested = matches!(
            self.mir.types.get(self.local_decl(*base)?.ty),
            Some(Type::Class { name, .. }) if self.nested_slot_level(*name, *field).is_some()
        );
        Ok(is_nested
            .then(|| self.class_field_declared_function_type(operand))
            .flatten())
    }

    /// Write the closure `plan` describes.
    fn write_adapter(
        &self,
        plan: &AdapterPlan,
        wrapped: Wrapped<'_>,
        wanted: &Wanted<'_>,
        site: &AdapterSite<'_>,
    ) -> Result<RustExpr, EmitError> {
        let arguments = plan
            .arguments
            .iter()
            .map(|argument| self.write_adapter_argument(argument, wanted, site.scope))
            .collect::<Result<Vec<_>, _>>()?
            .join(", ");
        let call = match wrapped.held {
            Held::Borrowed => {
                RustExpr::atom(format!("({})({arguments})", site.function.delimited()))
            }
            Held::Shared => RustExpr::atom(format!("({HELD_FUNCTION})({arguments})")),
            Held::Erased => RustExpr::chain(format!("{HELD_FUNCTION}.call({arguments})")),
        };
        let answer = self.write_adapter_answer(plan, &call, site.scope)?;
        let parameters = self
            .callback_arg_decls(wanted.abi, site.substitution, MutablePrefix::Apply)?
            .join(", ");
        let closure = match &site.result {
            // Rust requires a block body once a closure annotates its result.
            Some(result) => format!(
                "move |{parameters}| -> {result} {{ {} }}",
                answer.delimited()
            ),
            None => format!("move |{parameters}| {}", answer.delimited()),
        };
        let mut before = String::new();
        if wrapped.held != Held::Borrowed {
            before.push_str(&format!(
                "let {HELD_FUNCTION} = {}; ",
                site.function.cloned_value().delimited()
            ));
        }
        for argument in &plan.arguments {
            if let ArgumentSource::Own {
                index,
                is_kept: true,
                ..
            } = argument.from
            {
                before.push_str(&format!(
                    "let {} = ::std::cell::Cell::new(None); ",
                    view_name(index)
                ));
            }
        }
        if wanted.lasts_one_call {
            return Ok(RustExpr::loose(if before.is_empty() {
                format!("&mut {closure}")
            } else {
                format!("&mut {{ {before}{closure} }}")
            }));
        }
        self.write_stored_adapter(plan.tie, &before, &closure, site)
    }

    /// The adapter `closure` as a value of its own, tied to the function it
    /// wraps, after the statements `before`.
    fn write_stored_adapter(
        &self,
        tie: Tie,
        before: &str,
        closure: &str,
        site: &AdapterSite<'_>,
    ) -> Result<RustExpr, EmitError> {
        let handle = format!("::std::rc::Rc::new({closure})");
        // The closure is of its own type until something asks for the slot's.
        let typed = match &site.slot {
            Some(slot) => format!("{handle} as {slot}"),
            None => handle,
        };
        let shared = format!("let {TIED_FUNCTION} = {HELD_FUNCTION}.clone(); ");
        let text = match tie {
            Tie::None if before.is_empty() => return Ok(RustExpr::loose(typed)),
            Tie::None => format!("{{ {before}{typed} }}"),
            Tie::SameFunction => {
                let link = self.same_function_link("smelt_adapted", TIED_FUNCTION, site.length);
                format!("{{ {before}{shared}let smelt_adapted = {typed};{link} smelt_adapted }}")
            }
            // A typed call passes what the slot's type has. The function is the
            // same one all the same, so an erased call of the adapter reaches
            // it with every argument (`smelt_register_narrowed_callable`).
            Tie::Narrowed => {
                let whole = self.erase_rendered(&RustExpr::path(TIED_FUNCTION), site.source)?;
                format!(
                    "{{ {before}{shared}let smelt_adapted = {typed}; smelt_register_narrowed_callable(&smelt_adapted, {}); smelt_adapted }}",
                    whole.delimited()
                )
            }
            // Dynamic boundary: the wrapped function is a `SmeltErasedFunction`,
            // whose parameters and result were erased before it reached this
            // slot, so the adapter's arguments and result are erased whatever
            // the slot's types are. `smelt-unknown-report` recognises the line
            // by `boundary::ERASED_CALLABLE_NARROWING`. Its length is a field
            // of the handle, which the adapter's own handle has not.
            Tie::Erased => format!(
                "{{ {before}let smelt_source_length = {HELD_FUNCTION}.length; let {TIED_FUNCTION} = {HELD_FUNCTION}{marker}{typed}; smelt_link_function_identity(&smelt_narrowed_callable, &{TIED_FUNCTION}); {register}(&smelt_narrowed_callable, smelt_source_length); smelt_narrowed_callable }}",
                marker = smelt_stdlib::runtime_symbols::boundary::ERASED_CALLABLE_NARROWING,
                register = smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE,
            ),
        };
        Ok(RustExpr::atom(text))
    }

    /// What the adapter answers for `call`, the call of the wrapped function.
    fn write_adapter_answer(
        &self,
        plan: &AdapterPlan,
        call: &RustExpr,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let answered = match plan.errors {
            CallErrors::None => self.write_answer_value(plan.answer, call, scope)?,
            CallErrors::Propagated => self.write_answer_value(
                plan.answer,
                &RustExpr::atom(format!("{}?", call.tight())),
                scope,
            )?,
            CallErrors::Thrown => self.write_answer_value(
                plan.answer,
                &call.postfix(".unwrap_or_else(|error| smelt_panic_throw(error))"),
                scope,
            )?,
            CallErrors::Rejected => {
                let settled =
                    self.write_answer_value(plan.answer, &RustExpr::path("smelt_value"), scope)?;
                RustExpr::atom(format!(
                    "match {} {{ Ok(smelt_value) => {}, Err(smelt_error) => SmeltFuture::rejected(&*smelt_error) }}",
                    call.delimited(),
                    settled.delimited()
                ))
            }
        };
        Ok(if plan.is_fallible {
            RustExpr::loose(format!("Ok::<_, {ERROR_BOX}>({})", answered.delimited()))
        } else {
            answered
        })
    }

    /// The value of the call `value` as `answer` says.
    fn write_answer_value(
        &self,
        answer: Answer,
        value: &RustExpr,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        Ok(match answer {
            Answer::Nothing { wanted, is_promise } => {
                let nothing = self.default_value(wanted)?;
                // Calling the function starts it, here and now. A promise that
                // nobody awaits still has to be driven to its end.
                let called = if is_promise {
                    format!(
                        "let smelt_promise = {}; {spawn}(Box::pin(async move {{ let _ = smelt_promise.await; }}));",
                        value.delimited(),
                        spawn = smelt_stdlib::runtime_symbols::timers::SPAWN_PROMISE_TASK,
                    )
                } else {
                    format!("{};", value.delimited())
                };
                RustExpr::atom(format!("{{ {called} {} }}", nothing.delimited()))
            }
            // The converted value says nothing about the call, which happens.
            Answer::Absent { absence, wanted } => {
                let absent = self.type_id(Type::None(absence))?;
                let converted =
                    self.rendered_at_type(&self.default_value(absent)?, absent, wanted, scope)?;
                RustExpr::atom(format!(
                    "{{ {}; {} }}",
                    value.delimited(),
                    converted.delimited()
                ))
            }
            Answer::Value { from, wanted } => self.rendered_at_type(value, from, wanted, scope)?,
        })
    }

    /// The adapter's parameter `index` as an owned value.
    fn received_argument(&self, wanted: &Wanted<'_>, index: usize) -> RustExpr {
        let parameter = RustExpr::path(format!("smelt_arg{index}"));
        let declared = wanted.abi.params.get(index);
        match declared.map(|param| self.parameter_passed(wanted.abi, index, *param)) {
            Some(Passing::Shared) => parameter.cloned_value(),
            Some(Passing::Mutable) => {
                RustExpr::loose(format!("*{}", parameter.tight())).cloned_value()
            }
            Some(Passing::Value) | None => parameter,
        }
    }

    /// The text of `argument`, as the wrapped function takes it.
    ///
    /// # Errors
    /// When its value cannot be written.
    pub(in crate::emitter) fn write_adapter_argument(
        &self,
        argument: &Argument,
        wanted: &Wanted<'_>,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let param = argument.param;
        let value = match argument.from {
            ArgumentSource::Lent { index } => return Ok(format!("smelt_arg{index}")),
            ArgumentSource::Own {
                index,
                declared,
                is_kept,
            } => {
                let received = self.received_argument(wanted, index);
                let converted = self.argument_converted(argument, &received, declared, scope)?;
                if is_kept {
                    RustExpr::atom(format!(
                        "{{ let smelt_list = {}; {}.set(Some(smelt_list.clone())); smelt_list }}",
                        converted.delimited(),
                        view_name(index)
                    ))
                } else {
                    converted
                }
            }
            ArgumentSource::Element { list, offset, item } => {
                self.element_argument(argument, (list, offset, item), scope)?
            }
            ArgumentSource::Tail {
                list,
                offset,
                item,
                wanted: element,
            } => {
                let taken = format!("smelt_arg{list}.to_vec().into_iter().skip({offset})");
                let spread = self.spread_at(&taken, (item, element), scope)?;
                RustExpr::chain(format!("{spread}.collect::<SmeltList<_>>()"))
            }
            ArgumentSource::Collected {
                from,
                wanted: element,
            } => self.collected_arguments(wanted, from, element, scope)?,
            ArgumentSource::Missing => self.default_value(param)?,
        };
        // A borrowed temporary lives to the end of the call it is an argument of.
        Ok(match argument.passing {
            Passing::Value => value.into_string(),
            Passing::Shared => format!("&({})", value.delimited()),
            Passing::Mutable => format!("&mut ({})", value.delimited()),
        })
    }

    /// `value`, of type `given`, at the parameter `argument` is for.
    fn argument_converted(
        &self,
        argument: &Argument,
        value: &RustExpr,
        given: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let at_param = (argument.param, argument.may_be_omitted);
        if let Some(defaulted) = self.zero_defaulted_argument(value, given, at_param, scope)? {
            return Ok(defaulted);
        }
        // Rust finds the type of a parameter that has no name here.
        let is_erased = matches!(self.mir.types.get(given), Some(Type::Unknown | Type::Never));
        if self.is_unspelled(argument.param) && (is_erased || self.is_unspelled(given)) {
            return self.erased_argument_at_param_expr(value, argument.param);
        }
        self.rendered_at_type(value, given, argument.param, scope)
    }

    /// The argument that is the element `offset` of the adapter's rest list
    /// `list`, of type `item`: past the end, what the parameter holds for an
    /// argument that was not given.
    fn element_argument(
        &self,
        argument: &Argument,
        (list, offset, item): (usize, usize, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let element = RustExpr::path("smelt_value");
        let read = RustExpr::chain(format!("smelt_arg{list}.get_index({offset})"));
        let held = self.held_absence(argument.param, smelt_hir::Absence::Undefined, scope)?;
        let absent = match held {
            Some(absent) => absent,
            None if argument.may_be_omitted => self.default_value(argument.param)?,
            // The program is wrong about its length: it reads what the list
            // reads past its end.
            None => {
                let missing = self.element_missing_value(item)?;
                let owned = read.postfix(format!(".unwrap_or_else(|| {})", missing.delimited()));
                return self.argument_converted(argument, &owned, item, scope);
            }
        };
        let converted = self.argument_converted(argument, &element, item, scope)?;
        Ok(if converted == element {
            read.postfix(format!(".unwrap_or_else(|| {})", absent.delimited()))
        } else {
            read.postfix(format!(
                ".map_or_else(|| {}, |smelt_value| {})",
                absent.delimited(),
                converted.delimited()
            ))
        })
    }

    /// The iterator `items`, of values of type `from`, as one of type `to`.
    fn spread_at(
        &self,
        items: &str,
        (from, to): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let item = RustExpr::path("smelt_value");
        let converted = self.rendered_at_type(&item, from, to, scope)?;
        Ok(if converted == item {
            items.to_owned()
        } else {
            format!("{items}.map(|smelt_value| {})", converted.delimited())
        })
    }

    /// The list of the adapter's parameters after `from`, of type `element`,
    /// its rest list spread.
    fn collected_arguments(
        &self,
        wanted: &Wanted<'_>,
        from: usize,
        element: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let mut single = Vec::new();
        let mut spread = None;
        for (index, declared) in wanted.params.iter().enumerate().skip(from) {
            match self.mir.types.get(*declared) {
                Some(Type::List(item)) if wanted.abi.rest == Some(index) => {
                    let items = format!("smelt_arg{index}.to_vec().into_iter()");
                    spread = Some(self.spread_at(&items, (*item, element), scope)?);
                }
                _ => {
                    let received = self.received_argument(wanted, index);
                    single.push(
                        self.rendered_at_type(&received, *declared, element, scope)?
                            .into_string(),
                    );
                }
            }
        }
        let single_items = single.join(", ");
        Ok(match spread {
            Some(items) if single.is_empty() => {
                RustExpr::chain(format!("{items}.collect::<SmeltList<_>>()"))
            }
            Some(items) => RustExpr::atom(format!(
                "{{ let mut smelt_rest_items = vec![{single_items}]; smelt_rest_items.extend({items}); SmeltList::from(smelt_rest_items) }}"
            )),
            None if single.is_empty() => RustExpr::atom("SmeltList::new(Vec::new())"),
            None => RustExpr::atom(format!("SmeltList::from(vec![{single_items}])")),
        })
    }

    /// The statements that make the callable `adapted` the JavaScript function
    /// `source` that it wraps, for a program that has [`Need::FunctionIdentity`].
    ///
    /// The two share one identity, so also `===`, own properties and the length
    /// recorded when the function was created (ECMA-262 fixes it then). A
    /// function records nothing when its type says its length, and that type is
    /// lost behind the adapter, so `length`, the one it implies, is recorded
    /// here unless there is one already.
    pub(in crate::emitter) fn same_function_link(
        &self,
        adapted: &str,
        source: &str,
        length: usize,
    ) -> String {
        let link = format!(" smelt_link_function_identity(&{adapted}, &{source});");
        if !self.context.demand().has(Need::FunctionLengths) {
            return link;
        }
        format!(
            "{link} {register}(&{adapted}, {length}.0);",
            register = smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE
        )
    }

    /// Render one erased argument at a callee parameter's declared type.
    ///
    /// The ordinary answer is [`Self::extract_rendered`] at the ambient render
    /// scope. The exception is a parameter whose declared type is a
    /// `Type::TypeParam` this position CANNOT spell: the erasure arm there
    /// answers `SmeltUnknown`, which is a claim about the callee's Rust
    /// signature that this position is in no state to make. The callee is
    /// reached through a value whose type arguments were fixed somewhere else --
    /// a method of `Router<[unknown, RouterRoute]>` erased into a callable,
    /// whose `add(.., handler: T)` really takes `&(SmeltUnknown, RouterRoute)` --
    /// so asserting `SmeltUnknown` is wrong wherever the instantiation was not
    /// itself erased (E0308, 8 of them in Hono's router).
    ///
    /// An ARGUMENT position is exactly where the right answer needs no scope:
    /// the callee's signature IS the expected type, so
    /// `SmeltFromUnknown::smelt_from_unknown(..)` with an INFERRED target lets
    /// rustc solve it from the position, and the identity impl on `SmeltUnknown`
    /// makes a genuinely erased parameter render the value unchanged. This is
    /// the H42 rule -- the render position decides what a type parameter means --
    /// at the one position whose decision is not the emitter's to make.
    ///
    /// This is NOT a general licence for inference: it applies only where the
    /// declared type is a bare type parameter with no Rust name in scope. Every
    /// other shape keeps its checked extraction.
    ///
    /// The `.into_smelt_unknown()` on the source mirrors the SPELLED-target arm
    /// of `extract_rendered` character for character
    /// (`<T as SmeltFromUnknown>::smelt_from_unknown((..).into_smelt_unknown())`).
    /// It is identity on a value that is already erased, and keeping the two
    /// spellings identical is deliberate: they are the same boundary crossing
    /// with and without a name for the target, so `unknown_report`'s
    /// `into_smelt_unknown` boundary marker classifies them the same way and a
    /// baseline diff stays comparable across the change.
    fn erased_argument_at_param_expr(
        &self,
        item: &RustExpr,
        param_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let scope = self.render_scope();
        if self.is_unspelled(param_ty) {
            return Ok(RustExpr::atom(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "SmeltFromUnknown::smelt_from_unknown(({item}).into_smelt_unknown())",
                    item = item.delimited()
                ),
            )));
        }
        self.extract_rendered(item, param_ty, &scope)
    }

    /// Whether `ty` is a type parameter with no Rust name here, or an optional
    /// or a list of one.
    fn is_unspelled(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { name }) => !self.render_scope().spells(*name),
            Some(Type::Optional(inner, _) | Type::List(inner)) => self.is_unspelled(*inner),
            _ => false,
        }
    }

    /// The typed list a rest parameter at `index` takes from an erased argument
    /// vector: every argument from there on.
    pub(in crate::emitter) fn erased_rest_list_text(
        &self,
        index: usize,
        item_ty: TypeId,
    ) -> Result<String, EmitError> {
        let rest = format!("smelt_args.iter().skip({index}).cloned()");
        if self.mir.types.get(item_ty) == Some(&Type::Unknown) {
            return Ok(format!("{rest}.collect::<SmeltList<_>>()"));
        }
        let item = RustExpr::path("smelt_value");
        let item_text = self.erased_argument_at_param_expr(&item, item_ty)?;
        Ok(format!(
            "{rest}.map(|smelt_value| {item_text}).collect::<SmeltList<_>>()",
            item_text = item_text.delimited()
        ))
    }

    /// Render concrete callback arguments extracted from an erased JS argument vector.
    ///
    /// `target_abi` says which ABI the callee behind `smelt_callback` was
    /// rendered with, and it is not always the one `function` declares. A
    /// callback reached through a DECLARED function type follows
    /// [`Self::callback_param_is_shared_reference`], so a by-shared-reference
    /// parameter is handed `&(..)`. A callback that is a closure this emitter
    /// just rendered against a different contextual type — the erased-rest
    /// wrapper in `closures.rs` synthesizes a `FunctionType` purely to describe
    /// the closure's own parameter list — was rendered by value, and packing
    /// `&(..)` for it would not type-check (E0308). The two sites disagree about
    /// the callee, not about the rule, so the caller states which callee it has.
    pub(in crate::emitter) fn function_args_from_smelt_args_text(
        &self,
        function: &FunctionType,
        target_abi: ErasedCallTargetAbi,
    ) -> Result<String, EmitError> {
        function
            .params
            .iter()
            .enumerate()
            .map(|(index, param_ty)| {
                if function.rest == Some(index)
                    && let Some(Type::List(item_ty)) = self.mir.types.get(*param_ty)
                {
                    let by_ref = target_abi == ErasedCallTargetAbi::Declared
                        && self.callback_param_is_shared_reference(function, index, *param_ty);
                    let (open, close) = if by_ref { ("&(", ")") } else { ("", "") };
                    let list = self.erased_rest_list_text(index, *item_ty)?;
                    return Ok(format!("{open}{list}{close}"));
                }
                let item = RustExpr::chain(self.carrier_format(
                    self.carrier()?,
                    format_args!("smelt_args.get({index}).cloned().unwrap_or(SmeltUnknown::Null)"),
                ));
                let value = self.erased_argument_at_param_expr(&item, *param_ty)?;
                let may_be_omitted = function
                    .required_params
                    .is_some_and(|required_params| index >= required_params);
                let arg = if may_be_omitted && self.is_unspelled(*param_ty) {
                    let absent = RustExpr::chain(self.carrier_format(
                        self.carrier()?,
                        format_args!(
                            "smelt_args.get({index}).cloned().unwrap_or(SmeltUnknown::Undefined)"
                        ),
                    ));
                    self.erased_argument_at_param_expr(&absent, *param_ty)?
                        .into_string()
                } else if may_be_omitted {
                    let default = self.default_value(*param_ty)?;
                    format!(
                        "if smelt_args.get({index}).is_some() {{ {value} }} else {{ {default} }}",
                        value = value.delimited(),
                        default = default.delimited()
                    )
                } else {
                    value.into_string()
                };
                if self.param_passed_by_mut_ref(function, index) {
                    Ok(format!("&mut ({arg})"))
                } else if target_abi == ErasedCallTargetAbi::Declared
                    && self.callback_param_is_shared_reference(function, index, *param_ty)
                {
                    Ok(format!("&({arg})"))
                } else {
                    Ok(arg)
                }
            })
            .collect::<Result<Vec<_>, _>>()
            .map(|args| args.join(", "))
    }

    /// Resolve a callee parameter type through this call site's bindings.
    ///
    /// The adapter renders each parameter twice: once as a declaration
    /// (`arg0: f64`, via `callback_arg_decls` under a substitution carrying
    /// these bindings) and once as the source of the conversion into the wrapped
    /// callback's own parameter type. Both must start from the SAME type. The
    /// declaration side goes through `TypeSubstitution`, which resolves a bound
    /// name to its concrete type; this is the MIR-level equivalent for the body
    /// side, so the two cannot disagree.
    ///
    /// Falls back to the declared type when there are no bindings (this site
    /// did not monomorphize, and the declaration falls back the same way) or
    /// when the bindings leave a parameter unrendered. A substituted type no
    /// earlier phase interned is interned here: `() => Iterator<T>` at `T =
    /// f64`, fed a `Generator<number>` callback (`callback_matches_where_bound`),
    /// names `SmeltGenerator<f64, (), ()>` in the declaration, and the
    /// conversion must target the same type, not the erased `T`.
    pub(in crate::emitter) fn substituted_param_ty(
        &self,
        declared: TypeId,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> TypeId {
        callee_bindings
            .and_then(|bindings| {
                crate::generic_bindings::substituted_type_id(self.mir, declared, bindings).or_else(
                    || {
                        crate::generic_bindings::substituted_type_id_interning(
                            self.mir, declared, bindings,
                        )
                    },
                )
            })
            .unwrap_or(declared)
    }

    /// The explicit `-> R` return annotation a call-site adapter closure needs,
    /// or `None` when its return type is already determined.
    ///
    /// Callback PARAMETER positions are annotated by `callback_arg_decls`, but a
    /// closure's RETURN type is inferred from its body, and at a callee that infers
    /// a type parameter ONLY through this callback there is nothing else to solve
    /// it from (`E0282`/`E0283`).
    ///
    /// An inference variable exists only where the call site MONOMORPHIZED the
    /// callee, so `callee_bindings` is the whole precondition: `Some` means the
    /// callee is generic and this site pinned its type parameters, which is the
    /// only situation in which the closure's return is genuinely unsolved. When
    /// it is `None` the callee's signature carries no free variable at all — it
    /// either is not generic or was not instantiated here — and its declared
    /// callback return is a known expected type rustc coerces the closure to.
    ///
    /// That precondition also makes a whole class of miscompile structurally
    /// unreachable. `Symbol` is name-interned, so rendering a callee's declared
    /// type under the CALLER's lexical scope does not merely lose the binding,
    /// it silently captures the caller's unrelated `T` (see the
    /// `type_substitution` module docstring). Deriving the substitution here
    /// from the bindings alone — the `Some` arm of [`callee_substitution`]
    /// verbatim — means no caller scope can ever reach this rendering, so the
    /// annotation cannot spell a name that is not the callee's own.
    ///
    /// The remaining `substituted != erased` test is what keeps it from being
    /// churn: a binding that renders the same text the erasure would carries
    /// nothing, so nothing is emitted.
    ///
    /// Rendered by [`Self::function_value_return_type`], the same helper
    /// [`Self::callback_fn_trait_text`] uses to build the `F{n}: Fn(..) -> R`
    /// bound, so the annotation and the bound cannot drift; it also composes
    /// `may_throw` into `Result<T, Box<dyn Error>>` and a `Future` return into
    /// `SmeltFuture<T>`.
    pub(in crate::emitter) fn callback_return_annotation(
        &self,
        target_function: &FunctionType,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<Option<String>, EmitError> {
        let Some(bindings) = callee_bindings else {
            return Ok(None);
        };
        let substitution = TypeSubstitution::erased().with_bindings(bindings);
        let substituted = self.function_value_return_type(target_function, &substitution)?;
        let erased =
            self.function_value_return_type(target_function, &TypeSubstitution::erased())?;
        Ok((substituted != erased).then_some(substituted.into_string()))
    }

    /// If `operand` is a bare function-item-as-value wrapper, return its crate
    /// unique item cache key and the self-contained erased `SmeltUnknown::Function`
    /// accessor body for that item.
    ///
    /// The body forwards to the function item directly: the wrapper closure has
    /// no captures and references the free function by name, so the resulting
    /// expression captures no outer local and can be lifted verbatim into a
    /// module-level `__smelt_fn_value_<key>()` accessor that caches one shared
    /// erased value. Returns `None` for any operand that is not a bare function
    /// item value (e.g. user arrows), so those keep their fresh per-reference
    /// identity through the ordinary erase path.
    pub(in crate::emitter) fn function_item_erased_accessor(
        &self,
        operand: &Operand,
    ) -> Result<Option<(usize, String)>, EmitError> {
        let Some(local) = operand.local() else {
            return Ok(None);
        };
        let Some(closure_id) = self.closure_definitions().get(&local).copied() else {
            return Ok(None);
        };
        let Some(closure) = self
            .mir
            .closures
            .get(id_index(closure_id.0, "closure index does not fit usize")?)
        else {
            return Ok(None);
        };
        let Some(key) = closure.function_item_key else {
            return Ok(None);
        };
        let source_ty = self.operand_ty(operand)?;
        let Some(Type::Function(_)) = self.mir.types.get(source_ty) else {
            return Ok(None);
        };
        // Everything below is rendered into a MODULE-LEVEL accessor, so it is
        // rendered with no type parameters in scope: the enclosing function may
        // be generic, but `fn __smelt_fn_value_<key>()` is not, and spelling its
        // `T` there is `E0412`. A generic function item's erased value is its
        // `T = SmeltUnknown` instantiation, which is what the empty scope emits.
        let hoisted = HoistedModuleItemScope::enter(self);
        // Self-contained typed wrapper that forwards to the function item by name
        // (no captures, no local reference): `::std::rc::Rc::new(move |..| func1(..))`.
        let wrapper_text = self.closure_expr_for_type(closure_id, source_ty)?;
        // Erased forwarding closure using `smelt_callback` as the bound source.
        let inner = self.erased_rest_forwarding_closure(source_ty)?;
        // Register the source arity on the cached callable: an `Rc<dyn Fn>` cannot
        // carry `Function.prototype.length`, and this accessor is the only place a
        // function *item*'s erased value is built.
        let body = self.carrier_format(self.carrier()?, format_args!(
            "SmeltUnknown::Function({{ let smelt_callback = {wrapper_text}; let smelt_erased_fn: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, {ERROR_BOX}>> = {inner}; {register}(&smelt_erased_fn, {length}.0); smelt_erased_fn }})",
            register = smelt_stdlib::runtime_symbols::function_length::REGISTER,
            length = self.operand_function_length(operand)?, wrapper_text = wrapper_text.delimited(), inner = inner.delimited(),
        ));
        drop(hoisted);
        Ok(Some((key, body)))
    }

    /// Route a typed function-item-as-value wrapper through a cached accessor.
    ///
    /// Returns `__smelt_fn_typed_<key>_<ordinal>()` for a closure that is a bare
    /// function item referenced as a value (`function_item_key`, no captures)
    /// at a `Type::Function` destination whose Rust spelling needs no type
    /// parameter, registering the accessor's wrapper body on first use. See
    /// [`super::EmitContext::function_item_typed_accessors`] for why: every
    /// reference must share one `Rc` so `===` answers as in JavaScript.
    ///
    /// Returns `None` — keep the inline fresh wrapper — for a user closure
    /// (each arrow expression IS a distinct function), a non-function
    /// destination, an erased-rest callable (it has its own per-item accessor),
    /// or a callable type that mentions a type parameter in scope:
    /// the accessor is a module-level `fn` with no generics, so a type it
    /// cannot spell has no single cached value.
    pub(in crate::emitter) fn function_item_typed_accessor(
        &self,
        id: smelt_mir::ClosureId,
        dest_ty: TypeId,
    ) -> Result<Option<String>, EmitError> {
        let closure = self.mir_closure(id)?;
        let Some(key) = closure.function_item_key else {
            return Ok(None);
        };
        let Some(Type::Function(function)) = self.mir.types.get(dest_ty) else {
            return Ok(None);
        };
        // An erased-rest callable renders as `SmeltErasedFunction`, whose
        // per-item `__smelt_fn_erased_<key>()` accessor (`closure_expr_for_type`)
        // already gives every reference one shared identity.
        if !closure.captures.is_empty() || self.is_erased_unknown_rest_function(function) {
            return Ok(None);
        }
        let scoped_text = self.rendered_type(dest_ty)?;
        let hoisted = HoistedModuleItemScope::enter(self);
        let module_text = self.rendered_type(dest_ty)?;
        if module_text != scoped_text {
            return Ok(None);
        }
        let wrapper = self.closure_expr_for_type(id, dest_ty)?;
        drop(hoisted);
        let mut accessors = self
            .context
            .minted
            .function_item_typed_accessors
            .borrow_mut();
        let next_ordinal = accessors
            .keys()
            .filter(|(existing, _)| *existing == key)
            .count();
        let (ordinal, _) = accessors
            .entry((key, module_text.into_string()))
            .or_insert_with(|| (next_ordinal, wrapper.into_string()));
        Ok(Some(format!("__smelt_fn_typed_{key}_{ordinal}()")))
    }

    /// Build the erased rest-forwarding closure for a function type.
    ///
    /// Emits `::std::rc::Rc::new(move |smelt_args| { .. })` that forwards the
    /// erased `Vec<SmeltUnknown>` argument vector to a callback the caller has
    /// bound as `smelt_callback: Rc<dyn Fn..>`, then erases the result back into
    /// `SmeltUnknown`. The closure is self-contained: it references only
    /// `smelt_callback` and `smelt_args`, never the original operand local, so it
    /// can be reused both by `rest_vector_unknown_adapter` (owned callback
    /// path) and by the function-item value accessor.
    ///
    /// This mirrors the `needs_owned_callback` branch of
    /// `rest_vector_unknown_adapter`: the call is `smelt_callback.call(..)`
    /// when the source already exposes the erased rest ABI and cannot throw, and
    /// `(smelt_callback)(..)` otherwise. The `return_text` branches (None-return,
    /// fieldless class, may-throw, ordinary erase) match that function exactly.
    fn erased_rest_forwarding_closure(&self, source_ty: TypeId) -> Result<RustExpr, EmitError> {
        let Some(Type::Function(source)) = self.mir.types.get(source_ty) else {
            return Err(EmitError::new(
                "erased rest forwarding closure requires a function type",
            ));
        };
        let args =
            self.function_args_from_smelt_args_text(source, ErasedCallTargetAbi::Declared)?;
        let source_is_erased = self.is_erased_unknown_rest_function(source) && !source.may_throw;
        let call = if source_is_erased {
            RustExpr::chain(format!("smelt_callback.call({args})"))
        } else {
            RustExpr::atom(format!("(smelt_callback)({args})"))
        };
        // `SmeltErasedFunction::call` answers `SmeltUnknown` whatever the source's
        // DECLARED return type is, so the value is already erased and must not be
        // erased again. Mirrors the same correction in
        // `rest_vector_unknown_adapter`.
        let source = &FunctionType {
            return_ty: if source_is_erased {
                self.type_id(Type::Unknown)?
            } else {
                source.return_ty
            },
            ..source.clone()
        };
        // A `never`-returning callback (one that always throws) is still CALLED:
        // its throw is the whole point of invoking it, and erasing its "result"
        // must not replace the call with a constant. It therefore takes the
        // statement shape of a `void` callback, whose value is never observed.
        let return_text = if let Some(returned) = match self.mir.types.get(source.return_ty) {
            Some(Type::None(absence)) => Some(*absence),
            Some(Type::Never) => Some(smelt_hir::Absence::Undefined),
            _ => None,
        } {
            // A callback answering a bare absent value erased to a callable
            // value returns that value's tag: a `void` one JavaScript
            // `undefined`, not `null`.
            let tag = Self::absent_tag(returned);
            if source.may_throw {
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "{{ {call}?; Ok::<SmeltUnknown, {ERROR_BOX}>({tag}) }}",
                        call = call.tight()
                    ),
                )
            } else {
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "{{ {call}; Ok::<SmeltUnknown, {ERROR_BOX}>({tag}) }}",
                        call = call.delimited()
                    ),
                )
            }
        } else if matches!(self.mir.types.get(source.return_ty), Some(Type::Future(_))) {
            let value = self.erase_rendered(&call, source.return_ty)?;
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "Ok::<SmeltUnknown, {ERROR_BOX}>({value})",
                    value = value.delimited()
                ),
            )
        } else if self.is_erased_class_type(source.return_ty) {
            // A return value skips erasure only when its Rust
            // representation already IS `SmeltUnknown`
            // (`is_erased_class_type`), not merely when the class declares no
            // fields: a MODELED host class such as `Request` or `ArrayBuffer`
            // declares none here yet renders as its own concrete struct. See
            // the same seam in `coercion::erase_rendered`.
            if source.may_throw {
                call.into_string()
            } else {
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "Ok::<SmeltUnknown, {ERROR_BOX}>({call})",
                        call = call.delimited()
                    ),
                )
            }
        } else if source.may_throw {
            let value = self.erase_rendered(
                &RustExpr::atom(format!("{call}?", call = call.tight())),
                source.return_ty,
            )?;
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "Ok::<SmeltUnknown, {ERROR_BOX}>({value})",
                    value = value.delimited()
                ),
            )
        } else {
            let value = self.erase_rendered(&call, source.return_ty)?;
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "Ok::<SmeltUnknown, {ERROR_BOX}>({value})",
                    value = value.delimited()
                ),
            )
        };
        Ok(RustExpr::loose(self.carrier_format(
            self.carrier()?,
            format_args!("::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {return_text})"),
        )))
    }

    /// Registration text linking an erased callable to the class it constructs.
    ///
    /// Erasing `class X extends Host {}` to a callable value drops the one thing
    /// `instanceof` needs: which class the callable constructs. The instances
    /// record their own class (`__smelt_class`), so the callable records the
    /// class names whose instances belong to it — the class itself plus every
    /// subclass declared in this crate, resolved here where the hierarchy is
    /// known rather than by a runtime class-graph walk.
    ///
    /// Empty text unless the callable returns a class AND this crate has host
    /// override slots, since the registry only exists (and is only consulted)
    /// there: a crate that never reassigns a host global emits byte-identical
    /// output.
    fn constructed_class_registration_expr(&self, return_ty: TypeId) -> RustExpr {
        let Some(Type::Class { name, .. }) = self.mir.types.get(return_ty) else {
            return RustExpr::opaque("");
        };
        if crate::stdlib::host_override_slot_names(self.mir).is_empty() {
            return RustExpr::opaque("");
        }
        let Ok(class_name) = self.symbol_source_name(*name) else {
            return RustExpr::opaque("");
        };
        let mut classes = vec![format!("{class_name:?}")];
        for class in &self.mir.classes {
            if class.name != *name
                && self.class_extends_or_equals(class.name, *name)
                && let Ok(subclass_name) = self.symbol_source_name(class.name)
            {
                classes.push(format!("{subclass_name:?}"));
            }
        }
        RustExpr::loose(format!(
            "smelt_register_function_classes(&smelt_erased_fn, &[{}]); ",
            classes.join(", ")
        ))
    }

    /// Adapts a concrete callback to the erased JavaScript callback surface.
    pub(super) fn rest_vector_unknown_adapter(
        &self,
        operand: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let source_ty = self.operand_ty(operand)?;
        let Some(Type::Function(source)) = self.mir.types.get(source_ty) else {
            return Ok(None);
        };
        let function_text = self.callable_at_substituted_abi(operand)?;
        let needs_owned_callback = matches!(
            operand,
            Operand::Copy(place) | Operand::Move(place) if !self.is_function_parameter_place(place)?
        );
        if needs_owned_callback {
            // Bind the callback as `smelt_callback` and reuse the shared erased
            // forwarding closure builder. The bound name and call shapes match
            // the original owned-callback code, so the emitted text is identical.
            let inner = self.erased_rest_forwarding_closure(source_ty)?;
            return Ok(Some(RustExpr::atom(format!(
                // Bind the source ONCE, then record which callable the adapter
                // forwards to so JavaScript `===` can see through the wrapper
                // (`smelt_same_erased_function`). Two erasures of one closure
                // build two adapters; without this they compare unequal.
                // Register the source arity alongside the identity link: an
                // `Rc<dyn Fn>` cannot carry `Function.prototype.length`, so this is
                // the last point that knows both the arity and the allocation it
                // belongs to. es-toolkit `rest(func)` reads `func.length` off
                // exactly this adapter.
                // A callback built by an arity-NARROWING adapter
                // (`function_shape_adapter`) already recorded the
                // full-arity erased function it forwards to; that function, not
                // a fresh wrapper limited to the narrowed parameters, is the
                // value's erased form.
                "{{ let smelt_source_fn = {function_text}; let smelt_callback = smelt_source_fn.clone(); let smelt_erased_fn: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> = if let Some(SmeltUnknown::Function(smelt_narrowed_fn)) = smelt_lookup_callable_object(&smelt_source_fn) {{ smelt_narrowed_fn }} else {{ {inner} }}; smelt_link_function_identity(&smelt_erased_fn, &smelt_source_fn); {register}(&smelt_erased_fn, {length}.0); {class_registration}smelt_erased_fn }}",
                // A length recorded when the function was created is its
                // own; the one its type implies stands in for none.
                register = if self.context.demand().has(Need::FunctionLengths) {
                    smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE
                } else {
                    smelt_stdlib::runtime_symbols::function_length::REGISTER
                },
                length = self.operand_function_length(operand)?,
                class_registration = self
                    .constructed_class_registration_expr(source.return_ty)
                    .delimited(),
                function_text = function_text.cloned_value().delimited(),
                inner = inner.delimited(),
            ))));
        }
        // Non-owned (function-parameter) path: invoke the callback by its operand
        // text directly, with no binding or extra parentheses. Kept inline so the
        // emitted text remains byte-identical to the previous implementation.
        let args =
            self.function_args_from_smelt_args_text(source, ErasedCallTargetAbi::Declared)?;
        let source_is_erased = self.is_erased_unknown_rest_function(source) && !source.may_throw;
        let call = if source_is_erased {
            function_text.postfix(format!(".call({args})"))
        } else {
            function_text.postfix(format!("({args})"))
        };
        // A `never`-returning callback (one that always throws) is still CALLED:
        // its throw is the whole point of invoking it, and erasing its "result"
        // must not replace the call with a constant. It therefore takes the
        // statement shape of a `void` callback, whose value is never observed.
        let return_text = if let Some(returned) = match self.mir.types.get(source.return_ty) {
            Some(Type::None(absence)) => Some(*absence),
            Some(Type::Never) => Some(smelt_hir::Absence::Undefined),
            _ => None,
        } {
            // A callback answering a bare absent value erased to a callable
            // value returns that value's tag: a `void` one JavaScript
            // `undefined`, not `null`.
            let tag = Self::absent_tag(returned);
            if source.may_throw {
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "{{ {call}?; Ok::<SmeltUnknown, {ERROR_BOX}>({tag}) }}",
                        call = call.tight()
                    ),
                )
            } else {
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "{{ {call}; Ok::<SmeltUnknown, {ERROR_BOX}>({tag}) }}",
                        call = call.delimited()
                    ),
                )
            }
        } else if matches!(self.mir.types.get(source.return_ty), Some(Type::Future(_))) {
            let value = self.erase_rendered(&call, source.return_ty)?;
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "Ok::<SmeltUnknown, {ERROR_BOX}>({value})",
                    value = value.delimited()
                ),
            )
        } else if self.is_erased_class_type(source.return_ty) {
            // A return value skips erasure only when its Rust
            // representation already IS `SmeltUnknown`
            // (`is_erased_class_type`), not merely when the class declares no
            // fields: a MODELED host class such as `Request` or `ArrayBuffer`
            // declares none here yet renders as its own concrete struct. See
            // the same seam in `coercion::erase_rendered`.
            if source.may_throw {
                call.into_string()
            } else {
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "Ok::<SmeltUnknown, {ERROR_BOX}>({call})",
                        call = call.delimited()
                    ),
                )
            }
        } else if source.may_throw {
            let value = self.erase_rendered(
                &RustExpr::atom(format!("{call}?", call = call.tight())),
                source.return_ty,
            )?;
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "Ok::<SmeltUnknown, {ERROR_BOX}>({value})",
                    value = value.delimited()
                ),
            )
        } else {
            let value = self.erase_rendered(&call, source.return_ty)?;
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "Ok::<SmeltUnknown, {ERROR_BOX}>({value})",
                    value = value.delimited()
                ),
            )
        };
        Ok(Some(RustExpr::loose(self.carrier_format(
            self.carrier()?,
            format_args!("::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {return_text})"),
        ))))
    }
}
