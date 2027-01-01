//! A method read off an instance as a value: `this.set`, `bus.on.bind(bus)`.
//!
//! A TypeScript method is a function when it is read. A Rust one is no stored
//! field, so the value is a closure over the instance that calls the method,
//! whose arguments and answer have the types of the instance: the `T` of a
//! `Shelf<number>` is a `number`.
//!
//! Where a function type is wanted the closure has that type, and hands over
//! what it is given: the list a caller passes is the one the method changes.
//! Where none is, the closure is an erased function.

use std::fmt::Write as _;

use std::borrow::Cow;

use super::*;
use crate::rust::RustExpr;

/// The binding of the instance a method's closure captures.
const RECEIVER: &str = "smelt_receiver";
/// The binding of the closure.
const METHOD: &str = "smelt_method";

/// A method as one instance has it.
struct InstanceMethod<'mir> {
    /// The class of the instance.
    class: Symbol,
    /// The type of the instance.
    instance_ty: TypeId,
    /// The method, spelled in that class.
    function: Cow<'mir, MirFunction>,
    /// The function a call of it is, with the types the instance gives it.
    written: smelt_hir::FunctionType,
    /// Whether a call can name another instance for it to run on.
    takes_receiver: bool,
}

/// How a value `super.method` finds the instance its call names, and which
/// body it runs on it.
pub(super) struct SuperValueReceiver {
    /// The expression of the instance, an `Option` of the declaring class.
    pub(super) taken: String,
    /// The Rust name of the declaring class's own body.
    pub(super) body: String,
}

/// The statements that make a method's closure one function with every other
/// read of the method.
struct MethodLinks {
    /// Run before the instance moves into the closure.
    before: String,
    /// Run after the closure is made.
    after: String,
}

