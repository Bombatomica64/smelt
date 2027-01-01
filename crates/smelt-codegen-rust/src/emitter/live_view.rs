//! Live records: a reference record whose map-shaped views read and write it.
//!
//! # The defect this closes
//!
//! A record that crosses into a slot of another type — `any`, `unknown`, an
//! erased type parameter, `Record<string, V>` — was handed over as a snapshot
//! of its fields. JavaScript hands over the object. With
//! `const a: Point = { x: 1, label: "a" }`:
//!
//! ```text
//! function bump(p: any) { p.x = 200 }      bump(a); a.x            // 200, was 1
//! function keep(p: unknown) { held = p }   a.x = 5; (held as any).x // 5, was 1
//! function tag(p: any) { p.extra = true }  tag(a); Object.keys(a)   // x,label,extra
//! ```
//!
//! # The rule
//!
//! A *live record* is an object shape (an `interface` or an object type
//! literal) emitted as a reference record. It gets an
//! `impl SmeltLiveObject` ([`FunctionEmitter::live_object_impl_text`]), and
//! every erasure of it is `SmeltObject::smelt_live_view`: an erased object
//! whose store is linked to the record's own cell
//! (`smelt-runtime/src/runtime/live_view.rs`). The record keeps its concrete
//! Rust type and stays the single source of truth; typed code reads and writes
//! its fields exactly as before.
//!
//! # Requirements
//!
//! Behavior, for every live record `r` and every erased or map view `v` of it:
//!
//! - a write of a declared property through `v` is read back from `r`, and a
//!   write to `r` is read back through `v`, however long `v` was held;
//! - a write through `v` of a value the property's declared type cannot hold
//!   is read back through every view as written (JavaScript does not check a
//!   write); `r`'s typed field keeps its last typed value, since no typed
//!   read of it is valid TypeScript any more;
//! - `v` narrowed back to the record type is `r` (`===`), and two views of `r`
//!   are `===`;
//! - a property `v` adds that the record type does not declare, a declared
//!   property `v` deletes, and the resulting own-key order are properties of
//!   the object: every later view of `r` enumerates them as JavaScript does.
//!
//! Type preservation: the record's Rust type, its fields' types and every
//! typed access are unchanged. The erased carrier appears only inside the
//! `SmeltLiveObject` impl, which is the typed-to-erased crossing itself.
//!
//! # What is not a live record
//!
//! - A **class** is not a record, but an erased instance of a reference class
//!   is a view of the same kind ([`live_classes`]): its data keys are read and
//!   written on the instance, and the store beside them holds what the fields
//!   do not describe (class marker, prototype members).
//! - A **callable object** (a shape with a call signature) crosses an erased
//!   slot as a function value carrying its properties
//!   (`emitter::callable_object`), not as an object view.
//! - A **generic** record no value of which is also a typed dictionary keeps
//!   the snapshot view in an `unknown` slot, and its typed comparisons. One
//!   that is (passed as `Record<string, T>`, or built from one) is live, as is one
//!   with properties its type does not declare (`crate::json_extras`), and its
//!   impl carries the declaration's type parameters.
//! - A shape with a **getter-backed property** hands its getter and setter out
//!   as the accessor they are (`crate::accessor_prelude`), which the erased object
//!   runs at each read and write.
//! - A **value** record (never written, compared or shared) has no identity to
//!   share and stays a by-value struct; `classify` lifts it when one of its
//!   values reaches a slot that could observe one.

use crate::structural_views::cases;
use smelt_hir::{Absence, Symbol, Type, TypeId};
use smelt_mir::int_bools::operand_ty;
use smelt_mir::{Mir, MirBody, Operand, Place, Rvalue, Statement};

use super::field_entry::FieldEntry;
use super::keyed_record::NamedArms;
use super::{EmitContext, EmitError, FunctionEmitter, helper_reservation};
use crate::runtime_demand::Need;
use crate::rust::{Lending, RustExpr};

/// The live records of a program (see the module docs): every non-generic
/// object shape among `reference_classes`, and every generic one a value of
/// which is also a typed dictionary or owns properties its type does not declare,
/// in a program that carries the erased runtime and JavaScript strings its views
/// are written in.
pub(crate) fn live_records(
    mir: &Mir,
    reference_classes: &std::collections::HashSet<Symbol>,
    demand: &crate::runtime_demand::RuntimeDemand,
) -> std::collections::HashSet<Symbol> {
    if !demand.has(Need::Unknown) || !demand.has(Need::JsString) || mir.functions.is_empty() {
        return std::collections::HashSet::new();
    }
    let mut dictionaries = map_viewed_classes(mir, reference_classes, demand);
    let flows = crate::dict_adoption::record_flows(mir);
    dictionaries.extend(flows.adopters);
    dictionaries.extend(flows.read_as_dictionaries);
    mir.interfaces
        .iter()
        .filter(|interface| {
            (interface.type_params.is_empty()
                || crate::json_extras::keeps_extras(mir, interface.name)
                || dictionaries.contains(&interface.name)
                || crate::classify::class_has_index_store(mir, interface.name))
                && reference_classes.contains(&interface.name)
                && crate::classes::find_class(mir, interface.name).is_none()
                && !crate::classify::is_callable_shape(mir, interface)
        })
        .map(|interface| interface.name)
        .collect()
}

/// The classes whose erased instances are live views of the instance: every
/// reference class of a JavaScript program that erases values.
///
/// A class value ([`smelt_mir::MirClass::statics_of`]) is not one: its statics
/// have their own live view (`emitter::statics_frame`).
pub(crate) fn live_classes(
    mir: &Mir,
    reference_classes: &std::collections::HashSet<Symbol>,
    demand: &crate::runtime_demand::RuntimeDemand,
) -> std::collections::HashSet<Symbol> {
    if !demand.has(Need::Unknown) || !demand.has(Need::JsString) || mir.functions.is_empty() {
        return std::collections::HashSet::new();
    }
    mir.classes
        .iter()
        .filter(|class| class.statics_of.is_none() && reference_classes.contains(&class.name))
        .map(|class| class.name)
        .collect()
}

