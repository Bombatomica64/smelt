//! The erased form of a per-evaluation class's statics frame, and the frame
//! identity its instances carry.
//!
//! A class declared inside a function whose static initializers read the
//! function's locals keeps its statics in one *frame* per evaluation of its
//! declaration (`smelt_hir::Class::statics_of`): a reference class whose fields
//! are the static fields and whose methods are the static methods. The frame
//! IS that evaluation's class value. Typed, it is the frame handle; erased, it
//! must be the class value JavaScript code sees, so its erased object carries
//! the class-value markers on top of its fields and methods:
//!
//! - `name` and `__smelt_class_value` (the owner class's source name), so the
//!   runtime treats it as a class (`instanceof`, `typeof`, `.name`);
//! - `__smelt_call`, the constructor: it builds an owner instance of THIS
//!   evaluation, passing the frame as the constructor's hidden leading
//!   argument;
//! - `__smelt_class_fields` / `__smelt_class_methods`, so `Object.keys` and
//!   friends enumerate the static fields (not the methods or `name`), read
//!   live from the frame;
//! - `__smelt_class_frame`, the frame's identity.
//!
//! An erased owner INSTANCE carries `__smelt_class_frame` too (the identity
//! of the frame it was constructed by), and `smelt_instance_of_value` requires
//! the two to match: an instance of one evaluation is not an instance of
//! another evaluation's class, though both are the same Rust struct. It also
//! carries that class value, as what `x.constructor` answers.

use std::collections::HashSet;

use smelt_hir::{Symbol, Type};
use smelt_mir::{Mir, MirClass};
use smelt_stdlib::runtime_symbols::markers::{
    SMELT_CLASS_FIELDS, SMELT_CLASS_FRAME, SMELT_CLASS_METHODS, SMELT_METHOD,
};

use crate::class_identity::class_tag;
use crate::rust::RustExpr;

use super::taken_arguments::{self, REMAINING};
use super::{EmitContext, EmitError, FunctionEmitter, Need};

