//! Callable objects: records with a call signature, their `__smelt_call` slot,
//! and the dispatch of a call on a value only known at runtime to be callable.

use super::*;
use crate::rust::{FieldInit, RustExpr};

impl FunctionEmitter<'_> {
    /// The function a callable object of type `ty` holds in its call slot.
    ///
    /// An object shared by identity keeps the slot in its cell; the function is
    /// bound first, so that the cell is free again when the function runs.
    pub(super) fn callable_slot(&self, object: &RustExpr, ty: TypeId) -> RustExpr {
        if self.is_reference_class_type(ty) {
            return RustExpr::atom(format!(
                "{{ let smelt_callable_slot = {}.0.borrow().{SMELT_CALL}.clone(); smelt_callable_slot }}",
                object.read_in_place().tight()
            ))
            .owned();
        }
        object.postfix(format!(".{SMELT_CALL}")).cloned_value()
    }

    /// Render a call whose callee is a callable-object record, through the
    /// synthetic `__smelt_call` slot that holds its underlying callable.
    ///
    /// A callable object (a TypeScript interface with a call signature, or the
    /// `type`/intersection/type-literal spellings that lower to the same
    /// interface) is emitted as a struct, so it is not a Rust callable and the
    /// ordinary indirect-call ladders do not apply to it. The frontend leaves
    /// such a call as a plain `closure_call` on the record — the MIR-level
    /// instruction for "invoke this callable object" — and this is where that
    /// instruction is implemented: read the slot and invoke it with the slot's
    /// own ABI, which is `SmeltErasedFunction::call(vec![..])` for the erased
    /// rest shape and a direct invocation for a concrete signature.
    ///
    /// Answers `None` for any callee that is not a callable-object record, so
    /// callers keep their existing behaviour for every other shape.
    pub(super) fn callable_object_slot_call_expr(
        &self,
        callee: &Operand,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let callee_ty = self.operand_ty(callee)?;
        let Some(call_ty) = self.callable_interface_call_field_ty(callee_ty) else {
            return Ok(None);
        };
        let Some(Type::Function(function)) = self.mir.types.get(call_ty).cloned() else {
            return Ok(None);
        };
        // A callee read through a reference class's `RefCell` renders as
        // `recv.0.borrow().f.clone()`, whose `Ref` guard would live to the end
        // of the statement and so across the call. The call is often what
        // `borrow_mut()`s that same cell (Hono's `router.get(..)` slot sets
        // `this.#path`), which panicked "already borrowed" at startup. Binding
        // the slot in its own `let` drops the guard first, the same rule
        // `indirect_call` applies to a plain function-typed field.
        let object = self.operand_expr(callee)?;
        let slot = self.callable_slot(&object, callee_ty);
        let slot_text = if self.operand_reads_through_ref_cell(callee) {
            format!(
                "{{ let smelt_callable_slot = {}; smelt_callable_slot }}",
                slot.delimited()
            )
        } else {
            slot.tight().to_string()
        };
        let (call_text, source_ty) = if self.is_erased_unknown_rest_function(&function)
            && !function.may_throw
        {
            // The slot is a `SmeltErasedFunction`: its ABI takes the argument
            // vector and always answers a bare `SmeltUnknown`.
            let rendered = args
                .iter()
                .map(|arg| self.erase(arg))
                .collect::<Result<Vec<_>, EmitError>>()?;
            (
                RustExpr::atom(slot_text).postfix(format!(".call(vec![{}])", rendered.join(", "))),
                self.type_id(Type::Unknown)?,
            )
        } else {
            // The slot is a Rust closure with the borrowed-callback ABI of
            // any other callable value: a `&T` parameter takes a reference.
            let mut rendered = args
                .iter()
                .zip(function.params.iter())
                .enumerate()
                .map(|(index, (arg, param))| {
                    if self.callback_param_is_shared_reference(&function, index, *param) {
                        self.shared_reference_argument_expr(arg, *param)
                    } else {
                        self.closure_value_argument_expr(arg, *param)
                    }
                })
                .collect::<Result<Vec<_>, EmitError>>()?;
            // A call may omit trailing optional parameters; the slot is a
            // Rust closure, which takes every one.
            for (index, param) in function.params.iter().enumerate().skip(args.len()) {
                let padding = self.closure_value_padding_expr(*param)?;
                rendered.push(self.callback_call_arg_expr(&function, index, *param, &padding));
            }
            let call = format!("({slot_text})({})", rendered.join(", "));
            let call = if function.may_throw {
                if self.body_can_propagate_error() {
                    format!("{call}?")
                } else {
                    format!("{call}.unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))")
                }
            } else {
                call
            };
            (RustExpr::from(call).owned(), function.return_ty)
        };
        if self
            .mir
            .types
            .get(dest_ty)
            .is_some_and(Type::is_bare_absent)
        {
            return Ok(Some(RustExpr::atom(format!(
                "{{ {call_text}; {unit} }}",
                call_text = call_text.delimited(),
                unit = self.default_value(dest_ty)?.as_str()
            ))));
        }
        Ok(Some(self.rendered_at_type(
            &call_text,
            source_ty,
            dest_ty,
            &self.render_scope(),
        )?))
    }

    /// Render the runtime dispatch snippet for invoking a dynamically-typed
    /// callable (`SmeltUnknown`).
    ///
    /// When the callee is erased to `SmeltUnknown` (source `unknown`, a union, or
    /// an erased class), the concrete callable shape is only known at runtime: it
    /// may be a `SmeltUnknown::Function`, or an object that exposes a
    /// `__smelt_call` function member (a callable object). This snippet clones the
    /// callee value, coerces the argument expression into a `Vec<SmeltUnknown>`,
    /// extracts whichever callable form is present, invokes it (propagating a
    /// thrown error via `smelt_panic_throw`), and, when the value is not callable,
    /// throws JavaScript's `TypeError: <callee> is not a function`.
    ///
    /// `callee_text` is the expression producing the callee value. `args_expr` is
    /// the expression fed to `Into::into` to build the argument vector; callers
    /// differ only in how they materialize that expression (an explicit
    /// `vec![...]` for `ClosureCall`, a pre-flattened list for
    /// `ClosureCallSpread`), so it is the single parameterized hole in the shared
    /// snippet. `not_callable` is the callee's source spelling when one is known
    /// (see [`Self::callee_spelling`]).
    pub(super) fn dynamic_callable_dispatch_expr(
        &self,
        callee_text: &RustExpr,
        args_expr: &RustExpr,
        not_callable: Option<&str>,
    ) -> Result<RustExpr, EmitError> {
        // `callee_text` is usually already an owned temporary (an operand render
        // clones the local it reads), so take an owned copy rather than
        // deep-copying it a second time.
        let callee_text = &callee_text.cloned_value();
        let name = not_callable.unwrap_or("value");
        self.carrier()?;
        Ok(RustExpr::chain(format!(
            "smelt_call_erased({callee_text}, Into::into({args_expr}), {name:?})",
            callee_text = callee_text.delimited(),
            args_expr = args_expr.delimited(),
        )))
    }

    /// The name `TypeError: <name> is not a function` gives a callee that holds
    /// no function, as the source wrote it: `v`, `obj.run`, `host.bag.items.at`.
    ///
    /// MIR keeps no expression text, but the callee of an erased call is a
    /// binding, or a compiler temporary assigned once from a field read (`%t =
    /// copy %x.map`, possibly through a receiver bind and a forwarding copy), so
    /// the spelling is recovered by following those single assignments back to
    /// named locals and field symbols. `None` when the chain ends in a value the
    /// source gave no name (a call result, an element): the dispatch then throws
    /// the same `TypeError` under a generic name.
    pub(super) fn callee_spelling(&self, callee: &Operand) -> Option<String> {
        let (Operand::Copy(place) | Operand::Move(place)) = callee else {
            return None;
        };
        self.place_description(place, 0)
    }

    /// Wrap the dispatch of a call through an erased `callee` so the call
    /// installs JavaScript's receiver: the base of a member call, `undefined`
    /// for a plain call.
    ///
    /// JavaScript takes `this` from the CALL: `arr.map(f)` runs
    /// `Array.prototype.map` with `this = arr`, and `const m = arr.map; m(f)`
    /// runs the same function with `this = undefined`, which throws. The
    /// runtime's prototype methods are unbound and read the channel
    /// (`smelt_unbound_prototype_method`), so every erased call states its
    /// receiver here. What decides is the callee's SHAPE, followed through the
    /// compiler temporaries a call is lowered with (see
    /// [`Self::erased_call_receiver`]); an explicit receiver
    /// (`.call`/`.apply`/`.bind`) is installed inside the callee, over this one.
    pub(super) fn with_erased_call_receiver(
        &self,
        callee: &Operand,
        call_text: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        // A program that cannot observe a receiver carries no channel (see
        // `Need::ThisChannel`), and its calls install nothing.
        if !self.context.demand().has(Need::ThisChannel) {
            return Ok(call_text);
        }
        let install = match self.erased_call_receiver(callee) {
            ErasedCallReceiver::Base(base) => format!(
                "smelt_push_this({})",
                self.erase(&Operand::Copy(Place::Local(base)))?.delimited()
            ),
            ErasedCallReceiver::TypedBase(base) => {
                let base_ty = self.operand_ty(&base)?;
                let lazy_erase = self.lazy_receiver_erasure(
                    &RustExpr::path("smelt_bound_receiver").cloned_value(),
                    base_ty,
                )?;
                format!(
                    "smelt_push_this_lazy({}, |smelt_bound_receiver| {})",
                    self.operand_expr(&base)?.cloned_value().delimited(),
                    lazy_erase.delimited()
                )
            }
            // The snapshot is taken with the member read, so a call that reads
            // the member for the last time reads its receiver for the last time.
            ErasedCallReceiver::Snapshot(slot) => {
                let snapshot = RustExpr::path(self.receiver_snapshot_name(slot)?);
                let receiver = if matches!(callee, Operand::Move(_)) {
                    snapshot.given_up()
                } else {
                    snapshot.cloned_value()
                };
                format!("smelt_push_this({})", receiver.delimited())
            }
            // A generated callee with a concrete static type resets the
            // channel itself, at its frame's entry (`this_frame`), so its plain
            // call installs nothing. Only an ERASED callee can be a runtime
            // prototype method, a frame of the runtime's own that reads the
            // channel without a generated prologue.
            ErasedCallReceiver::Plain
                if !self
                    .operand_ty(callee)
                    .is_ok_and(|ty| self.has_dynamic_shape(ty)) =>
            {
                return Ok(call_text);
            }
            ErasedCallReceiver::Plain => "smelt_push_no_this()".to_owned(),
            ErasedCallReceiver::Unresolved => return Ok(call_text),
        };
        Ok(RustExpr::atom(format!(
            "{{ let _smelt_this_guard = {install}; {} }}",
            call_text.delimited()
        )))
    }

    /// [`Self::with_erased_call_receiver`] for a callee with a static function
    /// type: only a MEMBER call installs its receiver.
    ///
    /// The frontend can type a member read off an erased object as a function
    /// (`n.toFixed` inside an arrow lowers to `fn(Float) -> Unknown`), and the
    /// value is still the runtime's unbound prototype method, so the member
    /// call has to supply `this`. A plain call through a typed callee leaves
    /// the channel alone: a typed function value never reads it unless it came
    /// from such a read, and then the program wrote the detached call itself.
    pub(super) fn with_member_call_receiver(
        &self,
        callee: &Operand,
        call_text: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        if matches!(
            self.erased_call_receiver(callee),
            ErasedCallReceiver::Base(_)
                | ErasedCallReceiver::Snapshot(_)
                | ErasedCallReceiver::TypedBase(_)
        ) {
            return self.with_erased_call_receiver(callee, call_text);
        }
        Ok(call_text)
    }

    /// The function and the receiver that the temporary `bound` joins, when the next
    /// thing its block does is to call it: the call installs the receiver itself, so
    /// no function that does so is made.
    pub(super) fn bound_for_one_call(&self, bound: LocalId) -> Option<(&Operand, &Operand)> {
        let (block, at) = self.function.blocks.iter().find_map(|block| {
            let binds = |statement: &Statement| {
                statement.defs() == Some(bound)
                    && matches!(statement.value(), Some(Rvalue::BindThis { .. }))
            };
            Some((block, block.statements.iter().position(binds)?))
        })?;
        let Some(Rvalue::BindThis { callee, receiver }) = block.statements.get(at)?.value() else {
            return None;
        };
        let called = match block.statements.get(at.checked_add(1)?) {
            Some(next) => match next.value() {
                Some(Rvalue::ClosureCall { callee: called, .. }) => called,
                _ => return None,
            },
            None => match &block.terminator {
                Some(Terminator::Call {
                    callee: Callee::Indirect(called),
                    ..
                }) => called,
                _ => return None,
            },
        };
        let function = self.local_decl(callee.local()?).ok()?.ty;
        (called.local() == Some(bound)
            && matches!(self.mir.types.get(function), Some(Type::Function(_)))
            && !self.has_dynamic_shape(self.operand_ty(receiver).ok()?)
            && self.function.is_single_use_temp(bound))
        .then_some((callee, receiver))
    }

    /// The function that the call through `callee` binds to a receiver of its own.
    pub(super) fn function_bound_for(&self, callee: &Operand) -> Option<&Operand> {
        Some(self.bound_for_one_call(callee.local()?)?.0)
    }

    /// The receiver a call through `callee` supplies.
    ///
    /// A callee that is (or forwards from) a field or index read of an erased
    /// object is a member call, whose receiver is that object (read in place,
    /// or snapshotted at the read when a temporary carries the member). A callee that is
    /// a user binding, a parameter, a global or a constant is a plain call. A
    /// compiler temporary whose definition is anything else (a call result, a
    /// typed-receiver bind) is left to whatever installed the channel before,
    /// which is what every call did before this rule existed.
    fn erased_call_receiver(&self, callee: &Operand) -> ErasedCallReceiver {
        let (Operand::Copy(place) | Operand::Move(place)) = callee else {
            return ErasedCallReceiver::Plain;
        };
        self.place_call_receiver(place, 0)
    }

    /// [`Self::erased_call_receiver`] for a place, `depth` steps into its chain.
    fn place_call_receiver(&self, place: &Place, depth: usize) -> ErasedCallReceiver {
        match place {
            Place::Field { base, .. } | Place::Index { base, .. } => {
                let erased_base = self
                    .local_decl(*base)
                    .is_ok_and(|decl| self.has_dynamic_shape(decl.ty));
                if erased_base {
                    ErasedCallReceiver::Base(*base)
                } else if depth == 0 {
                    // A member call through a function-valued field of a TYPED
                    // object (`router.match(..)` on an interface view) supplies
                    // that object as its receiver too; it is erased only if the
                    // callee reads `this`.
                    ErasedCallReceiver::TypedBase(Operand::Copy(Place::Local(*base)))
                } else {
                    ErasedCallReceiver::Unresolved
                }
            }
            Place::Local(local) => match self.local_decl(*local).map(|decl| &decl.kind) {
                // A member read in an EARLIER statement: its receiver was
                // snapshotted there, while the base was certainly live (see
                // `receiver_snapshot_slots`), so what a later statement does
                // to the base cannot change the receiver this call installs.
                Ok(LocalKind::Temp) => self.temp_call_receiver(*local, depth),
                _ => ErasedCallReceiver::Plain,
            },
            Place::Global { .. } => ErasedCallReceiver::Plain,
        }
    }

    /// Recover `name` / `base.field` for a place, following single assignments.
    ///
    /// `depth` bounds the walk so a malformed (cyclic) assignment chain cannot
    /// loop; real chains are a handful of steps.
    fn place_description(&self, place: &Place, depth: usize) -> Option<String> {
        match place {
            Place::Local(local) => self.local_description(*local, depth),
            Place::Field { base, field } => {
                let field_name = self.symbol_source_name(*field).ok()?;
                // A `__smelt_`-prefixed field is a storage key Smelt minted (a
                // symbol-keyed member, say), not a name the source wrote, so
                // spelling it would put an internal key in a user-visible
                // message.
                if field_name.starts_with("__smelt_") {
                    return None;
                }
                let base_name = self.local_description(*base, depth)?;
                // V8 spells a private name in brackets: `this[#run]`.
                Some(if field_name.starts_with('#') {
                    format!("{base_name}[{field_name}]")
                } else {
                    format!("{base_name}.{field_name}")
                })
            }
            Place::Index { base, index, .. } => {
                let base_name = self.local_description(*base, depth)?;
                match index.as_ref() {
                    Operand::Const(Constant::String(key)) => Some(format!("{base_name}.{key}")),
                    Operand::Const(Constant::Float(key)) => Some(format!("{base_name}[{key}]")),
                    Operand::Copy(key) | Operand::Move(key) => Some(format!(
                        "{base_name}[{}]",
                        self.place_description(key, depth.saturating_add(1))?
                    )),
                    Operand::Const(_) => None,
                }
            }
            Place::Global { .. } => None,
        }
    }

    /// Recover the source spelling of one local: its binding name, or what the
    /// single assignment to a compiler temporary read.
    fn local_description(&self, local: LocalId, depth: usize) -> Option<String> {
        match self.local_decl(local).ok()?.kind {
            LocalKind::UserBinding(symbol)
            | LocalKind::Param {
                symbol: Some(symbol),
            } => {
                // A binding Smelt minted has no spelling in the source either.
                return self
                    .symbol_source_name(symbol)
                    .ok()
                    .filter(|name| !name.starts_with("__smelt_"))
                    .map(str::to_owned);
            }
            LocalKind::Param { symbol: None } => return None,
            LocalKind::Temp => {}
        }
        if let Some(name) = self.read_global_name(local) {
            return Some(name.to_owned());
        }
        let source = self.single_assigned_source(local, depth)?;
        self.place_description(source, depth.saturating_add(1))
    }

    /// The name of the module variable a compiler temporary was read from, when
    /// that read is all it is assigned.
    fn read_global_name(&self, local: LocalId) -> Option<&str> {
        let mut assigned = self.temp_assigned_values(local);
        let (Some(Rvalue::GlobalGet { global }), None) = (assigned.next(), assigned.next()) else {
            return None;
        };
        let variable = self.mir.globals.get(usize::try_from(*global).ok()?)?;
        self.symbol_source_name(variable.name).ok()
    }

    /// Emits `Object.assign` when the target is a callable JavaScript value.
    ///
    /// JavaScript functions can carry own properties, but Rust closures cannot.
    /// Three representations are emitted: an erased object path (the callable is
    /// kept as the `__smelt_call` entry of a runtime object, with each property
    /// value erased), a typed struct path for a concrete callable-interface
    /// destination (the callable fills `__smelt_call` and each property fills its
    /// like-named field), and a bare-callable fallback otherwise. MIR operands
    /// preserve evaluation of the property expressions before this rvalue is
    /// emitted. This gives the frontend and
    /// MIR a distinct operation for callable object assignment without making
    /// closure calls or function returns stop compiling.
    pub(super) fn callable_object_assign_expr(
        &self,
        callable: &Operand,
        props: &[(Symbol, Operand)],
        spreads: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if self.has_dynamic_shape(dest_ty) {
            let callable_text = self.erase(callable)?;
            let mut entries = vec![format!(
                "smelt_object.push((smelt_text!(\"{SMELT_CALL}\").clone(), {callable_text}));",
                callable_text = callable_text.delimited()
            )];
            for (key, value) in props {
                let key_text = self.symbol_source_name(*key)?;
                let value_text = self.erase(value)?;
                entries.push(format!(
                    "smelt_object.push((smelt_text!({key_text:?}).clone(), {value_text}));",
                    value_text = value_text.delimited()
                ));
            }
            // Dynamic record sources (`Object.assign(fn, def)` with a variable
            // `def`) contribute their OWN enumerable entries at runtime. Copying
            // them AFTER the literal props preserves JS last-write-wins order,
            // while `__smelt_call` is inserted first and never overwritten by a
            // spread (a callable's own `__smelt_call` slot is not user data).
            for spread in spreads {
                let spread_text = self.erase(spread)?;
                entries.push(self.carrier_format(self.carrier()?, format_args!(
                    "if let SmeltUnknown::Object(smelt_spread) = {spread_text} {{ for (smelt_key, smelt_value) in smelt_spread.iter() {{ if smelt_key != \"{SMELT_CALL}\" {{ smelt_object.push((smelt_key, smelt_value)); }} }} }}", spread_text = spread_text.delimited()
                )));
            }
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "{{ let mut smelt_object = Vec::new(); {} SmeltUnknown::Object(SmeltObject::new(smelt_object)) }}",
                entries.join(" ")
            ))));
        }
        // Dynamic record spreads only have a runtime home on the erased
        // (object) representation. A concrete callable-interface struct has
        // fixed fields, so a variable source cannot be merged into it.
        if !spreads.is_empty() {
            return Err(EmitError::new(
                "Object.assign with a dynamic record source onto a concrete callable interface is not supported",
            ));
        }
        // A concrete callable-interface destination (a struct carrying a
        // synthetic `__smelt_call` field plus its declared data/method fields)
        // is built as a typed struct literal: the base callable fills
        // `__smelt_call` and each recorded property fills its like-named field,
        // every value coerced to the field's exact type. This is what turns the
        // `debounce`/`throttle` pattern (a local function that receives
        // `fn.schedule = …` writes and is then returned at a callable-interface
        // type) into a real value instead of the previous behavior that dropped
        // the props and returned only the bare callable.
        if let Some(text) = self.callable_object_struct_expr(callable, props, dest_ty)? {
            return Ok(text);
        }
        self.operand_expr(callable)
    }

    /// Build a typed callable-interface struct literal for `CallableObjectAssign`.
    ///
    /// Reuses the same field-iteration contract as
    /// [`Self::record_literal_expr_for_dest`]: the destination's declared fields
    /// (including the synthetic `__smelt_call` slot and any generic phantom) are
    /// emitted in order. The base callable supplies `__smelt_call`; each other
    /// field is filled from the recorded property of the same name (last write
    /// wins, already deduplicated upstream), coerced to the field's exact type
    /// through `value_at_type`. An `Optional` field with no matching property
    /// falls back to its default. A non-`Optional` field with no covering
    /// property is a hard [`EmitError`] rather than a silent `Default::default()`
    /// — a build blocker is preferable to an inert struct, and this only fires
    /// for genuinely uncovered required fields (the working `Object.assign`
    /// construction path always covers every declared field it targets).
    ///
    /// Returns `Ok(None)` when the destination is not a known record shape or is
    /// not a callable interface (no `__smelt_call` field), so the caller keeps
    /// its bare-callable fallback for non-interface destinations.
    fn callable_object_struct_expr(
        &self,
        callable: &Operand,
        props: &[(Symbol, Operand)],
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(Type::Class { name, args }) = self.mir.types.get(dest_ty) else {
            return Ok(None);
        };
        let type_symbol = *name;
        let type_args = args.clone();
        if !self.is_interface_record_type(dest_ty) && !self.mir.has_class(type_symbol) {
            return Ok(None);
        }
        let Some(fields) = self.structural_record_fields(dest_ty) else {
            return Ok(None);
        };
        if fields.is_empty() {
            return Ok(None);
        }
        // Only a genuine callable interface (one carrying the synthetic
        // `__smelt_call` storage slot) is constructed this way; a plain record
        // destination is left to the ordinary record path.
        if !fields
            .iter()
            .any(|field| self.symbol_name(field.name) == Ok(SMELT_CALL))
        {
            return Ok(None);
        }

        let mut prop_values = HashMap::new();
        for (key, value) in props {
            // Keyed by the *interned* name, the same one the field side reads:
            // a source property `isPending` interns as `is_pending` and records
            // `isPending` as its source spelling, so matching source spelling
            // against interned field name would miss every camel-cased member.
            prop_values.insert(self.context.names().field_text(self.mir, *key), value);
        }

        let mut field_text = Vec::new();
        for field in &fields {
            let raw_name = self.symbol_name(field.name)?;
            let field_name = self.context.names().field_text(self.mir, field.name);
            let value = if raw_name == SMELT_CALL {
                self.value_at_type(callable, field.ty)?
            } else if let Some(entry_value) = prop_values.get(&field_name) {
                self.value_at_type(entry_value, field.ty)?
            } else if matches!(self.mir.types.get(field.ty), Some(Type::Optional(..))) {
                self.default_value(field.ty)?
            } else {
                return Err(EmitError::new(format!(
                    "callable object construction is missing a value for required field `{raw_name}`"
                )));
            };
            field_text.push(FieldInit::new(field_name, value.delimited()));
        }
        self.callable_record_literal(field_text, type_symbol, type_args.len())
            .map(Some)
    }

    /// The struct literal of a callable record, from its rendered `fields`.
    pub(super) fn callable_record_literal(
        &self,
        mut fields: Vec<FieldInit>,
        class: Symbol,
        type_arg_count: usize,
    ) -> Result<RustExpr, EmitError> {
        self.push_phantom_field(&mut fields, class, type_arg_count);
        self.push_class_identity_field(&mut fields, class, None);
        self.push_function_identity_field(&mut fields, class, None);
        let type_name = self.type_rust_name(class)?;
        // A callable object shared by identity is a fresh cell.
        if self.context.is_reference_class(class) {
            let inner =
                crate::class_polymorphism::inner_literal(self.mir, self.context, class, &fields)?;
            return Ok(RustExpr::atom(format!(
                "{type_name}({})",
                crate::record_cell::new_shared_cell(&inner)
            )));
        }
        Ok(RustExpr::loose(format!(
            "{type_name} {{ {} }}",
            FieldInit::list(&fields)
        )))
    }
}