/// The types of the own properties the program's live objects hold.
pub(crate) fn live_field_types(mir: &Mir, context: &EmitContext) -> Vec<TypeId> {
    let classes = mir
        .classes
        .iter()
        .filter(|class| context.is_live_class(class.name))
        .flat_map(|class| crate::classes::effective_class_fields(mir, class));
    let records = mir
        .interfaces
        .iter()
        .filter(|interface| context.is_live_record(interface.name))
        .flat_map(|interface| crate::classes::effective_interface_fields(mir, interface));
    classes
        .chain(records)
        .filter(|field| field.visibility.is_own_property())
        .map(|field| field.ty)
        .collect()
}

/// Whether a live object holds a typed dictionary, which its erased view shows
/// as the one object it is (`Need::LiveDicts`).
pub(crate) fn holds_live_dicts(mir: &Mir, context: &EmitContext) -> bool {
    live_field_types(mir, context).into_iter().any(|ty| {
        mir.types.get(ty).is_some_and(|held| {
            crate::runtime_demand::type_holds(mir, held, |part| {
                matches!(part, Type::Dict(key, value)
                    if matches!(mir.types.get(*key), Some(Type::String | Type::PropKey))
                        && mir.types.get(*value) != Some(&Type::Unknown))
            })
        })
    })
}

/// The classes and generic shapes some value of which is read as a typed
/// dictionary: passed to a
/// parameter `o: { v?: number }`, an object type written in place whose
/// properties have one type.
///
/// Such a dictionary shows the instance's own properties and nothing of its
/// prototype, so the instance is a live view under it exactly as a live record
/// is, without the prototype members its erasure to `unknown` carries. A class
/// with an accessor is not one: the view reads stored fields.
pub(crate) fn map_viewed_classes(
    mir: &Mir,
    reference_classes: &std::collections::HashSet<Symbol>,
    demand: &crate::runtime_demand::RuntimeDemand,
) -> std::collections::HashSet<Symbol> {
    let mut viewed = std::collections::HashSet::new();
    if !demand.has(Need::Unknown) || !demand.has(Need::JsString) || mir.functions.is_empty() {
        return viewed;
    }
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        let payload = |ty| smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
        let Some(Type::Class { name, .. }) = mir.types.get(payload(source)) else {
            return;
        };
        if crate::classify::is_typed_dictionary(mir, payload(slot))
            && reference_classes.contains(name)
            && crate::classify::is_map_viewable(mir, *name)
        {
            viewed.insert(*name);
        }
    });
    viewed
}

/// Whether some body hands a typed JavaScript dictionary (`Record<string, V>`
/// or a property-key record, `V` not `unknown`) to an erased slot: `unknown`
/// (`any`), an `unknown`-valued dictionary (`Record<PropertyKey, unknown>`),
/// or a type parameter of the callee.
///
/// A type parameter erases when its function cannot lift it into a Rust
/// generic (`generic_lifting::signature_type_params`: a bound with no rendering,
/// as `T extends Record<string, unknown>`), which is decided per function at
/// emission, after this demand. A lifted parameter takes the dictionary itself
/// and never reads the view, so the scan counts every type-parameter slot: the
/// demand may carry the view for a program that does not use it, never the
/// other way round, which would copy the caller's object and lose its writes.
///
/// Such a dictionary erases to a live view of itself (`SmeltLiveDict` in the
/// runtime, `FunctionEmitter::dict_erases_live`), which needs the live-view
/// link on erased stores; a program without such a flow keeps its runtime.
/// A dictionary inside another container handed to such a slot is found too.
/// A flow this scan does not see (`classify::for_each_value_flow_into_parts`
/// reads values straight from locals) erases by copy, as before.
pub(crate) fn program_erases_dicts(mir: &Mir) -> bool {
    let strip = |mut ty: TypeId| {
        while let Some(Type::Optional(inner, _)) = mir.types.get(ty) {
            ty = *inner;
        }
        ty
    };
    let typed_dict = |ty: TypeId| {
        matches!(
            mir.types.get(strip(ty)),
            Some(Type::Dict(key, value))
                if matches!(mir.types.get(*key), Some(Type::String | Type::PropKey))
                    && mir.types.get(*value) != Some(&Type::Unknown)
        )
    };
    // One inside another container is shown by that container's view.
    let holds_typed_dict = |ty: TypeId| {
        let mut held = vec![ty];
        let mut seen = std::collections::HashSet::new();
        while let Some(next) = held.pop() {
            if typed_dict(next) {
                return true;
            }
            if let Some(
                container @ (Type::List(_)
                | Type::Set(_)
                | Type::JsMap(..)
                | Type::Dict(..)
                | Type::Tuple(_)
                | Type::Optional(..)),
            ) = mir.types.get(next)
                && seen.insert(next)
            {
                held.extend(container.children());
            }
        }
        false
    };
    let erased_slot = |ty: TypeId| match mir.types.get(strip(ty)) {
        Some(Type::Unknown | Type::TypeParam { .. }) => true,
        Some(Type::Dict(_, value)) => mir.types.get(*value) == Some(&Type::Unknown),
        _ => false,
    };
    let mut found = false;
    for_each_object_flow(mir, |source, slot| {
        found |= holds_typed_dict(source) && erased_slot(slot);
    });
    found || hands_to_erased_calls(mir, holds_typed_dict)
}

/// Whether the program hands a `Set` to a slot of a type parameter, whose body
/// can erase it: the set's own conversion then says that it is a live view.
pub(crate) fn program_lends_sets(mir: &Mir) -> bool {
    let mut found = false;
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        found |= matches!(mir.types.get(source), Some(Type::Set(_)))
            && matches!(mir.types.get(slot), Some(Type::TypeParam { .. }));
    });
    found
}

/// Whether the program hands a value of a type `wanted` picks to a call of an
/// erased value (`service.merge(records)` with an `any` service), which
/// declares no parameter for the value to flow into.
///
/// A method called through the bound of a type parameter (`job.run(options)`
/// with `J extends Job`) counts too: the parameter may erase, which is decided
/// per function after this scan (see [`program_erases_dicts`]).
pub(crate) fn hands_to_erased_calls(mir: &Mir, wanted: impl Fn(TypeId) -> bool) -> bool {
    let is_erased = |ty: TypeId| mir.types.get(ty) == Some(&Type::Unknown);
    mir.bodies().any(|body| {
        let read = |operand: &Operand| {
            property_holder(mir, body, operand)
                .filter(|holder| is_erased(*holder))
                .or_else(|| operand_ty(mir, body, operand))
        };
        body.blocks
            .iter()
            .flat_map(crate::function_identity::block_operations)
            .any(|operation| {
                let handed = if let Rvalue::ClosureCall { callee, args } = operation
                    && read(callee).is_some_and(is_erased)
                {
                    args
                } else if let Rvalue::BoundMethod { args, .. } = operation {
                    args
                } else {
                    return false;
                };
                handed.iter().filter_map(read).any(&wanted)
            })
    })
}

