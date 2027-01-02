//! Calling and building function values: closure construction, closure calls
//! with fixed or spread arguments, and `this` binding.

use super::*;
use crate::rust::{FieldInit, RustExpr};
use smelt_hir::{FunctionType, Symbol};
use smelt_mir::FunctionKind;

impl FunctionEmitter<'_> {
    /// Statements that end in a callable object of type `ty` with the members of
    /// `smelt_bound_object`, a copy of the callee, and `slot` as its function.
    ///
    /// A copy of an object shared by identity is a handle on that object, which
    /// keeps the function it has: the result is an object of its own.
    fn callable_object_with_slot(&self, ty: TypeId, slot: &str) -> Result<String, EmitError> {
        if !self.is_reference_class_type(ty) {
            return Ok(format!(
                "let mut smelt_bound_object = smelt_bound_object; smelt_bound_object.{SMELT_CALL} = {slot}; smelt_bound_object"
            ));
        }
        let (Some(Type::Class { name, args }), Some(fields)) =
            (self.mir.types.get(ty), self.structural_record_fields(ty))
        else {
            return Err(EmitError::new("a callable object is a record"));
        };
        let mut members = Vec::new();
        for field in &fields {
            let member = self.context.names().field_text(self.mir, field.name);
            let value = if self.symbol_name(field.name)? == SMELT_CALL {
                slot.to_owned()
            } else {
                let held = RustExpr::chain(crate::record_cell::read_place(
                    self.mir,
                    self.context,
                    *name,
                    "smelt_bound_object.0",
                    field.name,
                ));
                if self.context.cell_fields().holds(*name, field.name) {
                    held.into_string()
                } else {
                    held.cloned_value().into_string()
                }
            };
            members.push(FieldInit::new(member, value));
        }
        Ok(self
            .callable_record_literal(members, *name, args.len())?
            .into_string())
    }

    /// Install a receiver on a callable value.
    ///
    /// `receiver` is `None` for `BindOwnThis`: the receiver is the running
    /// frame's own `this` (`smelt_frame_this`, already a `SmeltUnknown`), so
    /// no MIR temporary reads it and it always takes the eager install path.
    pub(super) fn bind_this_expr(
        &self,
        callee: &Operand,
        receiver: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let receiver_text = match receiver {
            Some(operand) => self.erase(operand)?,
            None => RustExpr::chain(self.this_read_text()),
        };
        // A callee that still has its `Type::Function` keeps it: the
        // typed `smelt_bind_this` method returns a `SmeltErasedFunction`
        // so binding a receiver never costs the callable its static
        // shape. Only an already-erased callee goes through the free
        // function, which also handles a callable OBJECT receiver.
        // A method read off an instance is made the function the bind answers.
        let method = self.typed_method_value(callee, dest_ty, &self.render_scope())?;
        let callee_ty = if method.is_some() {
            dest_ty
        } else {
            self.operand_ty(callee)?
        };
        // A function that may be absent takes the receiver when it is there; the
        // call says what an absent one throws, once its arguments ran.
        if let Some(&Type::Optional(present_ty, _)) = self.mir.types.get(callee_ty)
            && let Some(Type::Function(function)) = self.mir.types.get(present_ty)
        {
            let present = RustExpr::path("smelt_present_callee");
            let bound = if self.is_erased_unknown_rest_function(function) && !function.may_throw {
                present.postfix(format!(".smelt_bind_this({})", receiver_text.delimited()))
            } else {
                self.bound_function_expr(
                    (callee, present_ty),
                    (function, &present),
                    receiver,
                    &receiver_text,
                )?
            };
            let held = self.callable_at_substituted_abi(callee)?.cloned_value();
            return Ok(held.postfix(format!(
                ".map(|smelt_present_callee| {})",
                bound.delimited()
            )));
        }
        // An override that takes any arguments, read off the slot of a method
        // that names its own, is converted before the receiver is installed.
        if let (Some(Type::Function(held)), Some(Type::Function(taken))) =
            (self.mir.types.get(callee_ty), self.mir.types.get(dest_ty))
            && !self.is_erased_unknown_rest_function(held)
            && self.is_erased_unknown_rest_function(taken)
            && !taken.may_throw
        {
            let converted = self.value_at_type(callee, dest_ty)?;
            return Ok(converted.postfix(format!(
                ".smelt_bind_this({receiver_text})",
                receiver_text = receiver_text.delimited()
            )));
        }
        // A callable OBJECT (a callable interface's struct, such as es-toolkit's
        // `DebouncedFunction<F>`) carries its receiver on a copy whose call slot
        // installs it: `debounced.apply(this, args)` then passes `this`
        // explicitly instead of relying on the caller's channel.
        if let Some(call_ty) = self.callable_interface_call_field_ty(callee_ty)
            && let Some(Type::Function(function)) = self.mir.types.get(call_ty).cloned()
        {
            let held = self.callable_slot(&RustExpr::atom("smelt_bound_object"), callee_ty);
            let slot = if self.is_erased_unknown_rest_function(&function) && !function.may_throw {
                format!("{}.smelt_bind_this(smelt_bound_this.clone())", held.tight())
            } else {
                let params = (0..function.params.len())
                    .map(|index| format!("smelt_bound_arg_{index}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "{{ let smelt_bound_callee = {held}; let smelt_bound_receiver = smelt_bound_this.clone(); let smelt_bound: {ty} = ::std::rc::Rc::new(move |{params}| {{ let _smelt_this_guard = smelt_push_this(smelt_bound_receiver.clone()); (smelt_bound_callee)({params}) }}); smelt_bound }}",
                    held = held.delimited(),
                    ty = self.rendered_type(call_ty)?,
                )
            };
            let object = self.operand_expr(callee)?;
            let bound = self.callable_object_with_slot(callee_ty, &slot)?;
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_bound_object = {object}; let smelt_bound_this = {receiver_text}; {bound} }}",
                object = object.cloned_value().delimited(),
                receiver_text = receiver_text.delimited(),
            )));
        }
        if let Some(Type::Function(function)) = self.mir.types.get(callee_ty).cloned() {
            // A `Type::Function` has two Rust spellings (see `rust_type`):
            // the erased `SmeltErasedFunction` struct, which carries the
            // bind as a method, and a typed `Rc<dyn Fn(..)>` closure,
            // which does not. The typed form is rebound by wrapping it in
            // an arity-matched closure of the SAME type; the explicit
            // annotation is what lets the parameter types be inferred
            // from the coercion target instead of respelled here.
            if self.is_erased_unknown_rest_function(&function) && !function.may_throw {
                // The MIR type says "erased-rest function", but that is
                // not the same question as "the emitted Rust VALUE is an
                // owned `SmeltErasedFunction`". A borrowed callback
                // handle (`&dyn Fn(..)`, how a function PARAMETER is
                // rendered) and an erased field read on an erased
                // receiver (a `SmeltUnknown`) both carry this type while
                // being something else in Rust, and neither can host the
                // binding: a borrow cannot move into the `'static`
                // callback a bound callable needs, and a `SmeltUnknown`
                // is not the struct the destination expects.
                // `callee_uses_erased_call_method` is the single
                // authority for that distinction, so it decides here
                // too. When it says no, the callee is emitted unchanged
                // and the receiver is not installed -- the behavior
                // every member call had before the channel existed. It
                // is a known gap, recorded rather than turned into a
                // hard error, because erroring would reject programs
                // that transpile today.
                if !self.callee_uses_erased_call_method(callee)? {
                    return self.value_at_type(callee, dest_ty);
                }
                return Ok({
                    let bound_callee = self.operand_expr(callee)?;
                    bound_callee.postfix(format!(
                        ".smelt_bind_this({receiver_text})",
                        receiver_text = receiver_text.delimited()
                    ))
                });
            }
            let held = match method {
                Some(value) => value,
                None => self.operand_expr(callee)?.cloned_value(),
            };
            return self.bound_function_expr(
                (callee, callee_ty),
                (&function, &held),
                receiver,
                &receiver_text,
            );
        }
        {
            Ok(RustExpr::chain(format!(
                "smelt_bind_this({}, {receiver_text})",
                self.erase(callee)?.delimited(),
                receiver_text = receiver_text.delimited()
            )))
        }
    }

    /// `held`, a value of the typed function `callee` is, as a function of the
    /// same type that installs `receiver` for each of its calls.
    fn bound_function_expr(
        &self,
        (callee, callee_ty): (&Operand, TypeId),
        (function, held): (&FunctionType, &RustExpr),
        receiver: Option<&Operand>,
        receiver_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let params = (0..function.params.len())
            .map(|index| format!("smelt_bound_arg_{index}"))
            .collect::<Vec<_>>()
            .join(", ");
        // A receiver that is still a concrete value (a class
        // instance at an ordinary `obj.field(..)` call) is erased
        // only if the callee actually reads `this`: the wrapper
        // installs a THUNK, and `smelt_this()` forces it. Erasing
        // it eagerly would rebuild the instance's whole erased
        // view — every prototype member included — on every call
        // through a function-valued field.
        let typed_receiver = match receiver {
            Some(operand) => {
                let receiver_ty = self.operand_ty(operand)?;
                (!matches!(self.mir.types.get(receiver_ty), Some(Type::Unknown)))
                    .then_some((operand, receiver_ty))
            }
            None => None,
        };
        let (bind_receiver, install) = if let Some((typed_operand, receiver_ty)) = typed_receiver {
            let lazy_erase = self.lazy_receiver_erasure(
                &RustExpr::path("smelt_bound_receiver").cloned_value(),
                receiver_ty,
            )?;
            let erased_receiver = self.mark_erased_inline_constructor(typed_operand, lazy_erase)?;
            (
                format!(
                    "let smelt_bound_receiver = {};",
                    self.operand_expr(typed_operand)?.cloned_value().delimited()
                ),
                format!(
                    "smelt_push_this_lazy(smelt_bound_receiver.clone(), |smelt_bound_receiver| {lazy_erase})",
                    lazy_erase = erased_receiver.delimited()
                ),
            )
        } else if receiver.is_none() {
            (
                "let smelt_bound_this = smelt_frame_this.clone();".to_owned(),
                "smelt_push_binding(smelt_bound_this.clone())".to_owned(),
            )
        } else {
            (
                format!(
                    "let smelt_bound_this = {receiver_text};",
                    receiver_text = receiver_text.delimited()
                ),
                "smelt_push_this(smelt_bound_this.clone())".to_owned(),
            )
        };
        // A generic class's function-valued field is STORED with
        // its erased declared return (a union mentioning `T` has no
        // concrete spelling at the declaration), while the read is
        // typed with the receiver's arguments substituted. The
        // wrapper has the read's type, so it converts the stored
        // callable's result the way a direct call through the field
        // does (see `declared_slot_return_is_erased`).
        // The wrapper has the callee's substituted type, which every local
        // and call site of the bound value agrees on; a callee stored in a
        // generic record's slot is called at the slot's DECLARED ABI, so
        // each argument is bridged across that seam as it is forwarded
        // (`apply: (fn: (value: T) => T) => T` at `T = number` wants
        // `Fn(&f64)` callbacks, the wrapper receives `Fn(f64)` ones).
        let declared = self.class_field_declared_function_type(callee);
        let lends = |index: usize, param: TypeId| {
            declared.as_ref().is_some_and(|slot| {
                slot.params.get(index).is_some_and(|declared_param| {
                    self.with_declared_slot_abi(self.callee_is_nested_slot(callee), || {
                        self.callback_param_is_shared_reference(slot, index, *declared_param)
                    })
                })
            }) && !self.callback_param_is_shared_reference(function, index, param)
        };
        let bridged_args = function
            .params
            .iter()
            .enumerate()
            .map(|(index, param)| {
                let argument = RustExpr::path(format!("smelt_bound_arg_{index}"));
                if lends(index, *param) {
                    return Ok(argument.lent());
                }
                self.slot_argument_at_declared_abi(callee, index, *param, argument)
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        let forwarded_args = self
            .arguments_as_slot_takes_them(callee, bridged_args)?
            .join(", ");
        let direct_call = RustExpr::atom(format!("(smelt_bound_callee)({forwarded_args})"));
        let forwarded = if self.declared_slot_return_is_erased(callee, function) {
            let unknown_ty = self.type_id(Type::Unknown)?;
            self.rendered_at_type(
                &direct_call,
                unknown_ty,
                function.return_ty,
                &self.render_scope(),
            )?
        } else {
            direct_call
        };
        let (measured, recorded) = self.bound_target_record(callee, callee_ty, function)?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_bound_callee = {callee};{measured}                          {bind_receiver}                          let smelt_bound: {ty} = ::std::rc::Rc::new(move |{params}| {{                          let _smelt_this_guard = {install};                          {forwarded} }}); {recorded} }}",
            callee = held.tight(),
            // `impl Trait` is illegal in a `let` annotation, and the
            // annotation is precisely what drives parameter inference
            // here, so the boxed `dyn` spelling is required.
            ty = self.rendered_type(callee_ty)?,
            forwarded = forwarded.delimited(),
        )))
    }

    /// A closure value at its destination.
    pub(super) fn closure_value_expr(
        &self,
        id: smelt_mir::ClosureId,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let unnamed = self.closure_value_unnamed_expr(id, dest_ty)?;
        let measured = self.register_typed_function_length(id, dest_ty, unnamed)?;
        let named = self.register_typed_function_name(id, dest_ty, measured)?;
        self.as_made_class(id, dest_ty, named)
    }

    /// `function`, the closure `id` at `dest_ty`, as the class it is, where that is one
    /// made at each evaluation ([`smelt_hir::ClosureThis::MadeClass`]): it has the
    /// identity of the class read as an object, as the function of a class evaluated
    /// once has ([`super::class_items`]).
    fn as_made_class(
        &self,
        id: smelt_mir::ClosureId,
        dest_ty: TypeId,
        function: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let closure = self.mir_closure(id)?;
        if closure.this_binding != smelt_hir::ClosureThis::MadeClass
            || !self.context.demand().has(Need::ClassValue)
        {
            return Ok(function);
        }
        let Some(held) = closure.captures.first() else {
            return Ok(function);
        };
        let Some(Type::Class { name: frame, .. }) = self.mir.types.get(held.ty) else {
            return Ok(function);
        };
        // A class value that cannot construct is no function: code without types could
        // not call what it gets then.
        let constructs = crate::classes::find_class(self.mir, *frame)
            .and_then(|found| found.statics_of)
            .map(|owner| self.statics_frame_constructor(*frame, owner))
            .transpose()?
            .flatten()
            .is_some();
        if !constructs {
            return Ok(function);
        }
        let class = Operand::Copy(Place::Local(held.source_local));
        let callback = match self.mir.types.get(dest_ty) {
            Some(Type::Function(_)) if self.is_erased_callable(dest_ty)? => "smelt_class.callback",
            Some(Type::Function(_))
                if self.is_callable_handle(dest_ty)?
                    && !self.captures_borrowed_parameter(closure)? =>
            {
                "smelt_class"
            }
            // It is no allocation of its own that could have an identity.
            Some(Type::Function(_)) => return Ok(function),
            _ => return self.erase(&class),
        };
        let identity = self.made_class_identity(*frame, &self.operand_expr(&class)?.tight())?;
        // Read before the closure takes the class it holds.
        Ok(RustExpr::atom(format!(
            "{{ let smelt_identity = {identity}; let smelt_class = {function}; smelt_join_function_identity(&{callback}, &smelt_identity); smelt_class }}",
            function = function.delimited(),
        )))
    }

    /// A closure created as a typed `Rc<dyn Fn>` whose `Function.prototype.length`
    /// differs from the one its static signature implies, in a program that
    /// reads function lengths: its allocation records its own length.
    ///
    /// Rule (ECMA-262 `FunctionLength`, fixed when the function object is
    /// created): `(a, b?) => ..` has length 2, but a signature only knows how
    /// many arguments a call may omit (`b?` may be), so a read through a handle
    /// the emitter cannot trace to this closure (a record element, a list
    /// element, a parameter) fell back to the signature's `1`. Requirement:
    /// every handle to the value reads the closure's own length. A closure
    /// records nothing only when each of its parameters counts: `(a, b = 2) => ..`
    /// has the Rust type of a two-parameter function and may be stored as one,
    /// with no adapter between them.
    fn register_typed_function_length(
        &self,
        id: smelt_mir::ClosureId,
        dest_ty: TypeId,
        value: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        if !self.context.demand().has(Need::FunctionLengths) {
            return Ok(value);
        }
        let Some(Type::Function(signature)) = self.mir.types.get(dest_ty) else {
            return Ok(value);
        };
        let closure = self.mir_closure(id)?;
        if self.captures_borrowed_parameter(closure)? {
            return Ok(value);
        }
        let length = self.static_length_of(closure)?;
        // A trailing parameter typed `Option<T>` may be optional in another
        // signature of the same Rust type (`(a, b) => ..` stored in a
        // `(a: number, b?: number) => number` slot, no adapter between them),
        // whose implied length then differs from this closure's.
        let fixed = closure
            .params
            .get(..closure.rest.unwrap_or(closure.params.len()));
        let optional_tail = fixed.and_then(<[_]>::last).is_some_and(|param| {
            closure
                .locals
                .get(
                    id_index(param.0, "closure parameter does not fit usize").unwrap_or(usize::MAX),
                )
                .is_some_and(|decl| matches!(self.mir.types.get(decl.ty), Some(Type::Optional(..))))
        });
        let every_parameter_counts = fixed.is_some_and(|counted| Some(counted.len()) == length);
        if every_parameter_counts
            && length == Some(function_name::signature_length(signature))
            && !optional_tail
        {
            return Ok(value);
        }
        if !self.is_callable_handle(dest_ty)? {
            return Ok(value);
        }
        // Read before the closure takes the target it may be read off.
        let (measure, own_length) = match length {
            Some(known) => (String::new(), format!("{known}.0")),
            None => (
                format!(
                    " let smelt_own_length = {};",
                    self.created_length_expr(closure)?.delimited()
                ),
                "smelt_own_length".to_owned(),
            ),
        };
        Ok(RustExpr::atom(format!(
            "{{{measure} let smelt_function_value = {value}; {register}(&smelt_function_value, {own_length}); smelt_function_value }}",
            value = value.delimited(),
            register = smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE,
        )))
    }

    /// Whether `closure` holds a parameter its function only borrows: a callback
    /// (`compare: &dyn Fn`) or a list (`xs: &mut SmeltList<f64>`).
    ///
    /// Such a closure is not `'static`, so its allocation cannot carry a length
    /// or a name. Nothing reads them: the parameter is owned wherever a closure
    /// over it is read (`compute_owned_callback_params`).
    fn captures_borrowed_parameter(&self, closure: &MirClosure) -> Result<bool, EmitError> {
        for capture in &closure.captures {
            let local = capture.source_local;
            if self.capture_is_borrowed_callback_param(local)?
                || self.parameter_needs_mutable_reference(local)
                || self.context.is_lent(self.function.id, local)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// A named closure created as a typed `Rc<dyn Fn>` in a program that
    /// reads function names: its allocation is registered under its
    /// `Function.prototype.name` (`smelt_named_function`), so a read through a
    /// parameter, a list element or a reassigned field answers it at run time
    /// (`FunctionEmitter::function_name_expr`). An async function or a generator
    /// is registered as one too, since `console.log` says so. Anything else is
    /// `made`.
    fn register_typed_function_name(
        &self,
        id: smelt_mir::ClosureId,
        dest_ty: TypeId,
        made: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        if !self.context.demand().has(Need::FunctionNames) || !self.is_callable_handle(dest_ty)? {
            return Ok(made);
        }
        let closure = self.mir_closure(id)?;
        if self.captures_borrowed_parameter(closure)? {
            return Ok(made);
        }
        let value = if closure.kind == FunctionKind::Plain {
            made
        } else {
            RustExpr::atom(format!(
                "smelt_function_of_kind({kind:?}, {made})",
                kind = closure.kind.constructor_name(),
                made = made.delimited()
            ))
        };
        let Some(name) = self.static_name_of(closure)? else {
            // Read before the closure takes the target it is read off.
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_own_name = {name}; smelt_named_function({value}, smelt_own_name) }}",
                name = self.bound_name_expr(closure)?.delimited(),
                value = value.delimited()
            )));
        };
        if name.is_empty() {
            return Ok(value);
        }
        Ok(RustExpr::atom(format!(
            "smelt_named_function({value}, {name:?})",
            value = value.delimited()
        )))
    }

    /// `callback`, the shared callback of the erased function made for `closure`,
    /// registered under its name as a typed one is
    /// ([`Self::register_typed_function_name`]).
    pub(super) fn named_callback(
        &self,
        closure: &MirClosure,
        callback: String,
    ) -> Result<String, EmitError> {
        if !self.context.demand().has(Need::FunctionNames)
            || self.captures_borrowed_parameter(closure)?
        {
            return Ok(callback);
        }
        Ok(match self.static_name_of(closure)? {
            Some(name) if !name.is_empty() => {
                format!("smelt_named_function({callback}, {name:?})")
            }
            Some(_) | None => callback,
        })
    }

    /// [`Self::closure_value_expr`] before its name registration.
    fn closure_value_unnamed_expr(
        &self,
        id: smelt_mir::ClosureId,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if !matches!(
            self.mir.types.get(dest_ty),
            Some(Type::Function(_) | Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) && !self.is_erased_class_type(dest_ty)
        {
            return self.default_value(dest_ty);
        }
        if let Some(closure) = self
            .mir
            .closures
            .get(id_index(id.0, "closure id does not fit usize")?)
        {
            let erased = !matches!(self.mir.types.get(dest_ty), Some(Type::Function(_)));
            self.ensure_closure_owns_callbacks(closure, erased)?;
        }
        // Emit the closure value directly at its destination type.
        //
        // A bare function-item-as-value wrapper carries a stable
        // `function_item_key`. Its erased form keeps reference identity
        // through the ERASE site's per-item accessor (`coercion::erase`);
        // its typed form needs the same, because typed function values
        // are compared with `===` too (`smelt_same_function_identity`).
        if let Some(accessor) = self.function_item_typed_accessor(id, dest_ty)? {
            return Ok(RustExpr::from(accessor));
        }
        let value = self.closure_expr_for_type(id, dest_ty)?;
        // An inline `function` expression (its own `this`) is a JavaScript
        // constructor and owns a `prototype`; an arrow does not. Its identity
        // is marked where the value is created, so every later view of it --
        // typed, erased, in another module -- answers `f.prototype` alike.
        // Function items carry the mark on their item identity
        // (`crate_builder`). Only a program that can read a property of a
        // function value (the erased runtime) has the identity to mark.
        let is_function_expression = self.mir_closure(id).is_ok_and(|closure| {
            closure.this_binding == smelt_hir::ClosureThis::Constructor
                && closure.function_item_key.is_none()
                && !closure.is_generator
                && !matches!(self.mir.types.get(closure.return_ty), Some(Type::Future(_)))
        });
        let escapes = self.mir_closure(id).is_ok_and(|closure| closure.escapes);
        // Only a `'static` value has an identity to mark: an erased function, a
        // `SmeltErasedFunction`, or a typed `Rc<dyn Fn>` that escapes (an
        // escaping closure owns every capture, `compute_owned_callback_params`).
        // A local typed closure may borrow a parameter (`compare: &dyn Fn`), so
        // it is marked where it is erased instead (`coercion::erase`).
        if is_function_expression && self.context.demand().has(Need::Unknown) {
            let mark = if self.is_erased_callable(dest_ty)? {
                "smelt_mark_constructor(&smelt_value.callback);"
            } else if matches!(self.mir.types.get(dest_ty), Some(Type::Function(_))) {
                if !escapes {
                    return Ok(value);
                }
                "smelt_mark_constructor(&smelt_value);"
            } else {
                "if let SmeltUnknown::Function(smelt_function) = &smelt_value { smelt_mark_constructor(smelt_function); }"
            };
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_value = {value}; {mark} smelt_value }}",
                value = value.delimited()
            )));
        }
        Ok(value)
    }

    /// `raw_call`, a call of `smelt_function` answering a value of `answer_ty`,
    /// where the optional callee `callee` holds that function, and `undefined`
    /// at `dest_ty` where it holds none.
    ///
    /// An absent answer of the call is the answer of `f?.()` too: it takes the
    /// layer of the absent callee unless `dest_ty` tells the two apart.
    pub(super) fn call_where_callable(
        &self,
        (callee, callee_text): (&Operand, &RustExpr),
        raw_call: &RustExpr,
        answer_ty: TypeId,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let scope = self.render_scope();
        let types = &self.mir.types;
        if let Some(Type::Optional(present, absence)) = types.get(dest_ty) {
            let shares_the_layer = matches!(types.get(answer_ty), Some(Type::Optional(_, own))
                if own == absence || !matches!(types.get(*present), Some(Type::Optional(..))));
            let (method, answer) = if shares_the_layer {
                ("and_then", dest_ty)
            } else {
                ("map", *present)
            };
            let call = self.rendered_at_type(raw_call, answer_ty, answer, &scope)?;
            return Ok(self.present_callee_call_expr(callee, callee_text, method, &call));
        }
        // An erased destination holds `undefined` itself.
        let call = self.rendered_at_type(raw_call, answer_ty, dest_ty, &scope)?;
        let undefined = self.rendered_at_type(
            &self.carrier_expr(self.carrier()?, &RustExpr::undefined()),
            self.type_id(Type::Unknown)?,
            dest_ty,
            &scope,
        )?;
        Ok(self
            .present_callee_call_expr(callee, callee_text, "map", &call)
            .postfix(format!(".unwrap_or({})", undefined.delimited())))
    }

    /// A call of a closure value.
    pub(super) fn closure_call_rvalue_expr(
        &self,
        callee: &Operand,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let callee_ty = self.operand_ty(callee)?;
        if self.has_dynamic_shape(callee_ty) {
            // The dynamic dispatch below matches on the ERASED carrier.
            // A union with concrete members renders as its generated
            // enum, not as `SmeltUnknown`, so it crosses the boundary
            // adapter first.
            let callee_text = if matches!(self.mir.types.get(callee_ty), Some(Type::Union(_)))
                && self.concrete_union_members(callee_ty).is_some()
            {
                self.erase(callee)?
            } else {
                self.operand_expr(callee)?
            };
            let rendered_args = args
                .iter()
                .map(|arg| self.erase(arg))
                .collect::<Result<Vec<_>, EmitError>>()?;
            // A `ClosureCall` carries the exact argument list; spread calls
            // are represented separately as `ClosureCallSpread`, which packs
            // and flattens the runtime vector. Pass these arguments verbatim
            // so a single array argument is delivered as one value instead of
            // being mistaken for a spread and flattened into its elements.
            let smelt_call_args = RustExpr::atom(format!("vec![{}]", rendered_args.join(", ")));
            let call_text = self.with_erased_call_receiver(
                callee,
                self.dynamic_callable_dispatch_expr(
                    &callee_text,
                    &smelt_call_args,
                    self.callee_spelling(callee).as_deref(),
                )?,
            )?;
            let unknown_ty = self.type_id(Type::Unknown)?;
            if matches!(self.mir.types.get(dest_ty), Some(Type::Function(_))) {
                return Ok(call_text);
            }
            return self.rendered_at_type(&call_text, unknown_ty, dest_ty, &self.render_scope());
        }
        // An optional call `f?.(args)` whose callee is an absent-able
        // `Option<Rc<dyn Fn(..)>>` must short-circuit to `None`
        // (JavaScript `undefined`) when the callee is missing, rather
        // than substitute a null-returning default callback and call it
        // unconditionally. Render it as `callee.map(|f| f(args))` so an
        // absent callee yields `None` and a present one yields
        // `Some(result)`. The non-throwing case is handled here; a
        // throwing inner function is routed through the terminator call
        // path (see MIR `ClosureCall` lowering) where
        // `optional_indirect_call_expr_for_dest` applies the same rule.
        if let Some(Type::Optional(inner_callee_ty, _)) = self.mir.types.get(callee_ty)
            && let Some(Type::Function(function)) = self.mir.types.get(*inner_callee_ty).cloned()
        {
            let callee_text = self.callable_at_substituted_abi(callee)?;
            let rendered_args = self.indirect_call_args_expr(&function, args)?;
            let (raw_call, answer_ty) = if function.may_throw {
                let raw_call = RustExpr::atom(format!(
                    "(smelt_function)({rendered_args}).unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))",
                    rendered_args = rendered_args.delimited()
                ));
                (raw_call, function.return_ty)
            } else {
                self.present_function_call(&function, &rendered_args)?
            };
            // `o.m?.()` is still a member call: the present function runs
            // with `o` as its `this`.
            let call_text =
                self.call_where_callable((callee, &callee_text), &raw_call, answer_ty, dest_ty)?;
            let counted = self.counted_call(callee, args, call_text, dest_ty)?;
            return self.with_member_call_receiver(callee, counted);
        }
        // A callable-object record IS callable: its synthetic
        // `__smelt_call` slot holds the underlying function. Falling
        // through to `default_value` below silently replaced the whole
        // call with `null` — es-toolkit's `memoize` (whose result type is
        // `F & { cache }`) lost every `memoized(value)` inside a callback
        // that way, with no diagnostic. Route the call through the slot.
        if let Some(call_text) = self.callable_object_slot_call_expr(callee, args, dest_ty)? {
            return Ok(call_text);
        }
        if !matches!(self.mir.types.get(callee_ty), Some(Type::Function(_))) {
            let unknown_ty = self.type_id(Type::Unknown)?;
            let call_text = self.erased_callee_call_expr(callee, args)?;
            return self.rendered_at_type(&call_text, unknown_ty, dest_ty, &self.render_scope());
        }
        let call_text = self.typed_closure_call_expr(callee, args, dest_ty, callee_ty)?;
        let counted = self.counted_call(callee, args, call_text, dest_ty)?;
        self.with_member_call_receiver(callee, counted)
    }

    /// `receiver.call(..)` / `receiver.apply(..)` on an erased receiver
    /// (`Rvalue::ErasedFunctionMethodCall`).
    ///
    /// `smelt_function_method` resolves the member as JavaScript does: on a
    /// function or callable object it is `Function.prototype.call`/`apply`,
    /// which installs the leading argument as the callee's `this`; on any
    /// other object it is the object's own member, called here with the
    /// object as its `this`.
    pub(super) fn erased_function_method_call_expr(
        &self,
        receiver: &Operand,
        method: Symbol,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let method_name = self.symbol_name(method)?;
        let receiver_text = self.erase(receiver)?;
        let rendered_args = args
            .iter()
            .map(|arg| self.erase(arg))
            .collect::<Result<Vec<_>, EmitError>>()?;
        let args_expr = RustExpr::atom(format!("vec![{}]", rendered_args.join(", ")));
        // The receiver is `this` for an object's own member; a function's
        // `call`/`apply` installs its own `this` inside, over this one. The
        // guard lives across the dispatch.
        let callee = self
            .callee_spelling(receiver)
            .map(|name| format!("{name}.{method_name}"));
        let dispatch = self.dynamic_callable_dispatch_expr(
            &RustExpr::path("smelt_method"),
            &args_expr,
            callee.as_deref(),
        )?;
        let call_text = RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let smelt_receiver = {receiver_text}; let _smelt_this_guard = smelt_push_this(smelt_receiver.clone()); let smelt_method = smelt_function_method(smelt_receiver, {method_name:?}); {dispatch} }}",
            receiver_text = receiver_text.delimited(), dispatch = dispatch.delimited()
        )));
        let unknown_ty = self.type_id(Type::Unknown)?;
        self.rendered_at_type(&call_text, unknown_ty, dest_ty, &self.render_scope())
    }

    /// A call of a callee with no static function type left to call it
    /// through (an `undefined`-able erased value captured before its
    /// `typeof f === "function"` guard, `Option<SmeltUnknown>`): the callee
    /// crosses into its erased form and is called through the dynamic
    /// dispatch, which calls a function or a callable object and throws
    /// JavaScript's `TypeError` for anything else.
    ///
    /// Answering the destination's default instead, as this path once did,
    /// made `values => lastValue(values)` in es-toolkit's `intersectionBy`
    /// return `null` without calling `lastValue`.
    pub(super) fn erased_callee_call_expr(
        &self,
        callee: &Operand,
        args: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let callee_text = self.erase(callee)?;
        let rendered_args = args
            .iter()
            .map(|arg| self.erase(arg))
            .collect::<Result<Vec<_>, EmitError>>()?;
        let args_expr = RustExpr::atom(format!("vec![{}]", rendered_args.join(", ")));
        self.with_erased_call_receiver(
            callee,
            self.dynamic_callable_dispatch_expr(
                &callee_text,
                &args_expr,
                self.callee_spelling(callee).as_deref(),
            )?,
        )
    }

    /// A call of a value whose static type is a function.
    fn typed_closure_call_expr(
        &self,
        callee: &Operand,
        args: &[Operand],
        dest_ty: TypeId,
        callee_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let callee_text = self.called_in_place(callee, args, self.operand_expr(callee)?);
        if callee_text.is_unit() {
            return self.default_value(dest_ty);
        }
        // A callee that renders as a crate function's name IS that function:
        // no local can take a crate function's name (see
        // `names::RustNames::body_scope`), so the text identifies it, and the
        // emitted signature is then looked up by the function's identity.
        let emitted_params = match self.context.names().function_named(callee_text.as_str()) {
            Some(function) => {
                self.emitted_function_param_types(&function_item::SignatureKey::Free(function))?
            }
            None => None,
        };
        let local_function = match callee.local() {
            Some(local) => match self.mir.types.get(self.local_decl(local)?.ty) {
                Some(Type::Function(function)) => Some(function),
                _ => None,
            },
            None => None,
        };
        let local_params = local_function.map(|function| function.params.as_slice());
        let inferred_function = match self.mir.types.get(callee_ty) {
            Some(Type::Function(function)) => Some(function),
            _ => None,
        };
        let inferred_params = match self.mir.types.get(callee_ty) {
            Some(Type::Function(function)) => function.params.as_slice(),
            _ => &[],
        };
        let params = local_params
            .or(emitted_params.as_deref())
            .unwrap_or(inferred_params);
        let rest_function = local_function.or(inferred_function);
        // The by-reference ABI is the callee's, and a local that received
        // the result of a generic call holds a value whose ABI was decided
        // by the callee's DECLARED signature, not by the instantiated type
        // MIR gave the local. See `emitted_call_result_function_type`.
        // A class's function-typed FIELD answers the same way, from its
        // declaration rather than from the instantiated field type
        // MIR resolved: see `class_field_declared_function_type`.
        let abi_function = callee
            .local()
            .and_then(|local| self.emitted_call_result_function_type(local))
            .or_else(|| self.class_field_declared_function_type(callee));
        let mut rendered_args = {
            let mut rendered_args = args
                .iter()
                .zip(params.iter())
                .enumerate()
                .map(|(index, (arg, written))| {
                    let param = &self.erased_instance(self.operand_ty(arg)?, *written)?;
                    let zero_defaulted = self.zero_defaulted_operand(
                        arg,
                        (
                            *param,
                            rest_function.is_some_and(|function| function.may_omit(index)),
                        ),
                        &self.render_scope(),
                    )?;
                    let text = if rest_function
                        .is_some_and(|function| self.param_passed_by_mut_ref(function, index))
                    {
                        match zero_defaulted {
                            Some(value) => RustExpr::loose(format!("&mut ({})", value.delimited())),
                            None => match self
                                .container_handle_argument(args, index, *param, None)?
                            {
                                Some(value) => value,
                                None => self.mutable_reference_argument_expr(arg, *param, None)?,
                            },
                        }
                    } else if abi_function.as_ref().map_or_else(
                        || {
                            rest_function.is_some_and(|function| {
                                self.callback_param_is_shared_reference(function, index, *param)
                            })
                        },
                        |function| {
                            function.params.get(index).is_some_and(|declared| {
                                self.with_declared_slot_abi(
                                    self.callee_is_nested_slot(callee),
                                    || {
                                        self.callback_param_is_shared_reference(
                                            function, index, *declared,
                                        )
                                    },
                                )
                            })
                        },
                    ) {
                        // The parameter is `&T`, so pass a reference. Borrowing
                        // the place is the point: this is the per-element
                        // whole-list copy that made array callbacks quadratic.
                        match zero_defaulted {
                            Some(value) => value.lent(),
                            None => self.shared_reference_argument_expr(arg, *param)?,
                        }
                    } else {
                        let value = match zero_defaulted {
                            Some(value) => value,
                            None => self.closure_value_argument_expr(arg, *param)?,
                        };
                        self.slot_argument_at_declared_abi(callee, index, *param, value)?
                    };
                    Ok(text)
                })
                .collect::<Result<Vec<_>, _>>()?;
            // A padded argument is a fresh temporary, so a
            // by-shared-reference parameter borrows it in place. Without
            // this the padding is the one argument in the ladder that
            // ignores the callee's ABI (E0308) — es-toolkit's
            // `isEqualWith` calls a six-parameter comparator with two
            // required arguments and four padded ones.
            for (index, param) in params.iter().enumerate().skip(rendered_args.len()) {
                let default_text = self.closure_value_padding_expr(*param)?;
                rendered_args.push(match (abi_function.as_ref(), rest_function) {
                    (Some(function), _) => match function.params.get(index) {
                        Some(declared) => {
                            self.callback_call_arg_expr(function, index, *declared, &default_text)
                        }
                        None => default_text,
                    },
                    (None, Some(function)) => {
                        self.callback_call_arg_expr(function, index, *param, &default_text)
                    }
                    (None, None) => default_text,
                });
            }
            rendered_args
        };
        if args.is_empty()
            && rendered_args.len() == 1
            && matches!(
                self.mir.types.get(callee_ty),
                Some(Type::Function(function)) if function.params.is_empty()
            )
        {
            rendered_args.clear();
        }
        let args_text = self
            .arguments_as_slot_takes_them(callee, rendered_args)?
            .join(", ");
        let callee_is_erased_rest = matches!(
            self.mir.types.get(callee_ty),
            Some(Type::Function(function))
                if self.is_erased_unknown_rest_function(function) && !function.may_throw
        );
        // The choice between the erased `.call(..)` ABI and a direct
        // invocation is answered once, by
        // `callee_uses_erased_call_method` (see its docs for the
        // precedence and why it matters); `rendered_call`'s
        // `Callee::Indirect` arm consults the same helper.
        let uses_erased_call_method = self.callee_uses_erased_call_method(callee)?;
        let viewed = if uses_erased_call_method {
            None
        } else {
            self.viewed_method_call(callee, &args_text)?
        };
        let call_text = if let Some(call) = viewed {
            RustExpr::atom(call)
        } else if uses_erased_call_method {
            callee_text.postfix(format!(".call({args_text})"))
        } else if self.callee_is_borrowed_function_handle(callee)? {
            callee_text.postfix(format!("({args_text})"))
        } else if self.operand_reads_through_ref_cell(callee) {
            // The callee was read out of a `RefCell` (a reference
            // class's function-typed field, or a shared closure
            // capture), and that read's guard lives to the end of the
            // enclosing statement. Calling it in place therefore runs
            // the callee while the cell is borrowed, and a class-field
            // arrow's body mutates that same cell ("already borrowed").
            // Binding the callable drops the guard before the call, and
            // it is CLONED rather than moved: a shared capture renders
            // as `(*cell.borrow())`, and an `Rc<dyn Fn ..>` moved out of
            // a `Ref` deref is E0507. Twin of the same binding in
            // `call.rs`.
            RustExpr::atom(format!(
                "{{ let smelt_callable = ::std::clone::Clone::clone(&{callee_text}); (smelt_callable)({args_text}) }}",
                callee_text = callee_text.tight()
            ))
        } else {
            RustExpr::atom(format!(
                "({callee_text})({args_text})",
                callee_text = callee_text.delimited()
            ))
        }
        .owned();
        self.closure_call_result_expr(
            callee,
            dest_ty,
            callee_ty,
            call_text,
            callee_is_erased_rest,
            uses_erased_call_method,
        )
    }

    /// The rendered call brought to the destination type.
    fn closure_call_result_expr(
        &self,
        callee: &Operand,
        dest_ty: TypeId,
        callee_ty: TypeId,
        call_text: RustExpr,
        callee_is_erased_rest: bool,
        uses_erased_call_method: bool,
    ) -> Result<RustExpr, EmitError> {
        let (source_ty, rendered_call_text) = match self.mir.types.get(callee_ty) {
            Some(Type::Function(function)) => {
                let returns_future = matches!(
                    self.mir.types.get(function.return_ty),
                    Some(Type::Future(_))
                );
                // A throwing callee invoked in statement position
                // propagates its error with `?` when the enclosing
                // emitted body itself returns a `Result` — a recoverable
                // JavaScript exception must stay recoverable. The
                // `panic!` is kept only where the surrounding Rust
                // signature genuinely cannot carry an error (a
                // non-throwing body, or a generator whose `?` would
                // target the wrong output type).
                let throwing_call_text = if function.may_throw && !returns_future {
                    if self.body_can_propagate_error() {
                        RustExpr::atom_on(
                            &call_text,
                            format!("{call_text}?", call_text = call_text.tight()),
                        )
                    } else {
                        call_text.postfix(".unwrap_or_else(|error| smelt_panic_throw(error))")
                    }
                } else {
                    call_text
                }
                .owned();
                // The fully-erased `SmeltErasedFunction::call` ABI always
                // yields a bare `SmeltUnknown`, regardless of the callee's
                // declared return type. Coercing the call result from the
                // declared `return_ty` (e.g. `T | undefined`, which lowers
                // to `Option<SmeltUnknown>`) would suppress the wrap the
                // destination needs, so treat the erased-rest call's source
                // type as `Unknown` and let `rendered_at_type` inject the
                // correct `Some(..)`/extraction at the assignment seam.
                // Only that `.call(..)` ABI erases the result: a callee
                // of the same shape held as a borrowed `&dyn Fn` handle
                // (a callback parameter, a borrowed capture) is invoked
                // directly and returns its declared `return_ty`, so
                // `(...args: any[]) => number` / `Callable[..., int]`
                // yields the `f64`/`i64` itself, which must not be
                // re-extracted from a `SmeltUnknown` (E0308).
                let source_ty = if (callee_is_erased_rest && uses_erased_call_method)
                    || self.declared_slot_return_is_erased(callee, function)
                {
                    self.type_id(Type::Unknown)?
                } else {
                    function.return_ty
                };
                (source_ty, throwing_call_text)
            }
            _ => (dest_ty, call_text),
        };
        // An erased call result bound to a function-typed local is
        // extracted to that function like any other typed destination:
        // every later use (a call, `Object.assign(fn, ..)`, an erasure)
        // renders the local as the typed `Rc<dyn Fn>` its MIR type
        // says (remeda `const fn = lazy(...lazyArgs)`).
        if callee_is_erased_rest
            && self
                .mir
                .types
                .get(dest_ty)
                .is_some_and(Type::is_bare_absent)
        {
            return Ok(RustExpr::atom(format!(
                "{{ {rendered_call_text}; {unit} }}",
                rendered_call_text = rendered_call_text.delimited(),
                unit = self.default_value(dest_ty)?.as_str()
            )));
        }
        self.rendered_at_type(
            &rendered_call_text,
            source_ty,
            dest_ty,
            &self.render_scope(),
        )
    }

    /// A call of a closure value with spread arguments.
    pub(super) fn closure_call_spread_expr(
        &self,
        callee: &Operand,
        args: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // A callee whose whole argument list is a type parameter (`(...args:
        // FArgs) => R`, a lifted argument list of
        // `docs/design/variadic-callable-generics.md`) called with that list
        // spread (`func(...args)`, `args: FArgs`) takes the list as written:
        // its Rust signature is `Fn(FArgs) -> R`, with no runtime list to pack.
        if let Some(Type::Function(function)) = self.mir.types.get(self.operand_ty(callee)?)
            && function.rest == Some(0)
            && let [list] = function.params.as_slice()
            && matches!(self.mir.types.get(*list), Some(Type::TypeParam { .. }))
            && self.operand_ty(args)? == *list
        {
            return self.closure_call_rvalue_expr(callee, std::slice::from_ref(args), dest_ty);
        }
        let unknown_ty = self.type_id(Type::Unknown)?;
        let args_ty = self.type_id(Type::List(unknown_ty))?;
        let args_text = self
            .inline_list_concat_operand_expr(args)?
            .unwrap_or(self.value_at_type(args, args_ty)?);
        self.closure_call_with_list_expr(callee, &args_text, dest_ty)
    }

    /// Emits a call of an all-rest function value whose rest list is written
    /// out as `items` (`Rvalue::ClosureCallRest`).
    pub(super) fn closure_call_rest_expr(
        &self,
        callee: &Operand,
        items: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let unknown_ty = self.type_id(Type::Unknown)?;
        let args_ty = self.type_id(Type::List(unknown_ty))?;
        let args_text = self.rvalue_expr_for_dest(&Rvalue::List(items.to_vec()), args_ty)?;
        self.closure_call_with_list_expr(callee, &args_text, dest_ty)
    }

    /// Calls `callee` with `args_text`, its whole runtime argument list as one
    /// `SmeltList<SmeltUnknown>`: the shared tail of the spread and rest calls.
    fn closure_call_with_list_expr(
        &self,
        callee: &Operand,
        args_text: &RustExpr,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let callee_text = self.operand_expr(callee)?;
        let unknown_ty = self.type_id(Type::Unknown)?;
        if let Some(Type::Function(function)) = self.mir.types.get(self.operand_ty(callee)?) {
            let in_place = self.called_in_place(callee, &[], callee_text);
            let callee_is_erased_rest =
                self.is_erased_unknown_rest_function(function) && !function.may_throw;
            // A typed callee with leading positional parameters before its
            // rest cannot receive the packed spread list as a single
            // argument; redistribute the list into `(positionals…,
            // rest_list)` read from an in-scope `smelt_spread_args`.
            let split_args = if callee_is_erased_rest {
                None
            } else {
                self.spread_leading_positional_call_args_expr(function)?
            };
            // The argument list handed to the callee: either the split
            // positional+rest text (reads `smelt_spread_args`) or the
            // packed list verbatim.
            let inner_args = split_args.as_ref().unwrap_or(args_text);
            // See the `ClosureCall` arm: the ABI question is answered by
            // the shared `callee_uses_erased_call_method` helper.
            let uses_erased_call_method = self.callee_uses_erased_call_method(callee)?;
            let inner_call = if uses_erased_call_method {
                in_place.postfix(format!(
                    ".call({inner_args})",
                    inner_args = inner_args.delimited()
                ))
            } else if self.callee_is_borrowed_function_handle(callee)? {
                in_place.postfix(format!(
                    "({inner_args})",
                    inner_args = inner_args.delimited()
                ))
            } else {
                RustExpr::atom(format!(
                    "({in_place})({inner_args})",
                    in_place = in_place.delimited(),
                    inner_args = inner_args.delimited()
                ))
            };
            // When the arguments were split, bind the packed list once so
            // the positional/rest reads above resolve; otherwise the call
            // stands alone.
            let call_text = if split_args.is_some() {
                RustExpr::atom(format!(
                    "{{ let smelt_spread_args: Vec<SmeltUnknown> = ::std::iter::IntoIterator::into_iter({args_text}).collect(); {inner_call} }}",
                    args_text = args_text.delimited(),
                    inner_call = inner_call.delimited()
                ))
            } else {
                inner_call
            }
            .owned();
            if callee_is_erased_rest
                && self
                    .mir
                    .types
                    .get(dest_ty)
                    .is_some_and(Type::is_bare_absent)
            {
                return Ok(RustExpr::atom(format!(
                    "{{ {call_text}; {unit} }}",
                    call_text = call_text.delimited(),
                    unit = self.default_value(dest_ty)?.as_str()
                )));
            }
            // Same rule as the `ClosureCall` arm above, for the same
            // reason: the erased ABI, `SmeltErasedFunction::call`, always
            // yields a bare `SmeltUnknown`, whatever the callee's declared
            // return type says, while a borrowed `dyn Fn` handle returns
            // what it declares. Coercing from the declared `return_ty` emits an
            // identity conversion and leaves a `SmeltUnknown` assigned to,
            // say, a `bool` destination: an E0308 the moment a spread call
            // reaches such a callee with a non-`unknown` return, as
            // es-toolkit's `cond` does with `predicate.apply(this, args)`
            // on a `(...args: any[]) => boolean`.
            //
            // The condition keys on the ABI actually chosen for
            // `inner_call` above, not just on the erased-rest shape, so the
            // two cannot drift: ANY call rendered as `.call(..)` returns the
            // erased carrier and needs the same correction.
            let source_ty = if uses_erased_call_method
                || self.declared_slot_return_is_erased(callee, function)
            {
                unknown_ty
            } else {
                function.return_ty
            };
            return self.rendered_at_type(&call_text, source_ty, dest_ty, &self.render_scope());
        }
        // The runtime dispatch snippet matches the callee over
        // `SmeltUnknown` discriminants, so the callee value must be the
        // bare erased carrier. A callee typed as `Optional<..>` or a
        // concrete union renders as `Option<SmeltUnknown>` /
        // `SmeltUnion..`, not `SmeltUnknown`; erase it to the runtime
        // carrier first (flow can narrow an optional callable to a
        // definitely-present function, and this unwraps it) so the match
        // sees the shape it expects instead of failing to type-check
        // (E0308). An already-`Unknown` callee coerces to itself.
        let erased_callee = self.rendered_at_type(
            &callee_text,
            self.operand_ty(callee)?,
            unknown_ty,
            &self.render_scope(),
        )?;
        let call_text = self.with_erased_call_receiver(
            callee,
            self.dynamic_callable_dispatch_expr(
                &erased_callee,
                args_text,
                self.callee_spelling(callee).as_deref(),
            )?,
        )?;
        if matches!(self.mir.types.get(dest_ty), Some(Type::Function(_))) {
            return Ok(call_text);
        }
        self.rendered_at_type(&call_text, unknown_ty, dest_ty, &self.render_scope())
    }

    /// Converts an awaited future operand: moved at its last use, and cloned
    /// (one more handle on the same shared promise, `SmeltFuture` being
    /// `Clone`) when the promise is read again afterwards, since `.await`
    /// consumes the handle it is given.
    pub(super) fn await_operand_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        match operand {
            Operand::Move(place @ Place::Local(_)) => self.place_expr(place),
            Operand::Move(_) | Operand::Copy(_) | Operand::Const(_) => self.operand_expr(operand),
        }
    }

    /// Emits Rust for selecting a function value from a static string-keyed table.
    pub(super) fn function_table_lookup_expr(
        &self,
        key: &Operand,
        cases: &[(String, Operand)],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let key_text = self.operand_expr(key)?;
        let cases_text = cases
            .iter()
            .map(|(case_key, case)| {
                let case_text = self.value_at_type(case, dest_ty)?;
                Ok(format!(
                    "{case_key:?} => {case_text}",
                    case_text = case_text.delimited()
                ))
            })
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        Ok(RustExpr::atom(format!(
            "{{ let __smelt_function_key = {key_text}; match __smelt_function_key.to_string().as_str() {{ {cases_text}, _ => panic!(\"unknown function table key: {{}}\", __smelt_function_key) }} }}",
            key_text = key_text.delimited()
        )))
    }

    /// Render call-argument text for a spread across a leading-positional + rest
    /// signature, binding the packed list to `smelt_spread_args`.
    ///
    /// A JavaScript call like `callee(data, ...extraArgs)` lowers to a
    /// `ClosureCallSpread` whose runtime argument list is the concatenation
    /// `[data, ...extraArgs]`. When the typed callee declares leading positional
    /// parameters before its rest (`(data: T, ...rest: U[]) => …`, i.e. `rest`
    /// starts after index 0), the packed list must be redistributed: the first
    /// `rest` elements fill the positional parameters and the remainder becomes
    /// the rest `SmeltList`. A callee with NO rest reads every parameter by
    /// index. Returns `None` when the rest starts at index 0 (handled by the
    /// plain spread path) or when the shape does not match
    /// `[positionals…, rest_list]`.
    ///
    /// The returned string is the comma-separated argument list that reads from
    /// an in-scope `smelt_spread_args` binding; the caller wraps the whole call
    /// in a block that first binds `smelt_spread_args` to the packed list.
    fn spread_leading_positional_call_args_expr(
        &self,
        function: &FunctionType,
    ) -> Result<Option<RustExpr>, EmitError> {
        // A FIXED-arity callee (no rest parameter, possibly no parameters at
        // all) takes its parameters from the list by index and nothing else:
        // `f.apply(this, [])` on a `() => void` is a zero-argument call, and
        // `g.apply(this, xs)` on `(a, b) => ..` reads `xs[0]`, `xs[1]`.
        // Handing it the packed list as ONE argument does not type-check.
        let Some(rest_index) = function.rest else {
            let unknown_ty = self.type_id(Type::Unknown)?;
            let mut rendered = Vec::with_capacity(function.params.len());
            for (index, param) in function.params.iter().enumerate() {
                let element = RustExpr::chain(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "smelt_spread_args.get({index}).cloned().unwrap_or(SmeltUnknown::Undefined)"
                    ),
                ))
                .owned();
                let coerced =
                    self.rendered_at_type(&element, unknown_ty, *param, &self.render_scope())?;
                rendered.push(self.callback_call_arg_expr(function, index, *param, &coerced));
            }
            return Ok(Some(RustExpr::from(rendered.join(", "))));
        };
        if rest_index == 0 {
            return Ok(None);
        }
        // The rest parameter is the last declared parameter; everything before it
        // is a leading positional the packed list must supply by index.
        let Some(expected_params_len) = rest_index.checked_add(1) else {
            return Ok(None);
        };
        if function.params.len() != expected_params_len {
            return Ok(None);
        }
        let Some((rest_param, positional_params)) = function.params.split_last() else {
            return Ok(None);
        };
        let Some(Type::List(rest_item)) = self.mir.types.get(*rest_param) else {
            return Ok(None);
        };
        let unknown_ty = self.type_id(Type::Unknown)?;
        let rendered_capacity = positional_params
            .len()
            .checked_add(1)
            .ok_or_else(|| EmitError::new("spread call argument count overflowed usize"))?;
        let mut rendered = Vec::with_capacity(rendered_capacity);
        for (index, param) in positional_params.iter().enumerate() {
            // Each positional reads the erased element at its index (absent
            // arguments become `undefined`, matching JS) and coerces to the
            // declared parameter type.
            let element = RustExpr::chain(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "smelt_spread_args.get({index}).cloned().unwrap_or(SmeltUnknown::Undefined)"
                ),
            ))
            .owned();
            let coerced =
                self.rendered_at_type(&element, unknown_ty, *param, &self.render_scope())?;
            rendered.push(self.callback_call_arg_expr(function, index, *param, &coerced));
        }
        // The rest parameter collects the remaining elements as a fresh
        // `SmeltList`; coerce each element to the rest item type when needed.
        let rest_text = if self.mir.types.get(*rest_item) == Some(&Type::Unknown) {
            RustExpr::atom(format!(
                "SmeltList::from(smelt_spread_args.iter().skip({rest_index}).cloned().collect::<Vec<_>>())"
            ))
        } else {
            let item_text = self.rendered_at_type(
                &RustExpr::bound("smelt_value"),
                unknown_ty,
                *rest_item,
                &self.render_scope(),
            )?;
            RustExpr::atom(format!(
                "SmeltList::from(smelt_spread_args.iter().skip({rest_index}).cloned().map(|smelt_value| {item_text}).collect::<Vec<_>>())",
                item_text = item_text.delimited()
            ))
        };
        rendered.push(rest_text);
        Ok(Some(RustExpr::from(rendered.join(", "))))
    }

    /// Emits a field read against a named in-scope receiver value.
    /// Render `arg` passed to a closure VALUE's `param`.
    ///
    /// A closure value (`Rc<dyn Fn ..>`) is never generic, so its own signature
    /// fixes every argument's type, and an absent argument (`undefined` passed
    /// or padded for an optional parameter) is a bare `None` — what a hand port
    /// writes. Spelling `None::<T>` from the CALLER's view of the signature
    /// breaks whenever that view is less precise than the callee's: a callable
    /// interface's signature predeclared for an import cycle is lowered before
    /// an alias it names can resolve (`headers?: HeaderRecord`, whose
    /// `BaseMime` is computed from a const object), while the slot's real type
    /// is the precise one.
    pub(super) fn closure_value_argument_expr(
        &self,
        arg: &Operand,
        param: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // An absent constant is the slot's bare `None`, or the `Some(..)` an
        // inner layer holds it as (`Some(None)` for `null` in a
        // `T | null | undefined`).
        if let Operand::Const(
            constant @ (Constant::Undefined | Constant::None | Constant::Declined),
        ) = arg
            && matches!(self.mir.types.get(param), Some(Type::Optional(..)))
        {
            let absence = constant
                .absence(self.function.language)
                .unwrap_or(smelt_hir::Absence::Undefined);
            return Ok(self
                .absent_payload_at(param, absence)?
                .unwrap_or_else(|| RustExpr::path("None")));
        }
        self.value_at_type(arg, param)
    }

    /// The padding for an omitted argument to a closure value's `param`; see
    /// [`Self::closure_value_argument_expr`].
    pub(super) fn closure_value_padding_expr(&self, param: TypeId) -> Result<RustExpr, EmitError> {
        if matches!(self.mir.types.get(param), Some(Type::Optional(..))) {
            return Ok(RustExpr::path("None"));
        }
        self.missing_argument_value(param)
    }
}
