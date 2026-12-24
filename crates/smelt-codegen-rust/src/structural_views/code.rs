//! Properties an instance answers by running code.
//!
//! ```ts
//! interface Gauge { n: number; size: number; reset(): void }
//! class Meter { n = 1; get size() { return this.n * 2; } reset() { this.n = 0; } }
//! const meter = new Meter();
//! const gauge: Gauge = meter;
//! meter.n = 5;
//! gauge.n;       // 5, and gauge.size is 10
//! gauge.reset();
//! meter.n;       // 0
//! ```
//!
//! `gauge` is the instance. A `Meter` has no field `size` or `reset`, so the
//! accessor of such a property asks its class: a getter runs on every read and the
//! setter on every assignment, and a method is the instance's own, bound to it. An
//! assignment to a getter without a setter throws, as in JavaScript.
//!
//! No analysis asks whether a getter answers the same each time, or whether running
//! it shows: it runs whenever the program reads the property, and only then.
//!
//! # The handle
//!
//! Such code runs on the instance and not on its cell, so the accessors of the
//! property take the shared handle (`fn size(self: Rc<Self>)`) in every type that
//! implements the view's trait, and answer an owned value
//! ([`super::StructuralViews::computes_field`]). The other properties of the same
//! target are lent as before, and a target no class answers so has no accessor of
//! this kind at all.
//!
//! # What stays a record of bound methods
//!
//! A target that shares only methods with the class (`interface Greeter { greet():
//! string }`). It holds no value that could be out of date: each method is bound to
//! the instance and reads it when it is called. The record keeps the bound functions,
//! where a view would bind one at each read.
//!
//! A target one of whose methods the program assigns, too: an instance has no slot
//! the function could go to.

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::stray_properties::{PropertyKey, property_writes};
use smelt_mir::{Mir, MirField};

use super::{AccessorNames, ViewInstance, answers_by_code, record_type_params, scoped_type_text};
use crate::EmitError;
use crate::accessor_prelude::is_accessor_field;
use crate::class_getter_slots::instance_getter;
use crate::emitter::{EmitContext, FunctionEmitter};

/// The code by which an instance answers a property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Code {
    /// A getter.
    Getter,
    /// A method.
    Method,
    /// What the object itself holds: a getter that an object literal of its shape
    /// gives it, or the value another one does (`crate::accessor_prelude`).
    Accessor,
}

impl Code {
    /// Whether a read runs a getter, and an assignment its setter or none.
    pub(super) const fn is_getter(self) -> bool {
        matches!(self, Self::Getter | Self::Accessor)
    }
}

/// The code by which an object built as the view's own target answers `property`.
pub(super) fn own(
    mir: &Mir,
    (concrete, target): (Symbol, Symbol),
    property: Symbol,
) -> Option<Code> {
    (concrete == target && is_accessor_field(mir, target, property)).then_some(Code::Accessor)
}

/// The [`Code`] an instance of the class `source` answers the property `wanted` of
/// `target` by. `None` when no view can ask it: the field is one the class keeps to
/// itself, or an accessor's functions would have to be converted to other type
/// arguments.
pub(super) fn answering(
    mir: &Mir,
    source: Symbol,
    target: Symbol,
    wanted: &MirField,
) -> Option<Code> {
    if !record_type_params(mir, target).is_empty() {
        return None;
    }
    if is_accessor_field(mir, source, wanted.name) {
        return Some(Code::Accessor);
    }
    let callable = is_callable(mir, wanted.ty);
    if instance_getter(mir, source, wanted.name).is_some() {
        return (!callable).then_some(Code::Getter);
    }
    let class = crate::classes::find_class(mir, source)?;
    (callable && crate::classes::class_method_names(mir, class).contains(&wanted.name))
        .then_some(Code::Method)
}

/// Whether a property declared at `ty` holds a function when it is there.
fn is_callable(mir: &Mir, ty: TypeId) -> bool {
    let present = match mir.types.get(ty) {
        Some(Type::Optional(inner, _)) => *inner,
        _ => ty,
    };
    matches!(mir.types.get(present), Some(Type::Function(_)))
}

/// Whether every value of `ty` is a primitive or absent.
fn is_primitive(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Optional(inner, _)) => is_primitive(mir, *inner),
        Some(Type::Union(arms)) => arms.iter().all(|arm| is_primitive(mir, *arm)),
        Some(Type::Bool | Type::Int | Type::Float | Type::FixedInt(_) | Type::String) => true,
        _ => false,
    }
}

