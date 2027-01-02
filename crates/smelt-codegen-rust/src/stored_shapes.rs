//! How a container of functions over a class's type parameter converts through
//! the erased carrier.
//!
//! `class Bus<T> { listeners: ((value: T) => void)[] }` stores a
//! `SmeltList<Rc<dyn Fn(&T)>>`. A handle on the same `Bus` at other type
//! arguments, and an erased view of it, read that list through the erased
//! carrier, and so need each function in it to convert both ways. A concrete
//! function type gets those conversions written out for its signature
//! (`emitter::emit_linked_function_impls`); `Rc<dyn Fn(&T)>` is a different type
//! at each `T`, so one implementation has to serve them all:
//!
//! ```ignore
//! impl<A0: .., A1: ..> SmeltFromUnknown for Rc<dyn Fn(&A0) -> A1> { .. }
//! impl<A0: .., A1: ..> SmeltSharedErasure for Rc<dyn Fn(&A0) -> A1> { .. }
//! ```
//!
//! It is generic in everything but the *calling form*: which parameters are
//! passed by reference, and whether a call may throw. A concrete function of the
//! same form is served by it too, and then gets no implementation of its own.
//! A container that holds such a function inside another container is generic in
//! the same way.

#![expect(
    clippy::redundant_pub_crate,
    reason = "asked by the representation plan and the item emitters"
)]

use std::collections::{BTreeSet, HashSet};

use smelt_hir::{Absence, Symbol, Type, TypeId, TypeParamDef};
use smelt_mir::{Mir, MirField};

use crate::EmitError;
use crate::class_widening::{CallableSlot, SlotPassing};
use crate::emitter::{EmitContext, taken_arguments};
use crate::runtime_prelude;
use crate::rust::RustExpr;
use crate::type_substitution::TypeSubstitution;

/// What a type is made of, down to the functions in it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Shape {
    /// A value that converts both ways and holds no function.
    Data,
    /// A function whose parameters and answer are data.
    Function {
        /// For each parameter, whether it is passed by reference.
        by_reference: Vec<bool>,
        /// Whether a call may throw.
        fallible: bool,
    },
    /// An array.
    List(Box<Self>),
    /// A `Set`.
    Set(Box<Self>),
    /// A `Map`.
    Map(Box<Self>, Box<Self>),
    /// An object used as a dictionary with string keys.
    Dictionary(Box<Self>),
    /// A value that may be absent, and whether that is `null`.
    Optional(Box<Self>, bool),
}

/// The calling forms and containers the program converts generically.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StoredShapes {
    /// Every shape that holds a function, and each one inside another.
    shapes: BTreeSet<Shape>,
    /// Whether a widened class holds a dictionary over its parameters, which a
    /// view of the class reads and writes as the one object it is.
    dictionaries: bool,
}

impl StoredShapes {
    /// Those of the generic classes whose instances are seen at type arguments
    /// they were not built with ([`crate::class_widening`]), or through `any`.
    pub(crate) fn of(mir: &Mir, context: &EmitContext) -> Result<Self, EmitError> {
        let mut found = Self::default();
        for class in &mir.classes {
            let widened = context.widened_classes().contains(&class.name);
            if !(widened || context.is_live_class(class.name)) {
                continue;
            }
            let fields = crate::classes::effective_class_fields(mir, class);
            found.add_fields(mir, context, &class.type_params, &fields)?;
            found.dictionaries |= widened
                && fields.iter().any(|field| {
                    is_generic(mir, field.ty)
                        && matches!(present(mir, field.ty), Some(Type::Dict(..)))
                });
        }
        for interface in &mir.interfaces {
            if context.is_live_record(interface.name) {
                let fields = crate::classes::effective_interface_fields(mir, interface);
                found.add_fields(mir, context, &interface.type_params, &fields)?;
            }
        }
        Ok(found)
    }

    /// Add the containers among `fields` that hold functions over `type_params`.
    fn add_fields(
        &mut self,
        mir: &Mir,
        context: &EmitContext,
        type_params: &[TypeParamDef],
        fields: &[MirField],
    ) -> Result<(), EmitError> {
        let scoped: HashSet<Symbol> = type_params.iter().map(|param| param.name).collect();
        for field in fields {
            if !is_generic(mir, field.ty)
                || matches!(present(mir, field.ty), Some(Type::Function(_)))
            {
                continue;
            }
            let substitution = TypeSubstitution::lexical(&scoped);
            if let Some(shape) = Shape::of(mir, context, field.ty, &substitution)? {
                shape.collect(&mut self.shapes);
            }
        }
        Ok(())
    }