/// The type of the value whose property or element `operand` reads; what an
/// erased value holds is erased.
fn property_holder(mir: &Mir, body: MirBody<'_>, operand: &Operand) -> Option<TypeId> {
    match operand.place()? {
        Place::Local(_) => None,
        Place::Field { base, .. } | Place::Index { base, .. } => {
            crate::classify::declared_local_type(body.locals, *base)
        }
        Place::Global { base, .. } => mir.global(*base).map(|global| global.ty),
    }
}

/// Whether the program converts an erased value to a typed JavaScript
/// dictionary (`const o: { version: number } = Config`). In a program with
/// class values such a dictionary may be a view of a class
/// (`SmeltClassStatics` in the runtime), which the live-view runtime reads
/// and writes.
pub(crate) fn program_reads_erased_as_dicts(mir: &Mir) -> bool {
    reads_as_typed_dicts(mir, |ty| {
        matches!(ty, Type::Unknown | Type::TypeParam { .. })
    })
}

/// Whether the program converts an erased value or a record of erased values
/// to a typed JavaScript dictionary. Where such a record can store a getter,
/// the dictionary is a live view of it (`SmeltAccessorObject` in the runtime):
/// its type has no place for the getter, and a copy would run it once.
pub(crate) fn program_reads_stored_getters_typed(mir: &Mir) -> bool {
    reads_as_typed_dicts(mir, |ty| {
        matches!(ty, Type::Unknown | Type::TypeParam { .. })
            || matches!(ty, Type::Dict(_, value) if mir.types.get(*value) == Some(&Type::Unknown))
    })
}

/// Whether an untyped object read as a typed dictionary can change afterwards,
/// through either name: the program writes an untyped object, or a dictionary one
/// becomes ([`typed_dictionary_flows`]). In a program that does not, a dictionary of
/// converted entries cannot be told from the object.
pub(crate) fn program_shares_dictionaries(mir: &Mir) -> bool {
    let untyped = |ty: TypeId| is_untyped_object(mir, ty);
    let flows = typed_dictionary_flows(mir);
    let mut shared: std::collections::HashSet<TypeId> = flows
        .iter()
        .filter(|(from, _)| untyped(*from))
        .map(|(_, slot)| *slot)
        .collect();
    if shared.is_empty() {
        return false;
    }
    // Such a dictionary goes on to slots of other dictionary types, and holds others.
    loop {
        let further = flows
            .iter()
            .filter(|(from, _)| shared.contains(from))
            .map(|(_, slot)| *slot)
            .chain(shared.iter().filter_map(|ty| match mir.types.get(*ty) {
                Some(Type::Dict(_, value)) => Some(peeled(mir, *value)),
                _ => None,
            }))
            .filter(|ty| !shared.contains(ty))
            .collect::<Vec<_>>();
        if further.is_empty() {
            break;
        }
        shared.extend(further);
    }
    smelt_mir::stray_properties::property_writes(mir)
        .into_iter()
        .any(|(written, _)| untyped(written) || shared.contains(&written))
}

/// Whether the program can write a value of another type into a typed dictionary, through
/// an untyped name of it: one flows into an untyped slot, and an untyped object is written.
pub(crate) fn program_mixes_entries(mir: &Mir) -> bool {
    let mut lent = false;
    for_each_object_flow(mir, |from, slot| {
        lent |= is_property_dictionary(mir, peeled(mir, from))
            && is_untyped_object(mir, peeled(mir, slot));
    });
    lent && smelt_mir::stray_properties::property_writes(mir)
        .into_iter()
        .any(|(written, _)| is_untyped_object(mir, written))
}

/// Whether the program reads an object of another type as a typed dictionary, which then
/// sees properties the object holds at other types than the dictionary's.
///
/// A cast of a value without a type gives such a dictionary where the value is an object
/// that had a type before (`point as unknown as Record<string, number>`). Of any other
/// object it makes a converted copy, which holds what its type says.
pub(crate) fn program_sees_objects_as_dictionaries(mir: &Mir) -> bool {
    let mut sees = false;
    let mut loses_types = false;
    for_each_object_flow(mir, |from, slot| {
        let held = peeled(mir, from);
        let to = peeled(mir, slot);
        let is_typed = matches!(mir.types.get(held), Some(Type::Class { .. }));
        sees |= is_property_dictionary(mir, to) && (is_typed || is_untyped_object(mir, held));
        loses_types |= is_typed && is_untyped_object(mir, to);
    });
    sees || (loses_types && casts_to_dictionaries(mir))
}

/// Whether the program casts a value without a type to a typed dictionary.
fn casts_to_dictionaries(mir: &Mir) -> bool {
    mir.bodies()
        .flat_map(|body| body.blocks)
        .flat_map(|block| &block.statements)
        .any(|statement| {
            matches!(statement, Statement::Assign { value: Rvalue::UnknownCast { target, .. }, .. }
                if is_property_dictionary(mir, peeled(mir, *target)))
        })
}

/// Whether an object of any type can be seen as `ty`, which says nothing of its values.
fn is_untyped_object(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Unknown | Type::TypeParam { .. }) => true,
        Some(Type::Dict(_, value)) => mir.types.get(*value) == Some(&Type::Unknown),
        _ => false,
    }
}

/// Whether `ty` is a JavaScript dictionary of typed values, with text or property keys.
fn is_property_dictionary(mir: &Mir, ty: TypeId) -> bool {
    matches!(
        mir.types.get(ty),
        Some(Type::Dict(key, value))
            if matches!(mir.types.get(*key), Some(Type::String | Type::PropKey))
                && mir.types.get(*value) != Some(&Type::Unknown)
    )
}

/// `ty` without its absences.
fn peeled(mir: &Mir, ty: TypeId) -> TypeId {
    smelt_hir::type_normalize::peel_optional(&mir.types, ty).0
}

/// The types of the values a promise or a generator of type `ty` hands on.
fn handed_on(ty: &Type) -> impl Iterator<Item = TypeId> {
    let parts = if let Type::Future(item) = ty {
        [Some(*item), None]
    } else if let Type::Generator {
        yield_ty,
        return_ty,
        ..
    } = ty
    {
        [Some(*yield_ty), Some(*return_ty)]
    } else {
        [None, None]
    };
    parts.into_iter().flatten()
}