/// Whether some property of `instance` is answered by a getter.
pub(super) fn has_getter(instance: &ViewInstance) -> bool {
    instance
        .fields
        .iter()
        .any(|field| field.code.is_some_and(Code::is_getter))
}

/// Whether an instance of the subclass `cell` can answer `wanted`, for which its base
/// has no field: by code of its own, by a field only the subclass declares, or not
/// at all. Its cell has its own accessors, so these need not be what the base's
/// instances answer by.
pub(super) fn answers_beside_base(
    mir: &Mir,
    (cell, target): (Symbol, Symbol),
    wanted: &MirField,
    held: Option<TypeId>,
) -> bool {
    match held {
        Some(stored) => super::field_access(mir, stored, wanted.ty).is_some(),
        None if answers_by_code(mir, cell, wanted.name) => {
            answering(mir, cell, target, wanted).is_some()
        }
        None => super::may_lack(mir, cell, wanted),
    }
}

/// The names of the properties the program assigns or deletes, `None` when it may
/// write one it computes the name of.
///
/// A write counts for every property of its name, whatever it is written through.
pub(super) struct Assigned<'mir> {
    /// By symbol.
    symbols: HashSet<Symbol>,
    /// By the text of the key.
    texts: HashSet<&'mir str>,
}

impl<'mir> Assigned<'mir> {
    /// Those of `mir`.
    pub(super) fn of(mir: &'mir Mir) -> Self {
        let mut found = Self {
            symbols: HashSet::new(),
            texts: HashSet::new(),
        };
        for (_, key) in property_writes(mir) {
            match key {
                PropertyKey::Field(name) => {
                    found.symbols.insert(name);
                }
                PropertyKey::Named(text) => {
                    found.texts.insert(text);
                }
                // A record is written so only through its erased form, which is
                // the instance's own.
                PropertyKey::Computed => {}
            }
        }
        found
    }

    /// Whether `instance` answers one of them by a method.
    pub(super) fn replaces_method(&self, mir: &Mir, instance: &ViewInstance) -> bool {
        instance
            .fields
            .iter()
            .filter(|field| field.code == Some(Code::Method))
            .any(|field| {
                let text = mir
                    .names
                    .get(field.name)
                    .or_else(|| mir.symbols.get(field.name));
                self.symbols.contains(&field.name)
                    || text.is_some_and(|name| self.texts.contains(name))
            })
    }
}

/// The type a property answered by `code` has in the class `source`, or what the
/// method answers: what a view may see as another record.
pub(super) fn answered_type(
    mir: &Mir,
    source: Symbol,
    field: &super::ViewedField,
) -> Option<TypeId> {
    if field.code == Some(Code::Accessor) {
        let shape = super::is_viewable_shape(mir, source)?;
        return crate::classes::effective_interface_fields(mir, shape)
            .into_iter()
            .find(|own| own.name == field.name)
            .map(|own| own.ty);
    }
    let id = instance_getter(mir, source, field.name)?.getter?;
    let getter = mir.functions.get(usize::try_from(id.0).ok()?)?;
    (field.code == Some(Code::Getter)).then_some(getter.return_ty)
}

/// An emitter for the text of an item no function of the program holds.
pub(super) fn generated_item<'program>(
    mir: &'program Mir,
    context: &'program EmitContext,
) -> Result<FunctionEmitter<'program>, EmitError> {
    let host = mir
        .functions
        .first()
        .ok_or_else(|| EmitError::new("a program with a view has no function"))?;
    FunctionEmitter::for_generated_item(mir, context, host, HashSet::new())
}

/// One property of a view's target and the class whose instances answer it by code.
pub(super) struct Property<'text> {
    /// The class.
    pub(super) class: Symbol,
    /// The view's target.
    pub(super) target: Symbol,
    /// The property.
    pub(super) field: &'text MirField,
    /// How it is answered.
    pub(super) code: Code,
    /// The names of the trait's methods for it.
    pub(super) accessors: &'text AccessorNames,
    /// The type they answer.
    pub(super) answered: &'text str,
}