impl FunctionEmitter<'_> {
    /// The class-value markers an erased object of class `class` carries when
    /// `class` is a statics frame, spelled against the handle
    /// `smelt_struct_value`; nothing otherwise. An owner's instances list
    /// theirs with their prototype members ([`owner_frame_entries`]).
    pub(super) fn statics_frame_markers(&self, class: Symbol) -> Result<String, EmitError> {
        crate::classes::find_class(self.mir, class)
            .and_then(|found| found.statics_of)
            .map_or_else(
                || Ok(String::new()),
                |owner| self.statics_frame_class_value_markers(class, owner),
            )
    }

    /// The statements of a frame's own `into_smelt_unknown`: the class value,
    /// as the coercion seam renders it. A frame held in a container or a field
    /// erases through its trait, and is the same class there.
    pub(crate) fn frame_erasure_text(
        mir: &Mir,
        context: &EmitContext,
        frame: Symbol,
    ) -> Result<String, EmitError> {
        let host = mir
            .functions
            .first()
            .ok_or_else(|| EmitError::new("a class value in a program without functions"))?;
        let frame_ty = crate::classes::class_self_type(mir, frame)
            .ok_or_else(|| EmitError::new("statics frame class has no type"))?;
        let emitter = FunctionEmitter::new(mir, context, host)?;
        Ok(emitter
            .erase_rendered(&RustExpr::path("self"), frame_ty)?
            .into_string())
    }

    /// `value` (of type `ty`) erased through the coercion seam, for an
    /// erased adapter built outside the emitter (`class_proto`).
    pub(crate) fn erased_value_text(
        &self,
        value: &RustExpr,
        ty: smelt_hir::TypeId,
    ) -> Result<RustExpr, EmitError> {
        self.erase_rendered(value, ty)
    }

    /// The erased `value` at the type `ty`, through the same seam.
    pub(crate) fn typed_value_text(
        &self,
        value: &RustExpr,
        ty: smelt_hir::TypeId,
    ) -> Result<RustExpr, EmitError> {
        self.extract_rendered(value, ty, &self.render_scope())
    }

    /// `value` of type `from` at the type `to`, through the same seam.
    pub(crate) fn converted_value_text(
        &self,
        value: &RustExpr,
        from: smelt_hir::TypeId,
        to: smelt_hir::TypeId,
    ) -> Result<RustExpr, EmitError> {
        self.rendered_at_type(value, from, to, &self.render_scope())
    }

    /// The record bound to `smelt_struct_value`, of type `from`, as an `Option` of the
    /// type `to`: the same object, where it is one.
    pub(crate) fn same_record_text(
        &self,
        from: smelt_hir::TypeId,
        to: smelt_hir::TypeId,
    ) -> Result<String, EmitError> {
        if let Some(downcast) = self.downcast(from, to) {
            return self.write_downcast(&downcast, to);
        }
        self.viewed_records(from, to).map_or_else(
            || Ok("None".to_owned()),
            |viewed| self.write_viewed_record(&viewed, to),
        )
    }

    /// The erased promise of a future whose payload has type `item_ty`: what an
    /// `async` method's `SmeltFuture` crosses an erased boundary as.
    pub(crate) fn erased_future_text(
        &self,
        future: &RustExpr,
        item_ty: smelt_hir::TypeId,
    ) -> Result<RustExpr, EmitError> {
        self.promise_future_unknown_expr(future, item_ty)
    }

    /// Whether `class` is a statics frame, whose erased form is a class value
    /// rather than an instance (it carries no `__smelt_class` marker).
    pub(super) fn is_statics_frame_class(&self, class: Symbol) -> bool {
        crate::classes::find_class(self.mir, class).is_some_and(|found| found.statics_of.is_some())
    }

    /// The tags of `owner` and of every per-evaluation class whose
    /// frame descends from `frame`: what the class value of `frame` covers
    /// for `instanceof` (an instance of a subclass is an instance of its
    /// base), comma-joined as `smelt_class_value` takes them.
    fn statics_frame_covered(&self, frame: Symbol, owner: Symbol) -> String {
        let mut covered = vec![class_tag(self.mir, owner)];
        for candidate in &self.mir.classes {
            let Some(candidate_owner) = candidate.statics_of else {
                continue;
            };
            let mut base = candidate.base;
            while let Some(name) = base {
                if name == frame {
                    covered.push(class_tag(self.mir, candidate_owner));
                    break;
                }
                base = crate::classes::find_class(self.mir, name).and_then(|found| found.base);
            }
        }
        covered.join(",")
    }

    /// The class-value markers of frame class `frame` (statics of `owner`).
    fn statics_frame_class_value_markers(
        &self,
        frame: Symbol,
        owner: Symbol,
    ) -> Result<String, EmitError> {
        let carrier = self.carrier()?;
        // An anonymous class expression (`return class { .. }`) has the empty
        // name in JavaScript; its symbol is minted. A minted symbol of a class
        // the source names has that name recorded.
        let anonymous = self.mir.names.get(owner) == self.mir.symbols.get(owner)
            && self.mir.symbols.origin(owner) == smelt_hir::SymbolOrigin::Synthesized;
        let display_name = if anonymous {
            String::new()
        } else {
            self.symbol_source_name(owner)?.to_owned()
        };
        let frame_class = crate::classes::find_class(self.mir, frame)
            .ok_or_else(|| EmitError::new("statics frame class is missing"))?;
        let covered = self.statics_frame_covered(frame, owner);
        let mut markers = String::new();
        let mut fields = frame_class
            .fields
            .iter()
            .filter(|field| field.visibility.is_own_property())
            .map(|field| {
                let key = self.symbol_source_name(field.name)?;
                Ok(format!("SmeltUnknown::Array(vec![SmeltUnknown::String({key:?}.into()), SmeltUnknown::Bool(true)].into())"))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        // An inherited static is an own property of the subclass only once
        // the subclass has written it (`decls::evaluation_statics`); until
        // then `for...in` reaches it through the prototype chain.
        for slot in crate::classes::inherited_static_slots(self.mir, frame_class) {
            let key = self.symbol_source_name(slot.name)?;
            let own = crate::record_cell::read_place(
                self.mir,
                self.context,
                frame_class.name,
                "smelt_struct_value.0",
                slot.own,
            );
            fields.push(format!("SmeltUnknown::Array(vec![SmeltUnknown::String({key:?}.into()), SmeltUnknown::Bool({own})].into())"));
        }
        let field_list = fields.join(", ");
        let methods = frame_class
            .methods
            .iter()
            .filter_map(|id| self.function_by_id(*id))
            .filter_map(|function| {
                if let smelt_mir::HirOrigin::ClassMethod { method, .. } = function.origin {
                    Some(method)
                } else {
                    None
                }
            })
            // The frame's synthesized members (inherited-static accessors,
            // chain-level and constructor hooks) are not source statics.
            .filter(|method| {
                self.mir.symbols.origin(*method) != smelt_hir::SymbolOrigin::Synthesized
            })
            .map(|method| {
                let key = self.symbol_source_name(method)?;
                Ok(format!("SmeltUnknown::String({key:?}.into())"))
            })
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        markers.push_str(&self.carrier_format(carrier, format_args!(
            "smelt_object_entries.push((\"name\".to_owned(), SmeltUnknown::String({display_name:?}.into()))); \
             smelt_object_entries.push((\"__smelt_class_value\".to_owned(), SmeltUnknown::String({covered:?}.into()))); \
             smelt_object_entries.push((\"{SMELT_CLASS_FIELDS}\".to_owned(), SmeltUnknown::Array(::std::vec::Vec::<SmeltUnknown>::from([{field_list}]).into()))); \
             smelt_object_entries.push((\"{SMELT_CLASS_METHODS}\".to_owned(), SmeltUnknown::Array(::std::vec::Vec::<SmeltUnknown>::from([{methods}]).into()))); \
             smelt_object_entries.push((\"{SMELT_METHOD}:{SMELT_CLASS_FRAME}\".to_owned(), SmeltUnknown::Number(smelt_reference_object_identity(&smelt_struct_value.0) as f64))); "
        )));
        markers.push_str(&self.statics_frame_hooks(frame_class)?);
        if let Some(constructor) = self.statics_frame_constructor(frame, owner)? {
            markers.push_str(&format!(
                "smelt_object_entries.push((\"__smelt_call\".to_owned(), {constructor})); ",
                constructor = constructor.delimited()
            ));
        } else {
            // The function above answers `length`; a class without one (an
            // abstract class) states it.
            let length = crate::classes::find_class(self.mir, owner)
                .and_then(|class| self.function_by_id(class.constructor?))
                .map_or(0, crate::class_proto::method_length);
            markers.push_str(&self.carrier_format(carrier, format_args!(
                "smelt_object_entries.push((\"{SMELT_METHOD}:length\".to_owned(), SmeltUnknown::Number({length}.0))); "
            )));
        }
        Ok(markers)
    }

    /// The live static-field hooks of the class value of frame `frame_class`
    /// (the handle `smelt_struct_value`): `__smelt_static_get` reads a field
    /// from the frame, `__smelt_static_set` writes one into it, so a read
    /// through the erased class value sees every write, through it or
    /// through the typed frame, as the module-global hooks do for a class
    /// evaluated once (`FunctionEmitter::class_value_static_hooks`).
    fn statics_frame_hooks(&self, frame_class: &MirClass) -> Result<String, EmitError> {
        let carrier = self.carrier()?;
        let mut get_arms = String::new();
        let mut set_arms = String::new();
        for field in frame_class
            .fields
            .iter()
            .filter(|field| field.visibility.is_own_property())
        {
            let key = self.symbol_source_name(field.name)?.to_owned();
            let place = crate::record_cell::read_place(
                self.mir,
                self.context,
                frame_class.name,
                "smelt_frame.0",
                field.name,
            );
            let read = self.erase_rendered(&RustExpr::chain(place).cloned_value(), field.ty)?;
            get_arms.push_str(&format!("{key:?} => {}, ", read.delimited()));
            let value = self.extract_rendered(
                &RustExpr::path("smelt_static_value"),
                field.ty,
                &self.render_scope(),
            )?;
            set_arms.push_str(&format!(
                "{key:?} => {{ let smelt_stored = {}; {} true }}, ",
                value.delimited(),
                crate::record_cell::store(
                    self.mir,
                    self.context,
                    frame_class.name,
                    "smelt_frame.0",
                    (field.name, "smelt_stored"),
                )
            ));
        }
        for descriptor in self.static_accessors(frame_class) {
            let key = self.symbol_source_name(descriptor.name)?.to_owned();
            if let Some(get_name) = self.accessor_method(descriptor.getter)? {
                let read = self.erase_rendered(
                    &RustExpr::chain(format!("smelt_frame.{get_name}()")),
                    descriptor.read_ty,
                )?;
                get_arms.push_str(&format!("{key:?} => {}, ", read.delimited()));
            }
            let Some(set_name) = self.accessor_method(descriptor.setter)? else {
                continue;
            };
            let write_ty = descriptor.write_ty.unwrap_or(descriptor.read_ty);
            let value = self.extract_rendered(
                &RustExpr::path("smelt_static_value"),
                write_ty,
                &self.render_scope(),
            )?;
            set_arms.push_str(&format!(
                "{key:?} => {{ let smelt_stored = {}; smelt_frame.{set_name}(smelt_stored); true }}, ",
                value.delimited()
            ));
        }
        if get_arms.is_empty() && set_arms.is_empty() {
            return Ok(String::new());
        }
        let key_text = "let smelt_static_key = match smelt_args.first() { Some(SmeltUnknown::String(smelt_key)) => smelt_key.to_string(), _ => return Ok(SmeltUnknown::Undefined) };";
        Ok(self.carrier_format(carrier, format_args!(
            "smelt_object_entries.push((\"__smelt_method:{get_hook}\".to_owned(), {{ let smelt_frame = smelt_struct_value.clone(); SmeltUnknown::Function(::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {{ {key_text} Ok(match smelt_static_key.as_str() {{ {get_arms}_ => SmeltUnknown::Undefined }}) }})) }})); \
             smelt_object_entries.push((\"__smelt_method:{set_hook}\".to_owned(), {{ let smelt_frame = smelt_struct_value.clone(); SmeltUnknown::Function(::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {{ {key_text} let smelt_static_value = smelt_args.into_iter().nth(1).unwrap_or(SmeltUnknown::Undefined); let _ = &smelt_static_value; Ok(SmeltUnknown::Bool(match smelt_static_key.as_str() {{ {set_arms}_ => false }})) }})) }})); ",
            get_hook = smelt_stdlib::runtime_symbols::markers::SMELT_STATIC_GET,
            set_hook = smelt_stdlib::runtime_symbols::markers::SMELT_STATIC_SET,
        )))
    }

    /// The statics of the frame `frame_class` that a getter or a setter answers: its
    /// own, those it inherits as a value (`crate::classes::inherited_static_slots`),
    /// and those of the frames it extends that it does not have itself.
    fn static_accessors(&self, frame_class: &MirClass) -> Vec<&smelt_mir::MirDescriptor> {
        let mut known = HashSet::new();
        let mut accessors = Vec::new();
        let mut next = crate::classes::find_class(self.mir, frame_class.name);
        while let Some(class) = next {
            accessors.extend(
                (class.descriptors.iter()).filter(|descriptor| !known.contains(&descriptor.name)),
            );
            known.extend(class.descriptors.iter().map(|descriptor| descriptor.name));
            known.extend(class.fields.iter().map(|field| field.name));
            next = (class.base).and_then(|base| crate::classes::find_class(self.mir, base));
        }
        accessors
    }

    /// The Rust name of the method an accessor half is.
    fn accessor_method(
        &self,
        half: Option<smelt_mir::FuncId>,
    ) -> Result<Option<String>, EmitError> {
        match half
            .and_then(|id| self.function_by_id(id))
            .map(|function| function.origin)
        {
            Some(smelt_mir::HirOrigin::ClassMethod { method, .. }) => {
                self.method_rust_name(method).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// The erased constructor of per-evaluation class `owner` for the frame
    /// `smelt_struct_value`: each argument rebuilt from the erased carrier,
    /// the frame passed as the hidden leading argument, and the instance
    /// erased back out as a class instance (with its methods and its frame's
    /// identity). `None` when an argument cannot be rebuilt, or the class is
    /// abstract (no `new` can be spelled for it).
    ///
    /// A generic owner is constructed at `SmeltUnknown` for each of its type
    /// parameters. This is a genuine dynamic boundary, not an erasure of known
    /// shape: `new K(v)` through an erased class value has no static type
    /// arguments at all (the class value, the arguments and the result are
    /// all erased), so the instantiation an erased caller can name is the
    /// carrier itself. A typed `new` through the frame keeps its real
    /// instantiation (`decls::evaluation_statics::new_through_statics_frame`).
    pub(super) fn statics_frame_constructor(
        &self,
        frame: Symbol,
        owner: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(class) = crate::classes::find_class(self.mir, owner) else {
            return Ok(None);
        };
        if class.is_abstract {
            return Ok(None);
        }
        let Some(function) = class.constructor.and_then(|id| self.function_by_id(id)) else {
            return Ok(None);
        };
        let erased_args = if class.type_params.is_empty() {
            None
        } else {
            let unknown = self.mir.types.intern_late(Type::Unknown);
            Some(
                class
                    .type_params
                    .iter()
                    .map(|param| (param.name, unknown))
                    .collect::<std::collections::HashMap<_, _>>(),
            )
        };
        let constructed_ty = match &erased_args {
            None => crate::classes::class_self_type(self.mir, owner),
            Some(substitutions) => Some(
                self.mir.types.intern_late(Type::Class {
                    name: owner,
                    args: class
                        .type_params
                        .iter()
                        .map(|param| substitutions[&param.name])
                        .collect(),
                }),
            ),
        };
        let Some(self_ty) = constructed_ty else {
            return Ok(None);
        };
        if function.is_async {
            return Ok(None);
        }
        let mut args = vec!["smelt_frame.clone()".to_owned()];
        let mut taken = 0;
        for (index, param) in function.params.iter().skip(1).enumerate() {
            let Some(local) = function
                .locals
                .get(usize::try_from(param.0).unwrap_or(usize::MAX))
            else {
                return Ok(None);
            };
            let param_ty = match &erased_args {
                Some(substitutions) => self.substitute_type_params_late(local.ty, substitutions),
                None => local.ty,
            };
            if !super::record_coercion::field_recovers_from_unknown(
                self.mir,
                self.context,
                param_ty,
            ) {
                return Ok(None);
            }
            // `index` leaves out the hidden frame, `rest` counts it.
            let argument = if function.rest.and_then(|rest| rest.checked_sub(1)) == Some(index) {
                RustExpr::chain(format!(
                    "SmeltUnknown::Array({REMAINING}.collect::<Vec<_>>().into())"
                ))
                .owned()
            } else {
                taken = index.saturating_add(1);
                taken_arguments::given_or_undefined(index)
            };
            args.push(
                super::record_coercion::record_field_from_unknown_expr(
                    self.mir, &argument, param_ty,
                )?
                .into_string(),
            );
        }
        let rust_class = crate::class_proto::static_receiver_path(self.mir, self.context, owner)?;
        let try_operator = if function.can_throw { "?" } else { "" };
        let built = self.erase_rendered(&RustExpr::path("smelt_built"), self_ty)?;
        // A function of a constructor type made from the class value is that class too.
        let joined = if self.context.demand().has(Need::ClassValue) {
            format!(
                "smelt_join_function_identity(&smelt_method, &{}); ",
                self.made_class_identity(frame, "smelt_struct_value")?
            )
        } else {
            String::new()
        };
        Ok(Some(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let smelt_frame = smelt_struct_value.clone(); let smelt_method: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> = ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {{ let _ = &smelt_args; {taken}let smelt_built = {rust_class}::new({args}){try_operator}; Ok({built}) }}); {register}(&smelt_method, {length}.0); {joined}SmeltUnknown::Function(smelt_method) }}",
            register = smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE,
            length = crate::class_proto::method_length(function),
            taken = taken_arguments::take(taken),
            args = args.join(", "),
            built = built.delimited()
        )))))
    }

    /// The identity of every function that is the class whose statics the value `held` of
    /// the frame class `frame` holds.
    pub(super) fn made_class_identity(
        &self,
        frame: Symbol,
        held: &str,
    ) -> Result<String, EmitError> {
        let path = crate::class_proto::static_receiver_path(self.mir, self.context, frame)?;
        Ok(format!(
            "smelt_made_class_identity(&{held}.0, |smelt_cell| {path}(smelt_cell).into_smelt_unknown())"
        ))
    }
}