impl FunctionEmitter<'_> {
    /// The method `method` of an instance of type `receiver_ty`, which
    /// `receiver_text` is, as an erased function. `None` where the type is no
    /// class, or has no such method.
    pub(super) fn class_method_reference_expr(
        &self,
        receiver_text: &RustExpr,
        receiver_ty: TypeId,
        method: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(Type::Class { name: class, .. }) = self.mir.types.get(receiver_ty) else {
            return Ok(None);
        };
        let Some(found) = self.instance_method(receiver_ty, method)? else {
            return self.abstract_class_method_reference_expr(*class, method);
        };
        let (taken, owned) = self.erased_call_arguments(coercion::Wrapped {
            abi: &found.written,
            params: &found.written.params,
            held: coercion::Held::Written,
        })?;
        let call = self.method_value_call(&found, method, owned)?;
        // Rule (as `class_proto::erased_callable_adapter`): an async method's
        // value crosses as an erased promise of what it settles with, never as
        // the payload itself (which cast `SmeltFuture<f64>` as `f64`). Its
        // throw settles the promise, so no `?` propagates one. Requirement:
        // `await k.m.bind(k)(x)` and `await k.m(x)` settle with the same value.
        let answered = if let Some(Type::Future(payload)) =
            self.mir.types.get(found.written.return_ty)
            && found.function.is_async
        {
            self.erased_future_text(&call, *payload)?
        } else if found.written.may_throw {
            let propagated = RustExpr::atom(format!("{}?", call.tight())).owned();
            self.erase_rendered(&propagated, found.written.return_ty)?
        } else {
            self.erase_rendered(&call, found.written.return_ty)?
        };
        let body = taken_arguments::taking(
            taken,
            RustExpr::atom(self.carrier_format(
                self.carrier()?,
                format_args!("Ok::<SmeltUnknown, {ERROR_BOX}>({})", answered.delimited()),
            )),
        );
        let receiver = self.captured_receiver(receiver_text, found.class)?;
        let links = self.method_links(&found.function)?;
        Ok(Some(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "{{ let {RECEIVER} = {receiver}; {before}let {METHOD}: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, {ERROR_BOX}>> = ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {body}); {after}SmeltUnknown::Function({METHOD}) }}",
                receiver = receiver.delimited(),
                before = links.before,
                body = body.delimited(),
                after = links.after,
            ),
        ))))
    }

    /// The method `operand` reads off an instance, as a function of the type
    /// `target`; `None` where it reads none, or `target` is no function type
    /// that names its parameters.
    pub(super) fn typed_method_value(
        &self,
        operand: &Operand,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (Some(Place::Field { base, field }), Some(Type::Function(to))) =
            (operand.place(), self.mir.types.get(target))
        else {
            return Ok(None);
        };
        let receiver_ty = self.local_decl(*base)?.ty;
        if self.is_erased_unknown_rest_function(to)
            || self.class_has_named_field(receiver_ty, *field)
                && !self.slot_has_no_answer(operand, to)?
        {
            return Ok(None);
        }
        let Some(found) = self.instance_method(receiver_ty, *field)? else {
            return Ok(None);
        };
        let closure = self.method_closure(&found.written, target, scope, |owned| {
            self.method_value_call(&found, *field, owned)
        })?;
        let receiver = self.captured_receiver(&self.local_value(*base)?, found.class)?;
        let links = self.method_links(&found.function)?;
        Ok(Some(RustExpr::atom(format!(
            "{{ let {RECEIVER} = {receiver}; {before}let {METHOD} = {closure}; {after}{METHOD} }}",
            receiver = receiver.delimited(),
            before = links.before,
            closure = closure.delimited(),
            after = links.after,
        ))))
    }

    /// Whether `operand` reads the slot that a base keeps for its `void` method, which
    /// cannot give the answer of the override that `wanted` is the type of.
    fn slot_has_no_answer(
        &self,
        operand: &Operand,
        wanted: &smelt_hir::FunctionType,
    ) -> Result<bool, EmitError> {
        let answers_nothing = |ty: TypeId| self.mir.types.get(ty) == Some(&Type::UNDEFINED);
        Ok(!answers_nothing(wanted.return_ty)
            && self
                .nested_slot_declaration(operand)?
                .is_some_and(|slot| answers_nothing(slot.return_ty)))
    }

    /// The method `method` that an instance of `class` runs: the class's own
    /// declaration, else the one it inherits (`EraParser` reading `Parser`'s
    /// `validate`). The inherited copy emitted into the class's `impl` answers the
    /// call either way.
    pub(super) fn declared_method(&self, class: Symbol, method: Symbol) -> Option<&MirFunction> {
        let own = self.mir.functions.iter().find(|function| {
            matches!(
                function.origin,
                HirOrigin::ClassMethod { class: declaring, method: named, .. }
                    if declaring == class && named == method
            )
        });
        own.or_else(|| self.find_class_method_function(class, method))
    }

    /// The method `method` of an instance of type `receiver_ty`, with the types
    /// that instance gives it; `None` where the type is no class, or no body of
    /// the method is found.
    fn instance_method(
        &self,
        receiver_ty: TypeId,
        method: Symbol,
    ) -> Result<Option<InstanceMethod<'_>>, EmitError> {
        let Some(Type::Class { name, args }) = self.mir.types.get(receiver_ty) else {
            return Ok(None);
        };
        let class = *name;
        let Some(declared) = self.declared_method(class, method) else {
            return Ok(None);
        };
        // An inherited method's types are spelled in its declaring class
        // (`validate(value: V)` of `Parser<V>`); the receiver's copy takes them
        // at the receiver's arguments (`f64` for `EraParser extends
        // Parser<number>`), the same substitution the copy itself uses.
        let function = crate::classes::substituted_inherited_member(self.mir, declared, class)
            .map_or(Cow::Borrowed(declared), Cow::Owned);
        let instance: HashMap<Symbol, TypeId> = crate::classes::find_class(self.mir, class)
            .map_or_default(|item| item.type_params.iter())
            .map(|param| param.name)
            .zip(args.iter().copied())
            .collect();
        let params = function
            .params
            .iter()
            .skip(1)
            .map(|param| {
                let declared_ty = self.function_local_decl(&function, *param)?.ty;
                Ok(self.substitute_type_params_late(declared_ty, &instance))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        // The MIR return of an async method is what its promise settles with,
        // while the Rust method hands back the `SmeltFuture` of it.
        let answered = self.substitute_type_params_late(function.return_ty, &instance);
        let is_promise = function.is_async && !function.is_generator;
        let written = smelt_hir::FunctionType {
            // The method's own counts the receiver, the argument list does not.
            rest: function.rest.and_then(|rest| rest.checked_sub(1)),
            may_throw: function.can_throw && !function.is_generator && !is_promise,
            ..smelt_hir::FunctionType::new(
                params,
                if is_promise {
                    self.type_id(Type::Future(answered))?
                } else {
                    answered
                },
            )
        };
        Ok(Some(InstanceMethod {
            class,
            instance_ty: receiver_ty,
            function,
            written,
            takes_receiver: self.method_takes_receiver(class, method, receiver_ty),
        }))
    }

    /// Whether the method `method` of `class`, taken as a value off an instance of
    /// type `instance_ty`, runs on the receiver its call names: it asks for one,
    /// and an instance comes back from its erasure, as a call's receiver does.
    pub(super) fn method_takes_receiver(
        &self,
        class: Symbol,
        method: Symbol,
        instance_ty: TypeId,
    ) -> bool {
        self.context.demand().has(Need::MethodReceivers)
            && smelt_mir::this_channel::method_asks_for_receiver(self.mir, class, method)
            && record_coercion::type_round_trips_unknown(self.mir, self.context, instance_ty)
    }

    /// The instance the call of this closure names, where the closure is
    /// `super.method` read as a value and the call in it is the one of
    /// `function` on the captured `receiver`. The function is the ancestor's, so
    /// any instance of the ancestor's class is one it runs on.
    pub(super) fn super_value_receiver(
        &self,
        function: &MirFunction,
        receiver: &Operand,
    ) -> Result<Option<SuperValueReceiver>, EmitError> {
        let HirOrigin::ClassMethod { class, method, .. } = function.origin else {
            return Ok(None);
        };
        let is_super_value = self
            .closure
            .and_then(|id| self.mir.closure(id))
            .and_then(|closure| smelt_mir::this_channel::super_method_of(self.mir, closure))
            .is_some_and(|of| of.id == function.id);
        let (true, Some(own), Some(declared)) = (
            is_super_value,
            self.written_receiver_class(receiver)?,
            crate::classes::class_self_type(self.mir, class),
        ) else {
            return Ok(None);
        };
        let at_base = crate::classes::inherited_type_substitution(self.mir, own, class);
        let instance_ty = self.substitute_type_params_late(declared, &at_base);
        if !self.method_takes_receiver(class, method, instance_ty) {
            return Ok(None);
        }
        let body = match self.own_body_name(class, method) {
            Some(copy) => copy,
            None => self.method_rust_name(method)?,
        };
        Ok(Some(SuperValueReceiver {
            taken: self.called_instance_expr(class, instance_ty)?,
            body,
        }))
    }

    /// The instance of `class`, at the type `instance_ty`, a call names, if it
    /// names one. An object with an accessor for a field of the class is none, and
    /// is not asked.
    pub(super) fn called_instance_expr(
        &self,
        class: Symbol,
        instance_ty: TypeId,
    ) -> Result<String, EmitError> {
        let fields = crate::classes::find_class(self.mir, class)
            .map_or_default(|declared| crate::classes::effective_class_fields(self.mir, declared));
        let names = fields
            .iter()
            .filter(|field| field.visibility.is_own_property())
            .filter_map(|field| self.symbol_source_name(field.name).ok())
            .map(|name| format!("{name:?}"))
            .collect::<Vec<_>>();
        Ok(format!(
            "smelt_called_on::<{}>(&[{}])",
            self.rendered_type(instance_ty)?,
            names.join(", ")
        ))
    }

    /// The call of `found`, named `method`, on the captured instance with the
    /// arguments `owned`.
    fn method_value_call(
        &self,
        found: &InstanceMethod<'_>,
        method: Symbol,
        owned: Vec<RustExpr>,
    ) -> Result<RustExpr, EmitError> {
        let function = &*found.function;
        let name = self.method_rust_name(method)?;
        let turbofish = self.absence_turbofish(function, &[], function.params.len())?;
        let args = self.passed_to_method(function, &found.written.params, owned)?;
        let on = |receiver: &str, called: &str| format!("{receiver}.{called}{turbofish}({args})");
        if !found.takes_receiver {
            return Ok(RustExpr::chain(on(RECEIVER, &name)).owned());
        }
        // Taken before the arguments convert, which may call something.
        let named = self.called_instance_expr(found.class, found.instance_ty)?;
        let Some(own) = self.own_body_name(found.class, method) else {
            let receiver = format!("{named}.as_ref().unwrap_or(&{RECEIVER})");
            return Ok(RustExpr::chain(on(&receiver, &name)).owned());
        };
        // The function is the one the instance it was read from has, which may
        // be an override. An instance the call names with that override runs it.
        let bodies = self.overriding_bodies(found.class, method);
        Ok(RustExpr::atom(format!(
            "match {named} {{ \
             Some(smelt_named) => {{ \
             let smelt_body = |smelt_of: &str| match smelt_of {{ {bodies}_ => 0 }}; \
             match smelt_body({RECEIVER}.0.smelt_class_name()) {{ \
             0 => {own}, \
             smelt_read if smelt_read == smelt_body(smelt_named.0.smelt_class_name()) => {same}, \
             _ => {kept} }} }} \
             None => {kept} }}",
            own = on("smelt_named", &own),
            same = on("smelt_named", &name),
            kept = on(RECEIVER, &name),
        )))
    }

    /// The name of the body `class` itself has of `method`, where a call of the
    /// method may run a subclass's.
    pub(super) fn own_body_name(&self, class: Symbol, method: Symbol) -> Option<String> {
        crate::class_polymorphism::method_overridden_below(
            self.mir,
            self.context.polymorphic_classes(),
            class,
            method,
        )
        .then(|| crate::class_polymorphism::implementing_method(self.mir, class, method))
        .flatten()
        .and_then(|id| self.function_by_id(id))
        .and_then(|function| crate::classes::super_copy_name(self.context, function))
    }

    /// The arms of a `match` on a class's name that number the bodies its
    /// subclasses have of `method` in place of the one of `class`.
    fn overriding_bodies(&self, class: Symbol, method: Symbol) -> String {
        let body = |of| crate::class_polymorphism::implementing_method(self.mir, of, method);
        let own = body(class);
        let mut arms = String::new();
        for below in crate::class_polymorphism::concrete_classes(
            self.mir,
            self.context.polymorphic_classes(),
            class,
        ) {
            if let Some(id) = body(below).filter(|found| Some(*found) != own) {
                let name = crate::class_identity::identity_literal(self.mir, below);
                let _ = write!(arms, "{name} => {}, ", id.0.saturating_add(1));
            }
        }
        arms
    }

    /// The instance `receiver_text` of `class`, for a closure to keep.
    fn captured_receiver(
        &self,
        receiver_text: &RustExpr,
        class: Symbol,
    ) -> Result<RustExpr, EmitError> {
        if receiver_text.is_receiver() {
            self.self_struct_clone_expr(class)
        } else {
            Ok(receiver_text.cloned_value())
        }
    }

    /// What ties a closure of `function` to the method.
    ///
    /// Two reads of one method are `===` in JavaScript, because the method
    /// lives once on the prototype. The receiver capture makes each read a
    /// fresh allocation, so it is linked to the method's canonical identity
    /// (`class_proto::method_identity_expr`). An own-property method (an arrow
    /// field lowered as a method) is a function of each INSTANCE: its identity
    /// is minted per instance cell, before the receiver moves into the closure.
    fn method_links(&self, function: &MirFunction) -> Result<MethodLinks, EmitError> {
        // A program that compares no functions keeps no identities.
        if !self.context.demand().has(Need::FunctionIdentity) {
            return Ok(MethodLinks {
                before: String::new(),
                after: String::new(),
            });
        }
        let own = self.context.own_method_identity_key(self.mir, function)?;
        let (before, identity) = if let Some(key) = own {
            (
                format!("let smelt_identity = smelt_own_method_identity(&{RECEIVER}.0, {key:?}); "),
                RustExpr::path("smelt_identity"),
            )
        } else if let Some(shared) = crate::class_proto::method_identity_expr(self.mir, function)? {
            (String::new(), shared)
        } else {
            return Ok(MethodLinks {
                before: String::new(),
                after: String::new(),
            });
        };
        let after = format!(
            "smelt_link_function_identity_key(&{METHOD}, {identity}); {register}(&{METHOD}, {length}.0); ",
            identity = identity.delimited(),
            register = smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE,
            length = crate::class_proto::method_length(function),
        );
        Ok(MethodLinks { before, after })
    }

    /// The owned arguments `owned` of a call of `method`, whose parameters have
    /// the types `params` here, each passed the way the method's signature takes
    /// it: one its body changes in place by mutable reference, and a callback it
    /// only calls lent.
    fn passed_to_method(
        &self,
        method: &MirFunction,
        params: &[TypeId],
        owned: Vec<RustExpr>,
    ) -> Result<String, EmitError> {
        let taken = method.params.iter().skip(1).zip(params);
        let passed = owned
            .into_iter()
            .zip(taken)
            .map(|(value, (param, ty))| {
                Ok(
                    if self.parameter_needs_mutable_reference_in(method, *param) {
                        format!("&mut {{ {} }}", value.delimited())
                    } else if self.member_borrows_callback(method, *param, *ty) {
                        self.lent_function(&value, *ty, &self.render_scope())?
                            .into_string()
                    } else {
                        self.given_to(method, Some(*param), value).into_string()
                    },
                )
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        Ok(passed.join(", "))
    }

    /// Emits an erased callable placeholder for abstract method signatures.
    ///
    /// Abstract methods have no body to emit, but source code can still pass the
    /// method reference through generic callback storage on an abstract base.
    /// The concrete override is a later virtual-dispatch problem; this keeps the
    /// abstract slice type-checkable without inventing a stored field.
    fn abstract_class_method_reference_expr(
        &self,
        class: Symbol,
        method: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(class_item) = crate::classes::find_class(self.mir, class) else {
            return Ok(None);
        };
        if !class_item
            .abstract_methods
            .iter()
            .any(|candidate| candidate.name == method)
        {
            return Ok(None);
        }
        Ok(Some(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!("SmeltUnknown::Function(::std::rc::Rc::new(move |_smelt_args: Vec<SmeltUnknown>| Ok::<SmeltUnknown, {ERROR_BOX}>(SmeltUnknown::Null)))")))))
    }
}