impl FunctionEmitter<'_> {
    /// The temporaries whose value is a member read off an erased object that
    /// a later erased call invokes, through any number of forwarding copies.
    ///
    /// Each gets a receiver SLOT: the statement assigning the temporary
    /// copies the member read's base into it (an erased value's handle, so a
    /// reference-count bump), and the call installs `this` from the slot. The
    /// base is live at the read by construction -- the read reads it -- so the
    /// receiver never depends on whether a statement between the read and the
    /// call moves the base. Empty in a program without the receiver channel.
    pub(super) fn receiver_snapshot_slots(&self) -> &HashSet<LocalId> {
        self.receiver_snapshot_slots.get_or_init(|| {
            let mut slots = HashSet::new();
            if !self.context.demand().has(Need::ThisChannel) {
                return slots;
            }
            let mut note = |callee: &Operand| {
                if let Operand::Copy(place) | Operand::Move(place) = callee
                    && let Some(slot) = self.snapshot_slot_of_place(place, 0)
                {
                    slots.insert(slot);
                }
            };
            for block in &self.function.blocks {
                for statement in &block.statements {
                    if let Some(
                        Rvalue::ClosureCall { callee, .. }
                        | Rvalue::ClosureCallSpread { callee, .. }
                        | Rvalue::ClosureCallRest { callee, .. },
                    ) = statement.value()
                    {
                        note(callee);
                    }
                }
                if let Some(Terminator::Call {
                    callee: Callee::Indirect(operand),
                    ..
                }) = &block.terminator
                {
                    note(operand);
                }
            }
            slots
        })
    }

    /// The temporary in `place`'s forwarding chain whose own value is a member
    /// read off an erased value, when `place` is a temporary (a member read
    /// the call reads in place has no slot: the call reads its base itself).
    fn snapshot_slot_of_place(&self, place: &Place, depth: usize) -> Option<LocalId> {
        let Place::Local(local) = place else {
            return None;
        };
        if let ErasedCallReceiver::Snapshot(slot) = self.temp_call_receiver(*local, depth) {
            Some(slot)
        } else {
            None
        }
    }

    /// What a call through the compiler temporary `local` supplies as `this`.
    ///
    /// Followed through forwarding copies and receiver binds: a member read
    /// off an erased value is a member call (`Snapshot`), a chain ending at a
    /// user binding, a parameter, or any other single value (a call's result,
    /// a closure) is a plain call, and so is a temporary assigned in more than
    /// one branch (a conditional, comma or logical callee, none of which is a
    /// reference). A member read off a TYPED object is left `Unresolved`: it
    /// is a typed method call that installs its own receiver (`BindThis`).
    fn temp_call_receiver(&self, local: LocalId, depth: usize) -> ErasedCallReceiver {
        const MAX_DEPTH: usize = 8;
        if depth >= MAX_DEPTH {
            return ErasedCallReceiver::Unresolved;
        }
        if let Some((_, receiver)) = self.bound_for_one_call(local) {
            return ErasedCallReceiver::TypedBase(receiver.clone());
        }
        if self.member_read_receiver(local).is_some() {
            return ErasedCallReceiver::Snapshot(local);
        }
        match self.single_assigned_temp_value(local) {
            // A JOIN of branches: the value of a conditional, comma or logical
            // callee (`(c ? a.map : b.map)(f)`), none of which is a reference,
            // so JavaScript calls it with `this = undefined`. A member call's
            // callee is never a join: its member read is the one assignment.
            None if self.temp_assignment_count(local) > 1 => ErasedCallReceiver::Plain,
            None => ErasedCallReceiver::Unresolved,
            Some(
                Rvalue::Use(
                    Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source)),
                )
                | Rvalue::BindThis {
                    callee:
                        Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source)),
                    ..
                },
            ) => match self.local_decl(*source).map(|decl| &decl.kind) {
                Ok(LocalKind::Temp) => self.temp_call_receiver(*source, depth.saturating_add(1)),
                _ => ErasedCallReceiver::Plain,
            },
            Some(
                Rvalue::Use(
                    Operand::Copy(Place::Field { .. } | Place::Index { .. })
                    | Operand::Move(Place::Field { .. } | Place::Index { .. }),
                )
                | Rvalue::BindThis { .. }
                | Rvalue::BindOwnThis { .. }
                | Rvalue::OptionalField { .. }
                | Rvalue::OptionalIndex { .. },
            ) => ErasedCallReceiver::Unresolved,
            Some(_) => ErasedCallReceiver::Plain,
        }
    }

    /// How many times the body assigns the compiler temporary `local`.
    fn temp_assignment_count(&self, local: LocalId) -> usize {
        self.temp_assigned_values(local).count()
    }

    /// The rvalues the body assigns to the compiler temporary `local`: by an
    /// `Assign`, or by an operation that answers a value of its own type under a
    /// handler's unwind edge (`v.m` inside a `try`).
    pub(in crate::emitter) fn temp_assigned_values(
        &self,
        local: LocalId,
    ) -> impl Iterator<Item = &Rvalue> {
        self.function.blocks.iter().flat_map(move |block| {
            let guarded = match &block.terminator {
                Some(Terminator::Call {
                    callee: Callee::Op(value, Some(_)),
                    dest,
                    ..
                }) if *dest == local => Some(value.as_ref()),
                _ => None,
            };
            block
                .statements
                .iter()
                .filter_map(move |statement| local_analysis::temp_assigned_value(statement, local))
                .chain(guarded)
        })
    }

    /// The one rvalue a compiler temporary is assigned, if it is assigned once.
    pub(in crate::emitter) fn single_assigned_temp_value(&self, local: LocalId) -> Option<&Rvalue> {
        if !matches!(self.local_decl(local).ok()?.kind, LocalKind::Temp) {
            return None;
        }
        let mut assigned = self.temp_assigned_values(local);
        let value = assigned.next()?;
        assigned.next().is_none().then_some(value)
    }

    /// The receiver of the member read a temporary is assigned, when that read
    /// is off an erased value: `base` of `base.m` / `base[k]`, and the
    /// receiver of an optional `receiver?.m`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only a projected read, a receiver bind of one, or an optional member read is a member read"
    )]
    fn member_read_receiver(&self, local: LocalId) -> Option<Operand> {
        match self.single_assigned_temp_value(local)? {
            Rvalue::Use(
                Operand::Copy(Place::Field { base, .. } | Place::Index { base, .. })
                | Operand::Move(Place::Field { base, .. } | Place::Index { base, .. }),
            )
            | Rvalue::BindThis {
                callee:
                    Operand::Copy(Place::Field { base, .. } | Place::Index { base, .. })
                    | Operand::Move(Place::Field { base, .. } | Place::Index { base, .. }),
                ..
            } => self
                .local_decl(*base)
                .is_ok_and(|decl| self.has_dynamic_shape(decl.ty))
                .then_some(Operand::Copy(Place::Local(*base))),
            Rvalue::OptionalField {
                receiver: Operand::Copy(place) | Operand::Move(place),
                ..
            }
            | Rvalue::OptionalIndex {
                receiver: Operand::Copy(place) | Operand::Move(place),
                ..
            // An optional member read is a member read whatever its receiver's
            // type: `o?.m()` runs `m` with `o` as its `this` (only when `o` is
            // present), a typed `o` included.
            } => Some(Operand::Copy(place.clone())),
            _ => None,
        }
    }

    /// The Rust name of `slot`'s receiver snapshot.
    pub(super) fn receiver_snapshot_name(&self, slot: LocalId) -> Result<String, EmitError> {
        Ok(format!("smelt_receiver_{}", self.local_name(slot)?))
    }

    /// The statement that snapshots `slot`'s receiver, emitted just before the
    /// member read assigning `slot`; `None` for any other local.
    pub(super) fn receiver_snapshot_statement(
        &self,
        slot: LocalId,
    ) -> Result<Option<String>, EmitError> {
        if !self.receiver_snapshot_slots().contains(&slot) {
            return Ok(None);
        }
        let Some(receiver) = self.member_read_receiver(slot) else {
            return Ok(None);
        };
        // A typed receiver (`o?.m()` on an interface value) erases through
        // its own `IntoSmeltUnknown` view, as a typed member call's lazy
        // receiver does (see `lazy_receiver_erasure`).
        let receiver_ty = self.operand_ty(&receiver)?;
        let erased_receiver = self.has_dynamic_shape(receiver_ty)
            || matches!(self.mir.types.get(receiver_ty), Some(Type::Optional(inner, _)) if self.has_dynamic_shape(*inner));
        let erased = if erased_receiver {
            self.erase(&receiver)?
        } else {
            let lazy =
                self.lazy_receiver_erasure(&RustExpr::bound("smelt_bound_receiver"), receiver_ty)?;
            RustExpr::atom(format!(
                "{{ let smelt_bound_receiver = {}; {} }}",
                self.operand_expr(&receiver)?.cloned_value().delimited(),
                lazy.delimited()
            ))
        };
        Ok(Some(format!(
            "    {} = {};\n",
            self.receiver_snapshot_name(slot)?,
            erased.delimited()
        )))
    }
}