    /// Whether the program needs the conversions a container gives what it
    /// holds (`Need::ArgumentAliases`).
    pub(crate) fn needs_shared_erasure(&self) -> bool {
        self.dictionaries || !self.shapes.is_empty()
    }

    /// Whether the generic implementations serve the concrete type `ty`, a
    /// function or a container of functions.
    pub(crate) fn serve(
        &self,
        mir: &Mir,
        context: &EmitContext,
        ty: TypeId,
    ) -> Result<bool, EmitError> {
        if self.shapes.is_empty() {
            return Ok(false);
        }
        let shape = Shape::of(mir, context, ty, &TypeSubstitution::erased())?;
        Ok(shape.is_some_and(|found| self.shapes.contains(&found)))
    }

    /// The erased form of `value`, a container of type `ty` of a class whose own
    /// parameters are `scoped`: a live view that shows each function in its own
    /// erased form. `None` for a type with no function in it, or one that does
    /// not convert.
    pub(crate) fn container_erasure(
        &self,
        mir: &Mir,
        context: &EmitContext,
        ty: TypeId,
        scoped: &HashSet<Symbol>,
        value: &str,
    ) -> Result<Option<String>, EmitError> {
        if self.shapes.is_empty() {
            return Ok(None);
        }
        let shape = Shape::of(mir, context, ty, &TypeSubstitution::lexical(scoped))?;
        Ok(shape
            .filter(|found| self.shapes.contains(found))
            .and_then(|found| found.shared_view(context, value)))
    }

    /// The implementations, each function's with the constant `kind` (the
    /// element kind a linked list asks for).
    pub(crate) fn impls_text(&self, context: &EmitContext, kind: &str) -> String {
        self.shapes
            .iter()
            .map(|shape| shape.impls(context, kind))
            .collect()
    }
}

/// Whether `ty` mentions a type parameter.
fn is_generic(mir: &Mir, ty: TypeId) -> bool {
    crate::generic_bindings::visit_type_params(mir, ty, &mut |_| true)
}

/// The type `ty` holds when it is present.
fn present(mir: &Mir, ty: TypeId) -> Option<&Type> {
    let whole = mir.types.get(ty)?;
    if let Type::Optional(held, _) = whole {
        return present(mir, *held);
    }
    Some(whole)
}

/// The conversion from the erased carrier, called on a type the compiler infers.
const FROM_ERASED: &str = "SmeltFromUnknown::smelt_from_unknown";
/// The conversion to it.
const TO_ERASED: &str = "SmeltSharedErasure::smelt_shared_erasure";

/// A kind of container that holds functions.
#[derive(Clone, Copy)]
pub(crate) enum FunctionHolder {
    /// An array.
    List,
    /// A `Set`.
    Set,
    /// A `Map`.
    Map,
    /// A dictionary whose keys are JavaScript strings.
    Dictionary,
}

impl FunctionHolder {
    /// The erased form of `value`, one of these, with each thing it holds in that one's
    /// own erased form. It is a live view of `value` where the program has those of this
    /// kind. Where it has none, nothing tells the erased container from `value` itself,
    /// and it is a copy.
    pub(crate) fn shared_erasure(self, context: &EmitContext, value: &str) -> String {
        let has = |flag| runtime_prelude::flag(context, flag) == Some(true);
        let (is_live, in_view, in_copy) = match self {
            Self::List => (
                has("live_arrays"),
                TO_ERASED.to_owned(),
                TO_ERASED.to_owned(),
            ),
            Self::Set => (
                has("live_containers"),
                TO_ERASED.to_owned(),
                format!("&{TO_ERASED}"),
            ),
            Self::Map => (
                has("live_containers"),
                format!("{TO_ERASED}, {TO_ERASED}"),
                format!("&{TO_ERASED}, &{TO_ERASED}"),
            ),
            Self::Dictionary => (
                has("live_views"),
                "|smelt_held| smelt_held.clone().smelt_shared_erasure()".to_owned(),
                TO_ERASED.to_owned(),
            ),
        };
        if is_live {
            format!("{value}.into_live_smelt_unknown_with({in_view})")
        } else {
            format!("{value}.into_smelt_unknown_with({in_copy})")
        }
    }
}

/// What a generic implementation asks of the types it is generic in.
const DATA_BOUNDS: &str = "IntoSmeltUnknown + SmeltFromUnknown + Clone + 'static";