impl Property<'_> {
    /// The throw of an assignment to the property, which has no setter.
    fn refused_text(&self, mir: &Mir, context: &EmitContext) -> String {
        context.note_emitted_need(crate::runtime_demand::Need::AbsentRead);
        let name = mir.symbols.source(self.field.name).unwrap_or("property");
        let owner = match self.code {
            Code::Accessor => "Object",
            Code::Getter | Code::Method => crate::class_proto::class_source_name(mir, self.class),
        };
        format!(
            "smelt_throw_absent({:?})",
            format!("Cannot set property {name} of #<{owner}> which has only a getter")
        )
    }

    /// The accessors, in the `impl` for the class's cell.
    ///
    /// A value obtained through the mutable one and changed in place goes to the
    /// setter when there is one, and else stays what the getter answered.
    pub(super) fn methods(
        &self,
        mir: &Mir,
        context: &EmitContext,
        leaves: bool,
    ) -> Result<Vec<String>, EmitError> {
        let item = generated_item(mir, context)?;
        let class = context.names().type_name(self.class)?.as_str();
        // What the object holds is read of its cell, which the handle does not show.
        let holds = self.code == Code::Accessor;
        let own = |value: &str| {
            if holds {
                format!("let smelt_struct_value = {value};")
            } else {
                format!("let smelt_struct_value = {class}({value});")
            }
        };
        let read = if holds {
            item.held_accessor_expr(self.class, self.field)?
        } else {
            item.instance_member_expr(self.class, self.target, self.field)?
        };
        let keyed = crate::presence_storage::is_presence_field(mir, self.target, self.field.name);
        let present = if keyed {
            format!(
                "{}::Present({read})",
                crate::presence_storage::PRESENCE_TYPE
            )
        } else {
            read
        };
        let given = if keyed {
            "let smelt_value = smelt_value.into_value(); "
        } else {
            ""
        };
        let AccessorNames {
            get, get_mut, set, ..
        } = self.accessors;
        let answered = self.answered;
        let assigned = if holds {
            let assign = item.held_accessor_assignment(self.class, self.field)?;
            Some(if is_primitive(mir, self.field.ty) {
                format!("if !{assign} {{ {} }}", self.refused_text(mir, context))
            } else {
                format!("let _ = {assign};")
            })
        } else {
            item.instance_assignment(self.class, self.field)?
        };
        let kept = assigned.as_deref().unwrap_or("drop(smelt_value);");
        let mut methods = Vec::from([
            format!(
                "fn {get}(self: ::std::rc::Rc<Self>) -> SmeltFieldRead<'static, {answered}> {{ {} SmeltFieldRead::Owned({present}) }}",
                own("self")
            ),
            format!(
                "fn {get_mut}(self: ::std::rc::Rc<Self>{}) -> SmeltFieldWrite<'static, {answered}> {{ {} let smelt_current = {present}; SmeltFieldWrite::converted(smelt_current, move |smelt_value| {{ {given}{kept} }}) }}",
                super::cell_param(leaves),
                own("self")
            ),
        ]);
        if let Some(call) = &self.accessors.call {
            methods.extend(item.instance_call_text(
                (self.class, class),
                self.target,
                self.field,
                call,
            )?);
        }
        if self.accessors.assigned {
            let body = match (&assigned, self.code) {
                (Some(run), _) => run.clone(),
                // MIR stores a record back after a write through it, so only an
                // assignment of a value nothing is written through is the
                // program's own.
                (None, Code::Getter | Code::Accessor) if !is_primitive(mir, self.field.ty) => {
                    "drop((smelt_struct_value, smelt_value));".to_owned()
                }
                (None, Code::Getter | Code::Accessor) => {
                    format!(
                        "drop((smelt_struct_value, smelt_value)); {}",
                        self.refused_text(mir, context)
                    )
                }
                (None, Code::Method) => {
                    format!(
                        "drop(smelt_struct_value); {}",
                        super::unwritten_text(mir, self.field.name)
                    )
                }
            };
            let value = scoped_type_text(mir, context, self.field.ty, &HashSet::new())?;
            methods.push(format!(
                "fn {set}(self: ::std::rc::Rc<Self>, smelt_value: {value}) {{ {} {body} }}",
                own("self")
            ));
        }
        if leaves {
            // Only a `delete` comes here, and the instance has no such property of
            // its own: its class goes on answering.
            methods.push(format!(
                "{} {{ drop((smelt_cell, smelt_value)); }}",
                crate::stray_storage::store_signature(get_mut)
            ));
        }
        Ok(methods)
    }
}
