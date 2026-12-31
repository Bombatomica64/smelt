//! A callable stored in a nominal record's field keeps the slot's DECLARED ABI.
//!
//! This is the construction-side sibling of the call-side rule
//! `crate::emitter::local_analysis::FunctionEmitter::class_field_declared_function_type`
//! states (round 31, item 3): **substituting a type parameter does not change
//! how the callee is called.**
//!
//! A generated record struct is emitted ONCE, from its declaration, and then
//! instantiated. `interface Router<T> { add: (method: string, path: string,
//! handler: T) => void }` becomes
//!
//! ```ignore
//! struct Router<T> { add: ::std::rc::Rc<dyn Fn(String, String, &T)> }
//! ```
//!
//! — `&T` because
//! [`param_type_is_by_shared_reference`](crate::emitter::FunctionEmitter::param_type_is_by_shared_reference)
//! answers TRUE for a bare type parameter, which is what keeps the declaration's
//! rendering and an erased caller's `&SmeltUnknown` rendering agreeing about one
//! Rust type. At `Router<(SmeltUnknown, RouterRoute)>` Rust instantiates that
//! field as `Rc<dyn Fn(String, String, &(SmeltUnknown, RouterRoute))>`.
//!
//! Every *value* built for that field, however, is built from the field type
//! MIR hands the emitter, which
//! [`structural_record_fields`](crate::emitter::FunctionEmitter::structural_record_fields)
//! has already substituted: a tuple, which the same predicate answers FALSE for
//! on its own perfectly correct terms. The rebuilt callable therefore comes out
//! as `Rc<dyn Fn(String, String, (SmeltUnknown, RouterRoute))>` and does not fit
//! the slot (E0308).
//!
//! The two renderings are both right for the type they were given; what is
//! missing is that only the DECLARATION knows the slot's ABI. This module
//! recovers it and bridges the two with a typed adapter closure — one `&`
//! taken or one `.clone()` per parameter whose ABI the substitution changed,
//! and nothing else. No value is erased: both sides spell the same Rust types,
//! and the adapter exists purely because Rust distinguishes `T` from `&T` while
//! TypeScript does not.

use super::FunctionEmitter;
use super::function_name::signature_length;
use super::representation::Representation;
use super::types::MutablePrefix;
use crate::EmitError;
use crate::generic_bindings::{CalleeTypeParamBindings, bind_record_instantiation};
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use crate::type_substitution::TypeSubstitution;
use smelt_hir::{FunctionType, Symbol, Type, TypeId};
use smelt_mir::{LocalId, LocalKind, MirField, Operand, Place, Rvalue, Statement};

/// How one parameter position is passed on each side of the slot seam.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ParamAbi {
    /// The slot's own ABI, read off the record's DECLARED field type.
    declared_is_reference: bool,
    /// The ABI the value was rendered at, read off the substituted field type.
    rendered_is_reference: bool,
}

/// The callable of a slot whose declared and substituted types pass arguments
/// differently ([`FunctionEmitter::bridged_slot`]).
struct BridgedSlot {
    /// The callable as the record declares it.
    declared: TypeId,
    /// The callable at the record's type arguments.
    substituted: TypeId,
    /// Whether the slot may hold none.
    optional: bool,
}

impl BridgedSlot {
    /// `value` of the slot with its callable run through `bridge`.
    fn bridge(
        &self,
        value: &RustExpr,
        bridge: impl FnOnce(&RustExpr) -> Result<RustExpr, EmitError>,
    ) -> Result<RustExpr, EmitError> {
        if !self.optional {
            return bridge(value);
        }
        let bridged = bridge(&RustExpr::path("smelt_value"))?;
        Ok(value.postfix(format!(
            ".map(|smelt_value| {bridged})",
            bridged = bridged.delimited()
        )))
    }
}