/// Call `flow(source, slot)` for every value flow of the program
/// ([`crate::classify::for_each_value_flow_into_parts`]), and for those a function
/// makes when it flows into a slot of another type: each call through the slot hands
/// the slot's parameters to the function's, and the function's answer to the slot's.
/// A function in an untyped slot takes and answers untyped values, and a promise or
/// a generator in one hands on untyped values.
fn for_each_object_flow(mir: &Mir, mut flow: impl FnMut(TypeId, TypeId)) {
    let mut flows = Vec::new();
    crate::classify::for_each_value_flow_into_parts(mir, |from, slot| flows.push((from, slot)));
    let mut seen = std::collections::HashSet::new();
    while let Some((from, slot)) = flows.pop() {
        if !seen.insert((from, slot)) {
            continue;
        }
        flow(from, slot);
        let ends = (peeled(mir, from), peeled(mir, slot));
        match (mir.types.get(ends.0), mir.types.get(ends.1)) {
            (Some(Type::Function(given)), Some(Type::Function(wanted))) => {
                flows.extend(
                    wanted
                        .params
                        .iter()
                        .copied()
                        .zip(given.params.iter().copied()),
                );
                flows.push((given.return_ty, wanted.return_ty));
            }
            (Some(Type::Function(given)), Some(Type::Unknown | Type::TypeParam { .. })) => {
                flows.extend(given.params.iter().map(|param| (ends.1, *param)));
                flows.push((given.return_ty, ends.1));
            }
            (Some(Type::Unknown | Type::TypeParam { .. }), Some(Type::Function(wanted))) => {
                flows.extend(wanted.params.iter().map(|param| (*param, ends.0)));
                flows.push((ends.0, wanted.return_ty));
            }
            (Some(given), Some(Type::Unknown | Type::TypeParam { .. })) => {
                flows.extend(handed_on(given).map(|part| (part, ends.1)));
            }
            (Some(Type::Unknown | Type::TypeParam { .. }), Some(wanted)) => {
                flows.extend(handed_on(wanted).map(|part| (ends.0, part)));
            }
            (Some(given), Some(wanted)) => {
                flows.extend(handed_on(given).zip(handed_on(wanted)));
            }
            _ => {}
        }
    }
}

/// Each value flow into a slot of a typed JavaScript dictionary: the type of the value
/// and that of the slot, without their absences.
fn typed_dictionary_flows(mir: &Mir) -> Vec<(TypeId, TypeId)> {
    let mut flows = Vec::new();
    for_each_object_flow(mir, |from, slot| {
        let ends = (peeled(mir, from), peeled(mir, slot));
        if is_property_dictionary(mir, ends.1) {
            flows.push(ends);
        }
    });
    flows
}

/// Whether a value of a type `source` picks flows into a slot of a typed
/// JavaScript dictionary.
fn reads_as_typed_dicts(mir: &Mir, source: impl Fn(&Type) -> bool) -> bool {
    typed_dictionary_flows(mir)
        .into_iter()
        .any(|(from, _)| mir.types.get(from).is_some_and(&source))
}

/// Whether the record named `name` is a live record (see the module docs).
pub(crate) fn is_live_record(_mir: &Mir, context: &EmitContext, name: Symbol) -> bool {
    context.is_live_record(name)
}

/// A predicate over the erased value named `value` that holds exactly when it is of the
/// kind a field of type `ty` stores, or `None` when every erased value is
/// taken (an erased, generic or union field, and the types whose erased form
/// this does not pin down).
///
/// JavaScript does not check a write, so an `any` view can store an object
/// where the record type says `string`. The typed field cannot hold that
/// value, and converting it would store something nobody wrote
/// (`"[object Object]"`): a live record's setter refuses the write instead,
/// and the runtime keeps the value on the object (`SmeltOpenShape::extras`).
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the types not listed have no single runtime tag a write can be checked against: the write is admitted"
)]
fn erased_value_fits(mir: &Mir, value: &str, ty: TypeId) -> Option<String> {
    let tag = |variant: &str| Some(format!("matches!({value}, SmeltUnknown::{variant}(_))"));
    match mir.types.get(ty)? {
        Type::Float | Type::Int => tag("Number"),
        // A number the integer type has: `1.5` is not cut to fit it.
        Type::FixedInt(width) => Some(format!(
            "matches!({value}, SmeltUnknown::Number(smelt_number) if {})",
            crate::structural_views::whole_number_text("smelt_number", *width)
        )),
        Type::String => tag("String"),
        Type::Bool => tag("Bool"),
        Type::BigInt => tag("BigInt"),
        Type::List(_) | Type::Tuple(_) => tag("Array"),
        Type::Dict(_, _) => tag("Object"),
        Type::Function(_) => tag("Function"),
        Type::Class { name, .. } => {
            // A callable object crosses as a function value.
            let callable = mir.interfaces.iter().any(|interface| {
                interface.name == *name && crate::classify::is_callable_shape(mir, interface)
            });
            (!callable).then(|| format!("matches!({value}, SmeltUnknown::Object(_))"))
        }
        Type::Optional(inner, _) => erased_value_fits(mir, value, *inner).map(|fits| {
            format!("(matches!({value}, SmeltUnknown::Null | SmeltUnknown::Undefined) || {fits})")
        }),
        _ => None,
    }
}

/// [`erased_value_fits`] with a type's one absence: `null` is no value of
/// `T | undefined`, and nothing but it is one of `undefined`.
pub(crate) fn erased_value_is(mir: &Mir, value: &str, ty: TypeId) -> Option<String> {
    if let Some(Type::None(absence)) = mir.types.get(ty) {
        let absent = crate::stray_storage::absent_text(*absence);
        return Some(format!("matches!({value}, {absent})"));
    }
    let Some(Type::Optional(inner, absence)) = mir.types.get(ty) else {
        return erased_value_fits(mir, value, ty);
    };
    if matches!(mir.types.get(*inner), Some(Type::None(own)) if own == absence) {
        return erased_value_is(mir, value, *inner);
    }
    erased_value_is(mir, value, *inner).map(|fits| {
        format!(
            "(matches!({value}, {}) || {fits})",
            crate::stray_storage::absent_text(*absence)
        )
    })
}