impl Shape {
    /// The shape of `ty` as `substitution` renders it; `None` for a type that
    /// has no conversion both ways, or one only its own signature can write.
    fn of(
        mir: &Mir,
        context: &EmitContext,
        ty: TypeId,
        substitution: &TypeSubstitution<'_>,
    ) -> Result<Option<Self>, EmitError> {
        let inner = |part: TypeId| -> Result<Option<Box<Self>>, EmitError> {
            Ok(Self::of(mir, context, part, substitution)?.map(Box::new))
        };
        if is_data(mir, context, ty) {
            return Ok(Some(Self::Data));
        }
        Ok(match mir.types.get(ty) {
            Some(Type::Function(function)) => {
                let slot = CallableSlot::of(mir, context, ty, substitution, &|_| true)?;
                slot.filter(|_| {
                    function
                        .params
                        .iter()
                        .all(|param| is_data(mir, context, *param))
                        && answers_data(mir, context, function.return_ty)
                })
                .and_then(|found| {
                    let by_reference = found
                        .passings()
                        .map(|passing| match passing {
                            SlotPassing::Value => Some(false),
                            SlotPassing::Shared => Some(true),
                            SlotPassing::Mutable => None,
                        })
                        .collect::<Option<Vec<_>>>()?;
                    Some(Self::Function {
                        by_reference,
                        fallible: found.is_fallible(),
                    })
                })
            }
            Some(Type::List(item)) => inner(*item)?.map(Self::List),
            Some(Type::Set(item)) => inner(*item)?.map(Self::Set),
            Some(Type::Optional(item, absence)) => {
                inner(*item)?.map(|held| Self::Optional(held, *absence == Absence::Null))
            }
            Some(Type::JsMap(key, value)) => match (inner(*key)?, inner(*value)?) {
                (Some(keys), Some(values)) => Some(Self::Map(keys, values)),
                _ => None,
            },
            Some(Type::Dict(key, value)) if matches!(mir.types.get(*key), Some(Type::String)) => {
                inner(*value)?.map(Self::Dictionary)
            }
            _ => None,
        })
    }

    /// Add this shape to `shapes` when it holds a function, and every one in it.
    fn collect(&self, shapes: &mut BTreeSet<Self>) -> bool {
        let holds = match self {
            Self::Data => false,
            Self::Function { .. } => true,
            Self::List(inner)
            | Self::Set(inner)
            | Self::Dictionary(inner)
            | Self::Optional(inner, _) => inner.collect(shapes),
            // Both sides are visited.
            Self::Map(key, value) => key.collect(shapes) | value.collect(shapes),
        };
        if holds {
            shapes.insert(self.clone());
        }
        holds
    }

    /// The Rust type of this shape, over type parameters added to `params`
    /// (each with its bounds).
    fn target(&self, params: &mut Vec<String>) -> String {
        match self {
            Self::Data => fresh(params, ""),
            Self::Function {
                by_reference,
                fallible,
            } => {
                let taken: Vec<String> = by_reference
                    .iter()
                    .map(|by_ref| passed(*by_ref, &fresh(params, "")))
                    .collect();
                let answer = fresh(params, "");
                format!(
                    "::std::rc::Rc<dyn Fn({}) -> {}>",
                    taken.join(", "),
                    answer_text(&answer, *fallible)
                )
            }
            Self::List(item) => format!("SmeltList<{}>", item.target(params)),
            Self::Set(item) => format!("SmeltJsSet<{}>", item.target(params)),
            Self::Map(key, value) => {
                let keys = if **key == Self::Data {
                    fresh(params, " + SmeltKey")
                } else {
                    key.target(params)
                };
                format!("SmeltJsMap<{keys}, {}>", value.target(params))
            }
            Self::Dictionary(value) => format!("SmeltRecord<JsString, {}>", value.target(params)),
            Self::Optional(item, _) => format!("Option<{}>", item.target(params)),
        }
    }

    /// The erased form of `value`, a container, as [`FunctionHolder::shared_erasure`]
    /// writes it. `None` for a function and data, which are erased by their own conversion.
    fn shared_view(&self, context: &EmitContext, value: &str) -> Option<String> {
        Some(match self {
            Self::Data | Self::Function { .. } => return None,
            Self::List(_) => FunctionHolder::List.shared_erasure(context, value),
            Self::Set(_) => FunctionHolder::Set.shared_erasure(context, value),
            Self::Map(..) => FunctionHolder::Map.shared_erasure(context, value),
            Self::Dictionary(_) => FunctionHolder::Dictionary.shared_erasure(context, value),
            Self::Optional(_, null) => format!(
                "{value}.map_or(SmeltUnknown::{}, {TO_ERASED})",
                if *null { "Null" } else { "Undefined" }
            ),
        })
    }