/// The JavaScript receiver a call through an erased callee supplies (see
/// `FunctionEmitter::with_erased_call_receiver`).
enum ErasedCallReceiver {
    /// A member call reading its member in place: `this` is this erased local.
    Base(LocalId),
    /// A member call through a function-valued field of a TYPED object: `this`
    /// is that object, erased only when the callee reads it.
    TypedBase(Operand),
    /// A member call through a temporary: `this` is that temporary's
    /// receiver snapshot (`FunctionEmitter::receiver_snapshot_slots`).
    Snapshot(LocalId),
    /// A plain call: `this` is `undefined`.
    Plain,
    /// Not decidable from the callee's shape; the channel is left as it is.
    Unresolved,
}

impl FunctionEmitter<'_> {
    /// The erased view of a typed receiver, built inside a lazy `this` thunk.
    ///
    /// An instance of a generic class or interface erases through its own
    /// `IntoSmeltUnknown` impl, which renders each callable field with the
    /// type's parameters in scope (`with: Rc<dyn Fn(&T, ..)>` at
    /// `T = SmeltUnion1344`). The inline record erasure renders a callable
    /// field at its declared type from the CALLER's scope, where `T` is not
    /// bound, and spelled it `&SmeltUnknown`: the thunk did not compile
    /// (ts-pattern's `match(x).with(..)`, date-fns' `Parser<Value>`).
    pub(super) fn lazy_receiver_erasure(
        &self,
        receiver: &RustExpr,
        receiver_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if self.is_generic_instance(receiver_ty) {
            return Ok(RustExpr::chain(format!(
                "IntoSmeltUnknown::into_smelt_unknown({})",
                receiver.delimited()
            )));
        }
        self.erase_rendered(receiver, receiver_ty)
    }

    /// Whether `ty` is a class or interface instance with type arguments: the
    /// generated type's generic `IntoSmeltUnknown` impl then erases it. Every
    /// argument meets that impl's bounds: a concrete type or an out-of-scope
    /// parameter (rendered as the erased carrier) by its own impls, and an
    /// in-scope parameter because generated generics all carry the same bound
    /// set (`Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static`).
    fn is_generic_instance(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Class { args, .. }) if !args.is_empty())
    }
}