/// The text of a live object for the properties its index signature describes
/// ([`FunctionEmitter::open_part_text`]).
struct OpenPartText {
    /// What the single-key read does for a name that is not declared.
    read: String,
    /// The last statement of the single-key write.
    write: String,
    /// The last statement of the removal.
    remove: String,
    /// The method that lists them.
    entries: String,
    /// The dictionary that holds them.
    part: String,
}

impl Default for OpenPartText {
    /// The text for a type without a signature.
    fn default() -> Self {
        Self {
            read: String::new(),
            write: "        Err(value)\n".to_owned(),
            remove: "false".to_owned(),
            entries: String::new(),
            part: String::new(),
        }
    }
}

impl FunctionEmitter<'_> {
    /// Whether `source` is a map-viewed class ([`map_viewed_classes`]) and
    /// `target` a typed dictionary, which reads and writes its instance.
    pub(in crate::emitter) fn is_map_viewed(&self, source: TypeId, target: TypeId) -> bool {
        matches!(
            self.mir.types.get(source),
            Some(Type::Class { name, .. }) if self.context.is_map_viewed_class(*name)
        ) && crate::classify::is_typed_dictionary(self.mir, target)
    }

    /// The instance `value` of the map-viewed record `name`, as the object a typed
    /// dictionary reads and writes ([`Self::is_map_viewed`]).
    ///
    /// A record seen as `name` (`crate::structural_views`) is that other record: it
    /// has properties `name` does not declare.
    pub(in crate::emitter) fn map_view_of_instance(
        &self,
        value: &RustExpr,
        name: Symbol,
    ) -> Result<RustExpr, EmitError> {
        if self.context.structural_views().is_target(name)
            || self.context.is_polymorphic_class(name)
        {
            return Ok(RustExpr::chain(format!(
                "IntoSmeltUnknown::into_smelt_unknown({})",
                value.cloned_value().delimited()
            )));
        }
        Ok(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "{{ let smelt_instance = {instance}; SmeltUnknown::Object(SmeltObject::smelt_live_view(smelt_reference_object_identity(&smelt_instance.0), smelt_instance)) }}",
                instance = value.cloned_value().delimited()
            ),
        )))
    }

    /// Whether a value of type `source` is a view under the typed dictionary
    /// `target`: a live record or a map-viewed instance each property of which
    /// is a value of the dictionary's.
    pub(in crate::emitter) fn map_view_fits(&self, source: TypeId, target: TypeId) -> bool {
        let (Some(Type::Class { name, args }), Some(Type::Dict(key, value))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return false;
        };
        let params = crate::structural_views::record_type_params(self.mir, *name);
        let mut own =
            crate::generic_bindings::CalleeTypeParamBindings::unbound(params.iter().copied());
        for (param, arg) in params.iter().zip(args) {
            own.state(*param, *arg);
        }
        self.mir.types.get(*key) == Some(&Type::String)
            && (self.context.is_live_record(*name) || self.context.is_map_viewed_class(*name))
            && self
                .class_or_interface_fields(*name)
                .iter()
                .filter(|field| field.visibility.is_own_property())
                .filter_map(|field| {
                    crate::generic_bindings::substituted_type_id_interning(self.mir, field.ty, &own)
                })
                .all(|held| {
                    crate::generic_bindings::injects(self.mir, self.function.language, held, *value)
                })
    }

    /// Whether a value of type `source` is the same object at `target` because
    /// one of them is a record and the other a dictionary of its properties, or
    /// both are lists of such: the record adopts the dictionary, the dictionary
    /// views the record, and the lists are linked (`crate::list_links`) in a
    /// program that carries the link. Without it, a list converted to the other
    /// type is a copy.
    pub(in crate::emitter) fn is_one_object_at(&self, source: TypeId, target: TypeId) -> bool {
        match (self.mir.types.get(source), self.mir.types.get(target)) {
            (Some(Type::List(from)), Some(Type::List(to))) => {
                self.context.demand().has(Need::RecordListLinks)
                    && crate::list_links::shares_elements(self.mir, *from, *to)
                    && self.is_one_object_at(*from, *to)
            }
            (Some(Type::Class { .. }), Some(Type::Dict(..))) => self.map_view_fits(source, target),
            (Some(Type::Dict(..)), Some(Type::Class { .. })) => {
                self.is_live_record_type(target) && self.map_view_fits(target, source)
            }
            _ => false,
        }
    }

    /// Whether `ty` is a live record type.
    pub(in crate::emitter) fn is_live_record_type(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Class { name, .. }) if is_live_record(self.mir, self.context, *name)
        )
    }

    /// `field in record` for the live record `operand` (of type `ty`), asked
    /// of the object rather than the declaration: a view may have deleted a
    /// declared property (`delete (r as any).label`) or added one the type does
    /// not declare, and JavaScript's `in` sees both. `None` when `ty` is not a
    /// live record, or for an undeclared key an object answers from its
    /// prototype (`toString`, a method), which no view changes.
    pub(in crate::emitter) fn live_record_presence(
        &self,
        operand: &Operand,
        ty: TypeId,
        field: &str,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return Ok(None);
        };
        // A view of a class instance takes away a field the class declares; its
        // methods and accessors stay with the class.
        let instance =
            self.context.is_live_class(*name) && self.context.erased_view_write_through();
        let live = instance || self.is_live_record_type(ty);
        let mut declared = false;
        for own in self
            .class_or_interface_fields(*name)
            .iter()
            .filter(|own| own.visibility.is_own_property())
        {
            declared |= self.symbol_source_name(own.name)? == field;
        }
        // Whether the class has a method of the name is known without the object.
        let inherited = if self.is_live_record_type(ty) {
            smelt_stdlib::is_object_prototype_member(field)
        } else {
            self.type_has_property_statically(ty, field)
        };
        if !declared && inherited {
            return Ok(None);
        }
        let held = if declared {
            None
        } else {
            self.subclass_presence(operand, *name, field)?
        };
        if !live {
            return Ok(held);
        }
        let typed = held.map_or_else(|| declared.to_string(), |test| test.delimited().to_owned());
        let receiver = self.operand_borrow_expr(operand)?;
        Ok(Some(RustExpr::chain(format!(
            "smelt_live_has({}, {field:?}, {typed})",
            self.object_address(&receiver.tight(), ty, *name)
        ))))
    }

    /// `typed && live`: a present optional field is a property of the object
    /// only while no view deleted it (see [`Self::live_record_presence`]).
    pub(in crate::emitter) fn and_live(typed: RustExpr, live: Option<RustExpr>) -> RustExpr {
        match live {
            Some(check) => {
                RustExpr::opaque(format!("{} && {}", typed.delimited(), check.delimited()))
            }
            None => typed,
        }
    }

    /// The source spellings of the stray-capable properties of the record `name`
    /// (`crate::stray_storage`).
    fn stray_keys(&self, name: Symbol) -> Result<Vec<String>, EmitError> {
        self.class_or_interface_fields(name)
            .iter()
            .filter(|field| self.context.strays().stores(name, field.name))
            .map(|field| self.symbol_source_name(field.name).map(str::to_owned))
            .collect()
    }

    /// What the live object of the record `name` answers for its open part: the
    /// typed dictionary of the properties its index signature describes. `None`
    /// for one without a signature.
    fn open_part_text(
        &self,
        target: TypeId,
        (name, rust_name): (Symbol, &str),
    ) -> Result<Option<OpenPartText>, EmitError> {
        let Some(store) = self
            .class_or_interface_fields(name)
            .into_iter()
            .find(|field| self.mir.is_index_store(field))
        else {
            return Ok(None);
        };
        // A generic base may store it at another type than the record reads it.
        let stored = self
            .redeclared_field_storage(target, store.name)
            .unwrap_or(store.ty);
        let (Some(&Type::Dict(_, own_ty)), Some(&Type::Dict(key_ty, value_ty))) =
            (self.mir.types.get(store.ty), self.mir.types.get(stored))
        else {
            return Ok(None);
        };
        let unknown = self.type_id(Type::Unknown)?;
        let scope = self.render_scope();
        let erased =
            self.rendered_at_type(&RustExpr::path("smelt_held"), value_ty, unknown, &scope)?;
        let typed = self.rendered_at_type(&RustExpr::path("value"), unknown, value_ty, &scope)?;
        let guard = erased_value_is(self.mir, "value", own_ty)
            .map_or_default(|fits| format!("if !{fits} {{ return Err(value); }} "));
        // The dictionary is a handle, so a copy of it is the object's own.
        let held = if self.context.structural_views().is_target(name) {
            // The object itself, not a record seen as one: that one has none.
            format!(
                "{}.smelt_any().downcast::<::std::cell::RefCell<{rust_name}Inner{}>>().map_or_else(|_| ::std::default::Default::default(), |smelt_own| smelt_own.borrow().{}.clone())",
                cases::cloned_handle(self.context, name),
                crate::structural_views::own_generics_text(self.mir, self.context, name)?,
                self.context.names().field_text(self.mir, store.name)
            )
        } else {
            RustExpr::chain(self.reference_field_read_place("self", target, store.name)?)
                .cloned_value()
                .into_string()
        };
        let open = format!(
            "let mut smelt_open: {} = {held};",
            self.rendered_type(stored)?.as_str()
        );
        let part = if stored == store.ty {
            RustExpr::opaque(held)
        } else {
            self.stored_field_at_own_type(&RustExpr::atom(held), stored, store.ty)?
        };
        let symbols = self.mir.types.get(key_ty) == Some(&Type::PropKey);
        let (lent, owned, spelled) = if symbols {
            (
                "&SmeltToPropKey::smelt_to_prop_key(&key.to_js_string())",
                "SmeltToPropKey::smelt_to_prop_key(&key.to_js_string())",
                "smelt_key.storage_key()",
            )
        } else {
            ("key.units()", "key.to_js_string()", "smelt_key")
        };
        // The symbols among the properties are the object's, not a view's.
        let owned_symbols = if symbols {
            "    fn smelt_owns_internal_key(&self, key: JsStr<'_>) -> bool { key.eq_str_prefix(\"__smelt_symbol\") }\n"
        } else {
            ""
        };
        Ok(Some(OpenPartText {
            read: format!(
                "{{ {open} let smelt_held = smelt_open.get({lent}); if let Some(smelt_held) = smelt_held {{ smelt_object_entries.push((\"\", {})); }} }}",
                erased.delimited()
            ),
            write: format!(
                "        {{ {guard}let smelt_open_value = {}; {open} smelt_open.insert({owned}, smelt_open_value); Ok(()) }}\n",
                typed.delimited()
            ),
            remove: format!("{open} smelt_open.remove({lent}).is_some()"),
            part: part.into_string(),
            entries: format!(
                "    #[allow(unused_mut)]\n    fn smelt_open_entries(&self) -> Vec<(JsString, SmeltUnknown)> {{ {open} smelt_open.iter().into_iter().map(|(smelt_key, smelt_held)| ({spelled}, {})).collect() }}\n    fn smelt_has_open_part(&self) -> bool {{ true }}\n{owned_symbols}",
                erased.delimited()
            ),
        }))
    }

    /// The Rust type of what the cell of an object of the record `name` holds.
    fn inner_type_text(&self, name: Symbol, rust_name: &str) -> Result<String, EmitError> {
        let generics = crate::structural_views::own_generics_text(self.mir, self.context, name)?;
        Ok(format!("{rust_name}Inner{generics}"))
    }

    /// The method by which the live record `name` (`rust_name` in Rust) takes over the
    /// getters and setters of an erased object it is about to be
    /// (`SmeltObject::smelt_adopt`). Empty for one that stores no accessor.
    fn take_accessors_text(
        &self,
        target: TypeId,
        (name, rust_name): (Symbol, &str),
    ) -> Result<String, EmitError> {
        let mut statements = String::new();
        for field in self.class_or_interface_fields(name) {
            if !field.visibility.is_own_property()
                || !crate::accessor_prelude::is_accessor_field(self.mir, name, field.name)
            {
                continue;
            }
            let conversions = self.accessor_conversions(name, &field, &self.render_scope())?;
            // The cell of the object itself: a view's handle names one of several.
            let cell = if self.is_view_target_type(target) {
                crate::accessor_prelude::own_cell_expr(
                    "self",
                    &self.inner_type_text(name, rust_name)?,
                )
            } else {
                "self.0".to_owned()
            };
            let held = cases::held_text(self.context, name, name, "smelt_cell")?;
            let taken = crate::accessor_prelude::of_adopted_expr(
                &cell,
                &format!("{rust_name}({held})"),
                &conversions,
            );
            let place = format!(
                "::std::cell::RefCell::borrow_mut(&{cell}).{}",
                self.context.names().field_text(self.mir, field.name)
            );
            statements.push_str(&format!(
                " if let Some(smelt_found) = smelt_getter_of(object, {key:?}) {{ let smelt_taken = {taken}; {place} = smelt_taken; }}",
                key = self.symbol_source_name(field.name)?,
                taken = taken.delimited()
            ));
        }
        Ok(if statements.is_empty() {
            statements
        } else {
            format!("    fn smelt_take_accessors(&self, object: &SmeltObject) {{{statements} }}\n")
        })
    }

    /// Render `impl SmeltLiveObject` for the live record `name`, whose Rust
    /// type is `rust_name`.
    ///
    /// Reads reuse the per-field entries of the snapshot view
    /// ([`Self::record_field_entries`]), so a live read and a snapshot
    /// agree on every field, an absent optional included. A write of a value
    /// of the field's kind ([`erased_value_fits`]) converts it to the field's
    /// declared type with the same checked conversion a typed assignment from
    /// an erased value uses. Any other value, and a field whose type has no
    /// such conversion, is handed back: the runtime keeps it on the object,
    /// where every view reads it.
    ///
    /// `self` is an emitter with the record's own type parameters in scope.
    pub(crate) fn live_object_impl_text(
        &self,
        name: Symbol,
        rust_name: &str,
    ) -> Result<String, EmitError> {
        let args = crate::structural_views::record_type_params(self.mir, name)
            .into_iter()
            .map(|param| self.type_id(Type::TypeParam { name: param }))
            .collect::<Result<Vec<_>, _>>()?;
        let target = self.mir.types.intern_late(Type::Class { name, args });
        let unknown_ty = self.type_id(Type::Unknown)?;
        let own_generics =
            crate::structural_views::own_generics_text(self.mir, self.context, name)?;
        let impl_generics =
            crate::structural_views::own_impl_generics_text(self.mir, self.context, name)?;
        let conversion_frame =
            helper_reservation::push_entry(&self.conversions.record_conversion_stack, target);
        self.recovers_type_params.set(true);
        let rendered = self.record_field_entries(target, name);
        self.recovers_type_params.set(false);
        drop(conversion_frame);
        let mut entries = rendered?;
        let class = crate::classes::find_class(self.mir, name);
        // A closure capturing the instance weakly holds it strongly once it is
        // reachable from an erased view (`emitter::weak_receiver`).
        for field in self.class_or_interface_fields(name) {
            if self
                .context
                .weak_receivers()
                .is_weak_field(name, field.name)
            {
                let key = self.symbol_source_name(field.name)?;
                for entry in entries.iter_mut().filter(|entry| entry.key == key) {
                    *entry = entry.clone().kept_as(RustExpr::chain(
                        "smelt_keep_receiver_alive(smelt_kept, self)",
                    ));
                }
            }
        }
        // Own-property methods take their field's place among the own keys.
        if let Some(declared) = class {
            for own in crate::class_proto::own_method_entries(self.mir, self.context, declared)? {
                let at = own
                    .anchor
                    .and_then(|anchor| entries.iter().position(|entry| entry.key == anchor))
                    .unwrap_or(entries.len());
                entries.insert(at, FieldEntry::always(own.key, RustExpr::opaque(own.value)));
            }
        }
        let names = entries
            .iter()
            .map(|entry| format!("{:?}", entry.key))
            .collect::<Vec<_>>()
            .join(", ");
        // A single-key read runs that key's statement into a one-value slot.
        let get_arms = entries
            .iter()
            .map(|entry| format!("if key == {:?} {{ {} }}", entry.key, entry.borrowed()))
            .collect::<Vec<_>>()
            .join(" else ");
        let stray = self.stray_keys(name)?;
        let all = entries
            .iter()
            .map(|entry| {
                let key = &entry.key;
                let listed = entry.borrowed();
                // What the object keeps for such a property is listed beside
                // its fields (`crate::stray_storage`).
                if stray.contains(key) {
                    format!("if smelt_stray_get(self.smelt_live_address(), {key:?}).is_none() {{ {listed} }}")
                } else {
                    listed
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let mut set_arms = String::new();
        let mut remove_arms = String::new();
        let mut arms = NamedArms::default();
        for field in self.class_or_interface_fields(name) {
            if !field.visibility.is_own_property() {
                continue;
            }
            // A field a subclass redeclares is stored at its declaring level's
            // type, and a slot a nested base level stores at that level's
            // declared ABI (`redeclared_field`, `record_slot_abi`).
            let stored_ty = self
                .redeclared_field_storage(target, field.name)
                .unwrap_or(field.ty);
            // Every arm returns, so the value is the field's to take.
            let Ok(typed) = self.rendered_at_type(
                &RustExpr::path("value").given_up(),
                unknown_ty,
                stored_ty,
                &self.render_scope(),
            ) else {
                continue;
            };
            let stored = if class.is_some() && stored_ty == field.ty {
                self.record_slot_abi_adapter(&typed, target, &field)?
                    .unwrap_or(typed)
            } else {
                typed
            };
            // A plain value takes the place of an accessor: the object runs a setter
            // itself. A view's place takes the value, whichever object is behind it.
            let converted = if self.reads_accessor(target, field.name) {
                crate::accessor_prelude::constant_expr(&stored)
            } else {
                stored
            };
            let key = self.symbol_source_name(field.name)?;
            let place = self.reference_field_write_place("self", target, field.name)?;
            // A field that can be empty loses the property itself: the typed code that
            // reads it asks nothing else.
            let is_stray = stray.iter().any(|own| own == key);
            if crate::presence_storage::is_presence_field(self.mir, name, field.name)
                || is_stray && crate::presence_storage::omits_empty(self.mir, name, &field)
            {
                let removal = self.record_property_removal("self", None, target, field.name)?;
                remove_arms.push_str(&format!("if key == {key:?} {{ {removal}; return true; }} "));
            } else if is_stray
                && matches!(
                    self.mir.types.get(field.ty),
                    Some(Type::Optional(_, Absence::Undefined))
                )
            {
                // A class has the key of an empty field all the same, so the runtime hides
                // it. A typed read takes the field, which must be empty.
                let removal = self.record_property_removal("self", None, target, field.name)?;
                remove_arms.push_str(&format!(
                    "if key == {key:?} {{ {removal}; return false; }} "
                ));
            }
            // A value of another type than the field's is handed back, not
            // coerced: the runtime keeps it on the object, shadowing the field.
            let guard = if is_stray {
                let held_text = self.rendered_type(field.ty)?;
                Some(crate::stray_storage::kind_fits_text(
                    self.mir,
                    "value",
                    (field.ty, held_text.as_str()),
                ))
            } else {
                erased_value_fits(self.mir, "value", field.ty)
            }
            .map_or_default(|fits| format!("if !{fits} {{ return Err(value); }} "));
            // Overwriting a weak-receiver closure someone else still holds
            // keeps the instance alive for it (`emitter::weak_receiver`).
            let pin = if self
                .context
                .weak_receivers()
                .is_weak_field(name, field.name)
            {
                let shared = format!(
                    "{field_name}{slot}.smelt_closure_shared()",
                    field_name = self.context.names().field_text(self.mir, field.name),
                    slot = super::weak_receiver::closure_slot(self.mir, field.ty).unwrap_or("")
                );
                let is_shared = if self.is_view_target_type(target) {
                    format!(
                        "self.0.clone().smelt_any().downcast::<::std::cell::RefCell<{}>>().is_ok_and(|smelt_cell| smelt_cell.borrow().{shared})",
                        self.inner_type_text(name, rust_name)?
                    )
                } else {
                    format!("self.0.borrow().{shared}")
                };
                format!("if {is_shared} {{ smelt_pin_receiver(self); }} ")
            } else {
                String::new()
            };
            if stored_ty == field.ty
                && pin.is_empty()
                && self.is_signature_type(name, field.ty)
                && entries
                    .iter()
                    .any(|entry| entry.key == key && entry.is_always_present())
            {
                let held = self.reference_field_read_expr(
                    &RustExpr::receiver(Lending::Shared),
                    target,
                    field.name,
                )?;
                arms.push(key, &held.cloned_value(), &place);
            }
            // The slot of an overridable method is the typed callers' side of
            // the write; the object gets an own property that hides the method.
            let (written, taken) = if entries.iter().any(|entry| entry.key == key) {
                ("", "return Ok(());")
            } else {
                (
                    "let smelt_written = value.clone(); ",
                    "return Err(smelt_written);",
                )
            };
            set_arms.push_str(&format!(
                "        if key == {key:?} {{ {guard}{written}let smelt_field_value = {converted}; {pin}{place} = smelt_field_value; {taken} }}\n",
                converted = converted.delimited()
            ));
        }
        for entry in &entries {
            arms.declare(&entry.key);
        }
        // Where no value of the record can lack a property, the record's own
        // keys are its declared names and a view lists them without reading a
        // value (`smelt_live_keys` in the runtime). A property that may be
        // missing (an optional one) leaves the default, which asks.
        let open = self.open_part_text(target, (name, rust_name))?;
        let is_open = open.is_some();
        let always_present =
            !is_open && stray.is_empty() && entries.iter().all(FieldEntry::is_always_present);
        let always_present_method = if always_present {
            "    fn smelt_fields_always_present(&self) -> bool { true }\n"
        } else {
            ""
        };
        let OpenPartText {
            read,
            write,
            remove,
            entries: open_entries,
            part,
        } = open.unwrap_or_default();
        // The declared names come first.
        let otherwise = if read.is_empty() || get_arms.is_empty() {
            read
        } else {
            format!(" else {read}")
        };
        let remove_method = if remove_arms.is_empty() && !is_open {
            String::new()
        } else {
            format!(
                "    fn smelt_field_remove(&self, key: JsStr<'_>) -> bool {{ {remove_arms}{remove} }}\n"
            )
        };
        // The cell the object is: a view target's handle, and one of a
        // polymorphic class, holds it as its trait object
        // (`crate::structural_views`, `crate::class_polymorphism`).
        let live_cell =
            if self.is_view_target_type(target) || self.context.is_polymorphic_class(name) {
                "self.0.clone().smelt_any()"
            } else {
                "self.0.clone()"
            };
        let live_address = cases::address_text(self.context, name, "self");
        let keyed = self.keyed_record_impl_text((name, rust_name), &part, &arms)?;
        let take_accessors = self.take_accessors_text(target, (name, rust_name))?;
        // The whole impl is the typed-to-erased crossing of this record, which
        // `smelt-unknown-report` classifies by the `impl SmeltLiveObject for`
        // marker.
        Ok(self.carrier_format(
            self.carrier()?,
            format_args!(
                "/// `{rust_name}` as its erased and map views read and write it (`SmeltLiveObject`).\n\
                 impl{impl_generics} SmeltLiveObject for {rust_name}{own_generics} {{\n\
                 \x20   fn smelt_field_names(&self) -> &'static [&'static str] {{ &[{names}] }}\n\
                 \x20   #[allow(unused_mut, unused_variables)]\n\
                 \x20   fn smelt_field_get(&self, key: JsStr<'_>) -> Option<SmeltUnknown> {{\n\
                 \x20       let smelt_object_value = self;\n\
                 \x20       let smelt_struct_value = self;\n\
                 \x20       let mut smelt_object_entries = SmeltLiveSlot(None);\n\
                 \x20       {get_arms}{otherwise}\n\
                 \x20       smelt_object_entries.0\n\
                 \x20   }}\n\
                 \x20   #[allow(unused_variables)]\n\
                 \x20   fn smelt_field_set(&self, key: JsStr<'_>, value: SmeltUnknown) -> Result<(), SmeltUnknown> {{\n\
                 {set_arms}{write}\
                 \x20   }}\n\
                 \x20   #[allow(unused_mut, unused_variables)]\n\
                 \x20   fn smelt_field_entries(&self) -> Vec<(&'static str, SmeltUnknown)> {{\n\
                 \x20       let smelt_object_value = self;\n\
                 \x20       let smelt_struct_value = self;\n\
                 \x20       let mut smelt_object_entries = Vec::<(&'static str, SmeltUnknown)>::new();\n\
                 \x20       {all}\n\
                 \x20       smelt_object_entries\n\
                 \x20   }}\n\
                 \x20   fn smelt_live_cell(&self) -> ::std::rc::Rc<dyn ::std::any::Any> {{ {live_cell} }}\n\
                 \x20   fn smelt_live_address(&self) -> usize {{ {live_address} }}\n\
                 \x20   fn smelt_live_handle(&self) -> &dyn ::std::any::Any {{ self }}\n\
                 {take_accessors}{always_present_method}{open_entries}{remove_method}\
                 }}\n{keyed}"
            ),
        ))
    }
}