    /// The implementations of this shape.
    fn impls(&self, context: &EmitContext, kind: &str) -> String {
        let mut params = Vec::new();
        let target = self.target(&mut params);
        let generics = params.join(", ");
        let Self::Function {
            by_reference,
            fallible,
        } = self
        else {
            return self
                .shared_view(context, "self")
                .map_or_else(String::new, |view| {
                    format!(
                        "impl<{generics}> SmeltSharedErasure for {target} {{\n    fn smelt_shared_erasure(self) -> SmeltUnknown {{ {view} }}\n}}\n"
                    )
                });
        };
        let names: Vec<String> = (0..by_reference.len())
            .map(|index| format!("smelt_arg{index}"))
            .collect();
        let parameters: Vec<String> = names
            .iter()
            .zip(by_reference)
            .enumerate()
            .map(|(index, (name, by_ref))| {
                format!("{name}: {}", passed(*by_ref, &format!("SmeltA{index}")))
            })
            .collect();
        let (declared, forwarded) = (parameters.join(", "), names.join(", "));
        let answer = answer_text(&format!("SmeltA{}", by_reference.len()), *fallible);
        let erased_args: Vec<String> = names
            .iter()
            .zip(by_reference)
            .map(|(name, by_ref)| {
                let given = RustExpr::path(name.as_str());
                let owned = if *by_ref { given.cloned_value() } else { given };
                format!("{TO_ERASED}({owned})", owned = owned.tight())
            })
            .collect();
        let called = format!("(smelt_function)(vec![{}])", erased_args.join(", "));
        let answered = if *fallible {
            format!("Ok({FROM_ERASED}({called}?))")
        } else {
            format!(
                "{FROM_ERASED}({called}.unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error)))"
            )
        };
        let typed_args: Vec<String> = by_reference
            .iter()
            .enumerate()
            .map(|(index, by_ref)| {
                format!(
                    "{}{FROM_ERASED}({})",
                    if *by_ref { "&" } else { "" },
                    taken_arguments::given_or_undefined(index).delimited()
                )
            })
            .collect();
        let answer_erased = taken_arguments::taking(
            typed_args.len(),
            RustExpr::atom(format!(
                "Ok({TO_ERASED}((smelt_function)({}){}))",
                typed_args.join(", "),
                if *fallible { "?" } else { "" },
            )),
        );
        format!(
            "impl<{generics}> SmeltFromUnknown for {target} {{\n{kind}    fn smelt_from_unknown(value: SmeltUnknown) -> Self {{\n        smelt_typed_callable::<{pointee}>(value, |smelt_function| ::std::rc::Rc::new(move |{declared}| -> {answer} {{ {answered} }}), |smelt_function| ::std::rc::Rc::new(move |{declared}| (smelt_function)({forwarded})))\n    }}\n}}\n\
             impl<{generics}> SmeltSharedErasure for {target} {{\n    fn smelt_shared_erasure(self) -> SmeltUnknown {{\n        smelt_erase_callable(self, {length}.0, |smelt_function| ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {answer_erased}))\n    }}\n}}\n",
            pointee = target
                .trim_start_matches("::std::rc::Rc<")
                .strip_suffix('>')
                .unwrap_or(&target),
            answer_erased = answer_erased.delimited(),
            length = by_reference.len(),
        )
    }
}

/// Declare one more type parameter, bounded as data and by `more`; answers its
/// name.
fn fresh(params: &mut Vec<String>, more: &str) -> String {
    let name = format!("SmeltA{}", params.len());
    params.push(format!("{name}: {DATA_BOUNDS}{more}"));
    name
}

/// The parameter type `ty` as it is passed.
fn passed(by_reference: bool, ty: &str) -> String {
    if by_reference {
        format!("&{ty}")
    } else {
        ty.to_owned()
    }
}

/// What a call answers when it gives a `ty`.
fn answer_text(ty: &str, fallible: bool) -> String {
    if fallible {
        format!("Result<{ty}, {}>", crate::thrown::ERROR_BOX)
    } else {
        ty.to_owned()
    }
}

/// Whether a value of type `ty` converts both ways and holds no function.
fn is_data(mir: &Mir, context: &EmitContext, ty: TypeId) -> bool {
    crate::emitter::record_coercion::type_round_trips_with(mir, context, ty, &HashSet::new())
}

/// [`is_data`] of what a function answers, which may be nothing.
fn answers_data(mir: &Mir, context: &EmitContext, ty: TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::None(_))) || is_data(mir, context, ty)
}