impl FunctionEmitter<'_> {
    /// What makes `smelt_slot_adapted` the JavaScript function `value`, of the
    /// type `from_ty`, that it wraps: the statement before the adapter and those
    /// after it. Both are empty where the function has no identity to hand on.
    fn slot_identity_link(
        &self,
        value: &RustExpr,
        from_ty: TypeId,
        from_env: &TypeSubstitution<'_>,
    ) -> Result<(&'static str, String), EmitError> {
        let Some(Type::Function(from)) = self.mir.types.get(from_ty) else {
            return Ok(("", String::new()));
        };
        if !self.context.demand().has(Need::FunctionIdentity)
            || value.is_borrowed_callback()
            || !matches!(
                self.representation(from_ty, from_env)?,
                Representation::Callable(_)
            )
        {
            return Ok(("", String::new()));
        }
        Ok((
            "let smelt_identity_source = smelt_slot_callback.clone(); ",
            self.same_function_link(
                "smelt_slot_adapted",
                "smelt_identity_source",
                signature_length(from),
            ),
        ))
    }

    /// The DECLARED type of `field` on the nominal record `record_ty`, plus the
    /// bindings that instantiate the record's own type parameters.
    ///
    /// `Type::Class` names a generated NOMINAL type, which is a generated class
    /// OR an interface record; both carry callable slots and both get
    /// instantiated, so both have a declaration to ask. Answers `None` for a
    /// name that is neither, for a field the declaration does not have, and for
    /// a record whose argument list does not match its parameter list — in every
    /// such case there is nothing to recover and the substituted type stays in
    /// charge, exactly as before.
    fn declared_record_field_slot(
        &self,
        record_ty: TypeId,
        field: Symbol,
    ) -> Option<(TypeId, CalleeTypeParamBindings)> {
        let Type::Class { name, .. } = self.mir.types.get(record_ty)? else {
            return None;
        };
        if let Some(nested) = self.nested_level_slot(*name, record_ty, field) {
            return Some(nested);
        }
        let (declared_ty, type_params) = crate::classes::find_class(self.mir, *name)
            .and_then(|class| {
                let declared = self.class_layout(class).field(field).cloned()?;
                Some((declared.ty, class.type_params.clone()))
            })
            .or_else(|| {
                let interface = self
                    .mir
                    .interfaces
                    .iter()
                    .find(|interface| interface.name == *name)?;
                let declared = crate::classes::interface_field(interface, field)?;
                Some((declared.ty, interface.type_params.clone()))
            })?;
        let names = type_params
            .iter()
            .map(|param| param.name)
            .collect::<Vec<_>>();
        if names.is_empty() {
            // Nothing was substituted, so the declaration and the rendered type
            // are the same type and the seam cannot exist.
            return None;
        }
        let bindings = bind_record_instantiation(self.mir, &names, record_ty);
        Some((declared_ty, bindings))
    }

    /// Whether `field` of the record `record_ty` lives in a nested ancestor
    /// level, whose slot keeps its declared ABI.
    fn record_slot_is_nested(&self, record_ty: TypeId, field: Symbol) -> bool {
        matches!(
            self.mir.types.get(record_ty),
            Some(Type::Class { name, .. }) if self.nested_slot_level(*name, field).is_some()
        )
    }

    /// The ancestor level of a nested class layout (`crate::class_polymorphism`)
    /// that stores `field`, when it is not `class`'s own level.
    ///
    /// Memoized per class and field for the crate
    /// (`EmitContext::nested_slot_level`): every field access asks, and the
    /// answer re-derives each level's layout up the chain (#571).
    pub(super) fn nested_slot_level(&self, class: Symbol, field: Symbol) -> Option<Symbol> {
        self.context.nested_slot_level(class, field, || {
            crate::class_polymorphism::storing_level(
                self.mir,
                self.context.polymorphic_classes(),
                class,
                field,
            )
        })
    }

    /// The declared slot of `field` when a nested ancestor level stores it:
    /// that level's declared field type, and its type parameters bound to
    /// what `class` passes up the chain (`Year extends Parser<number>` binds
    /// `Parser`'s `T = f64`), read at `record_ty`'s own arguments.
    ///
    /// The nested record is that declaration instantiated, so its slot takes
    /// a bare type parameter by reference (`Fn(&f64)`), while every value
    /// and call the subclass builds is spelled at the substituted type, by
    /// value; this is the declaration the bridging adapters need.
    fn nested_level_slot(
        &self,
        class: Symbol,
        record_ty: TypeId,
        field: Symbol,
    ) -> Option<(TypeId, CalleeTypeParamBindings)> {
        let declaring = self.nested_slot_level(class, field)?;
        let declaring_class = crate::classes::find_class(self.mir, declaring)?;
        let declared_ty = self.class_layout(declaring_class).field(field).cloned()?.ty;
        let names: Vec<Symbol> = declaring_class
            .type_params
            .iter()
            .map(|param| param.name)
            .collect();
        if names.is_empty() {
            return None;
        }
        let through_chain = crate::classes::inherited_type_substitution(self.mir, class, declaring);
        let own_params: Vec<Symbol> = crate::classes::find_class(self.mir, class)?
            .type_params
            .iter()
            .map(|param| param.name)
            .collect();
        let own_bindings = (!own_params.is_empty())
            .then(|| bind_record_instantiation(self.mir, &own_params, record_ty));
        let mut actual = Vec::with_capacity(names.len());
        for name in &names {
            let in_class_scope = *through_chain.get(name)?;
            let mapped = match &own_bindings {
                Some(bindings) if bindings.all_concrete() => {
                    crate::generic_bindings::substituted_type_id_interning(
                        self.mir,
                        in_class_scope,
                        bindings,
                    )
                    .unwrap_or(in_class_scope)
                }
                _ => in_class_scope,
            };
            actual.push(mapped);
        }
        let bindings = crate::generic_bindings::bind_to_arguments(self.mir, &names, &actual);
        Some((declared_ty, bindings))
    }

    /// Per-parameter ABI on both sides of the slot, or `None` when the two
    /// function types are not comparable position by position.
    fn record_slot_param_abis(
        &self,
        declared: &FunctionType,
        rendered: &FunctionType,
    ) -> Option<Vec<ParamAbi>> {
        if declared.params.len() != rendered.params.len()
            || declared.rest != rendered.rest
            || declared.mutable_params != rendered.mutable_params
        {
            return None;
        }
        Some(
            declared
                .params
                .iter()
                .zip(rendered.params.iter())
                .enumerate()
                .map(|(index, (declared_param, rendered_param))| ParamAbi {
                    declared_is_reference: self.callback_param_is_shared_reference(
                        declared,
                        index,
                        *declared_param,
                    ),
                    rendered_is_reference: self.callback_param_is_shared_reference(
                        rendered,
                        index,
                        *rendered_param,
                    ),
                })
                .collect(),
        )
    }

    /// Whether the callable stored in the slot `field` of the record `record_ty`
    /// takes the argument at `index` by reference, as the slot's declaration says.
    pub(super) fn slot_takes_by_reference(
        &self,
        record_ty: TypeId,
        field: Symbol,
        index: usize,
    ) -> bool {
        let Some((declared_ty, _)) = self.declared_record_field_slot(record_ty, field) else {
            return false;
        };
        let _declared_abi =
            self.enter_declared_slot_abi(self.record_slot_is_nested(record_ty, field));
        self.optional_callable(declared_ty)
            .1
            .is_some_and(|declared| {
                declared.params.get(index).is_some_and(|param| {
                    self.callback_param_is_shared_reference(declared, index, *param)
                })
            })
    }

    /// Whether the function in the property `field` of a record of type
    /// `record_ty` goes to and from the form its declaration stores it in
    /// typed: the two forms take the same arguments, and differ at most in which
    /// of them they borrow.
    pub(super) fn slot_abi_stays_typed(
        &self,
        record_ty: TypeId,
        field: &MirField,
    ) -> Result<bool, EmitError> {
        let Some((declared, bindings)) = self.declared_record_field_slot(record_ty, field.name)
        else {
            return Ok(true);
        };
        if declared == field.ty {
            return Ok(true);
        }
        let Some(pair) = self.bridged_slot(declared, field.ty) else {
            return Ok(true);
        };
        let has_rest = |ty| matches!(self.mir.types.get(ty), Some(Type::Function(function)) if function.rest.is_some());
        let caller_scope = self.current_function_type_params();
        let slot = TypeSubstitution::lexical(&caller_scope).with_bindings(&bindings);
        Ok(!has_rest(pair.declared)
            && !has_rest(pair.substituted)
            && !self.rust_type(pair.declared, false, &slot)?.holds_carrier())
    }

    /// Re-wrap a callable already rendered at a record field's SUBSTITUTED type
    /// so it fits the slot's DECLARED ABI.
    ///
    /// `value_text` is whatever the ordinary coercion produced for the field —
    /// a rebuilt callable, a default callback, a `map_or` over a record lookup.
    /// Answers `None`, leaving that text untouched, unless
    ///
    /// * the record is a generated class or interface with type parameters,
    /// * the field's declared type and its substituted type are both callables
    ///   of the same shape, and
    /// * at least one parameter position's by-shared-reference axis actually
    ///   differs between them.
    ///
    /// The last condition is what keeps this inert: a non-generic record, a
    /// non-callable field and a substitution that did not move the ABI all
    /// render exactly the bytes they rendered before.
    pub(super) fn record_slot_abi_adapter(
        &self,
        value_text: &RustExpr,
        record_ty: TypeId,
        field: &MirField,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some((declared_ty, bindings)) = self.declared_record_field_slot(record_ty, field.name)
        else {
            return Ok(None);
        };
        if declared_ty == field.ty {
            return Ok(None);
        }
        let _declared_abi =
            self.enter_declared_slot_abi(self.record_slot_is_nested(record_ty, field.name));
        let Some(pair) = self.bridged_slot(declared_ty, field.ty) else {
            return Ok(None);
        };
        // The slot's own Rust type: the DECLARED type rendered at the record's
        // real type arguments. That is the same rendering the generated struct
        // field got, because it is the same declaration under the same
        // instantiation — `Rc<dyn Fn(String, String, &(SmeltUnknown,
        // RouterRoute))>` for `Router<[unknown, RouterRoute]>`.
        //
        // The caller's lexical scope is the base so a record instantiated at a
        // type parameter the enclosing item DOES declare keeps spelling it;
        // `TypeSubstitution::resolve` lets the lexical scope win over a binding
        // for exactly that reason.
        let caller_scope = self.current_function_type_params();
        let slot = TypeSubstitution::lexical(&caller_scope).with_bindings(&bindings);
        let value_side = TypeSubstitution::lexical(&caller_scope);
        pair.bridge(value_text, |callable| {
            self.slot_abi_bridge(
                callable,
                (pair.substituted, &value_side),
                (pair.declared, &slot),
            )
        })
        .map(Some)
    }

    /// The callable a slot of the declared type `declared` holds, `F` or
    /// `F | undefined`, with its substituted type in `substituted`. `None` when
    /// the slot holds something else, or both types pass arguments alike.
    fn bridged_slot(&self, declared: TypeId, substituted: TypeId) -> Option<BridgedSlot> {
        let types = &self.mir.types;
        let slot = match (types.get(declared)?, types.get(substituted)?) {
            (Type::Optional(declared_inner, _), Type::Optional(substituted_inner, _)) => {
                BridgedSlot {
                    declared: *declared_inner,
                    substituted: *substituted_inner,
                    optional: true,
                }
            }
            _ => BridgedSlot {
                declared,
                substituted,
                optional: false,
            },
        };
        let (Type::Function(left), Type::Function(right)) =
            (types.get(slot.declared)?, types.get(slot.substituted)?)
        else {
            return None;
        };
        self.slot_abis_differ(left, right).then_some(slot)
    }

    /// Whether two shapes of one callable slot pass any argument differently,
    /// at any depth.
    ///
    /// The top level compares each parameter's by-shared-reference axis. A
    /// parameter or return that is itself a callable is compared the same way,
    /// recursively: `otherwise: (handler: (value: i) => R) => R` declares the
    /// INNER parameter `&i`, so at `i = number` the slot holds
    /// `Fn(Rc<dyn Fn(&f64) -> R>) -> R` while the substituted type renders
    /// `Fn(Rc<dyn Fn(f64) -> R>) -> R`. Only the declaration knows the former.
    fn slot_abis_differ(&self, left: &FunctionType, right: &FunctionType) -> bool {
        let packs = |function| crate::generic_bindings::argument_list_slot(self.mir, function);
        if packs(left).is_some() != packs(right).is_some() {
            return true;
        }
        if self.is_erased_rest_value(left) != self.is_erased_rest_value(right) {
            return true;
        }
        let Some(abis) = self.record_slot_param_abis(left, right) else {
            return false;
        };
        abis.iter()
            .any(|abi| abi.declared_is_reference != abi.rendered_is_reference)
            || left
                .params
                .iter()
                .zip(right.params.iter())
                .any(|(left_param, right_param)| {
                    self.nested_slot_callables(*left_param, *right_param)
                        .is_some()
                })
            || (!left.may_throw
                && !right.may_throw
                && self
                    .nested_slot_callables(left.return_ty, right.return_ty)
                    .is_some())
    }

    /// The two function types of one nested callable position, when both are
    /// callables and their ABIs differ somewhere ([`Self::slot_abis_differ`]).
    fn nested_slot_callables(
        &self,
        left: TypeId,
        right: TypeId,
    ) -> Option<(FunctionType, FunctionType)> {
        if left == right {
            return None;
        }
        let (Some(Type::Function(left_function)), Some(Type::Function(right_function))) =
            (self.mir.types.get(left), self.mir.types.get(right))
        else {
            return None;
        };
        self.slot_abis_differ(left_function, right_function)
            .then(|| (left_function.clone(), right_function.clone()))
    }

    /// Wrap `value_text`, a callable rendered at `from`, as a callable of the
    /// Rust type `to` renders, where both describe the same slot and differ
    /// only in how arguments are passed ([`Self::slot_abis_differ`]).
    ///
    /// Each side is a function type plus the environment its type parameters
    /// render in. Per parameter the closure takes the `to` ABI and forwards the
    /// `from` ABI: one `&` taken or one `.clone()` where the reference axis
    /// differs; a nested callable whose own ABI differs is bridged the other
    /// way round (parameters are contravariant). A nested callable return is
    /// bridged in the same direction as the slot. No value is converted, so no
    /// type is erased: both sides are the same Rust types up to `&`.
    pub(super) fn slot_abi_bridge(
        &self,
        value_text: &RustExpr,
        (from_ty, from_env): (TypeId, &TypeSubstitution<'_>),
        (to_ty, to_env): (TypeId, &TypeSubstitution<'_>),
    ) -> Result<RustExpr, EmitError> {
        let (Some(Type::Function(from_function)), Some(Type::Function(to_function))) =
            (self.mir.types.get(from_ty), self.mir.types.get(to_ty))
        else {
            return Ok(value_text.clone());
        };
        let (from, to) = (from_function.clone(), to_function.clone());
        if let Some(bridged) =
            self.argument_list_bridge(value_text, (from_ty, &from, from_env), (to_ty, &to, to_env))?
        {
            return Ok(bridged);
        }
        if let Some(bridged) = self.erased_rest_bridge(value_text, &from, (to_ty, &to, to_env))? {
            return Ok(bridged);
        }
        let Some(abis) = self.record_slot_param_abis(&to, &from) else {
            return Ok(value_text.clone());
        };
        let slot_text = self.rust_type(to_ty, false, to_env)?.into_string();
        let param_decls = self
            .callback_arg_decls(&to, to_env, MutablePrefix::Apply)?
            .join(", ");
        let forwarded = abis
            .iter()
            .enumerate()
            .map(|(index, abi)| {
                if let (Some(to_param), Some(from_param)) =
                    (to.params.get(index), from.params.get(index))
                    && self.nested_slot_callables(*to_param, *from_param).is_some()
                {
                    let owned = if abi.declared_is_reference {
                        RustExpr::path(format!("smelt_arg{index}")).cloned_value()
                    } else {
                        RustExpr::path(format!("smelt_arg{index}"))
                    };
                    let bridged =
                        self.slot_abi_bridge(&owned, (*to_param, to_env), (*from_param, from_env))?;
                    return Ok(if abi.rendered_is_reference {
                        format!("&{bridged}", bridged = bridged.tight())
                    } else {
                        bridged.into_string()
                    });
                }
                Ok(
                    match (abi.declared_is_reference, abi.rendered_is_reference) {
                        // The slot hands the body a borrow, the wrapped callable
                        // wants the value: copy it out, per call, only where the
                        // two genuinely disagree.
                        (true, false)
                            if from
                                .params
                                .get(index)
                                .is_some_and(|ty| self.is_copy_type(*ty)) =>
                        {
                            format!("*smelt_arg{index}")
                        }
                        (true, false) => format!("smelt_arg{index}.clone()"),
                        // The slot hands the body an owned value and the wrapped
                        // callable takes a borrow of it; Rust extends the borrow to
                        // the end of the statement, so naming it is enough.
                        (false, true) => format!("&smelt_arg{index}"),
                        _ => format!("smelt_arg{index}"),
                    },
                )
            })
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        let call = RustExpr::atom(format!("(smelt_slot_callback)({forwarded})"));
        let returned = if !from.may_throw
            && !to.may_throw
            && self
                .nested_slot_callables(from.return_ty, to.return_ty)
                .is_some()
        {
            self.slot_abi_bridge(&call, (from.return_ty, from_env), (to.return_ty, to_env))?
        } else {
            call
        };
        // The adapter is the SAME JavaScript function: `===` and its `length`
        // read the source's through it.
        let (identity_source, identity_link) =
            self.slot_identity_link(value_text, from_ty, from_env)?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_slot_callback = {value_text}; {identity_source}let smelt_slot_adapted: {slot_text} = \
             ::std::rc::Rc::new(move |{param_decls}| {returned});{identity_link} \
             smelt_slot_adapted }}",
            value_text = value_text.delimited(),
            returned = returned.delimited()
        )))
    }

    /// [`Self::slot_abi_bridge`] of the callbacks `value_text` holds, where a
    /// parameter takes them behind an absence or in a list.
    pub(super) fn held_slot_abi_bridge(
        &self,
        value_text: &RustExpr,
        (from_ty, from_env): (TypeId, &TypeSubstitution<'_>),
        (to_ty, to_env): (TypeId, &TypeSubstitution<'_>),
    ) -> Result<RustExpr, EmitError> {
        let types = &self.mir.types;
        let held = RustExpr::path("smelt_held");
        let (from, to, is_list) = match (types.get(from_ty), types.get(to_ty)) {
            (Some(Type::Optional(from, _)), Some(Type::Optional(to, _))) => (*from, *to, false),
            (Some(Type::List(from)), Some(Type::List(to))) => (*from, *to, true),
            _ if self.slot_abi_bridge_needed((from_ty, from_env), (to_ty, to_env))? => {
                return self.slot_abi_bridge(value_text, (from_ty, from_env), (to_ty, to_env));
            }
            _ => return Ok(value_text.clone()),
        };
        let inner = self.held_slot_abi_bridge(&held, (from, from_env), (to, to_env))?;
        if inner.as_str() == held.as_str() {
            return Ok(value_text.clone());
        }
        let bridged = inner.delimited();
        Ok(if is_list {
            RustExpr::atom(format!(
                "{{ let smelt_callbacks: SmeltList<_> = {value_text}; \
                 SmeltList::with_id(smelt_callbacks.id(), smelt_callbacks.into_iter()\
                 .map(|smelt_held| {bridged}).collect::<Vec<_>>()) }}",
                value_text = value_text.delimited()
            ))
        } else {
            value_text
                .clone()
                .postfix(format!(".map(|smelt_held| {bridged})"))
        })
    }

    /// Whether a function of this type is a `SmeltErasedFunction`.
    pub(in crate::emitter) fn is_erased_rest_value(&self, function: &FunctionType) -> bool {
        !function.may_throw && self.is_erased_unknown_rest_function(function)
    }

    /// Bridge a function between a rest parameter of the record's own type
    /// parameter and the same one at `unknown`: `rest: (...values: T[]) => number`
    /// is an `Rc<dyn Fn(SmeltList<T>) -> f64>`, and `(...values: unknown[]) =>
    /// number` a `SmeltErasedFunction`. `None` when both sides are one of them.
    fn erased_rest_bridge(
        &self,
        value_text: &RustExpr,
        from: &FunctionType,
        (to_ty, to, to_env): (TypeId, &FunctionType, &TypeSubstitution<'_>),
    ) -> Result<Option<RustExpr>, EmitError> {
        let (from_erased, to_erased) = (
            self.is_erased_rest_value(from),
            self.is_erased_rest_value(to),
        );
        if from_erased == to_erased {
            return Ok(None);
        }
        let has_identity = self.context.demand().has(Need::FunctionIdentity);
        let link = |adapted: &str, source: &str| {
            if has_identity {
                format!("smelt_link_function_identity(&{adapted}, &{source}); ")
            } else {
                String::new()
            }
        };
        let source = if has_identity {
            "let smelt_slot_source = smelt_slot_callback.clone(); "
        } else {
            ""
        };
        let unknown = self.type_id(Type::Unknown)?;
        if to_erased {
            let call = RustExpr::atom("(smelt_slot_callback)(SmeltList::from(smelt_args))");
            let answer = self.erase_rendered(&call, to.return_ty)?;
            return Ok(Some(RustExpr::atom(format!(
                "{{ let smelt_slot_callback = {value_text}; {source}let smelt_slot_adapted: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> SmeltUnknown> = ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {answer}); {link}SmeltErasedFunction {{ callback: smelt_slot_adapted, length: 0.0, object: None }} }}",
                value_text = value_text.delimited(),
                answer = answer.delimited(),
                link = link("smelt_slot_adapted", "smelt_slot_source"),
            ))));
        }
        let slot_text = self.rust_type(to_ty, false, to_env)?.into_string();
        let call = RustExpr::chain("smelt_slot_callback.call(smelt_arg0.into_vec())");
        let answer = self.rendered_at_type(&call, unknown, from.return_ty, &self.render_scope())?;
        Ok(Some(RustExpr::atom(format!(
            "{{ let smelt_slot_callback = {value_text}; {source}let smelt_slot_adapted: {slot_text} = ::std::rc::Rc::new(move |smelt_arg0: SmeltList<SmeltUnknown>| {answer}); {link}smelt_slot_adapted }}",
            value_text = value_text.delimited(),
            answer = answer.delimited(),
            link = link("smelt_slot_adapted", "smelt_slot_source.callback"),
        ))))
    }

    /// The argument tuple a function type's argument-list slot is bound to
    /// in `env`: `(index, elements)` for `(.., ...args: A) => R` with `A`
    /// substituted by a tuple (`docs/design/variadic-callable-generics.md`).
    fn bound_argument_list(
        &self,
        function: &FunctionType,
        env: &TypeSubstitution<'_>,
    ) -> Result<Option<(usize, Vec<TypeId>)>, EmitError> {
        let Some((index, name)) = crate::generic_bindings::argument_list_slot(self.mir, function)
        else {
            return Ok(None);
        };
        if env.spells(name) {
            return Ok(None);
        }
        let crate::type_substitution::Resolved::Substituted(bound) = env.resolve(name)? else {
            return Ok(None);
        };
        Ok(match self.mir.types.get(bound) {
            Some(Type::Tuple(elements)) => Some((index, elements.clone())),
            _ => None,
        })
    }

    /// Bridge a callable between the PACKED argument-list ABI and the
    /// positional one (`Fn((X, Y)) -> R` and `Fn(X, Y) -> R`), in either
    /// direction; `None` when neither side is a bound argument list.
    ///
    /// A callee keeping an argument list as a Rust tuple parameter (Rule A of
    /// `docs/design/variadic-callable-generics.md`) declares `Fn(A) -> R`; at
    /// `A := (X, Y)` its slot takes one tuple, while the caller's value takes
    /// `X, Y`. Into the slot, the adapter destructures the tuple
    /// (`move |smelt_arg0: (X, Y)| f(smelt_arg0.0, smelt_arg0.1)`); out of a
    /// returned packed callable, it rebuilds one (`move |smelt_arg0: X,
    /// smelt_arg1: Y| g((smelt_arg0, smelt_arg1))`). Each element keeps its own
    /// type; the reference axis is adjusted per element as for any slot.
    fn argument_list_bridge(
        &self,
        value_text: &RustExpr,
        (from_ty, from, from_env): (TypeId, &FunctionType, &TypeSubstitution<'_>),
        (to_ty, to, to_env): (TypeId, &FunctionType, &TypeSubstitution<'_>),
    ) -> Result<Option<RustExpr>, EmitError> {
        let packed_to = self.bound_argument_list(to, to_env)?;
        let packed_from = self.bound_argument_list(from, from_env)?;
        let forward = |abi_from: bool, abi_to: bool, text: String| match (abi_from, abi_to) {
            (true, false) => format!("&{text}"),
            (false, true) => format!("{text}.clone()"),
            _ => text,
        };
        let forwarded = match (packed_to, packed_from) {
            (Some((index, elements)), None) => {
                if from.rest.is_some()
                    || index.checked_add(elements.len()) != Some(from.params.len())
                {
                    return Ok(None);
                }
                let mut forwarded = Vec::new();
                for (position, &param) in from.params.iter().enumerate() {
                    let from_ref = self.callback_param_is_shared_reference(from, position, param);
                    let (text, to_ref) = match position.checked_sub(index) {
                        Some(element) => (format!("smelt_arg{index}.{element}"), false),
                        None => (
                            format!("smelt_arg{position}"),
                            to.params.get(position).is_some_and(|&to_param| {
                                self.callback_param_is_shared_reference(to, position, to_param)
                            }),
                        ),
                    };
                    forwarded.push(forward(from_ref, to_ref, text));
                }
                forwarded.join(", ")
            }
            (None, Some((index, elements))) => {
                if to.rest.is_some() || index.checked_add(elements.len()) != Some(to.params.len()) {
                    return Ok(None);
                }
                let mut forwarded = Vec::new();
                for (position, (&from_param, &to_param)) in
                    from.params.iter().zip(&to.params).take(index).enumerate()
                {
                    forwarded.push(forward(
                        self.callback_param_is_shared_reference(from, position, from_param),
                        self.callback_param_is_shared_reference(to, position, to_param),
                        format!("smelt_arg{position}"),
                    ));
                }
                let packed = to
                    .params
                    .iter()
                    .enumerate()
                    .skip(index)
                    .map(|(position, &to_param)| {
                        RustExpr::opaque(forward(
                            false,
                            self.callback_param_is_shared_reference(to, position, to_param),
                            format!("smelt_arg{position}"),
                        ))
                    })
                    .collect::<Vec<_>>();
                forwarded.push(super::coercion::container_step::tuple_of(&packed).into_string());
                forwarded.join(", ")
            }
            _ => return Ok(None),
        };
        let slot_text = self.rust_type(to_ty, false, to_env)?.into_string();
        let param_decls = self
            .callback_arg_decls(to, to_env, MutablePrefix::Apply)?
            .join(", ");
        let call = RustExpr::atom(format!("(smelt_slot_callback)({forwarded})"));
        let returned = if !from.may_throw
            && !to.may_throw
            && (self
                .nested_slot_callables(from.return_ty, to.return_ty)
                .is_some()
                || self.argument_list_bridge_needed(
                    (from.return_ty, from_env),
                    (to.return_ty, to_env),
                )?) {
            self.slot_abi_bridge(&call, (from.return_ty, from_env), (to.return_ty, to_env))?
        } else {
            call
        };
        // The re-packed callable is the SAME JavaScript function (`===`, its
        // `prototype`), as for every other function-shape adapter: it shares
        // the source's identity when the source is a shared callable.
        let (identity_source, identity_link) =
            self.slot_identity_link(value_text, from_ty, from_env)?;
        Ok(Some(RustExpr::atom(format!(
            "{{ let smelt_slot_callback = {value_text}; {identity_source}let smelt_slot_adapted: {slot_text} = \
             ::std::rc::Rc::new(move |{param_decls}| {returned});{identity_link} \
             smelt_slot_adapted }}",
            value_text = value_text.delimited(),
            returned = returned.delimited()
        ))))
    }

    /// Whether a callable of `from` must be re-packed to be a callable of
    /// `to`: exactly one side is a bound argument list
    /// ([`Self::argument_list_bridge`]).
    pub(super) fn argument_list_bridge_needed(
        &self,
        (from_ty, from_env): (TypeId, &TypeSubstitution<'_>),
        (to_ty, to_env): (TypeId, &TypeSubstitution<'_>),
    ) -> Result<bool, EmitError> {
        let (Some(Type::Function(from)), Some(Type::Function(to))) =
            (self.mir.types.get(from_ty), self.mir.types.get(to_ty))
        else {
            return Ok(false);
        };
        Ok(self.bound_argument_list(from, from_env)?.is_some()
            != self.bound_argument_list(to, to_env)?.is_some())
    }

    /// Whether [`Self::slot_abi_bridge`] changes a callable of `from` to make
    /// it a callable of `to`: one side packs an argument list the other takes
    /// positionally ([`Self::argument_list_bridge_needed`]), or the two pass
    /// some argument differently ([`Self::slot_abis_differ`]).
    pub(super) fn slot_abi_bridge_needed(
        &self,
        (from_ty, from_env): (TypeId, &TypeSubstitution<'_>),
        (to_ty, to_env): (TypeId, &TypeSubstitution<'_>),
    ) -> Result<bool, EmitError> {
        let (Some(Type::Function(from)), Some(Type::Function(to))) =
            (self.mir.types.get(from_ty), self.mir.types.get(to_ty))
        else {
            return Ok(false);
        };
        Ok(
            self.argument_list_bridge_needed((from_ty, from_env), (to_ty, to_env))?
                || self.slot_abis_differ(from, to),
        )
    }

    /// An argument for parameter `index` of a call through a record slot,
    /// re-wrapped at the slot's DECLARED ABI when that parameter is a callable
    /// whose nested ABI the record's instantiation changed.
    ///
    /// The call-side sibling of [`Self::record_slot_abi_adapter`]. The top
    /// level `&`/value choice is already taken from the declaration by the
    /// caller (`class_field_declared_function_type`); this covers what that
    /// cannot: a callback argument whose own parameters the declaration passes
    /// by reference (`m.otherwise((v) => v + 1)` against `otherwise: (handler:
    /// (value: i) => R) => R` at `i = number` needs `Fn(&f64)`, the argument
    /// was rendered `Fn(f64)`). Answers `rendered` unchanged otherwise.
    pub(super) fn slot_argument_at_declared_abi(
        &self,
        callee: &Operand,
        index: usize,
        substituted_param: TypeId,
        rendered: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let Some((base, field)) = self.callee_slot_field(callee) else {
            return Ok(rendered);
        };
        let base_ty = self.local_decl(base)?.ty;
        let Some((declared_ty, bindings)) = self.declared_record_field_slot(base_ty, field) else {
            return Ok(rendered);
        };
        let Some(Type::Function(declared)) = self.mir.types.get(declared_ty) else {
            return Ok(rendered);
        };
        let Some(declared_param) = declared.params.get(index).copied() else {
            return Ok(rendered);
        };
        if self
            .nested_slot_callables(substituted_param, declared_param)
            .is_none()
        {
            return Ok(rendered);
        }
        let caller_scope = self.current_function_type_params();
        let slot = TypeSubstitution::lexical(&caller_scope).with_bindings(&bindings);
        let value_side = TypeSubstitution::lexical(&caller_scope);
        self.slot_abi_bridge(
            &rendered,
            (substituted_param, &value_side),
            (declared_param, &slot),
        )
    }

    /// The position from which a call through the record slot `callee` passes
    /// its arguments as one tuple, when the slot's declaration takes an
    /// argument list (`call: (...args: A) => void`) and the record binds the
    /// list to a tuple.
    pub(super) fn slot_packs_arguments_from(
        &self,
        callee: &Operand,
    ) -> Result<Option<usize>, EmitError> {
        let Some((base, field)) = self.callee_slot_field(callee) else {
            return Ok(None);
        };
        let Some((declared_ty, bindings)) =
            self.declared_record_field_slot(self.slot_record_ty(base)?, field)
        else {
            return Ok(None);
        };
        let Some(Type::Function(declared)) = self.mir.types.get(declared_ty) else {
            return Ok(None);
        };
        let caller_scope = self.current_function_type_params();
        let slot = TypeSubstitution::lexical(&caller_scope).with_bindings(&bindings);
        Ok(self
            .bound_argument_list(declared, &slot)?
            .map(|(index, _)| index))
    }

    /// `arguments`, rendered one by one for a call through the record slot
    /// `callee`, as the slot takes them
    /// ([`Self::slot_packs_arguments_from`]).
    pub(super) fn arguments_as_slot_takes_them(
        &self,
        callee: &Operand,
        mut arguments: Vec<RustExpr>,
    ) -> Result<Vec<RustExpr>, EmitError> {
        if let Some(index) = self.slot_packs_arguments_from(callee)? {
            let packed = arguments.split_off(index.min(arguments.len()));
            arguments.push(super::coercion::container_step::tuple_of(&packed));
        }
        Ok(arguments)
    }

    /// Whether a value read off `source_field` of the record `source` is
    /// already at the slot ABI `target_field` of `target` declares.
    ///
    /// True when both records instantiate the SAME declared slot (one
    /// declaration, so one Rust field type). The caller asks only when the
    /// field's coercion passed the read through untouched, so the value is the
    /// stored callable as it is, which the generated struct already holds at
    /// the declared ABI. Wrapping it in
    /// [`Self::record_slot_abi_adapter`] would treat it as rendered at the
    /// substituted ABI and forward the wrong side of the `&`/`.clone()` seam
    /// (E0308 on Hono's `Router<[unknown, RouterRoute]>` rebuilt from an
    /// `options.router ?? new SmartRouter(..)` value).
    pub(super) fn record_slot_read_keeps_slot_abi(
        &self,
        source: TypeId,
        source_field: &MirField,
        target: TypeId,
        target_field: &MirField,
    ) -> bool {
        let (Some((source_declared, _)), Some((target_declared, _))) = (
            self.declared_record_field_slot(source, source_field.name),
            self.declared_record_field_slot(target, target_field.name),
        ) else {
            return false;
        };
        source_declared == target_declared
    }

    /// The reverse of [`Self::record_slot_abi_adapter`]: a callable READ out
    /// of `field`'s slot on `record_ty` (stored at the declared ABI), bridged
    /// to the substituted field type the rest of the emitter spells it at.
    /// `None` when the two ABIs agree.
    pub(crate) fn record_slot_read_at_substituted_abi(
        &self,
        value_text: &RustExpr,
        record_ty: TypeId,
        field: &MirField,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some((declared_ty, bindings)) = self.declared_record_field_slot(record_ty, field.name)
        else {
            return Ok(None);
        };
        if declared_ty == field.ty {
            return Ok(None);
        }
        let _declared_abi =
            self.enter_declared_slot_abi(self.record_slot_is_nested(record_ty, field.name));
        let Some(pair) = self.bridged_slot(declared_ty, field.ty) else {
            return Ok(None);
        };
        let caller_scope = self.current_function_type_params();
        let slot = TypeSubstitution::lexical(&caller_scope).with_bindings(&bindings);
        let value_side = TypeSubstitution::lexical(&caller_scope);
        pair.bridge(value_text, |callable| {
            self.slot_abi_bridge(
                callable,
                (pair.declared, &slot),
                (pair.substituted, &value_side),
            )
        })
        .map(Some)
    }

    /// `value`, a read of field `field` off a value of record type
    /// `record_ty`, at the substituted ABI the rest of the emitter spells the
    /// field at: bridged when the field is a callable slot whose declared ABI
    /// differs ([`Self::record_slot_read_at_substituted_abi`]), else unchanged.
    /// An optional chain's read (`store?.get`) takes the slot as a value, so it
    /// needs the bridge the call-side rule gives a direct call.
    pub(super) fn slot_read_at_substituted_abi(
        &self,
        value: RustExpr,
        record_ty: TypeId,
        field: Symbol,
    ) -> Result<RustExpr, EmitError> {
        let Some(slot) = self
            .structural_record_fields(record_ty)
            .and_then(|fields| fields.into_iter().find(|candidate| candidate.name == field))
        else {
            return Ok(value);
        };
        Ok(self
            .record_slot_read_at_substituted_abi(&value, record_ty, &slot)?
            .unwrap_or(value))
    }

    /// A callable operand (the callee of `slot.test?.(value)`, a slot that is
    /// erased) at the substituted ABI its arguments are rendered for.
    pub(super) fn callable_at_substituted_abi(
        &self,
        callable: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let value = self.operand_expr(callable)?;
        let Some((base, field)) = self.callee_slot_field(callable) else {
            return Ok(value);
        };
        self.slot_read_at_substituted_abi(value, self.slot_record_ty(base)?, field)
    }

    /// The type of the record in the local `base` whose slots are asked for. The
    /// receiver of a base's method or constructor copied into a subclass is an
    /// instance of the subclass, which binds the base's type parameters.
    pub(super) fn slot_record_ty(&self, base: LocalId) -> Result<TypeId, EmitError> {
        let initialized = self
            .role
            .base_initializer()
            .filter(|receiver| receiver.receivers.contains(&base))
            .map(|receiver| receiver.owner);
        let copied = || {
            self.role
                .inherited_impl_owner()
                .filter(|_| self.function.params.first() == Some(&base))
        };
        Ok(initialized
            .or_else(copied)
            .and_then(|owner| crate::classes::class_self_type(self.mir, owner))
            .unwrap_or(self.local_decl(base)?.ty))
    }

    /// `rendered`, the value a source binding `dest` takes from `value`: a
    /// callable read off a record slot (`const f = box.hit`) is held at the type
    /// the binding is declared at. A temporary copied from a slot is only the
    /// callee of a call, which passes its arguments as the slot does
    /// ([`Self::callee_slot_field`]).
    pub(super) fn slot_copy_at_local_abi(
        &self,
        rendered: RustExpr,
        dest: LocalId,
        value: &Rvalue,
    ) -> Result<RustExpr, EmitError> {
        let Rvalue::Use(operand) = value else {
            return Ok(rendered);
        };
        let (Operand::Copy(Place::Field { base, field })
        | Operand::Move(Place::Field { base, field })) = operand
        else {
            return Ok(rendered);
        };
        let record_ty = self.slot_record_ty(*base)?;
        let read_ty = self.operand_ty(operand)?;
        if matches!(self.local_decl(dest)?.kind, LocalKind::Temp)
            && !self.is_optional(read_ty)
            && !self.slot_is_erased_apart(record_ty, *field, operand)?
        {
            return Ok(rendered);
        }
        // The shape adapter has read a nested level's slot at its declared ABI.
        // It adapts a function, and leaves one that may be absent as it is.
        if read_ty != self.local_decl(dest)?.ty
            || !self.is_optional(read_ty) && self.record_slot_is_nested(record_ty, *field)
        {
            return Ok(rendered);
        }
        self.slot_read_at_substituted_abi(rendered, record_ty, *field)
    }

    /// Whether a value of `ty` may be absent. A temporary with a function of such
    /// a type is tested before it is called, so it is no callee itself.
    fn is_optional(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Optional(..)))
    }

    /// Whether the slot `field` of `record_ty`, read as `operand`, holds a Rust
    /// function where the type it is read at is a `SmeltErasedFunction`, or the
    /// other way round: a call takes no argument form that fits both.
    pub(super) fn slot_is_erased_apart(
        &self,
        record_ty: TypeId,
        field: Symbol,
        operand: &Operand,
    ) -> Result<bool, EmitError> {
        let read = self.operand_ty(operand)?;
        let Some((declared, _)) = self.declared_record_field_slot(record_ty, field) else {
            return Ok(false);
        };
        let is_erased = |ty| match self
            .mir
            .types
            .get(crate::classify::strip_optionals(self.mir, ty))
        {
            Some(Type::Function(function)) => self.is_erased_rest_value(function),
            _ => false,
        };
        Ok(is_erased(declared) != is_erased(read))
    }

    /// Whether `operand` is a callable as a record slot stores it, whose Rust
    /// type is not the one its type renders.
    pub(super) fn operand_is_at_slot_abi(&self, operand: &Operand) -> Result<bool, EmitError> {
        let Some((base, field)) = self.callee_slot_field(operand) else {
            return Ok(false);
        };
        let base_ty = self.local_decl(base)?.ty;
        let substituted = self.operand_ty(operand)?;
        Ok(self
            .declared_record_field_slot(base_ty, field)
            .is_some_and(|(declared, _)| self.bridged_slot(declared, substituted).is_some()))
    }

    /// `value`, rendered at the type `field` has on `record_ty`, as the slot
    /// holds it: a write to a property (`router.add = add`) stores what
    /// building the record there would.
    pub(super) fn slot_write_at_declared_abi(
        &self,
        value: RustExpr,
        record_ty: TypeId,
        field: Symbol,
    ) -> Result<RustExpr, EmitError> {
        let Some(slot) = self
            .structural_record_fields(record_ty)
            .and_then(|fields| fields.into_iter().find(|candidate| candidate.name == field))
        else {
            return Ok(value);
        };
        Ok(self
            .record_slot_abi_adapter(&value, record_ty, &slot)?
            .unwrap_or(value))
    }

    /// The record field a callee holds as it is: the field itself, or a
    /// temporary copied once from it (the callee a receiver bind wraps). A
    /// receiver bind's RESULT is not the slot: it is a wrapper at the
    /// substituted ABI (`bind_this_expr` bridges inside it), so it answers
    /// `None` like any other callee.
    pub(super) fn callee_slot_field(&self, callee: &Operand) -> Option<(LocalId, Symbol)> {
        let (Operand::Copy(start) | Operand::Move(start)) = callee else {
            return None;
        };
        match start {
            Place::Field { base, field } => Some((*base, *field)),
            Place::Local(local) => {
                if self
                    .local_decl(*local)
                    .is_ok_and(|held| self.is_optional(held.ty))
                {
                    return None;
                }
                let copied_from_field = self
                    .function
                    .blocks
                    .iter()
                    .flat_map(|block| &block.statements)
                    .any(|statement| {
                        matches!(statement, Statement::Assign { dest, value: Rvalue::Use(Operand::Copy(Place::Field { .. }) | Operand::Move(Place::Field { .. })) } if dest == local)
                    });
                if !copied_from_field {
                    return None;
                }
                let Place::Field { base, field } = self.single_assigned_source(*local, 0)? else {
                    return None;
                };
                Some((*base, *field))
            }
            // An element or a global's cell is not a class slot.
            Place::Index { .. } | Place::Global { .. } => None,
        }
    }

    /// Apply [`Self::record_slot_abi_adapter`] to a field value, returning
    /// the original text when no adaptation is needed.
    ///
    /// The shape every record adapter's field loop wants: one call, one string
    /// back, no branch at the call site.
    pub(super) fn record_field_value_at_slot_abi(
        &self,
        value_text: String,
        record_ty: TypeId,
        field: &MirField,
    ) -> Result<RustExpr, EmitError> {
        Ok(self
            .record_slot_abi_adapter(&RustExpr::opaque(&value_text), record_ty, field)?
            .unwrap_or_else(|| RustExpr::from(value_text)))
    }
}