/// The entries an erased instance of `class` carries for the statics frames it
/// was constructed by, as `(key, value)` texts read off `self`: the identity of
/// each, which `instanceof` compares, and the class value of its own, which
/// `constructor` answers. Empty for a class evaluated once, and for a frame: it is
/// a class itself, whose identity is its own though it holds its base's frame.
pub(crate) fn owner_frame_entries(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Vec<(String, String)> {
    if class.statics_of.is_some() {
        return Vec::new();
    }
    let base = if context.is_reference_class(class.name) {
        "self.0.borrow()"
    } else {
        "self"
    };
    // Its own frame and, flattened in from each per-evaluation base, that
    // base's frame.
    let frames = crate::classes::effective_class_fields(mir, class)
        .iter()
        .filter_map(|field| {
            let Some(Type::Class { name, .. }) = mir.types.get(field.ty) else {
                return None;
            };
            let owner = crate::classes::find_class(mir, *name)?.statics_of?;
            let place = format!("{base}.{}", context.names().field_text(mir, field.name));
            Some((owner, place))
        })
        .collect::<Vec<_>>();
    let identities = frames
        .iter()
        .map(|(_, place)| {
            format!("SmeltUnknown::Number(smelt_reference_object_identity(&{place}.0) as f64)")
        })
        .collect::<Vec<_>>();
    // One frame (a class with no per-evaluation base) is its identity; a
    // subclass instance is an instance of every class in its chain, so it
    // carries the frame of each level (`smelt_instance_of_value`).
    let identity = match identities.as_slice() {
        [] => return Vec::new(),
        [only] => only.clone(),
        chain => format!(
            "SmeltUnknown::Array(::std::vec::Vec::<SmeltUnknown>::from([{}]).into())",
            chain.join(", ")
        ),
    };
    let mut entries = vec![(format!("{SMELT_METHOD}:{SMELT_CLASS_FRAME}"), identity)];
    if let Some((_, own)) = frames.iter().find(|(owner, _)| *owner == class.name) {
        entries.push((
            crate::class_proto::CONSTRUCTOR_KEY.to_owned(),
            format!("{own}.clone().into_smelt_unknown()"),
        ));
    }
    entries
}
