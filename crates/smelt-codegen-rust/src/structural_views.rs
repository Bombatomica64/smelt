//! Structural views: a record handed to a slot of ANOTHER record type is the
//! same object there.
//!
//! # The defect this closes
//!
//! A reference record is `struct Point(Rc<RefCell<PointInner>>)`: one cell,
//! one JavaScript object. A slot of another record type (an interface, a
//! structural subset with mixed property types, the same properties declared
//! under another name) cannot hold that cell, so the conversion built a new
//! value of the slot's type, a copy
//! (`emitter::coercion::record_adapter`). With
//! `const a: Point = { x: 1, label: "a" }`:
//!
//! ```text
//! function rename(p: Named) { p.label = "renamed" }   rename(a); a.label   // renamed, was a
//! function keep(p: Named) { kept = p }                a.label = "z"; kept.label // z, was a
//! function same(p: Named): Named { return p }         same(a) === same(a)  // true, was false
//! ```
//!
//! # The representation
//!
//! What a hand-porting team writes for "one of these records" is an enum of
//! them, with one accessor pair per property. That is what a *view target*
//! becomes ([`cases`]):
//!
//! ```text
//! struct Named(NamedSmeltView);                  // any object used as a Named
//! struct NamedInner { label: JsString }          // a Named built as one
//! enum NamedSmeltView { Named(Rc<RefCell<NamedInner>>), Point(Rc<RefCell<PointInner>>) }
//! impl NamedSmeltView {
//!     fn label(&self) -> Ref<'_, JsString>;       // one pair per declared property,
//!     fn label_mut(&self) -> RefMut<'_, JsString>; // at the property's own type
//!     fn smelt_any(self) -> Rc<dyn Any>;                 // checked casts back
//!     fn smelt_debug(&self, ..) -> fmt::Result;
//!     fn into_smelt_unknown_as_concrete(self) -> SmeltUnknown; // erasure (when the crate erases)
//!     fn smelt_as_Other(self) -> OtherSmeltView; // one per view target this one converts to
//! }
//! ```
//!
//! A record with type parameters has one cell type for each list of arguments, so
//! the records behind a view it takes part in are not a list the program can write.
//! Such a view is a trait with the same methods, implemented by the cell of every
//! record used as one, and its handle holds a trait object (`Slot<T>(Rc<dyn
//! SlotSmeltView<T>>)`; [`StructuralViews::is_closed`] tells the two apart).
//!
//! - **A conversion keeps the very same `Rc`**
//!   (`Named(NamedSmeltView::Point(point.0.clone()))`): one allocation, so
//!   identity (the cell address), every write in either direction and the
//!   object's open shape (`smelt-runtime/src/runtime/live_view.rs`, keyed by
//!   that address) hold through either handle. A view converted on to a further
//!   view goes through its `smelt_as_<Target>` method.
//! - **The source keeps its concrete type** and its direct field access
//!   (`point.0.borrow().x`). Only a type that some OTHER record is converted
//!   to pays for asking which record it has, exactly as only a class with
//!   subclasses does (`crate::class_polymorphism`).
//! - **An accessor lends the property in place** (`Ref::map` over the
//!   source's cell) when the two records declare it at the same type. When
//!   the target declares it wider ([`property_widens`]: `unknown`, an optional of
//!   the stored type, a union with the stored type as an arm), the accessor
//!   answers converting guards (`SmeltFieldRead`/`SmeltFieldWrite`): a read
//!   is the stored value at the target's type, a write stores the value
//!   back at the stored type ([`FieldAccess`]).
//! - **Whole-object operations ask the object, not the view.** Erasure
//!   (`into_smelt_unknown_as_concrete`) hands out the concrete record's own
//!   erased view, so `Object.keys`, `JSON.stringify`, inspection and deep
//!   equality of a `Named` that is a `Point` enumerate the `Point`'s
//!   properties, as JavaScript does.
//! - **A cast back is checked** through `smelt_any`
//!   (`emitter::structural_view`): the handle of the record the object was
//!   built as, when it is one, else the field-wise conversion as before.
//!
//! # The rule
//!
//! [`StructuralViews::plan`] reads the program once. A record type `S`
//! *converts to* a record type `T` when some value flow
//! (`classify::for_each_value_flow_into_parts`) hands a value whose type holds
//! `S` to a slot whose type holds `T` at the same position (the value itself,
//! an array element, a tuple member, a dictionary value, through `Optional`),
//! and `S` [`shares`] with `T`: both are plain object shapes
//! ([`is_viewable_shape`]) and every property `T` declares is declared by `S`
//! at the same type. `T` is then a view target, every shape that reaches it
//! through such conversions is one of its cases, and both are reference
//! records (`classify::reference_classes`).
//!
//! # Requirements
//!
//! Behavior, for every converted pair `S -> T`, a value `s: S` and its view
//! `t: T`:
//!
//! - a write of a property through `t` is read back from `s`, and a write to
//!   `s` is read back through `t`, however long `t` was held;
//! - `t` converted back, or two views of `s` compared, are the same object
//!   (`===`);
//! - a whole-object read of `t` (keys, JSON, inspection) enumerates the
//!   properties of `s` in `s`'s own key order.
//!
//! Type preservation: `S` keeps its struct and its fields their types; `T`'s
//! accessors are typed by `T`'s own property types; no value is erased by a
//! conversion, and the erased carrier appears only in the erasure method,
//! which is the typed-to-erased crossing the record already had.
//!
//! # What still copies
//!
//! A pair that does not [`shares`]: `T` declares a property at a type `S`'s
//! does not widen to (a different type, or a widening other than the three
//! above), a class as the
//! TARGET (a class slot is nominal), a class source whose instances do not
//! store `T`'s properties as data fields (a method, a `get`/`set` accessor,
//! a subclass redeclaring the property narrower), a generic class seen as a `T` over
//! its own type parameters, a callable or accessor-backed shape. Those keep the field-wise conversion of
//! `record_adapter`.
//!
//! # Generic records
//!
//! `interface Slot<T> { v?: T }` is a target like any other. A source is ONE
//! instance of it, decided by the source's own fields ([`view_instance`]): `Num
//! { v?: number }` is a `Slot<number>` whatever call converts it, so its cell
//! implements the trait once. A function whose type parameter is erased, or
//! that states a wider argument, takes the same object at other arguments
//! through a wrapper over that handle (`crate::view_retarget`). A call reads
//! the same instance when it decides its type arguments
//! (`emitter::call_generics`), so it never keeps a `T` its argument is copied
//! for.
//!
//! # Optional properties the source does not declare
//!
//! `{ a: number }` is seen as `{ a: number; b?: string }`: the object may be
//! given a `b` through that view. The source has no field for it, so what is
//! written is kept beside its cell, as a value a field cannot hold is, and every
//! view of the object and its keys, JSON and printed form have it from then on
//! ([`FieldAccess::Absent`]). A pair whose objects may already hold the property
//! at another type keeps the copy ([`absent_edges_refused`]).
//!
//! # Values the source's property cannot hold
//!
//! A write through a wider view may store one; `crate::stray_storage` says
//! where it is kept.
//!
//! # Class instances as sources
//!
//! A class instance is a source like any shape ([`is_viewable_class`],
//! [`view_source_fields`]): its cell answers the target's methods from its
//! own stored data fields, so `rename(new Pt(..))` through a `Labeled`
//! parameter writes the `Pt`. A class with subclasses is converted through
//! its polymorphic cell trait's `smelt_as_<Target>` method, which every
//! concrete cell of the hierarchy implements (`crate::class_polymorphism`).
//! Where neither the class nor the target is written, compared or otherwise shared,
//! and only fields and methods answer, nobody can tell the instance from a record
//! with its values and bound methods, and the conversion builds that.
//! `docs/design/record-identity.md` states the requirements.
//!
//! # A class used as an object
//!
//! `const o: { version: number } = Config` holds the class itself: its
//! statics are the properties. They live in the class's own storage
//! (`crate::globals`), so what implements the target's trait is a unit struct
//! per class, `ConfigSmeltStaticSide`, whose accessors read and store that
//! storage through the converting guards. The frontend lowers the class name
//! at the slot's type. A property that is no such static ([`SideHolds`]) is one of the
//! class value, the object code without types has: a static method, an accessor, the
//! class's `name`, and an optional one the class lacks until it is assigned.
#![expect(
    clippy::redundant_pub_crate,
    reason = "view planning is shared by classification, the storage emitters and the function emitter"
)]

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::record_views::{
    counts_as_number, holds_callable, nested_arm, property_widens, seen_in_place, widened_arm,
};
use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField, MirInterface};

use crate::emitter::record_coercion::type_round_trips_unknown;
use crate::generic_bindings::visit_type_params;
use crate::generic_lifting::holds_bare_function;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use crate::stray_storage::Crossing;
use crate::union_arm_fit::RecordFacts;
use crate::untyped_names::OtherNames;

pub(crate) mod cases;
mod code;
pub(crate) mod instance_of;
mod nested;
mod param_slots;

use cases::{Case, Declared, Form, Method};
pub(crate) use code::Code;
pub(crate) use nested::params_of;
use param_slots::ParamSlots;

/// The Rust name of the view trait of a view target whose handle type is
/// named `type_name`; claimed with the type
/// (`crate::class_polymorphism::REFERENCE_COMPANIONS`).
pub(crate) fn view_trait_name(type_name: &str) -> String {
    format!("{type_name}SmeltView")
}

/// The conversion method a view trait carries toward the view target whose
/// handle type is named `target_type_name`.
pub(crate) fn upcast_method_name(target_type_name: &str) -> String {
    format!("smelt_as_{target_type_name}")
}

/// The inherent method a view target erases its OWN cell through (its
/// `IntoSmeltUnknown` dispatches to the concrete cell's erasure instead).
pub(crate) const OWN_ERASURE_METHOD: &str = "__smelt_own_into_smelt_unknown";

/// The object shape named `name`, when it is one a view can stand for or
/// over: an `interface` or object type literal that is not a
/// class nor a callable object and, when it is generic, has no accessor-backed
/// property.
///
/// Those `emitter::live_view` makes live records, for the same reasons: each of the
/// excluded kinds has storage or an erased form the shared cell does not spell. A
/// shape some object literal gives a getter is one too, whose accessor runs what the
/// cell holds ([`Code::Accessor`]).
pub(crate) fn is_viewable_shape(mir: &Mir, name: Symbol) -> Option<&MirInterface> {
    let interface = mir
        .interfaces
        .iter()
        .find(|interface| interface.name == name)?;
    (crate::classes::find_class(mir, name).is_none()
        && !crate::classify::is_callable_shape(mir, interface)
        && (interface.type_params.is_empty()
            || !crate::classify::has_accessor_fields(mir, interface)))
    .then_some(interface)
}

/// The properties `shape` declares, which a view of it answers.
///
/// What its index signature describes is none of them: those keys are asked of the
/// object itself, which the dictionary view that reads them is a view of.
pub(crate) fn viewed_properties(mir: &Mir, shape: &MirInterface) -> Vec<MirField> {
    let mut fields = crate::classes::effective_interface_fields(mir, shape);
    fields.retain(|field| field.visibility.is_own_property());
    fields
}

/// Whether a value of shape `source` can be viewed as shape `target` in
/// place: they are two distinct viewable shapes, and every property `target`
/// declares is declared by `source` at the same type or at a narrower one
/// the view converts ([`property_widens`]).
///
/// At the same type an accessor lends the source's own field
/// (`Ref<'_, F>`). At a wider type (`{ n: number }` as
/// `{ n: number | string }` or `{ n: unknown }`) the accessor answers the
/// field converted to the target's type and writes a value back into the
/// source's field (`SmeltFieldRead`/`SmeltFieldWrite`, the guards
/// `crate::class_widening` introduced): the object stays one object.
pub(crate) fn shares(mir: &Mir, source: Symbol, target: Symbol) -> bool {
    view_instance(mir, source, target).is_some_and(|instance| shares_state(&instance))
}

/// Whether a view that is `instance` shares more than methods with its object: with
/// those alone nothing is ([`code`]). A property the object lacks is kept beside it,
/// so the two may have none in common.
fn shares_state(instance: &ViewInstance) -> bool {
    instance.fields.iter().all(|field| field.code.is_none())
        || instance.fields.iter().any(|field| field.held.is_some())
        || code::has_getter(instance)
}

/// The instance of a generic view target a source record is.
///
/// `interface Num { v?: number }` is a `Slot<number>` of `interface Slot<T>
/// { v?: T }`, and `interface Pair<A, B> { v?: A; w: B }` a `Slot<A>`: the
/// source's own fields decide it, so a pair of records has one instance
/// whatever calls convert between them, and one `impl` of the target's trait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ViewInstance {
    /// The target's type arguments, in the source's type parameters.
    pub(crate) args: Vec<TypeId>,
    /// Each property of the target with the type the source stores it at and
    /// the target's own type for it under [`Self::args`].
    pub(crate) fields: Vec<ViewedField>,
}

/// One property of a [`ViewInstance`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ViewedField {
    /// The property's name.
    pub(crate) name: Symbol,
    /// The type the source stores it at; `None` when the source does not
    /// declare it, the target having it optional.
    pub(crate) held: Option<TypeId>,
    /// The type the view answers it at.
    pub(crate) wanted: TypeId,
    /// The code a source that does not store it answers it by ([`code`]).
    pub(crate) code: Option<Code>,
}

impl ViewedField {
    /// How the view reaches it.
    pub(crate) fn access(&self, mir: &Mir) -> Option<FieldAccess> {
        let beside = if self.code.is_some() {
            FieldAccess::Converted
        } else {
            FieldAccess::Absent
        };
        self.held
            .map_or(Some(beside), |held| field_access(mir, held, self.wanted))
    }
}

/// The type parameters `name` declares, as a class or an object shape.
pub(crate) fn record_type_params(mir: &Mir, name: Symbol) -> Vec<Symbol> {
    let params = crate::classes::find_class(mir, name).map_or_else(
        || {
            mir.interfaces
                .iter()
                .find(|interface| interface.name == name)
                .map(|interface| &interface.type_params)
        },
        |class| Some(&class.type_params),
    );
    params
        .into_iter()
        .flatten()
        .map(|param| param.name)
        .collect()
}

/// The [`ViewInstance`] of `target` that `source` is, or `None` when it is
/// none in place ([`shares`]).
pub(crate) fn view_instance(mir: &Mir, source: Symbol, target: Symbol) -> Option<ViewInstance> {
    let instance = record_instance(mir, source, target)?;
    // The object behind a placeholder was built at other arguments than its handle says.
    let params =
        crate::classes::find_class(mir, source).map_or_default(|_| record_type_params(mir, source));
    let names_param = |ty: &TypeId| {
        params
            .iter()
            .any(|param| crate::generic_bindings::type_param_occurs(mir, *ty, *param))
    };
    if instance.args.iter().any(names_param) {
        return None;
    }
    instance
        .fields
        .iter()
        .all(|field| field.access(mir).is_some())
        .then_some(instance)
}

/// [`view_instance`] before each property is asked whether its type can be read at
/// the target's.
fn record_instance(mir: &Mir, source: Symbol, target: Symbol) -> Option<ViewInstance> {
    use crate::generic_bindings::{TypeParamBinding, type_param_occurs};
    if source == target {
        return None;
    }
    let source_fields = view_source_fields(mir, source)?;
    let target_fields = viewed_properties(mir, is_viewable_shape(mir, target)?);
    let params = record_type_params(mir, target);
    let mut answers: HashMap<Symbol, Code> = HashMap::new();
    let pairs: Vec<(MirField, Option<TypeId>)> = target_fields
        .into_iter()
        .map(|wanted| {
            let held = source_fields
                .iter()
                .find(|candidate| candidate.name == wanted.name)
                .map(|found| found.ty);
            if held.is_none() && answers_by_code(mir, source, wanted.name) {
                let by = code::answering(mir, source, target, &wanted)?;
                answers.insert(wanted.name, by);
            } else if held.is_none() && !may_lack(mir, source, &wanted) {
                return None;
            }
            Some((wanted, held))
        })
        .collect::<Option<_>>()?;
    if pairs.is_empty() {
        return None;
    }
    // A required property is present in the target's optional one, so its type is
    // what the optional holds.
    let (declared, stored): (Vec<TypeId>, Vec<Option<TypeId>>) = pairs
        .iter()
        .filter_map(|(wanted, held)| {
            let own = (*held)?;
            let payload = match (mir.types.get(wanted.ty), mir.types.get(own)) {
                (Some(Type::Optional(..)), Some(Type::Optional(..))) => wanted.ty,
                (Some(Type::Optional(inner, _)), _) => *inner,
                _ => wanted.ty,
            };
            Some((payload, Some(own)))
        })
        .unzip();
    let bindings = crate::generic_bindings::collect_bindings_from_types_in_scope(
        mir,
        &params,
        &declared,
        &stored,
        &record_type_params(mir, source).into_iter().collect(),
        &|ty| crate::union_storage::union_is_concrete(mir, ty, &|_| false),
    );
    let mut said = None;
    let mut stated = |param: &Symbol| {
        said.get_or_insert_with(|| stated_arguments(mir, source, target))
            .get(param)
            .copied()
    };
    let args = params
        .iter()
        .map(
            |param| match bindings.get(*param).unwrap_or(TypeParamBinding::Unbound) {
                // No instance of the program's holds a function
                // (`crate::function_arguments`).
                TypeParamBinding::Concrete(bound) if holds_bare_function(mir, bound) => {
                    mir.types.lookup(&Type::Unknown)
                }
                TypeParamBinding::Concrete(bound) => Some(bound),
                // The source stores `unknown` there.
                TypeParamBinding::Erased => mir.types.lookup(&Type::Unknown),
                // No property names it.
                TypeParamBinding::Unbound => stated(param),
                TypeParamBinding::Conflict { .. } | TypeParamBinding::Unsupported(_) => None,
            },
        )
        .collect::<Option<Vec<_>>>()?;
    let mut at_args = crate::generic_bindings::CalleeTypeParamBindings::unbound(params.clone());
    for (param, bound) in params.iter().zip(&args) {
        at_args.state(*param, *bound);
    }
    let names_param = |ty: TypeId| matches!(mir.types.get(ty), Some(Type::TypeParam { .. }));
    let fields = pairs
        .into_iter()
        .map(|(declared_field, held)| {
            // A callable slot keeps the parameter passing its DECLARATION
            // gave it (`emitter::record_slot_abi`): `(v: T) => void` and
            // `(v: number) => void` are two Rust types.
            let respelled = params.iter().zip(&args).any(|(param, bound)| {
                type_param_occurs(mir, declared_field.ty, *param) && !names_param(*bound)
            });
            if respelled && holds_callable(&mir.types, declared_field.ty) {
                return None;
            }
            let wanted = crate::generic_bindings::substituted_type_id_interning(
                mir,
                declared_field.ty,
                &at_args,
            )?;
            Some(ViewedField {
                name: declared_field.name,
                held,
                wanted,
                code: answers.get(&declared_field.name).copied(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(ViewInstance { args, fields })
}

/// The type arguments at which `source` is a `target` where no property tells:
/// those its `extends` clause gives (`interface Kid extends Reg<string>`), else
/// what is left of the values its index signature holds without the ones the
/// target's own names (`string | number` as `T | number`).
fn stated_arguments(mir: &Mir, source: Symbol, target: Symbol) -> HashMap<Symbol, TypeId> {
    inherited_arguments(mir, source, target, &mut HashSet::from([source]))
        .or_else(|| signature_argument(mir, source, target))
        .unwrap_or_default()
}

/// The arguments of the interface `target` that `source` extends, directly or
/// through others, in the type parameters of `source`.
fn inherited_arguments(
    mir: &Mir,
    source: Symbol,
    target: Symbol,
    seen: &mut HashSet<Symbol>,
) -> Option<HashMap<Symbol, TypeId>> {
    mir.interface_named(source)?
        .extends
        .iter()
        .find_map(|heritage| {
            let own: HashMap<Symbol, TypeId> = record_type_params(mir, heritage.parent)
                .into_iter()
                .zip(heritage.args.iter().copied())
                .collect();
            if heritage.parent == target {
                return Some(own);
            }
            if !seen.insert(heritage.parent) {
                return None;
            }
            let further = inherited_arguments(mir, heritage.parent, target, seen)?;
            Some(
                further
                    .into_iter()
                    .map(|(param, ty)| {
                        let at = crate::generic_bindings::substitute_existing_type(mir, ty, &own);
                        (param, at)
                    })
                    .collect(),
            )
        })
}

/// The argument of the one parameter the index signature of `target` names bare,
/// from the one of `source`.
fn signature_argument(
    mir: &Mir,
    source: Symbol,
    target: Symbol,
) -> Option<HashMap<Symbol, TypeId>> {
    let values = |record| match mir.types.get(mir.index_dictionary(record)?) {
        Some(Type::Dict(_, value)) => {
            smelt_mir::record_storage::ValueArms::of(&mir.types, *value).map(|found| found.arms)
        }
        _ => None,
    };
    let (held, declared) = (values(source)?, values(target)?);
    let mut params = declared.iter().filter_map(|arm| match mir.types.get(*arm) {
        Some(Type::TypeParam { name }) => Some(*name),
        _ => None,
    });
    let (param, None) = (params.next()?, params.next()) else {
        return None;
    };
    let left: Vec<TypeId> = held
        .iter()
        .copied()
        .filter(|arm| !declared.contains(arm))
        .collect();
    let argument = match left.as_slice() {
        // The parameter stands for a type the others name too.
        [] => *held.first().filter(|_| held.len() == 1)?,
        [one] => *one,
        _ => mir.types.intern_late(Type::Union(left)),
    };
    Some(HashMap::from([(param, argument)]))
}

/// Whether an object built as a `source`, which stores no property
/// `wanted`, is seen by a target that has it optional: `undefined` there
/// until it is written. A class that answers the name some other way (a method,
/// an accessor, a hidden field) has the property.
fn may_lack(mir: &Mir, source: Symbol, wanted: &MirField) -> bool {
    matches!(
        mir.types.get(wanted.ty),
        Some(Type::Optional(_, smelt_hir::Absence::Undefined))
    ) && crate::classes::find_class(mir, source)
        .is_none_or(|class| !crate::classes::class_declares(mir, class, wanted.name))
}

/// Whether an instance of the class `name` answers its property `property` by
/// code: a method, a getter, or a field no view may read. An object of a shape does
/// when some literal of that shape gives the property a getter.
fn answers_by_code(mir: &Mir, name: Symbol, property: Symbol) -> bool {
    crate::accessor_prelude::is_accessor_field(mir, name, property)
        || crate::classes::find_class(mir, name).is_some_and(|class| {
            crate::union_arm_fit::class_answers(mir, name, property)
                || crate::classes::effective_class_fields(mir, class)
                    .iter()
                    .any(|field| field.name == property)
                    && view_source_fields(mir, name)
                        .is_none_or(|fields| fields.iter().all(|field| field.name != property))
        })
}

/// The optional properties that must be stored with their presence because
/// their record is seen as one whose property is (`crate::presence_storage`):
/// `"v" in slot` asks the object, which was built as another record type.
///
/// So must one a class keeps for a shape it is seen as: `delete shape.v` and
/// `shape.v = undefined` leave different keys, and whoever has the class may ask.
pub(crate) fn presence_of_sources(mir: &Mir, views: &StructuralViews) -> Vec<(Symbol, Symbol)> {
    if mir.presence_fields.is_empty() && !reads_a_class(mir) {
        return Vec::new();
    }
    let mut found = BTreeSet::new();
    for (class, shapes) in views.static_sides() {
        for shape in shapes {
            let properties = static_side_properties(mir, class, *shape);
            found.extend(
                properties
                    .into_iter()
                    .flatten()
                    .filter(|(field, held)| field.optional && matches!(held, SideHolds::Nowhere))
                    .map(|(field, _)| (shape.0, field.name.0)),
            );
        }
    }
    let kept = found.clone();
    for (target, sources) in &views.implementors {
        for source in sources {
            let Some(shape) = is_viewable_shape(mir, *source) else {
                continue;
            };
            for field in viewed_properties(mir, shape) {
                let optional = field.optional
                    && matches!(
                        mir.types.get(field.ty),
                        Some(Type::Optional(_, smelt_hir::Absence::Undefined))
                    );
                if optional
                    && (crate::presence_storage::is_presence_field(mir, *target, field.name)
                        || kept.contains(&(target.0, field.name.0)))
                    && !crate::presence_storage::is_presence_field(mir, *source, field.name)
                {
                    found.insert((source.0, field.name.0));
                }
            }
        }
    }
    smelt_mir::presence::along_inheritance(mir, found)
        .into_iter()
        .filter(|(record, field)| !crate::presence_storage::is_presence_field(mir, *record, *field))
        .collect()
}

/// Whether some operation of `mir` reads a class as a value.
fn reads_a_class(mir: &Mir) -> bool {
    mir.bodies()
        .flat_map(|body| body.blocks)
        .flat_map(|block| &block.statements)
        .any(|statement| {
            matches!(
                statement,
                smelt_mir::Statement::Assign {
                    value: smelt_mir::Rvalue::ClassValue { .. },
                    ..
                }
            )
        })
}

/// The properties a value of the record type `name` lends a view of it, when
/// it can be the source of one: a viewable object shape
/// ([`is_viewable_shape`]) lends every property it declares, an instance of a
/// [`is_viewable_class`] lends its own data fields.
///
/// A view only ever lends a source's STORED fields, so what a class keeps
/// elsewhere is left out: methods (on the prototype), virtual method slots,
/// accessor-backed properties (`get`/`set`, answered by functions) and hidden
/// fields. A target declaring one of those does not [`shares`] with the
/// class, and its conversion keeps copying.
pub(crate) fn view_source_fields(mir: &Mir, name: Symbol) -> Option<Vec<MirField>> {
    let lends = is_viewable_shape(mir, name).is_some() || is_viewable_class(mir, name).is_some();
    lends.then(|| stored_properties(mir, name)).flatten()
}

/// The properties an object of the record type `name` stores as fields, whether or not
/// it can lend them to a view ([`view_source_fields`]): a generic class has them too.
pub(crate) fn stored_properties(mir: &Mir, name: Symbol) -> Option<Vec<MirField>> {
    if let Some(shape) = is_viewable_shape(mir, name) {
        // A getter an object literal gives is no value to lend.
        let stored =
            |field: &MirField| !crate::accessor_prelude::is_accessor_field(mir, name, field.name);
        let mut fields = viewed_properties(mir, shape);
        fields.retain(stored);
        return Some(fields);
    }
    let class = cell_class(mir, name)?;
    let slots = crate::classes::own_virtual_slot_names(mir, class);
    let accessors: HashSet<Symbol> = class
        .descriptors
        .iter()
        .filter(|descriptor| !descriptor.data_descriptor)
        .map(|descriptor| descriptor.name)
        .collect();
    Some(
        crate::classes::effective_class_fields(mir, class)
            .into_iter()
            .filter(|field| {
                field.visibility.is_own_property()
                    && !slots.contains(&field.name)
                    && !accessors.contains(&field.name)
            })
            .collect(),
    )
}

/// The class named `name`, when its instances can be the SOURCE of a view
/// (never a target: a slot of a class type is nominal, and an object of
/// another class or shape reaches it through `crate::class_polymorphism` or
/// the field-wise conversion).
///
/// The class's handle must be `Rc<RefCell<NameInner>>`, the one cell a view
/// trait object is unsized from, and its inner record must hold every field
/// it lends:
///
/// - a generic class qualifies: each instantiation's cell implements the trait, and a
///   placeholder of a widened one hands on the object it stands for
///   ([`object_views`]);
/// - a class with subclasses qualifies when each of them does and stores the
///   viewed properties at the base's types ([`StructuralViews::plan`]): its
///   handle is polymorphic (`Rc<dyn NameSmeltCell>`), every concrete cell of
///   the hierarchy implements the target's trait, and the conversion goes
///   through the cell trait's `smelt_as_<Target>` method. A subclass's cell
///   is `RefCell<SubInner>`, which dereferences to its base's fields;
/// - no call signature (the same storage reason as [`is_viewable_shape`]).
///
/// The statics frame of a class a function evaluates per call qualifies too:
/// it is the class value, and its cell holds the statics a view shares.
pub(crate) fn is_viewable_class(mir: &Mir, name: Symbol) -> Option<&smelt_mir::MirClass> {
    cell_class(mir, name)
}

/// The class named `name`, when its instances are records in a cell and not functions.
fn cell_class(mir: &Mir, name: Symbol) -> Option<&smelt_mir::MirClass> {
    let class = crate::classes::find_class(mir, name)?;
    let callable = mir
        .interfaces
        .iter()
        .find(|interface| interface.name == name)
        .is_some_and(|interface| crate::classify::is_callable_shape(mir, interface));
    (!callable).then_some(class)
}

/// The subclass relation of a program's classes, indexed once so the
/// descendants of a class are found by walking down from it rather than up
/// from every class.
pub(crate) struct Subclasses<'mir> {
    /// The program, for declaration order.
    mir: &'mir Mir,
    /// Each base class name with the classes that name it as their base.
    direct: HashMap<Symbol, Vec<Symbol>>,
}

impl<'mir> Subclasses<'mir> {
    /// Index the `base` links of `mir`'s classes.
    pub(crate) fn of(mir: &'mir Mir) -> Self {
        let mut direct: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
        for class in &mir.classes {
            if let Some(base) = class.base {
                direct.entry(base).or_default().push(class.name);
            }
        }
        Self { mir, direct }
    }

    /// Every class below `class` (its subclasses, theirs, ...), in
    /// declaration order. Empty for a shape or a class nothing extends.
    pub(crate) fn descendants(&self, class: Symbol) -> Vec<Symbol> {
        let mut below: HashSet<Symbol> = HashSet::new();
        let mut pending = vec![class];
        while let Some(current) = pending.pop() {
            for sub in self.direct.get(&current).into_iter().flatten() {
                if below.insert(*sub) {
                    pending.push(*sub);
                }
            }
        }
        if below.is_empty() {
            return Vec::new();
        }
        self.mir
            .classes
            .iter()
            .map(|candidate| candidate.name)
            .filter(|name| below.contains(name))
            .collect()
    }
}

/// Whether an instance of the subclass `cell` of `base` lends the view
/// target `target` exactly what `base` lends it: `cell` is a view source
/// itself ([`is_viewable_class`]) and stores each of `target`'s properties at
/// the type `base` declares, or `base` has no such field and `cell` answers it its
/// own way. A subclass redeclaring one narrower stores it
/// at the declaring level's type
/// (`class_polymorphism::redeclared_field_storage`), which a lent accessor
/// cannot answer, so the conversion keeps copying.
fn lends_as_base(mir: &Mir, cell: Symbol, base: Symbol, target: Symbol) -> bool {
    let (Some(cell_fields), Some(base_fields), Some(target_shape)) = (
        view_source_fields(mir, cell),
        view_source_fields(mir, base),
        is_viewable_shape(mir, target),
    ) else {
        return false;
    };
    viewed_properties(mir, target_shape).iter().all(|wanted| {
        let at = |fields: &[MirField]| {
            fields
                .iter()
                .find(|field| field.name == wanted.name)
                .map(|field| field.ty)
        };
        if at(&base_fields).is_none() {
            code::answers_beside_base(mir, (cell, target), wanted, at(&cell_fields))
        } else {
            at(&cell_fields) == at(&base_fields)
        }
    }) && record_instance(mir, cell, target).map(|found| found.args)
        == record_instance(mir, base, target).map(|found| found.args)
}

/// Whether the `f64` named `number` is one of the integer type's: `-0`, `NaN`,
/// a fraction and a number out of its range are not.
pub(crate) fn whole_number_text(number: &str, width: smelt_hir::IntWidth) -> String {
    let rust = width.rust_name();
    format!("(({number} as {rust}) as f64).to_bits() == {number}.to_bits()")
}

/// How a view of the target property `wanted` reaches a concrete record's
/// field stored at `held`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldAccess {
    /// The same type: the field is lent in place (`Ref::map`).
    Lent,
    /// A wider type ([`property_widens`]), another record the held one is seen as
    /// ([`nested`]), or no field and code that answers ([`code`]): each access
    /// converts.
    Converted,
    /// The record does not declare it: what is kept beside the object's cell
    /// (`crate::stray_storage`), else the absence.
    Absent,
}

/// The [`FieldAccess`] of a property stored at `held` seen at `wanted`;
/// `None` when the view cannot reach it.
pub(crate) fn field_access(mir: &Mir, held: TypeId, wanted: TypeId) -> Option<FieldAccess> {
    if held == wanted {
        Some(FieldAccess::Lent)
    } else if property_widens(&mir.types, held, wanted) || nested::is_answered(mir, held, wanted) {
        Some(FieldAccess::Converted)
    } else {
        None
    }
}

/// The arms of the union `ty` when it is stored as a generated enum, `ty`
/// itself when it is no union, and nothing for an erased union.
pub(crate) fn stored_arms<'mir>(mir: &'mir Mir, ty: &'mir TypeId) -> Option<&'mir [TypeId]> {
    match mir.types.get(*ty) {
        Some(Type::Union(arms)) => {
            crate::union_storage::union_is_concrete(mir, *ty, &|_| false).then_some(arms)
        }
        _ => Some(std::slice::from_ref(ty)),
    }
}

/// Call `pair(source, target)` for every record type of `source` that sits at
/// the position of another record type in `slot`: the two types themselves,
/// or the same position inside matching `Optional`, array, tuple and
/// dictionary-value types, or a union's arm and the arm it enters
/// (`crate::union_arm_fit`). A generic record at two sets of type arguments is
/// paired with itself, and in a slot over type parameters where `at_params` says so.
fn for_each_record_pair(
    mir: &Mir,
    facts: &RecordFacts,
    source: TypeId,
    slot: TypeId,
    depth: u8,
    (at_params, pair): (
        &mut impl FnMut(TypeId, TypeId) -> bool,
        &mut impl FnMut(Symbol, Symbol),
    ),
) {
    if depth > 8 || source == slot {
        return;
    }
    let strip = |mut ty: TypeId| {
        while let Some(Type::Optional(inner, _)) = mir.types.get(ty) {
            ty = *inner;
        }
        ty
    };
    let (held, wanted) = (strip(source), strip(slot));
    let deeper = depth.saturating_add(1);
    match (mir.types.get(held), mir.types.get(wanted)) {
        (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. }))
            if from != to =>
        {
            pair(*from, *to);
        }
        (Some(Type::Class { name, .. }), Some(Type::Class { args, .. })) => {
            let is_param =
                |arg: &TypeId| crate::generic_bindings::visit_type_params(mir, *arg, &mut |_| true);
            // A slot naming a type parameter is bound from the value where that is a
            // generic.
            if !args.iter().any(is_param) || at_params(held, wanted) {
                pair(*name, *name);
            }
        }
        (Some(Type::List(from)), Some(Type::List(to))) => {
            for_each_record_pair(mir, facts, *from, *to, deeper, (at_params, pair));
        }
        (Some(Type::Dict(_, from)), Some(Type::Dict(_, to))) => {
            for_each_record_pair(mir, facts, *from, *to, deeper, (at_params, pair));
        }
        (Some(Type::Tuple(from)), Some(Type::Tuple(to))) if from.len() == to.len() => {
            for (from_item, to_item) in from.iter().zip(to) {
                for_each_record_pair(mir, facts, *from_item, *to_item, deeper, (at_params, pair));
            }
        }
        (Some(Type::Union(_)), _) | (_, Some(Type::Union(_))) => {
            let (Some(from), Some(to)) = (stored_arms(mir, &held), stored_arms(mir, &wanted))
            else {
                return;
            };
            for arm in from.iter().filter(|arm| !to.contains(arm)) {
                // Only an object enters an arm of another type as itself.
                if !matches!(mir.types.get(*arm), Some(Type::Class { .. })) {
                    continue;
                }
                for fit in crate::union_arm_fit::fitting_arms(mir, facts, *arm, to) {
                    for_each_record_pair(mir, facts, *arm, fit.arm, deeper, (at_params, pair));
                }
            }
        }
        _ => {}
    }
}

/// The static fields of `class` an object view of the class reads and
/// writes, with their types: those it declares itself, each a live global, and
/// those it inherits, each an accessor pair.
fn static_side_fields(mir: &Mir, class: Symbol) -> HashMap<Symbol, TypeId> {
    crate::classes::find_class(mir, class)
        .into_iter()
        .flat_map(|found| &found.static_fields)
        .filter(|field| {
            field.visibility.is_own_property()
                && (field.inherited.is_some() || (field.mutable && field.global.is_some()))
        })
        .map(|field| (field.name, field.ty))
        .collect()
}

/// Where the class `class`, as an object, has a property of a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SideHolds {
    /// In a static field that a view reaches ([`static_side_fields`]), of this type.
    Static(TypeId),
    /// In the class value: a static method, a `readonly` static, and the `name`,
    /// `length` and `prototype` of every class.
    ClassValue,
    /// In the class value, as an accessor.
    Accessor,
    /// Nowhere, until one is assigned.
    Nowhere,
    /// Where no view reaches it: at a type the shape does not have, or in the prototype
    /// of every function, whose members the class value lacks.
    OutOfReach,
}

/// Whether the class `class`, as an object, can be viewed as the shape
/// `target`: the static fields are seen in place ([`seen_in_place`]), and each other
/// property is one the class value answers, or an optional one it may be given.
pub(crate) fn static_side_shares(mir: &Mir, class: Symbol, target: Symbol) -> bool {
    let Some(properties) = static_side_properties(mir, class, target) else {
        return false;
    };
    let closed = record_type_params(mir, target).is_empty();
    !properties.is_empty()
        && properties.iter().all(|(field, held)| match held {
            SideHolds::Static(stored) => seen_in_place(&mir.types, [(Some(*stored), field.ty)]),
            SideHolds::ClassValue | SideHolds::Accessor => closed,
            SideHolds::Nowhere => {
                closed
                    && matches!(
                        mir.types.get(field.ty),
                        Some(Type::Optional(_, smelt_hir::Absence::Undefined))
                    )
            }
            SideHolds::OutOfReach => false,
        })
}

/// The properties of the shape `target`, each with where the class `class`, as an
/// object, has it.
pub(crate) fn static_side_properties(
    mir: &Mir,
    class: Symbol,
    target: Symbol,
) -> Option<Vec<(MirField, SideHolds)>> {
    let statics = static_side_fields(mir, class);
    let wanted = viewed_properties(mir, is_viewable_shape(mir, target)?);
    Some(
        wanted
            .into_iter()
            .map(|field| {
                let held = statics.get(&field.name).map_or_else(
                    || other_side_property(mir, class, &field),
                    |held| SideHolds::Static(*held),
                );
                (field, held)
            })
            .collect(),
    )
}

/// What the class value answers a property with.
#[derive(Clone, Copy)]
enum ClassMember {
    /// A value of this type.
    Of(TypeId),
    /// What an accessor of this type answers.
    Accessor(TypeId),
    /// The class's name.
    Name,
    /// The number of its constructor's parameters.
    Length,
    /// A static method.
    Method,
    /// Its prototype.
    Prototype,
}

impl ClassMember {
    /// That of the class `class` under the name `field`, which is no static field that
    /// a view reaches.
    fn of(mir: &Mir, class: Symbol, field: Symbol) -> Option<Self> {
        let text = mir.symbols.source(field).unwrap_or_default();
        let declared = |own: Symbol| {
            crate::classes::find_class(mir, own)
                .into_iter()
                .flat_map(|found| &found.static_fields)
                .find(|held| held.name == field && held.visibility.is_own_property())
                .map(|held| Self::Of(held.ty))
                .or_else(|| Self::declared_method(mir, own, text))
        };
        std::iter::once(class)
            .chain(mir.class_mro(class))
            .find_map(declared)
            .or(match text {
                "name" => Some(Self::Name),
                "length" => Some(Self::Length),
                "prototype" => Some(Self::Prototype),
                _ => None,
            })
    }

    /// The static method or accessor `text` the class `own` declares.
    fn declared_method(mir: &Mir, own: Symbol, text: &str) -> Option<Self> {
        mir.functions.iter().find_map(|function| {
            let smelt_mir::HirOrigin::ClassStaticMethod { class, method, .. } = function.origin
            else {
                return None;
            };
            let name = mir.symbols.source(method).filter(|_| class == own)?;
            if name == text {
                return Some(Self::Method);
            }
            (crate::class_proto::accessor_property(name)? == text).then(|| {
                // A setter takes what the property holds.
                let taken = function.params.first().and_then(|param| {
                    let index = usize::try_from(param.0).ok()?;
                    Some(function.locals.get(index)?.ty)
                });
                Self::Accessor(taken.unwrap_or(function.return_ty))
            })
        })
    }

    /// Whether a property of type `wanted` can hold it.
    fn fits(self, mir: &Mir, slot: TypeId) -> bool {
        let wanted = smelt_hir::type_normalize::peel_optional(&mir.types, slot).0;
        match mir.types.get(wanted) {
            Some(Type::Unknown) => return true,
            Some(Type::Union(arms)) => return arms.iter().any(|arm| self.fits(mir, *arm)),
            _ => {}
        }
        match self {
            Self::Of(held) | Self::Accessor(held) => field_access(mir, held, wanted).is_some(),
            Self::Name => mir.types.get(wanted).is_some_and(Type::is_text),
            Self::Length => matches!(mir.types.get(wanted), Some(Type::Float | Type::Int)),
            Self::Method => matches!(mir.types.get(wanted), Some(Type::Function(_))),
            Self::Prototype => true,
        }
    }
}

/// Where the class `class` has the property `field` of a shape, which is no static
/// field that a view reaches.
fn other_side_property(mir: &Mir, class: Symbol, field: &MirField) -> SideHolds {
    let text = mir.symbols.source(field.name).unwrap_or_default();
    let of_functions = smelt_stdlib::is_object_prototype_member(text)
        || matches!(text, "apply" | "arguments" | "bind" | "call" | "caller");
    match ClassMember::of(mir, class, field.name) {
        Some(member) if member.fits(mir, field.ty) => match member {
            ClassMember::Accessor(_) => SideHolds::Accessor,
            ClassMember::Of(_)
            | ClassMember::Name
            | ClassMember::Length
            | ClassMember::Method
            | ClassMember::Prototype => SideHolds::ClassValue,
        },
        None if !of_functions => SideHolds::Nowhere,
        _ => SideHolds::OutOfReach,
    }
}

/// The shapes each class is read as an object of. One with a property the class lacks
/// is left out, and gets a copy, where another shape the class is seen as has that
/// property at a type that does not fit ([`absent_edges_refused`] asks the same of a
/// record: a class is one more object, built with its statics).
fn static_side_views(
    mir: &Mir,
    edges: &BTreeSet<(usize, usize)>,
    order: &[Symbol],
    position: &HashMap<Symbol, usize>,
) -> Vec<(Symbol, Symbol)> {
    let mut found: Vec<(Symbol, Symbol)> = Vec::new();
    for_each_static_side_view(mir, |class, shape| {
        if !found.contains(&(class, shape)) {
            found.push((class, shape));
        }
    });
    let mut targets: HashMap<usize, Vec<usize>> = HashMap::new();
    for (from, to) in edges {
        targets.entry(*from).or_default().push(*to);
    }
    let stands = |(class, shape): &(Symbol, Symbol)| {
        let absent: Vec<(Symbol, TypeId)> = static_side_properties(mir, *class, *shape)
            .into_iter()
            .flatten()
            .filter(|(_, held)| *held == SideHolds::Nowhere)
            .map(|(field, _)| (field.name, field.ty))
            .collect();
        if absent.is_empty() {
            return true;
        }
        let first = found
            .iter()
            .filter(|(own, _)| own == class)
            .filter_map(|(_, seen)| position.get(seen).copied());
        reachable(first, &targets)
            .into_iter()
            .filter_map(|index| order.get(index))
            .all(|seen| fits_absent(mir, &absent, *seen))
    };
    found.iter().filter(|view| stands(view)).copied().collect()
}

/// The classes a value without a type may hold, each with the shapes such a value is
/// converted to that can view it, and every shape those lead to.
///
/// ```text
/// const held: any = Pet;  const pet: Named = held;  // `pet` is the class
/// ```
///
/// Which value reaches which conversion is not known, so each class that some value
/// without a type may hold pairs with each record made from one
/// (`crate::untyped_records`). A shape that leads to one the class has no view as is
/// left out: the conversion copies there.
fn untyped_side_views(
    mir: &Mir,
    edges: &BTreeSet<(usize, usize)>,
    order: &[Symbol],
    position: &HashMap<Symbol, usize>,
    records: &UntypedRecords,
) -> Vec<(Symbol, Symbol)> {
    let untyped = |shape: &Symbol| records.of(mir).contains(shape);
    let mut classes: HashSet<Symbol> =
        crate::class_observation::ObservedClasses::constructed_with_statics(mir)
            .into_iter()
            .map(|class| class.name)
            .collect();
    for_each_class_value(mir, |class, slot| {
        if !classes.contains(&class)
            && slot.is_none_or(|shape| !static_side_shares(mir, class, shape) || untyped(&shape))
        {
            classes.insert(class);
        }
    });
    if classes.is_empty() {
        return Vec::new();
    }
    let mut targets: HashMap<usize, Vec<usize>> = HashMap::new();
    for (from, to) in edges {
        targets.entry(*from).or_default().push(*to);
    }
    let shapes: Vec<Vec<Symbol>> = order
        .iter()
        .filter(|shape| untyped(shape))
        .filter_map(|shape| position.get(shape))
        .map(|shape| {
            reachable([*shape], &targets)
                .into_iter()
                .filter_map(|index| order.get(index).copied())
                .collect()
        })
        .collect();
    let mut found = Vec::new();
    for class in mir.classes.iter().map(|class| class.name) {
        if classes.contains(&class) {
            for led_to in &shapes {
                if led_to
                    .iter()
                    .all(|shape| static_side_shares(mir, class, *shape))
                {
                    found.extend(led_to.iter().map(|shape| (class, *shape)));
                }
            }
        }
    }
    found
}

/// Whether the record `other` declares none of the properties `absent`, or each at a
/// type that widens to the one given or is widened by it.
fn fits_absent(mir: &Mir, absent: &[(Symbol, TypeId)], other: Symbol) -> bool {
    absent.iter().all(|(name, wanted)| {
        crate::classify::record_field_type(mir, other, *name).is_none_or(|ty| {
            field_access(mir, ty, *wanted).is_some() || field_access(mir, *wanted, ty).is_some()
        })
    })
}

/// Call `found(class, target)` for every place a class is read as an object of
/// the shape `target`.
fn for_each_static_side_view(mir: &Mir, mut found: impl FnMut(Symbol, Symbol)) {
    for_each_class_value(mir, |class, slot| {
        if let Some(shape) = slot
            && static_side_shares(mir, class, shape)
        {
            found(class, shape);
        }
    });
}

/// Call `found(class, slot)` for every place a class is read as a value, `slot` being
/// the record type it is read at, if it is one.
fn for_each_class_value(mir: &Mir, mut found: impl FnMut(Symbol, Option<Symbol>)) {
    let functions = mir
        .functions
        .iter()
        .map(|function| (&function.locals, &function.blocks));
    let closures = mir
        .closures
        .iter()
        .map(|closure| (&closure.locals, &closure.blocks));
    for (locals, blocks) in functions.chain(closures) {
        let type_of = |dest: smelt_mir::LocalId| {
            let index = usize::try_from(dest.0).ok()?;
            mir.types.get(locals.get(index)?.ty)
        };
        for statement in blocks.iter().flat_map(|block| &block.statements) {
            if let smelt_mir::Statement::Assign {
                dest,
                value: smelt_mir::Rvalue::ClassValue { class, .. },
                ..
            } = statement
            {
                found(
                    *class,
                    match type_of(*dest) {
                        Some(Type::Class { name, .. }) => Some(*name),
                        _ => None,
                    },
                );
            }
        }
    }
}

/// The structural views of a program (see the module docs).
#[derive(Debug, Default)]
pub(crate) struct StructuralViews {
    /// Each class read as an object, with the view targets it is read as and
    /// those they convert on to.
    static_sides: HashMap<Symbol, Vec<Symbol>>,
    /// Those of them that a value without a type may hold on its way to such a view.
    untyped_sides: HashSet<Symbol>,
    /// Each view target with the shapes some value flow converts straight
    /// to it.
    direct_sources: HashMap<Symbol, Vec<Symbol>>,
    /// Each view target with every OTHER shape whose cell implements its
    /// trait (the shapes that reach it through conversions), in declaration
    /// order.
    implementors: HashMap<Symbol, Vec<Symbol>>,
    /// Each shape with every view target it converts to (straight, or
    /// through other views), in declaration order.
    targets: HashMap<Symbol, Vec<Symbol>>,
    /// The properties of view targets that some implementor stores at a
    /// narrower type ([`FieldAccess::Converted`]): the target's trait
    /// answers those through converting guards.
    converted_fields: HashSet<(Symbol, Symbol)>,
    /// The properties of view targets that some implementor answers by code
    /// ([`code`]), each with whether an assignment of it may run a setter.
    computed_fields: HashMap<(Symbol, Symbol), bool>,
    /// The generic pairs whose conversion stays a copy ([`Self::copies`]).
    copies: HashSet<(Symbol, Symbol)>,
    /// The classes of the instances a view answers as ones of a class above, with
    /// these classes: one object behind both.
    upcast: HashSet<Symbol>,
    /// The generic targets that can be seen at other type arguments than their
    /// object has ([`crate::view_retarget`]).
    retargets: HashSet<Symbol>,
    /// The targets behind which every record is known ([`cases`]).
    closed: HashSet<Symbol>,
    /// The targets with a trait object some `instanceof` asks for the class behind it
    /// ([`instance_of`]).
    names_class: HashSet<Symbol>,
    /// What the program does to its objects through names of another type.
    other_names: OtherNames,
    /// The records some object of which may have properties they do not declare.
    untyped_records: UntypedRecords,
    /// The slots a record is handed to that it may cross to other type arguments in.
    param_slots: ParamSlots,
}

/// The answer of [`crate::untyped_records`] for one program, found when it is asked for:
/// most programs have no view that does.
#[derive(Clone, Debug, Default)]
struct UntypedRecords(std::cell::OnceCell<HashSet<Symbol>>);

impl UntypedRecords {
    /// Those of `mir`.
    fn of(&self, mir: &Mir) -> &HashSet<Symbol> {
        self.0.get_or_init(|| crate::untyped_records::of(mir))
    }
}

/// Whether the record `name` declares type parameters.
fn is_generic(mir: &Mir, name: Symbol) -> bool {
    !record_type_params(mir, name).is_empty()
}

/// Move into `edges` every pair of `open` one of whose records is shared for
/// another reason, or through a pair already in `edges`; the others are
/// answered as copies.
///
/// A record of `viewed`, those seen at other type arguments, that is no copy shares the
/// records its functions give: the view hands on each as the one it is.
fn settle_open_edges(
    mir: &Mir,
    edges: &mut BTreeSet<(usize, usize)>,
    mut open: BTreeSet<(usize, usize)>,
    name_at: &impl Fn(usize) -> Option<Symbol>,
    (others, viewed): (&OtherNames, &HashSet<Symbol>),
) -> HashSet<(Symbol, Symbol)> {
    if open.is_empty() {
        return HashSet::new();
    }
    let mut shared = crate::classify::references_besides_views(mir, others);
    for (from, to) in edges.iter() {
        shared.extend([name_at(*from), name_at(*to)].into_iter().flatten());
    }
    loop {
        let (views, rest): (BTreeSet<_>, BTreeSet<_>) = open.into_iter().partition(|(from, to)| {
            [*from, *to]
                .into_iter()
                .filter_map(name_at)
                .any(|name| shared.contains(&name))
        });
        open = rest;
        if views.is_empty() {
            break;
        }
        for (from, to) in views {
            for name in [name_at(from), name_at(to)].into_iter().flatten() {
                shared.insert(name);
                if viewed.contains(&name) {
                    shared.extend(crate::class_widening::given_records(mir, [name]));
                }
            }
            edges.insert((from, to));
        }
    }
    open.into_iter()
        .filter_map(|(from, to)| Some((name_at(from)?, name_at(to)?)))
        .collect()
}

/// The conversions of `edges` that give a target an optional property its source
/// does not declare ([`FieldAccess::Absent`]), and that stay copies because an
/// object reaching them may hold the property at a type the target cannot answer.
///
/// ```text
/// interface Own { a: number; b: number }  interface Bare { a: number }
/// interface Opt { a: number; b?: string }
/// ```
///
/// An `Own` seen as a `Bare` has a number under `b`, and a read of `b` as an
/// `Opt` would throw. The objects of `Bare -> Opt` are those built as a record
/// that leads to `Bare`, and they are seen as every record those lead to. The
/// conversion is a view when
///
/// - each record they are built as fits the target: it declares no `b`, or one
///   that the target's widens;
/// - each class seen as one of those records fits the target in the same way: a
///   class is an object built with its statics, and is seen as every record it is
///   read as and those they lead to;
/// - each record they are seen as, where `b` may be written, declares no `b`, or
///   one that widens to the target's or is widened by it.
///
/// An untyped record (`crate::untyped_records`) refuses nothing, though its objects
/// may have a `b` of any type: they come from a place without types, or went to
/// one. The view keeps such a value (`StrayPlan::may_be_undeclared`), so a use that
/// takes any value gets it and one that needs the declared type throws.
///
/// Every edge is judged against all of `edges`. Removing one only takes objects
/// and types away from the others, so the answer for those that stay holds and
/// does not depend on an order (`proofs/src/View.antt`).
fn absent_edges_refused(
    mir: &Mir,
    edges: &BTreeSet<(usize, usize)>,
    name_at: &impl Fn(usize) -> Option<Symbol>,
    position: &HashMap<Symbol, usize>,
) -> BTreeSet<(usize, usize)> {
    let mut sources: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut targets: HashMap<usize, Vec<usize>> = HashMap::new();
    for (from, to) in edges {
        sources.entry(*to).or_default().push(*from);
        targets.entry(*from).or_default().push(*to);
    }
    let mut statics: Vec<(Symbol, Symbol)> = Vec::new();
    for_each_static_side_view(mir, |class, shape| statics.push((class, shape)));
    let records = |found: BTreeSet<usize>| found.into_iter().filter_map(name_at).collect();
    // By the source of an edge: what its objects are built as, and seen as.
    let mut known: HashMap<usize, (Vec<Symbol>, Vec<Symbol>)> = HashMap::new();
    let mut refused = BTreeSet::new();
    for edge in edges {
        let (Some(from), Some(to)) = (name_at(edge.0), name_at(edge.1)) else {
            continue;
        };
        let absent: Vec<(Symbol, TypeId)> = view_instance(mir, from, to)
            .into_iter()
            .flat_map(|instance| instance.fields)
            .filter(|field| field.held.is_none() && field.code.is_none())
            .map(|field| (field.name, field.wanted))
            .collect();
        if absent.is_empty() {
            continue;
        }
        let (built, seen) = known.entry(edge.0).or_insert_with(|| {
            let built = reachable([edge.0], &sources);
            // A class seen as one of them is seen as whatever else it is read as.
            let sides: HashSet<Symbol> = statics
                .iter()
                .filter(|(_, shape)| position.get(shape).is_some_and(|at| built.contains(at)))
                .map(|(class, _)| *class)
                .collect();
            let of_sides = statics
                .iter()
                .filter(|(class, _)| sides.contains(class))
                .filter_map(|(_, shape)| position.get(shape).copied());
            let seen = reachable(built.iter().copied().chain(of_sides), &targets);
            (records(built), records(seen))
        });
        let class_lacks = statics
            .iter()
            .any(|(class, shape)| built.contains(shape) && !static_side_shares(mir, *class, to));
        if class_lacks
            || built.iter().any(|own| *own != to && !shares(mir, *own, to))
            || seen.iter().any(|other| !fits_absent(mir, &absent, *other))
        {
            refused.insert(*edge);
        }
    }
    refused
}

/// With `SMELT_STRUCT_VIEW_TRACE` set, print the conversion `from -> to` that
/// [`absent_edges_refused`] keeps as a copy.
fn trace_refused(mir: &Mir, from: Option<Symbol>, to: Option<Symbol>) {
    if std::env::var_os("SMELT_STRUCT_VIEW_TRACE").is_none() {
        return;
    }
    let name = |symbol: Option<Symbol>| symbol.and_then(|one| mir.symbols.get(one)).unwrap_or("?");
    #[expect(
        clippy::print_stderr,
        reason = "SMELT_STRUCT_VIEW_TRACE is an opt-in developer trace"
    )]
    {
        eprintln!("struct-view-refused {} -> {}", name(from), name(to));
    }
}

/// The places `from` leads to by `next`, `from` included.
fn reachable(
    from: impl IntoIterator<Item = usize>,
    next: &HashMap<usize, Vec<usize>>,
) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    let mut pending: Vec<usize> = from.into_iter().collect();
    while let Some(current) = pending.pop() {
        if found.insert(current) {
            pending.extend(next.get(&current).into_iter().flatten());
        }
    }
    found
}

/// The code by which an object built as `source` answers properties of `target`
/// ([`code`]).
fn answering_code(mir: &Mir, source: Symbol, target: Symbol) -> impl Iterator<Item = Code> {
    view_instance(mir, source, target)
        .into_iter()
        .flat_map(|instance| instance.fields)
        .filter_map(|field| field.code)
}

/// Whether some property of `target` is no field of an object built as `source`: code
/// answers it, or what is kept beside the object.
fn reads_beside_fields(mir: &Mir, source: Symbol, target: Symbol) -> bool {
    view_instance(mir, source, target)
        .is_some_and(|instance| instance.fields.iter().any(|field| field.held.is_none()))
}

/// Call `flow(source, slot)` for an argument handed to a parameter `x: T` of a
/// generic closure and what each other argument has at `T`: `add(items, item)` puts
/// the `item` among the `items`.
fn for_each_generic_closure_flow(mir: &Mir, flow: &mut impl FnMut(TypeId, TypeId)) {
    use smelt_mir::{Operand, Place, Rvalue, Statement};
    for body in mir.bodies() {
        let type_of = |operand: &Operand| {
            let Some(Place::Local(local)) = operand.place() else {
                return None;
            };
            body.local_decl(*local).map(|decl| decl.ty)
        };
        for statement in body.blocks.iter().flat_map(|block| &block.statements) {
            let Statement::Assign {
                value: Rvalue::ClosureCall { callee, args },
                ..
            } = statement
            else {
                continue;
            };
            let Some(Type::Function(function)) = type_of(callee).and_then(|ty| mir.types.get(ty))
            else {
                continue;
            };
            for (index, param) in function.params.iter().enumerate() {
                let (Some(Type::TypeParam { name }), Some(source)) =
                    (mir.types.get(*param), args.get(index).and_then(type_of))
                else {
                    continue;
                };
                for (other, declared) in function.params.iter().enumerate() {
                    if other == index {
                        continue;
                    }
                    let bound = crate::generic_bindings::collect_bindings_from_types_in_scope(
                        mir,
                        &[*name],
                        &[*declared],
                        &[args.get(other).and_then(type_of)],
                        &HashSet::new(),
                        &|ty| crate::union_storage::union_is_concrete(mir, ty, &|_| false),
                    );
                    if let Some(crate::generic_bindings::TypeParamBinding::Concrete(slot)) =
                        bound.get(*name)
                    {
                        flow(source, slot);
                    }
                }
            }
        }
    }
}

impl StructuralViews {
    /// Plan the views of `mir`: one `source -> target` conversion per value
    /// flow between two shapes that [`shares`].
    pub(crate) fn plan(mir: &Mir) -> Self {
        Self::plan_at(mir, &HashSet::new())
    }

    /// [`Self::plan`], where the type parameters `erased` are known to be no Rust generics
    /// ([`param_slots`]).
    pub(crate) fn plan_at(mir: &Mir, erased: &HashSet<Symbol>) -> Self {
        let mut edges: BTreeSet<(usize, usize)> = BTreeSet::new();
        // Every record type in declaration order: the object shapes, then
        // the classes a view can be built over that are not also listed as a
        // shape.
        let mut order: Vec<Symbol> = mir
            .interfaces
            .iter()
            .map(|interface| interface.name)
            .collect();
        let listed: HashSet<Symbol> = order.iter().copied().collect();
        order.extend(
            mir.classes
                .iter()
                .map(|class| class.name)
                .filter(|name| !listed.contains(name)),
        );
        let position: HashMap<Symbol, usize> = order
            .iter()
            .enumerate()
            .map(|(index, name)| (*name, index))
            .collect();
        // The edges a pair adds depend on the pair alone: each is judged once,
        // however many value flows carry it.
        let mut judged: HashSet<(Symbol, Symbol)> = HashSet::new();
        // Pairs with a generic record, or answered in part by methods: a view only
        // where someone could tell it from a copy (the module docs, "Generic records"
        // and "Class instances as sources").
        let mut open_edges: BTreeSet<(usize, usize)> = BTreeSet::new();
        let subclasses = Subclasses::of(mir);
        let facts = RecordFacts::default();
        let assigned = code::Assigned::of(mir);
        let wrapped = crate::view_retarget::wrapped_records(mir);
        let mut param_slots = ParamSlots::of(
            crate::view_retarget::classes_seen_whole(mir, &wrapped)
                .into_iter()
                .chain(wrapped.iter().copied())
                .collect(),
        );
        let mut see_flow = |source: TypeId, slot: TypeId| {
            let mut at_params = |held, wanted| param_slots.crosses(mir, (held, wanted), erased);
            let mut see_pair = |from: Symbol, to: Symbol| {
                if !judged.insert((from, to)) {
                    return;
                }
                // One record at other type arguments: its handle is wrapped
                // (`crate::view_retarget`).
                if from == to {
                    if wrapped.contains(&to)
                        && let Some(index) = position.get(&to)
                    {
                        open_edges.insert((*index, *index));
                    }
                    return;
                }
                // A value of a class with subclasses may be an instance of
                // any of them: each one's cell is viewed as `to` too.
                let below = subclasses.descendants(from);
                if shares(mir, from, to)
                    && below.iter().all(|cell| lends_as_base(mir, *cell, from, to))
                {
                    let cells: Vec<Symbol> = std::iter::once(from).chain(below).collect();
                    let mut answers = cells
                        .iter()
                        .flat_map(|cell| answering_code(mir, *cell, to))
                        .peekable();
                    let asked = answers.peek().is_some();
                    // A copy would copy the records it holds, and theirs, and the value a
                    // getter answers.
                    let always = !nested::names(mir, from, to).is_empty()
                        || !nested::ancestors(mir, from, to).is_empty()
                        || answers.any(Code::is_getter);
                    for cell in cells {
                        if let (Some(from_index), Some(to_index)) =
                            (position.get(&cell), position.get(&to))
                        {
                            let edge = (*from_index, *to_index);
                            if (asked || is_generic(mir, cell) || is_generic(mir, to)) && !always {
                                open_edges.insert(edge);
                            } else {
                                edges.insert(edge);
                            }
                        }
                    }
                }
            };
            let see = (&mut at_params, &mut see_pair);
            for_each_record_pair(mir, &facts, source, slot, 0, see);
        };
        crate::classify::for_each_value_flow_into_parts(mir, &mut see_flow);
        for_each_generic_closure_flow(mir, &mut see_flow);
        // A view of a generic class sees the records in its fields so too, and a view of
        // either kind of record those that its functions give.
        let mut viewed =
            crate::class_widening::viewed_records(mir, param_slots.crossed_classes(mir));
        let seen_again = open_edges
            .iter()
            .filter(|(from, to)| from == to)
            .filter_map(|(index, _)| order.get(*index).copied());
        viewed.extend(crate::class_widening::given_records(mir, seen_again));
        open_edges.extend(
            viewed
                .iter()
                .copied()
                .filter(|record| wrapped.contains(record))
                .filter_map(|record| position.get(&record).map(|index| (*index, *index))),
        );
        let name_at = |index: usize| order.get(index).copied();
        for refused in absent_edges_refused(
            mir,
            &edges.union(&open_edges).copied().collect(),
            &name_at,
            &position,
        ) {
            trace_refused(mir, name_at(refused.0), name_at(refused.1));
            edges.remove(&refused);
            open_edges.remove(&refused);
        }
        let other_names = OtherNames::of(mir);
        let copies = settle_open_edges(
            mir,
            &mut edges,
            open_edges,
            &name_at,
            (&other_names, &viewed),
        );
        let records = nested::Records {
            mir,
            order: &order,
            position: &position,
            subclasses: &subclasses,
        };
        if records.add_edges(&mut edges) {
            for refused in absent_edges_refused(mir, &edges, &name_at, &position) {
                trace_refused(mir, name_at(refused.0), name_at(refused.1));
                edges.remove(&refused);
            }
        }
        let asked: BTreeSet<(usize, usize)> = edges
            .iter()
            .copied()
            .filter(|(from, to)| {
                name_at(*from)
                    .zip(name_at(*to))
                    .is_some_and(|(source, target)| reads_beside_fields(mir, source, target))
            })
            .collect();
        let answers = |source, target| {
            view_instance(mir, source, target)
                .is_some_and(|instance| !assigned.replaces_method(mir, &instance))
        };
        records.drop_unanswered(&mut edges, &asked, &answers);
        let mut direct_sources: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
        for (from, to) in &edges {
            if let (Some(source), Some(target)) = (name_at(*from), name_at(*to)) {
                let sources = direct_sources.entry(target).or_default();
                if source != target {
                    sources.push(source);
                }
            }
        }
        // A class read as an object makes its slot's shape a target too.
        let mut static_sides: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
        let untyped_records = UntypedRecords::default();
        let recovered = untyped_side_views(mir, &edges, &order, &position, &untyped_records);
        let untyped_sides = recovered.iter().map(|(class, _)| *class).collect();
        let read = static_side_views(mir, &edges, &order, &position);
        for (class, target) in read.into_iter().chain(recovered) {
            direct_sources.entry(target).or_default();
            static_sides.entry(class).or_default().push(target);
        }
        // Every shape that reaches a target through conversions implements
        // the target's trait: a `Point` viewed as a `Named` and converted on
        // to a `Labelled` is still that `Point`'s cell.
        let mut implementors: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
        for target in direct_sources.keys() {
            let mut reached: HashSet<Symbol> = HashSet::new();
            let mut pending = vec![*target];
            while let Some(current) = pending.pop() {
                for source in direct_sources.get(&current).into_iter().flatten() {
                    if *source != *target && reached.insert(*source) {
                        pending.push(*source);
                    }
                }
            }
            let mut ordered: Vec<Symbol> = reached.into_iter().collect();
            ordered.sort_by_key(|name| position.get(name).copied());
            implementors.insert(*target, ordered);
        }
        let mut targets: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
        let mut upcast: HashSet<Symbol> = HashSet::new();
        for (target, sources) in &implementors {
            for source in sources {
                targets.entry(*source).or_default().push(*target);
                for (own, above) in nested::ancestors(mir, *source, *target) {
                    upcast.insert(own);
                    upcast.insert(above);
                }
            }
        }
        for found in targets.values_mut() {
            found.sort_by_key(|name| position.get(name).copied());
        }
        for found in static_sides.values_mut() {
            let further: Vec<Symbol> = found
                .iter()
                .filter_map(|target| targets.get(target))
                .flatten()
                .copied()
                .collect();
            found.extend(further);
            found.sort_by_key(|name| position.get(name).copied());
            found.dedup();
        }
        let mut converted_fields = HashSet::new();
        // A static is no field of a cell to lend, so every access converts.
        for target in static_sides.values().flatten() {
            let shape = is_viewable_shape(mir, *target);
            converted_fields.extend(
                shape
                    .into_iter()
                    .flat_map(|found| viewed_properties(mir, found))
                    .map(|field| (*target, field.name)),
            );
        }
        let mut computed_fields: HashMap<(Symbol, Symbol), bool> = static_sides
            .iter()
            .flat_map(|(class, seen)| seen.iter().map(move |target| (*class, *target)))
            .flat_map(|(class, target)| {
                static_side_properties(mir, class, target)
                    .into_iter()
                    .flatten()
                    .filter(|(_, held)| *held == SideHolds::Accessor)
                    .map(move |(field, _)| ((target, field.name), true))
            })
            .collect();
        for (target, sources) in &implementors {
            for source in sources {
                let instance = view_instance(mir, *source, *target);
                for field in instance.into_iter().flat_map(|found| found.fields) {
                    if let Some(by) = field.code {
                        let assigns = computed_fields
                            .entry((*target, field.name))
                            .or_insert(false);
                        *assigns |= by.is_getter();
                    }
                }
            }
            let Some(shape) = is_viewable_shape(mir, *target) else {
                continue;
            };
            for wanted in viewed_properties(mir, shape) {
                if crate::accessor_prelude::is_accessor_field(mir, *target, wanted.name) {
                    computed_fields.insert((*target, wanted.name), true);
                    converted_fields.insert((*target, wanted.name));
                }
                let keyed = crate::presence_storage::is_presence_field(mir, *target, wanted.name);
                let converted = sources.iter().any(|source| {
                    (keyed
                        && !crate::presence_storage::is_presence_field(mir, *source, wanted.name))
                        || view_instance(mir, *source, *target).is_some_and(|instance| {
                            instance.fields.iter().any(|field| {
                                field.name == wanted.name
                                    && field.access(mir) != Some(FieldAccess::Lent)
                            })
                        })
                });
                if converted {
                    converted_fields.insert((*target, wanted.name));
                }
            }
        }
        let closed: HashSet<Symbol> = implementors
            .iter()
            .filter(|(target, sources)| {
                std::iter::once(*target)
                    .chain(sources.iter())
                    .all(|record| !is_generic(mir, *record))
            })
            .map(|(target, _)| *target)
            .collect();
        let mut retargets: HashSet<Symbol> = direct_sources
            .keys()
            .copied()
            .filter(|target| wrapped.contains(target))
            .collect();
        let mut views = Self {
            static_sides,
            untyped_sides,
            direct_sources,
            implementors,
            targets,
            converted_fields,
            computed_fields,
            copies,
            upcast,
            retargets: HashSet::new(),
            names_class: instance_of::tested_types(mir)
                .into_iter()
                .filter(|record| !closed.contains(record))
                .collect(),
            closed,
            other_names,
            untyped_records,
            param_slots,
        };
        crate::view_retarget::settle(mir, &views, &mut retargets);
        for target in &retargets {
            for property in crate::view_retarget::converted_properties(mir, *target) {
                views.converted_fields.insert((*target, property));
            }
        }
        views.retargets = retargets;
        views
    }

    /// The types that a record is seen at because a function erases the type parameters
    /// its slot names.
    pub(crate) fn erased_instances(&self) -> impl Iterator<Item = TypeId> + '_ {
        self.param_slots.crossed()
    }

    /// The classes an object of which is seen at other type arguments because a function
    /// erases the type parameters its slot names.
    pub(crate) fn erased_classes<'plan>(
        &'plan self,
        mir: &'plan Mir,
    ) -> impl Iterator<Item = Symbol> + 'plan {
        self.param_slots.crossed_classes(mir)
    }

    /// Whether an object of `class` is seen at other type arguments with all it holds.
    pub(crate) fn sees_class_whole(&self, class: Symbol) -> bool {
        self.param_slots.sees_whole(class)
    }

    /// Whether a record is handed to a slot over a type parameter that would need a
    /// crossing this plan does not have if the parameter were no Rust generic.
    pub(crate) fn has_waiting(&self, mir: &Mir) -> bool {
        self.param_slots.has_waiting(mir)
    }

    /// Whether a record is handed to a slot that has other type arguments with the type
    /// parameters `erased`, and this plan does not know.
    pub(crate) fn waits_for(&self, mir: &Mir, erased: &HashSet<Symbol>) -> bool {
        self.param_slots.wait_for(mir, erased)
    }

    /// Whether a container is stored to at another type than its own.
    pub(crate) const fn has_wider_names(&self) -> bool {
        self.other_names.store_wider
    }

    /// What the program does to its objects through names of another type.
    pub(crate) const fn other_names(&self) -> &OtherNames {
        &self.other_names
    }

    /// [`crate::untyped_records`] of `mir`, the program these are the views of.
    pub(crate) fn untyped_records(&self, mir: &Mir) -> &HashSet<Symbol> {
        self.untyped_records.of(mir)
    }

    /// Whether a handle of the view target `name` may wrap one at other type
    /// arguments ([`crate::view_retarget`]).
    pub(crate) fn retargets(&self, name: Symbol) -> bool {
        self.retargets.contains(&name)
    }

    /// Whether a handle that does has a list to convert.
    pub(crate) fn wraps_a_list(&self, mir: &Mir) -> bool {
        self.retargets.iter().any(|target| {
            crate::view_retarget::handed_properties(mir, *target)
                .iter()
                .any(|(_, ty)| match mir.types.get(*ty) {
                    Some(Type::Optional(held, _)) => {
                        matches!(mir.types.get(*held), Some(Type::List(_)))
                    }
                    declared => matches!(declared, Some(Type::List(_))),
                })
        })
    }

    /// Whether any handle may ([`Self::retargets`]): the wrapper holds the
    /// conversions of its arguments, converted properties or none.
    pub(crate) fn has_retargets(&self) -> bool {
        !self.retargets.is_empty()
    }

    /// Whether the handles of the view target `name` hold an enum of the records behind
    /// it ([`cases`]), and not a trait object.
    pub(crate) fn is_closed(&self, name: Symbol) -> bool {
        self.closed.contains(&name)
    }

    /// Whether the trait of the view target `name` has [`instance_of::CLASS_METHOD`].
    pub(crate) fn names_class(&self, name: Symbol) -> bool {
        self.names_class.contains(&name)
    }

    /// Whether a value of `source` handed to a slot of `target` is copied into
    /// it with no way to tell: neither record is written, compared or
    /// otherwise shared, so a copy and the object itself read alike.
    pub(crate) fn copies(&self, source: Symbol, target: Symbol) -> bool {
        self.copies.contains(&(source, target))
    }

    /// Whether the view target `target` answers its property `field`
    /// through converting guards, because some implementor stores it at a
    /// narrower type.
    pub(crate) fn converts_field(&self, target: Symbol, field: Symbol) -> bool {
        self.converted_fields.contains(&(target, field))
    }

    /// Whether the accessors of the property `field` of the view target `target`
    /// take the shared handle, because some object runs code to answer it
    /// ([`code`]).
    pub(crate) fn computes_field(&self, target: Symbol, field: Symbol) -> bool {
        self.computed_fields.contains_key(&(target, field))
    }

    /// Whether every class that answers the property `field` of the view target
    /// `target` by code does so by a method.
    pub(crate) fn calls_field(&self, target: Symbol, field: Symbol) -> bool {
        self.computed_fields.get(&(target, field)) == Some(&false)
    }

    /// Whether an assignment of the property `field` through the view target
    /// `target` may run a setter.
    pub(crate) fn assigns_field(&self, target: Symbol, field: Symbol) -> bool {
        self.computed_fields.get(&(target, field)) == Some(&true)
    }

    /// Whether any view converts a property ([`Self::converts_field`]): the
    /// field guards and the erased carrier's checked store are then part of
    /// the runtime.
    pub(crate) fn has_converted_fields(&self) -> bool {
        !self.converted_fields.is_empty()
    }

    /// Whether a view stores what it is assigned through the erased value
    /// ([`narrowed_value_text`]): a value of the property's wider type that is
    /// none of the field's is converted by the erased runtime.
    pub(crate) fn stores_through_the_erased(&self, mir: &Mir) -> bool {
        !self.static_sides.is_empty()
            || self.implementors.iter().any(|(target, sources)| {
                sources.iter().any(|source| {
                    view_instance(mir, *source, *target).is_some_and(|instance| {
                        instance.fields.iter().any(|field| {
                            field.code.is_none()
                                && field
                                    .held
                                    .is_some_and(|held| narrows_erased(mir, held, field.wanted))
                        })
                    })
                })
            })
    }

    /// Whether `name` is a view target: its handle holds a trait object.
    pub(crate) fn is_target(&self, name: Symbol) -> bool {
        self.direct_sources.contains_key(&name)
    }

    /// Whether a value of shape `source` converts to the view target
    /// `target` in place (directly or through other views).
    pub(crate) fn converts(&self, source: Symbol, target: Symbol) -> bool {
        self.implementors
            .get(&target)
            .is_some_and(|found| found.contains(&source))
    }

    /// The other shapes whose cell implements `target`'s trait, in
    /// declaration order.
    pub(crate) fn implementors(&self, target: Symbol) -> &[Symbol] {
        self.implementors.get(&target).map_or(&[], Vec::as_slice)
    }

    /// Whether the class `class` read as an object is viewed as `target`.
    pub(crate) fn views_static_side(&self, class: Symbol, target: Symbol) -> bool {
        self.static_sides
            .get(&class)
            .is_some_and(|found| found.contains(&target))
    }

    /// The classes read as an object that a value without a type may hold on its way
    /// there: the class value says which class it is.
    pub(crate) const fn untyped_sides(&self) -> &HashSet<Symbol> {
        &self.untyped_sides
    }

    /// Every class read as an object, by name, with the shapes it is viewed as.
    pub(crate) fn static_sides(&self) -> impl Iterator<Item = (Symbol, &[Symbol])> {
        self.static_sides
            .iter()
            .map(|(class, shapes)| (*class, shapes.as_slice()))
    }

    /// The classes viewed as `target`, by name, each with whether `target` is
    /// the first of its views.
    pub(crate) fn static_sides_of(&self, mir: &Mir, target: Symbol) -> Vec<(Symbol, bool)> {
        mir.classes
            .iter()
            .filter_map(|class| {
                let found = self.static_sides.get(&class.name)?;
                found
                    .contains(&target)
                    .then(|| (class.name, found.first() == Some(&target)))
            })
            .collect()
    }

    /// Whether a handle of the generic view target `target` may hold a cell its
    /// own type arguments do not name: another generic record's, or its own at
    /// the arguments it was built at.
    pub(crate) fn holds_unnamed_cells(&self, mir: &Mir, target: Symbol) -> bool {
        self.retargets(target)
            && self
                .implementors(target)
                .iter()
                .any(|source| !record_type_params(mir, *source).is_empty())
    }

    /// Every view target `source` converts to, in declaration order.
    pub(crate) fn targets(&self, source: Symbol) -> &[Symbol] {
        self.targets.get(&source).map_or(&[], Vec::as_slice)
    }

    /// Every shape that takes part in a view, as a source or as a target:
    /// the records `classify::reference_classes` lifts for it.
    pub(crate) fn participants(&self) -> impl Iterator<Item = Symbol> + '_ {
        self.direct_sources
            .keys()
            .chain(self.targets.keys())
            .chain(&self.upcast)
            .copied()
    }
}

/// The accessor names of one property of a view trait: the shared borrow and
/// the mutable one.
pub(crate) struct AccessorNames {
    /// `fn <get>(&self) -> Ref<'_, F>`.
    pub(crate) get: String,
    /// `fn <get_mut>(&self) -> RefMut<'_, F>`.
    pub(crate) get_mut: String,
    /// `fn <set>(self: Rc<Self>, value: F)`, of a property whose assignment may run
    /// a setter.
    pub(crate) set: String,
    /// `fn <call>(self: Rc<Self>, ..)`, of a method some class answers
    /// ([`StructuralViews::calls_field`]).
    pub(crate) call: Option<String>,
    /// Whether the accessors take the shared handle: those of a trait object do for a
    /// property some class computes ([`StructuralViews::computes_field`]).
    pub(crate) computed: bool,
    /// Whether the trait has the assignment ([`StructuralViews::assigns_field`]).
    pub(crate) assigned: bool,
}

impl AccessorNames {
    /// The view of the handle `base` as the accessors take it.
    fn receiver(&self, base: &str) -> String {
        if self.computed {
            format!("{base}.0.clone()")
        } else {
            format!("{base}.0")
        }
    }

    /// The shared borrow of the property through the handle `base`.
    pub(crate) fn read_call(&self, base: &str) -> String {
        format!("{}.{}()", self.receiver(base), self.get)
    }

    /// The statement assigning `value` to the property through the handle `base`.
    pub(crate) fn assign_call(&self, base: &str, value: &str) -> String {
        format!("{}.{}({value});", self.receiver(base), self.set)
    }

    /// The call of the method through the handle `base` with the arguments `args`,
    /// when it needs no function value. The handle is bound first: the method may
    /// assign the variable that held it.
    pub(crate) fn method_call(&self, base: &str, args: &str) -> Option<String> {
        let call = self.call.as_ref()?;
        Some(format!(
            "{{ let smelt_viewed = {base}.0.clone(); smelt_viewed.{call}({args}) }}"
        ))
    }

    /// The mutable borrow of the property through the handle `base`, which
    /// passes the object's cell when a write may `leave` a value there that
    /// its field cannot hold (`crate::stray_storage`).
    pub(crate) fn write_call(&self, base: &str, leave: bool) -> String {
        let cell = if leave {
            format!("{base}.0.clone().smelt_any()")
        } else {
            String::new()
        };
        format!("(*{}.{}({cell}))", self.receiver(base), self.get_mut)
    }
}

/// The trait methods every view trait declares besides its accessors.
const RESERVED_METHODS: &[&str] = &[
    "smelt_any",
    "smelt_address",
    "smelt_debug",
    "smelt_handles",
    "smelt_identity",
    crate::protocol_objects::OBJECT_METHOD,
    "smelt_root",
    instance_of::CLASS_METHOD_NAME,
    "into_smelt_unknown_as_concrete",
];

/// The accessor names of the properties `fields` of the view target `target`, by
/// field symbol.
///
/// A property `label` is read through `label()` and written through
/// `label_mut()`, or assigned through `label_set()` when that may run a setter. When two of those names would meet (a record declaring both
/// `label` and `label_mut`, or a property named like one of the trait's own
/// methods) every accessor of that trait takes the `smelt_field_` prefix
/// instead, which no planned field name carries.
pub(crate) fn accessor_names(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    target: Symbol,
    fields: &[MirField],
) -> HashMap<Symbol, AccessorNames> {
    let views = context.structural_views();
    let plain = |field: &MirField| context.names().field_text(mir, field.name);
    let named = |prefix: &str| -> HashMap<Symbol, AccessorNames> {
        fields
            .iter()
            .filter(|field| field.visibility.is_own_property())
            .map(|field| {
                let ident = plain(field);
                let bare = ident.strip_prefix("r#").unwrap_or(&ident);
                let get = if prefix.is_empty() {
                    ident.clone()
                } else {
                    format!("{prefix}{bare}")
                };
                (
                    field.name,
                    AccessorNames {
                        get_mut: format!("{prefix}{bare}_mut"),
                        set: format!("{prefix}{bare}_set"),
                        computed: views.computes_field(target, field.name)
                            && !views.is_closed(target),
                        assigned: views.assigns_field(target, field.name),
                        call: (views.calls_field(target, field.name)
                            && called_function(mir, field.ty).is_some())
                        .then(|| format!("{prefix}{bare}_call")),
                        get,
                    },
                )
            })
            .collect()
    };
    let direct = named("");
    let mut seen: HashSet<&str> = RESERVED_METHODS.iter().copied().collect();
    let clash = direct.values().any(|names| {
        names.assigned && !seen.insert(names.set.as_str())
            || names
                .call
                .as_ref()
                .is_some_and(|call| !seen.insert(call.as_str()))
            || !seen.insert(names.get.strip_prefix("r#").unwrap_or(&names.get))
            || !seen.insert(names.get_mut.as_str())
            || names.get.starts_with("smelt_as_")
            || names.get.starts_with("r#smelt_as_")
            || names.get.starts_with("smelt_store_")
    });
    if clash { named("smelt_field_") } else { direct }
}

/// The function a property declared at `ty` always holds.
fn called_function(mir: &Mir, ty: TypeId) -> Option<&smelt_hir::FunctionType> {
    match mir.types.get(ty) {
        Some(Type::Function(function)) => Some(function),
        _ => None,
    }
}

/// The type parameters `name` declares in Rust, `<T>` or nothing.
pub(crate) fn own_generics_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    name: Symbol,
) -> Result<String, crate::EmitError> {
    if let Some(class) = crate::classes::find_class(mir, name) {
        return crate::classes::class_type_params_text(mir, context, class);
    }
    mir.interfaces
        .iter()
        .find(|interface| interface.name == name)
        .map_or_else(
            || Ok(String::new()),
            |interface| crate::classes::interface_type_params_text(mir, context, interface),
        )
}

/// [`own_generics_text`] with the bounds an `impl` over them needs.
pub(crate) fn own_impl_generics_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    name: Symbol,
) -> Result<String, crate::EmitError> {
    if let Some(class) = crate::classes::find_class(mir, name) {
        return crate::classes::class_impl_generics_text(mir, context, class);
    }
    mir.interfaces
        .iter()
        .find(|interface| interface.name == name)
        .map_or_else(
            || Ok(String::new()),
            |interface| crate::classes::interface_impl_generics_text(mir, context, interface),
        )
}

/// The type arguments of the view target `target` for a value of `source`, in
/// `source`'s own type parameters.
///
/// `None` when `source` is not a view source of it.
pub(crate) fn instance_args(mir: &Mir, source: Symbol, target: Symbol) -> Option<Vec<TypeId>> {
    if source != target {
        return view_instance(mir, source, target).map(|instance| instance.args);
    }
    record_type_params(mir, target)
        .into_iter()
        .map(|name| mir.types.lookup(&Type::TypeParam { name }))
        .collect()
}

/// [`instance_args`] as Rust, `<f64>` or nothing.
pub(crate) fn instance_args_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    source: Symbol,
    target: Symbol,
) -> Result<String, crate::EmitError> {
    let args = instance_args(mir, source, target).ok_or_else(|| {
        crate::EmitError::new("a record is converted to a view target it is no instance of")
    })?;
    let scope: HashSet<Symbol> = record_type_params(mir, source).into_iter().collect();
    let rendered = crate::emitter::record_absence::listed_args(
        mir,
        context,
        target,
        &args,
        &crate::type_substitution::TypeSubstitution::lexical(&scope),
    )?;
    let carried = context
        .type_param_elision()
        .retain_carried(target, rendered);
    Ok(if carried.is_empty() {
        String::new()
    } else {
        format!("<{}>", carried.join(", "))
    })
}

/// The Rust type of `ty` where the type parameters `scope` are declared.
pub(crate) fn scoped_type_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    ty: TypeId,
    scope: &HashSet<Symbol>,
) -> Result<String, crate::EmitError> {
    crate::emitter::FunctionEmitter::type_text_for_with_scoped_type_params(
        mir,
        context,
        ty,
        &crate::type_substitution::TypeSubstitution::lexical(scope),
    )
}

/// The declaration of `target`'s view (see the module docs): an enum of the records
/// behind it ([`cases`]), or the trait each of them implements.
///
/// `field_types` gives each of `target`'s properties its rendered Rust type,
/// in declaration order. `erases` is whether the crate carries the erased
/// runtime, so the view has the erasure method.
pub(crate) fn view_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    target: Symbol,
    (fields, field_types): (&[MirField], &[String]),
    erases: bool,
) -> Result<String, crate::EmitError> {
    if context.structural_views().is_closed(target) {
        cases_text(mir, context, target, (fields, field_types), erases)
    } else {
        view_trait_text(mir, context, target, (fields, field_types), erases)
    }
}

/// The trait of the view `target` and its impl for the cell of every record behind it.
fn view_trait_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    target: Symbol,
    (fields, field_types): (&[MirField], &[String]),
    erases: bool,
) -> Result<String, crate::EmitError> {
    let view = view_trait_name(context.names().type_name(target)?.as_str());
    let views = context.structural_views();
    let generics = own_generics_text(mir, context, target)?;
    let declared = declared_methods(mir, context, target, (fields, field_types), erases)?;
    let items: Vec<String> = declared.iter().map(Declared::item).collect();
    let mut text = format!(
        "#[allow(dead_code, non_snake_case)]\ntrait {view}{generics} {{ {} }}",
        items.join(" ")
    );
    for concrete in std::iter::once(&target).chain(views.implementors(target)) {
        let methods = record_methods(
            mir,
            context,
            (target, *concrete),
            (fields, field_types),
            (Form::Trait(&view), erases),
        )?;
        let name = context.names().type_name(*concrete)?;
        text.push_str(&trait_impl_text(
            &format!(
                "{} {view}{}",
                own_impl_generics_text(mir, context, *concrete)?,
                instance_args_text(mir, context, *concrete, target)?
            ),
            &crate::record_cell::cell_type(
                name.as_str(),
                &own_generics_text(mir, context, *concrete)?,
            ),
            &methods,
        ));
    }
    for side in views.static_sides_of(mir, target) {
        let name = static_side_name(context.names().type_name(side.0)?.as_str());
        let methods = static_side_methods(
            mir,
            context,
            (side.0, target),
            (fields, field_types),
            (Form::Trait(&view), erases),
        )?;
        if side.1 {
            text.push('\n');
            text.push_str(&static_side_declaration(mir, context, side.0, &name)?);
        }
        text.push_str(&trait_impl_text(&format!(" {view}"), &name, &methods));
    }
    Ok(text)
}

/// The enum of the view `target` with a case for every record behind it.
fn cases_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    target: Symbol,
    (fields, field_types): (&[MirField], &[String]),
    erases: bool,
) -> Result<String, crate::EmitError> {
    let view = view_trait_name(context.names().type_name(target)?.as_str());
    let views = context.structural_views();
    let counts = crate::emitter::weak_receiver::holds_others_closures(mir, context, target);
    let mut declared = declared_methods(mir, context, target, (fields, field_types), erases)?;
    declared.extend(cases::shared_methods(counts));
    let mut found = Vec::new();
    let mut sides_text = String::new();
    for concrete in std::iter::once(&target).chain(views.implementors(target)) {
        let name = context.names().type_name(*concrete)?.as_str().to_owned();
        let methods = record_methods(
            mir,
            context,
            (target, *concrete),
            (fields, field_types),
            (Form::Case(&name), erases),
        )?;
        found.push(Case {
            cell: crate::record_cell::cell_type(&name, ""),
            name,
            methods,
        });
    }
    for side in views.static_sides_of(mir, target) {
        let name = static_side_name(context.names().type_name(side.0)?.as_str());
        let methods = static_side_methods(
            mir,
            context,
            (side.0, target),
            (fields, field_types),
            (Form::Case(&name), erases),
        )?;
        if side.1 {
            sides_text.push_str(&static_side_declaration(mir, context, side.0, &name)?);
            sides_text.push('\n');
        }
        found.push(Case {
            cell: name.clone(),
            name,
            methods,
        });
    }
    for case in &mut found {
        case.methods.extend(cases::shared_method_bodies(counts));
    }
    Ok(format!(
        "{sides_text}{}",
        cases::enum_text(&view, &declared, &found)?
    ))
}

/// `impl{head} for {cell}` with `methods`, on lines of its own.
fn trait_impl_text(head: &str, cell: &str, methods: &[Method]) -> String {
    let items: Vec<String> = methods.iter().map(Method::item).collect();
    format!(
        "\n#[allow(non_snake_case)]\nimpl{head} for {cell} {{ {} }}",
        items.join(" ")
    )
}

/// The type a handle of the view target `target` holds, at the type arguments `args`:
/// `Rc<dyn NamedSmeltView>`, or `NamedSmeltView` where that is an enum.
pub(crate) fn held_type_text(
    context: &crate::emitter::EmitContext,
    target: Symbol,
    args: &str,
) -> Result<String, crate::EmitError> {
    let view = view_trait_name(context.names().type_name(target)?.as_str());
    Ok(if context.structural_views().is_closed(target) {
        view
    } else {
        format!("::std::rc::Rc<dyn {view}{args}>")
    })
}

/// The methods of `target`'s view.
fn declared_methods(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    target: Symbol,
    (fields, field_types): (&[MirField], &[String]),
    erases: bool,
) -> Result<Vec<Declared>, crate::EmitError> {
    let names = accessor_names(mir, context, target, fields);
    let mut methods = Vec::new();
    for (field, field_type) in fields.iter().zip(field_types) {
        let Some(accessors) = names.get(&field.name) else {
            continue;
        };
        let (read, write) =
            accessor_signatures(context, (target, field.name), accessors, field_type);
        methods.extend([Declared::required(read), Declared::required(write)]);
        methods.extend(
            assignment_text(mir, context, (target, field), accessors)?.map(Declared::with_default),
        );
        if let (Some(call), Some(function)) = (&accessors.call, called_function(mir, field.ty)) {
            methods.push(Declared::with_default(
                code::generated_item(mir, context)?.viewed_method_text(
                    function,
                    call,
                    &accessors.get,
                )?,
            ));
        }
        if context.strays().leaves(target, field.name) {
            methods.push(Declared::required(crate::stray_storage::store_signature(
                &accessors.get_mut,
            )));
        }
    }
    methods.extend([
        Declared::required(ANY_METHOD),
        Declared::required(DEBUG_METHOD),
    ]);
    methods.extend(
        crate::emitter::weak_receiver::closure_check_declaration(mir, context, target)
            .map(Declared::with_default),
    );
    if erases {
        methods.push(Declared::required(ERASE_METHOD));
    }
    if context.structural_views().names_class(target) {
        methods.push(Declared::required(instance_of::CLASS_METHOD));
    }
    if crate::protocol_objects::are_kept(context) {
        methods.push(Declared::required(
            crate::protocol_objects::OBJECT_SIGNATURE,
        ));
    }
    if wrapped(context, target, erases) {
        methods.extend(
            crate::view_retarget::TRAIT_METHODS
                .iter()
                .map(|signature| Declared::required(*signature)),
        );
    }
    for further in context.structural_views().targets(target) {
        methods.push(Declared::required(upcast_signature(
            mir, context, target, *further,
        )?));
    }
    Ok(methods)
}

/// The method that answers the cell itself.
const ANY_METHOD: &str =
    "fn smelt_any(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn ::std::any::Any>";

/// The method that prints the record the object was built as.
const DEBUG_METHOD: &str =
    "fn smelt_debug(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result";

/// The method that erases the object as the record it was built as.
const ERASE_METHOD: &str =
    "fn into_smelt_unknown_as_concrete(self: ::std::rc::Rc<Self>) -> SmeltUnknown";

/// The method that answers an object of the record `source` as what a handle of the
/// view target `target` holds.
fn upcast_signature(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    source: Symbol,
    target: Symbol,
) -> Result<String, crate::EmitError> {
    let args = instance_args_text(mir, context, source, target)?;
    Ok(format!(
        "fn {}(self: ::std::rc::Rc<Self>) -> {}",
        upcast_method_name(context.names().type_name(target)?.as_str()),
        held_type_text(context, target, &args)?
    ))
}

/// The two accessors of the property `field` of `target`, which answer a
/// `field_type`, as its trait declares them.
fn accessor_signatures(
    context: &crate::emitter::EmitContext,
    (target, field): (Symbol, Symbol),
    accessors: &AccessorNames,
    field_type: &str,
) -> (String, String) {
    let (read, write) = guard_types(context, target, field);
    let (this, lent) = if accessors.computed {
        ("self: ::std::rc::Rc<Self>", "'static")
    } else {
        ("&self", "'_")
    };
    let cell = cell_param(context.strays().leaves(target, field));
    (
        format!(
            "fn {}({this}) -> {read}<{lent}, {field_type}>",
            accessors.get
        ),
        format!(
            "fn {}({this}{cell}) -> {write}<{lent}, {field_type}>",
            accessors.get_mut
        ),
    )
}

/// The trait's method that assigns `field` of `target`, when that may run a setter.
/// What an object without one does is the default: it stores the value.
fn assignment_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    (target, field): (Symbol, &MirField),
    accessors: &AccessorNames,
) -> Result<Option<Method>, crate::EmitError> {
    if !accessors.assigned {
        return Ok(None);
    }
    let given = if crate::presence_storage::is_presence_field(mir, target, field.name) {
        format!(
            "{}::Present(smelt_value)",
            crate::presence_storage::PRESENCE_TYPE
        )
    } else {
        "smelt_value".to_owned()
    };
    let cell = if context.strays().leaves(target, field.name) {
        "self.clone().smelt_any()"
    } else {
        ""
    };
    let value = scoped_type_text(mir, context, field.ty, &HashSet::new())?;
    Ok(Some(Method::new(
        assignment_signature(accessors, &value),
        format!("*self.{}({cell}) = {given};", accessors.get_mut),
    )))
}

/// The signature of [`assignment_text`] for a value of the Rust type `value`.
fn assignment_signature(accessors: &AccessorNames, value: &str) -> String {
    let receiver = if accessors.computed {
        "self: ::std::rc::Rc<Self>"
    } else {
        "&self"
    };
    format!("fn {}({receiver}, smelt_value: {value})", accessors.set)
}

/// The guard of a write of a property that is `current` and is stored by `on_write`.
///
/// The accessor of a computed property has the handle itself, which `on_write` takes
/// along: `current` is read, and its borrow over, before.
fn converted_write(accessors: &AccessorNames, current: &str, on_write: &str) -> String {
    let guard = |value: &str| {
        format!("SmeltFieldWrite::converted({value}, move |smelt_value| {{ {on_write} }})")
    };
    if accessors.computed {
        format!("let smelt_current = {current}; {}", guard("smelt_current"))
    } else {
        guard(current)
    }
}

/// The body of a write no statement of the program makes
/// (`crate::stray_storage::StrayPlan`). A write that reaches it was missed by
/// that plan, and stops the program instead of being lost.
fn unwritten_text(mir: &Mir, field: Symbol) -> String {
    let name = mir.symbols.source(field).unwrap_or("field");
    format!(
        "drop(smelt_value); ::std::unreachable!(\"no statement writes `{name}` through this view\")"
    )
}

/// The further parameter of a mutable accessor whose write may leave a value
/// the field cannot hold (`crate::stray_storage`).
pub(crate) fn cell_param(leaves: bool) -> String {
    if leaves {
        format!(", {}", crate::stray_storage::CELL_PARAM)
    } else {
        String::new()
    }
}

/// How the cell of the shape `concrete` (the target itself, or a shape that converts to
/// it) answers `target`'s properties from its own fields, in the view's `form`.
fn record_methods(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    (target, concrete): (Symbol, Symbol),
    (fields, field_types): (&[MirField], &[String]),
    (form, erases): (Form<'_>, bool),
) -> Result<Vec<Method>, crate::EmitError> {
    let concrete_type = context.names().type_name(concrete)?.as_str().to_owned();
    let concrete_generics = own_generics_text(mir, context, concrete)?;
    let scope: HashSet<Symbol> = record_type_params(mir, concrete).into_iter().collect();
    let instance = view_instance(mir, concrete, target);
    let names = accessor_names(mir, context, target, fields);
    let crossing = Crossing {
        mir,
        context,
        scope: &scope,
    };
    let mut methods = Vec::new();
    for (field, field_type) in fields.iter().zip(field_types) {
        let Some(accessors) = names.get(&field.name) else {
            continue;
        };
        let leaves = context.strays().leaves(target, field.name);
        let by = instance
            .iter()
            .flat_map(|found| &found.fields)
            .find(|found| found.name == field.name)
            .and_then(|found| found.code)
            .or_else(|| code::own(mir, (concrete, target), field.name));
        if let Some(code) = by {
            let property = code::Property {
                class: concrete,
                target,
                field,
                code,
                accessors,
                answered: field_type,
                form,
            };
            methods.extend(property.methods(mir, context, leaves)?);
            continue;
        }
        // The accessors of a property another object computes have the handle.
        let (cell, kept_cell) = (form.cell(accessors.computed), form.cell(false));
        // One symbol is one planned field name, so the concrete record
        // stores this property under the same Rust field.
        let stored = context.names().field_text(mir, field.name);
        let slot = ViewedSlot {
            cell: &cell,
            stored: &stored,
            own_cell: context.cell_fields().path(concrete, field.name, &stored),
            source_keyed: crate::presence_storage::is_presence_field(mir, concrete, field.name),
            target_keyed: crate::presence_storage::is_presence_field(mir, target, field.name),
        };
        let (lend_read, lend_write) = slot.lent();
        let (read, _) = guard_types(context, target, field.name);
        let (stored_ty, wanted) = if concrete == target {
            (Some(field.ty), field.ty)
        } else {
            instance
                .as_ref()
                .and_then(|found| {
                    found
                        .fields
                        .iter()
                        .find(|candidate| candidate.name == field.name)
                })
                .map(|found| (found.held, found.wanted))
                .ok_or_else(|| {
                    crate::EmitError::new(
                        "a structural view's implementor lacks a property of its target",
                    )
                })?
        };
        let answered = if concrete == target {
            field_type.clone()
        } else {
            accessor_type_text(mir, context, (target, field.name), wanted, &scope)?
        };
        let strays = context.strays().stores(concrete, field.name);
        let order = own_keys_text(context, concrete, &concrete_type, &concrete_generics)?;
        let (on_read, on_write) =
            accessor_signatures(context, (target, field.name), accessors, &answered);
        let Some(held) = stored_ty else {
            let wanted_text = scoped_type_text(mir, context, wanted, &scope)?;
            let absent = crate::stray_storage::AbsentField {
                crossing: &crossing,
                keeper: crate::stray_storage::Keeper::Cell(&cell),
                name: field.name,
                wanted: (wanted, &wanted_text),
                keyed: slot.target_keyed,
            };
            let current = absent.current(strays, false)?;
            let guard = converted_write(
                accessors,
                &absent.current(strays, true)?,
                &absent.written(&accessors.get_mut, leaves)?,
            );
            methods.push(Method::new(
                on_read,
                format!("SmeltFieldRead::Owned({current})"),
            ));
            methods.push(Method::new(on_write, guard));
            if leaves {
                methods.push(absent.store_method(&accessors.get_mut, &order));
            }
            continue;
        };
        let access = field_access(mir, held, wanted).map(|found| {
            // A property with no presence of its own is present in the view, and a
            // handle that is the accessor's own lends nothing of the cell.
            if slot.target_keyed && !slot.source_keyed || accessors.computed {
                FieldAccess::Converted
            } else {
                found
            }
        });
        let held_text = scoped_type_text(mir, context, held, &scope)?;
        let wanted_text = scoped_type_text(mir, context, wanted, &scope)?;
        let stray = crate::stray_storage::StrayField {
            crossing: &crossing,
            cell: &cell,
            name: field.name,
            held: (held, &held_text),
            wanted: (wanted, &wanted_text),
            stored: &stored,
            own_cell: slot.own_cell.as_deref(),
            source_keyed: slot.source_keyed,
            always_owned: crate::classes::find_class(mir, concrete).is_some(),
            target_keyed: slot.target_keyed,
        };
        let (read_place, write_place) = match access {
            Some(FieldAccess::Lent) if read == LENT_READ || slot.own_cell.is_some() => {
                (lend_read, lend_write)
            }
            Some(FieldAccess::Lent) => (
                format!("SmeltFieldRead::Cell({lend_read})"),
                format!("SmeltFieldWrite::Cell({lend_write})"),
            ),
            Some(FieldAccess::Converted) if strays => {
                let seen =
                    slot.seen(&|value| widened_value_text(&crossing, value, held, wanted))?;
                let current = stray.current(&seen, false)?;
                let replaced = stray.current(&seen, true)?;
                let kept = if leaves {
                    let fit = fitting_value_text(&crossing, "smelt_held", wanted, held)?;
                    stray.written(&accessors.get_mut, "smelt_held", &fit)
                } else {
                    // Nothing in the program writes it through this view.
                    slot.kept(&|value| narrowed_value_text(&crossing, value, wanted, held))?
                };
                (
                    format!("SmeltFieldRead::Owned({current})"),
                    converted_write(accessors, &replaced, &kept),
                )
            }
            Some(FieldAccess::Converted) => {
                let seen =
                    slot.seen(&|value| widened_value_text(&crossing, value, held, wanted))?;
                let kept =
                    slot.kept(&|value| narrowed_value_text(&crossing, value, wanted, held))?;
                (
                    format!("SmeltFieldRead::Owned({seen})"),
                    converted_write(accessors, &seen, &kept),
                )
            }
            Some(FieldAccess::Absent) | None => {
                return Err(crate::EmitError::new(
                    "a structural view's implementor stores a property its target cannot view",
                ));
            }
        };
        let (read_body, write_body) = if strays && access == Some(FieldAccess::Lent) {
            let checked = format!("{} {read_place}", stray.before_lent(false));
            (
                stray.lent_or_stand_in(&read_place)?.unwrap_or(checked),
                format!("{} {write_place}", stray.before_lent(true)),
            )
        } else {
            (read_place, write_place)
        };
        methods.push(Method::new(on_read, read_body));
        methods.push(Method::new(on_write, write_body));
        if leaves {
            methods.push(stray.store_method(&accessors.get_mut, &order, &kept_cell)?);
        }
    }
    let (cell, taken) = (form.cell(false), form.handle());
    methods.push(Method::new(ANY_METHOD.to_owned(), taken.to_owned()));
    methods.push(Method::new(
        DEBUG_METHOD.to_owned(),
        if context.cell_fields().splits(concrete) {
            format!("::std::fmt::Debug::fmt({}, formatter)", cell.place)
        } else {
            format!("::std::fmt::Debug::fmt(&{}, formatter)", cell.borrows.0)
        },
    ));
    methods.extend(crate::emitter::weak_receiver::closure_check_impl(
        mir,
        context,
        (target, concrete),
        cell.try_borrow,
    ));
    if erases {
        // The object erases as the record it was built as: that record's own
        // erased view, with all of its properties. A view target's own cell
        // erases through its inherent method, never back through the trait.
        let erase = if context.structural_views().is_target(concrete) {
            format!(
                "{concrete_type}({}).{OWN_ERASURE_METHOD}()",
                cases::held_text(context, concrete, concrete, taken)?
            )
        } else {
            format!("IntoSmeltUnknown::into_smelt_unknown({concrete_type}({taken}))")
        };
        methods.push(Method::new(ERASE_METHOD.to_owned(), erase));
    }
    if context.structural_views().names_class(target) {
        methods.push(instance_of::record_method(mir, concrete));
    }
    if crate::protocol_objects::are_kept(context) {
        methods.push(Method::new(
            crate::protocol_objects::OBJECT_SIGNATURE.to_owned(),
            crate::protocol_objects::view_body(mir, concrete, &concrete_type, taken),
        ));
    }
    if wrapped(context, target, erases) {
        methods.extend(
            crate::view_retarget::TRAIT_METHODS
                .iter()
                .zip(crate::view_retarget::CELL_BODIES)
                .map(|(signature, body)| Method::new((*signature).to_owned(), body.to_owned())),
        );
    }
    for further in context.structural_views().targets(target) {
        methods.push(Method::new(
            upcast_signature(mir, context, concrete, *further)?,
            cases::held_text(context, concrete, *further, taken)?,
        ));
    }
    Ok(methods)
}

/// The unit struct standing for the static side of the class whose Rust name is
/// `type_name`; claimed with the type.
pub(crate) fn static_side_name(type_name: &str) -> String {
    format!("{type_name}SmeltStaticSide")
}

/// How an object view of a class reaches one of its statics.
pub(crate) struct StaticSideField {
    /// The static's name.
    pub(crate) name: Symbol,
    /// Its declared type.
    pub(crate) ty: TypeId,
    /// The expression that reads it.
    pub(crate) read: String,
    /// The statement that stores `smelt_stored` in it.
    pub(crate) store: String,
}

/// How the static side of `class` answers the properties of the shape `target`, in the
/// view's `form`.
fn static_side_methods(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    (class, target): (Symbol, Symbol),
    (fields, field_types): (&[MirField], &[String]),
    (form, erases): (Form<'_>, bool),
) -> Result<Vec<Method>, crate::EmitError> {
    let (statics, class_value) = crate::emitter::FunctionEmitter::static_side(mir, context, class)?;
    let names = accessor_names(mir, context, target, fields);
    // A static property has no type parameter in scope.
    let scope = HashSet::new();
    let crossing = Crossing {
        mir,
        context,
        scope: &scope,
    };
    let side = static_side_name(context.names().type_name(class)?.as_str());
    let mut methods = Vec::new();
    for (field, field_type) in fields.iter().zip(field_types) {
        let Some(accessors) = names.get(&field.name) else {
            return Err(crate::EmitError::new(
                "a property of a class viewed as an object has no accessor",
            ));
        };
        let property = SideProperty {
            crossing: &crossing,
            side: &side,
            class,
            target,
            field,
            keyed: crate::presence_storage::is_presence_field(mir, target, field.name),
        };
        let same_name = statics
            .iter()
            .find(|candidate| candidate.name == field.name);
        let (read, write) =
            accessor_signatures(context, (target, field.name), accessors, field_type);
        let (current, guard, store) = match same_name {
            Some(held) => property.of_static(held, accessors)?,
            None => property.assigned(accessors)?,
        };
        methods.push(Method::new(
            read,
            format!("SmeltFieldRead::Owned({current})"),
        ));
        methods.push(Method::new(write, guard));
        if accessors.assigned && same_name.is_none() {
            methods.push(property.assignment(accessors)?);
        }
        if context.strays().leaves(target, field.name) {
            methods.push(store);
        }
    }
    let taken = form.handle();
    methods.push(Method::new(ANY_METHOD.to_owned(), taken.to_owned()));
    methods.push(Method::new(
        DEBUG_METHOD.to_owned(),
        format!(
            "::std::fmt::Debug::fmt({}, formatter)",
            match form {
                Form::Trait(_) => "self",
                Form::Case(_) => "smelt_viewed",
            }
        ),
    ));
    if erases {
        methods.push(Method::new(ERASE_METHOD.to_owned(), class_value));
    }
    if context.structural_views().names_class(target) {
        methods.push(instance_of::static_side_method());
    }
    if crate::protocol_objects::are_kept(context) {
        methods.push(Method::new(
            crate::protocol_objects::OBJECT_SIGNATURE.to_owned(),
            crate::protocol_objects::NO_OBJECT.to_owned(),
        ));
    }
    for further in context.structural_views().targets(target) {
        let further_type = context.names().type_name(*further)?.as_str().to_owned();
        let held = if context.structural_views().is_closed(*further) {
            cases::case_text(&further_type, &side, taken)
        } else {
            taken.to_owned()
        };
        methods.push(Method::new(
            upcast_signature(mir, context, target, *further)?,
            held,
        ));
    }
    Ok(methods)
}

/// A property of the shape `target` as the class `class` answers it.
struct SideProperty<'text> {
    /// How its values cross.
    crossing: &'text Crossing<'text>,
    /// The struct standing for the class.
    side: &'text str,
    /// The class.
    class: Symbol,
    /// The shape it is seen as.
    target: Symbol,
    /// The property.
    field: &'text MirField,
    /// Whether the shape answers its presence.
    keyed: bool,
}

impl SideProperty<'_> {
    /// Its value, the guard that assigns it and the store of an erased value, where
    /// the static `held` stores it.
    ///
    /// The static is a variable of its type. A value it cannot be is refused where it
    /// is written, for a read of the variable asks nobody.
    fn of_static(
        &self,
        held: &StaticSideField,
        accessors: &AccessorNames,
    ) -> Result<(String, String, Method), crate::EmitError> {
        let Crossing {
            mir,
            context,
            scope,
        } = *self.crossing;
        let wanted = self.field.ty;
        let current = widened_value_text(self.crossing, &held.read, held.ty, wanted)?;
        let held_text = scoped_type_text(mir, context, held.ty, scope)?;
        let refused = crate::stray_storage::RefusedStore {
            crossing: self.crossing,
            name: self.field.name,
            held: (held.ty, &held_text),
            store: &held.store,
        };
        let stored = if context.strays().side_refuses(self.class, self.field.name) {
            refused.written(&fitting_value_text(
                self.crossing,
                "smelt_value",
                wanted,
                held.ty,
            )?)?
        } else {
            let stored = narrowed_value_text(self.crossing, "smelt_value", wanted, held.ty)?;
            format!("let smelt_stored = {stored}; {};", held.store)
        };
        let (read, write) = if self.keyed {
            let presence = crate::presence_storage::PRESENCE_TYPE;
            (
                format!("{presence}::Present({current})"),
                format!(
                    "match smelt_value {{ {} => {}, {presence}::Present(smelt_value) => {{ {stored} }} }}",
                    crate::presence_storage::ABSENT,
                    refused.deleted()
                ),
            )
        } else {
            (current, stored)
        };
        Ok((
            read.clone(),
            format!("SmeltFieldWrite::converted({read}, |smelt_value| {{ {write} }})"),
            refused.store_method(&accessors.get_mut)?,
        ))
    }

    /// The same where the class has no such static field: the property is one of the
    /// class value, which code without types sees too.
    fn assigned(
        &self,
        accessors: &AccessorNames,
    ) -> Result<(String, String, Method), crate::EmitError> {
        let Crossing {
            mir,
            context,
            scope,
        } = *self.crossing;
        let wanted_text = scoped_type_text(mir, context, self.field.ty, scope)?;
        let absent = self.in_class_value(&wanted_text);
        let kept = context.strays().side_keeps(self.class, self.field.name);
        let guard = converted_write(
            accessors,
            &absent.current(kept, true)?,
            &absent.written(&accessors.get_mut, kept)?,
        );
        debug_assert!(
            static_side_shares(mir, self.class, self.target),
            "a class is seen as a shape it is not"
        );
        Ok((
            absent.current(kept, false)?,
            guard,
            absent.store_method(&accessors.get_mut, ""),
        ))
    }
}

impl<'text> SideProperty<'text> {
    /// The property as one of the class value, `wanted_text` being its type as Rust.
    const fn in_class_value(
        &self,
        wanted_text: &'text str,
    ) -> crate::stray_storage::AbsentField<'text> {
        crate::stray_storage::AbsentField {
            crossing: self.crossing,
            keeper: crate::stray_storage::Keeper::Class(self.side),
            name: self.field.name,
            wanted: (self.field.ty, wanted_text),
            keyed: self.keyed,
        }
    }

    /// The method that assigns it in the class value, whose accessor it may be.
    fn assignment(&self, accessors: &AccessorNames) -> Result<Method, crate::EmitError> {
        let Crossing {
            mir,
            context,
            scope,
        } = *self.crossing;
        let wanted_text = scoped_type_text(mir, context, self.field.ty, scope)?;
        Ok(Method::new(
            assignment_signature(accessors, &wanted_text),
            self.in_class_value(&wanted_text).assigned()?,
        ))
    }
}

/// The unit struct `side` that stands for the static side of `class`. It answers the
/// class value where that keeps a property (`crate::stray_storage`).
fn static_side_declaration(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: Symbol,
    side: &str,
) -> Result<String, crate::EmitError> {
    let class_name = mir.symbols.source(class).unwrap_or_default();
    let value = if context.strays().side_keeps_any(class) {
        let (_, class_value) = crate::emitter::FunctionEmitter::static_side(mir, context, class)?;
        format!(
            " fn class_value() -> SmeltUnknown {{ ::std::thread_local! {{ static SMELT_VALUE: SmeltUnknown = {class_value}; }} SMELT_VALUE.with(Clone::clone) }}"
        )
    } else {
        String::new()
    };
    Ok(format!(
        "/// The class `{class_name}` itself, as an object whose properties are its statics.\n#[derive(Debug)]\nstruct {side};\nimpl {side} {{ fn of_class() -> ::std::rc::Rc<Self> {{ ::std::thread_local! {{ static SMELT_SIDE: ::std::rc::Rc<{side}> = ::std::rc::Rc::new({side}); }} SMELT_SIDE.with(::std::rc::Rc::clone) }}{value} }}"
    ))
}

/// Whether handles of the view target `target` may be wrappers
/// ([`crate::view_retarget`]) in a crate that `erases`: only an erased value
/// passes between two sets of type arguments.
pub(crate) fn wrapped(context: &crate::emitter::EmitContext, target: Symbol, erases: bool) -> bool {
    erases && context.structural_views().retargets(target)
}

/// Where a property is stored in a source's record, and whether it and the
/// target keep its presence (`crate::presence_storage`).
struct ViewedSlot<'text> {
    /// The cell.
    cell: &'text cases::ViewedCell,
    /// The Rust field.
    stored: &'text str,
    /// Whether it has a `Cell` of its own (`crate::record_cell`).
    own_cell: Option<String>,
    /// Whether the source stores its presence.
    source_keyed: bool,
    /// Whether the target's accessors answer it.
    target_keyed: bool,
}

/// Renders the conversion of one owned property value.
type Convert<'text> = dyn Fn(&str) -> Result<String, crate::EmitError> + 'text;

impl ViewedSlot<'_> {
    /// The shared and the mutable borrow of the field as the target's accessor
    /// answers it: a target that keeps no presence sees the value alone.
    fn lent(&self) -> (String, String) {
        let (cell, stored) = (self.cell, self.stored);
        if let Some(path) = &self.own_cell {
            let own = format!("{}.{path}", cell.object);
            return (
                format!("SmeltFieldRead::Owned({own}.get())"),
                format!("SmeltFieldWrite::Copied(Some({own}.get()), &{own})"),
            );
        }
        let (shared, mutable) = if self.source_keyed && !self.target_keyed {
            (
                format!("smelt_inner.{stored}.value()"),
                format!("smelt_inner.{stored}.value_mut()"),
            )
        } else {
            (
                format!("&smelt_inner.{stored}"),
                format!("&mut smelt_inner.{stored}"),
            )
        };
        (
            format!(
                "::std::cell::Ref::map({}, |smelt_inner| {shared})",
                cell.borrows.0
            ),
            format!(
                "::std::cell::RefMut::map({}, |smelt_inner| {mutable})",
                cell.borrows.1
            ),
        )
    }

    /// The property as the target sees it, its value converted by `widen`.
    fn seen(&self, widen: &Convert<'_>) -> Result<String, crate::EmitError> {
        if let Some(own) = &self.own_cell {
            let value = widen(&format!("{}.{own}.get()", self.cell.object))?;
            return Ok(if self.target_keyed {
                format!(
                    "{}::Present({value})",
                    crate::presence_storage::PRESENCE_TYPE
                )
            } else {
                value
            });
        }
        let held = format!("{}.{}", self.cell.borrows.0, self.stored);
        Ok(match (self.source_keyed, self.target_keyed) {
            (true, true) => crate::presence_storage::mapped_text(
                &format!("{held}.clone()"),
                &widen("smelt_held")?,
            ),
            (true, false) => widen(&format!("{held}.value().clone()"))?,
            (false, true) => format!(
                "{}::Present({})",
                crate::presence_storage::PRESENCE_TYPE,
                widen(&format!("{held}.clone()"))?
            ),
            (false, false) => widen(&format!("{held}.clone()"))?,
        })
    }

    /// The statements storing `smelt_value`, a value the target's accessor was
    /// written, converted by `narrow`. The conversion runs before the source is
    /// borrowed.
    fn kept(&self, narrow: &Convert<'_>) -> Result<String, crate::EmitError> {
        let value = match (self.source_keyed, self.target_keyed) {
            (true, true) => {
                crate::presence_storage::mapped_text("smelt_value", &narrow("smelt_held")?)
            }
            (false, true) => narrow("smelt_value.into_value()")?,
            (true | false, false) => narrow("smelt_value")?,
        };
        if let Some(own) = &self.own_cell {
            return Ok(format!(
                "let smelt_stored = {value}; {}.{own}.set(smelt_stored);",
                self.cell.object
            ));
        }
        let stored = format!("{}.{}", self.cell.borrows.1, self.stored);
        let place = if self.source_keyed && !self.target_keyed {
            format!("*{stored}.value_mut()")
        } else {
            stored
        };
        Ok(format!(
            "let smelt_stored = {value}; {place} = smelt_stored;"
        ))
    }
}

/// The Rust type the accessors of `target`'s property `field` lend, whose value
/// has type `ty` where the type parameters `scope` are declared.
pub(crate) fn accessor_type_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    (target, field): (Symbol, Symbol),
    ty: TypeId,
    scope: &HashSet<Symbol>,
) -> Result<String, crate::EmitError> {
    if !crate::presence_storage::is_presence_field(mir, target, field) {
        return scoped_type_text(mir, context, ty, scope);
    }
    let value = crate::presence_storage::stored_value_type(mir, ty);
    Ok(crate::presence_storage::storage_type_text(
        &scoped_type_text(mir, context, value, scope)?,
    ))
}

/// The shared-borrow guard type of a property lent in place.
const LENT_READ: &str = "::std::cell::Ref";

/// The guard types the view trait of `target` answers its property `field`
/// with: the cell's own `Ref`/`RefMut` when every implementor stores the
/// property at the target's type, the converting `SmeltFieldRead`/
/// `SmeltFieldWrite` when one stores it narrower (which on a cell of the
/// target's type are those same borrows) or in a `Cell` of its own, which lends
/// nothing (`crate::record_cell`).
pub(crate) fn guard_types(
    context: &crate::emitter::EmitContext,
    target: Symbol,
    field: Symbol,
) -> (&'static str, &'static str) {
    let views = context.structural_views();
    if views.converts_field(target, field)
        || std::iter::once(&target)
            .chain(views.implementors(target))
            .any(|record| context.cell_fields().holds(*record, field))
        || context.strays().stands_in_at(views, target, field)
    {
        ("SmeltFieldRead", "SmeltFieldWrite")
    } else {
        (LENT_READ, "::std::cell::RefMut")
    }
}

/// The arm of the union `arms` a value stored at `held` enters: [`widened_arm`], or
/// the one record a held record is seen as.
fn entered_arm(mir: &Mir, arms: &[TypeId], held: TypeId) -> Option<usize> {
    widened_arm(&mir.types, arms, held).or_else(|| nested_arm(&mir.types, arms).map(|(arm, _)| arm))
}

/// Whether a property stored at `held` and seen at the union `wanted` is read arm by arm
/// (`nested::held_records`): its value is a union, or a record that may enter one of
/// several.
fn reads_by_arm(mir: &Mir, held: TypeId, items: &[TypeId]) -> bool {
    match mir.types.get(held) {
        Some(Type::Union(_)) => true,
        Some(Type::Class { .. }) => entered_arm(mir, items, held).is_none(),
        _ => false,
    }
}

/// `value`, an owned value of the stored type `held`, at the wider type
/// `wanted` ([`property_widens`]): erased, wrapped in `Some`, or injected into the
/// union arm `held` is.
fn widened_value_text(
    crossing: &Crossing<'_>,
    value: &str,
    held: TypeId,
    wanted: TypeId,
) -> Result<String, crate::EmitError> {
    let Crossing { mir, context, .. } = *crossing;
    Ok(match mir.types.get(wanted) {
        _ if held == wanted => value.to_owned(),
        Some(Type::Optional(inner, _))
            if let Some(Type::Optional(stored, _)) = mir.types.get(held) =>
        {
            format!(
                "{value}.map(|smelt_present| {})",
                widened_value_text(crossing, "smelt_present", *stored, *inner)?
            )
        }
        Some(Type::Optional(inner, _)) => {
            format!(
                "Some({})",
                widened_value_text(crossing, value, held, *inner)?
            )
        }
        Some(Type::Union(items)) if reads_by_arm(mir, held, items) => {
            nested::converted_text(mir, context, value, (held, wanted))?
        }
        Some(Type::Union(items)) if !renders_erased(mir, context, wanted)? => {
            let arms = context.arms_as_stored(mir, wanted, items);
            let arm = entered_arm(mir, arms, held).ok_or_else(|| {
                crate::EmitError::new("a widened property is no arm of its union")
            })?;
            format!(
                "{}::M{arm}({})",
                context.union_name(mir, wanted),
                match arms.get(arm) {
                    Some(own) if counts_as_number(&mir.types, held, *own) =>
                        format!("{value} as f64"),
                    Some(own) => widened_value_text(crossing, value, held, *own)?,
                    None => value.to_owned(),
                }
            )
        }
        Some(Type::Float) if counts_as_number(&mir.types, held, wanted) => {
            format!("({value} as f64)")
        }
        Some(Type::Class { .. }) if nested::is_ancestor(mir, (held, wanted)) => {
            nested::converted_text(mir, context, value, (held, wanted))?
        }
        Some(Type::Class { .. }) => nested::view_text(mir, context, value, (held, wanted))?,
        // `unknown`, or a union the generated crate stores erased.
        _ if holds_bare_function(mir, held) => crossing.erased(held, value)?,
        _ if erases_live(crossing, held) => format!("{value}.into_live_smelt_unknown()"),
        _ => format!("IntoSmeltUnknown::into_smelt_unknown({value})"),
    })
}

/// Whether an erased `ty` is a live view of the list, map or set it was: a `push` through
/// the erased one is seen in the object that holds it.
fn erases_live(crossing: &Crossing<'_>, ty: TypeId) -> bool {
    let Crossing { mir, context, .. } = *crossing;
    let (need, held) = match mir.types.get(ty) {
        Some(Type::List(item)) => (Need::LiveArrays, vec![*item]),
        Some(Type::Set(item)) => (Need::LiveContainers, vec![*item]),
        Some(Type::JsMap(key, item)) => (Need::LiveContainers, vec![*key, *item]),
        _ => return false,
    };
    let demand = context.demand();
    demand.has(need)
        && demand.has(Need::Unknown)
        && held.into_iter().all(|part| {
            !visit_type_params(mir, part, &mut |_| true)
                && type_round_trips_unknown(mir, context, part)
        })
}

/// `value`, an owned value of the wider type `wanted`, stored back at the
/// narrower type `held`.
///
/// A value of `held` itself goes in as it is (the `Some` payload, the union
/// arm, the erased value's checked extraction). A property the program writes
/// through the wider type asks [`fitting_value_text`] instead, which hands back
/// what the field cannot hold (`crate::stray_storage`); any other value reaching
/// here is converted (`smelt_view_store`), and the field is never erased.
fn narrowed_value_text(
    crossing: &Crossing<'_>,
    value: &str,
    wanted: TypeId,
    held: TypeId,
) -> Result<String, crate::EmitError> {
    let Crossing {
        mir,
        context,
        scope,
    } = *crossing;
    let held_text = scoped_type_text(mir, context, held, scope)?;
    // The field's value made of the erased `value`.
    let taken = |erased: &str| {
        if holds_bare_function(mir, held) {
            crossing.taken((held, &held_text), erased)
        } else {
            Ok(format!("smelt_view_store::<{held_text}>({erased})"))
        }
    };
    Ok(match mir.types.get(wanted) {
        _ if held == wanted => value.to_owned(),
        Some(Type::Optional(inner, _))
            if let Some(Type::Optional(stored, _)) = mir.types.get(held) =>
        {
            format!(
                "{value}.map(|smelt_present| {})",
                narrowed_value_text(crossing, "smelt_present", *inner, *stored)?
            )
        }
        Some(Type::Optional(inner, _)) => format!(
            "match {value} {{ Some(smelt_present) => {}, None => {} }}",
            narrowed_value_text(crossing, "smelt_present", *inner, held)?,
            taken("SmeltUnknown::Undefined")?
        ),
        Some(Type::Union(items)) if reads_by_arm(mir, held, items) => {
            let fits = fitting_value_text(crossing, value, wanted, held)?;
            format!(
                "match {fits} {{ Ok(smelt_stored) => smelt_stored, Err(smelt_other) => {} }}",
                taken("smelt_other")?
            )
        }
        Some(Type::Union(items)) if !renders_erased(mir, context, wanted)? => {
            let arms = context.arms_as_stored(mir, wanted, items);
            let arm = entered_arm(mir, arms, held).ok_or_else(|| {
                crate::EmitError::new("a widened property is no arm of its union")
            })?;
            let own = arms.get(arm).copied().unwrap_or(held);
            let kept = narrowed_value_text(crossing, "smelt_present", own, held)?;
            format!(
                "match {value} {{ {}::M{arm}(smelt_present) => {kept}, smelt_other => {} }}",
                context.union_name(mir, wanted),
                taken("IntoSmeltUnknown::into_smelt_unknown(smelt_other)")?
            )
        }
        Some(Type::Float) => taken(&format!("SmeltUnknown::Number({value})"))?,
        Some(Type::Class { .. }) => {
            nested::stored_record_text(mir, context, value, (wanted, held), &held_text)?
        }
        _ => taken(value)?,
    })
}

/// Whether [`narrowed_value_text`] of a `wanted` stored at `held` names the
/// erased value. A record seen as another is the same object.
fn narrows_erased(mir: &Mir, held: TypeId, wanted: TypeId) -> bool {
    match (mir.types.get(held), mir.types.get(wanted)) {
        _ if held == wanted => false,
        (Some(Type::Optional(stored, _)), Some(Type::Optional(inner, _))) => {
            narrows_erased(mir, *stored, *inner)
        }
        (_, Some(Type::Class { .. })) => false,
        _ => true,
    }
}

/// `value`, an owned value of the wider type `wanted`, as a `Result`: the value
/// of the stored type `held` it is, or the erased one it otherwise is.
///
/// An erased value is left to the store that tells whether it is one of
/// `held`'s (`crate::stray_storage`).
fn fitting_value_text(
    crossing: &Crossing<'_>,
    value: &str,
    wanted: TypeId,
    held: TypeId,
) -> Result<String, crate::EmitError> {
    let Crossing { mir, context, .. } = *crossing;
    Ok(match mir.types.get(wanted) {
        _ if held == wanted => format!("Ok({value})"),
        Some(Type::Optional(inner, _))
            if let Some(Type::Optional(stored, _)) = mir.types.get(held) =>
        {
            format!(
                "match {value} {{ None => Ok(None), Some(smelt_present) => ({}).map(Some) }}",
                fitting_value_text(crossing, "smelt_present", *inner, *stored)?
            )
        }
        Some(Type::Optional(inner, absence)) => format!(
            "match {value} {{ None => Err({}), Some(smelt_present) => {} }}",
            crate::stray_storage::absent_text(*absence),
            fitting_value_text(crossing, "smelt_present", *inner, held)?
        ),
        Some(Type::Union(items)) if reads_by_arm(mir, held, items) => format!(
            "{{ let smelt_whole = {value}; match {} {{ Some(smelt_own) => Ok(smelt_own), None => Err(IntoSmeltUnknown::into_smelt_unknown(smelt_whole)) }} }}",
            nested::restored_union_text(mir, context, "smelt_whole.clone()", (wanted, held))?
        ),
        Some(Type::Union(items)) if !renders_erased(mir, context, wanted)? => {
            let arms = context.arms_as_stored(mir, wanted, items);
            let arm = entered_arm(mir, arms, held).ok_or_else(|| {
                crate::EmitError::new("a widened property is no arm of its union")
            })?;
            let own = arms.get(arm).copied().unwrap_or(held);
            let fits = fitting_value_text(crossing, "smelt_present", own, held)?;
            format!(
                "match {value} {{ {}::M{arm}(smelt_present) => {fits}, smelt_other => Err(IntoSmeltUnknown::into_smelt_unknown(smelt_other)) }}",
                context.union_name(mir, wanted)
            )
        }
        Some(Type::Float) if let Some(Type::FixedInt(width)) = mir.types.get(held) => format!(
            "{{ let smelt_number: f64 = {value}; if {} {{ Ok(smelt_number as {}) }} else {{ Err(SmeltUnknown::Number(smelt_number)) }} }}",
            whole_number_text("smelt_number", *width),
            width.rust_name()
        ),
        Some(Type::Class { .. }) => nested::own_record_text(mir, context, value, (wanted, held))?,
        _ => format!("Err(IntoSmeltUnknown::into_smelt_unknown({value}))"),
    })
}

/// The own keys, in order, of the object whose cell is `smelt_cell`, a record
/// `concrete` named `type_name` with `generics` in Rust. Only a record its erased views read live
/// lists its keys from there (`emitter::live_view`).
fn own_keys_text(
    context: &crate::emitter::EmitContext,
    concrete: Symbol,
    type_name: &str,
    generics: &str,
) -> Result<String, crate::EmitError> {
    Ok(
        if context.is_live_record(concrete)
            || context.is_live_class(concrete)
            || context.is_map_viewed_class(concrete)
        {
            format!(
                "::std::rc::Rc::clone(&smelt_cell).downcast::<{record_cell}>().map_or_else(|_| Vec::new(), |smelt_own| smelt_stray_order(&{type_name}({})))",
                cases::held_text(context, concrete, concrete, "smelt_own")?,
                record_cell = crate::record_cell::cell_type(type_name, generics)
            )
        } else {
            "Vec::new()".to_owned()
        },
    )
}

/// Whether the generated crate stores `ty` as the erased carrier.
fn renders_erased(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    ty: TypeId,
) -> Result<bool, crate::EmitError> {
    Ok(
        crate::emitter::FunctionEmitter::type_text_for_with_scoped_type_params(
            mir,
            context,
            ty,
            &crate::type_substitution::TypeSubstitution::lexical(&HashSet::new()),
        )? == "SmeltUnknown",
    )
}

/// The conversion of the handle `value` of shape `source` into the view
/// target `target`: the very same `Rc`, unsized (a concrete source) or
/// re-viewed through the source trait's conversion method (a source that is
/// a view target itself). `args` are the target's type arguments as Rust,
/// `<f64>` or nothing.
pub(crate) fn upcast_handle_expr(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    (source, target): (Symbol, Symbol),
    args: &str,
    value: &RustExpr,
) -> Result<String, crate::EmitError> {
    let target_type = context.names().type_name(target)?.as_str().to_owned();
    let constructor = if args.is_empty() {
        target_type.clone()
    } else {
        format!("{target_type}::{args}")
    };
    let cell = cases::held_by(mir, context, source, value);
    let held = if context.is_widened_class(source) {
        format!("{}.{}()", value.tight(), upcast_method_name(&target_type))
    } else if context.structural_views().is_target(source)
        || context.polymorphic_classes().contains(&source)
    {
        format!("{}.{}()", cell.tight(), upcast_method_name(&target_type))
    } else {
        cases::held_text(context, source, target, cell.delimited())?
    };
    Ok(format!("{constructor}({held})"))
}

/// The conversions a handle of the widened class `class` has toward the view targets its
/// objects are seen as: the method's name, its answer's type, and the object's own cell
/// `self.0` as that.
pub(crate) fn object_views(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: Symbol,
) -> Result<Vec<ObjectView>, crate::EmitError> {
    let polymorphic = context.polymorphic_classes().contains(&class);
    context
        .structural_views()
        .targets(class)
        .iter()
        .map(|target| {
            let method = upcast_method_name(context.names().type_name(*target)?.as_str());
            let args = instance_args_text(mir, context, class, *target)?;
            let own = if polymorphic {
                format!("::std::rc::Rc::clone(&self.0).{method}()")
            } else {
                cases::held_text(context, class, *target, "self.0.clone()")?
            };
            Ok(ObjectView {
                answers: held_type_text(context, *target, &args)?,
                method,
                own,
            })
        })
        .collect()
}

/// One conversion of [`object_views`].
pub(crate) struct ObjectView {
    /// The method's name.
    pub(crate) method: String,
    /// The type it answers.
    pub(crate) answers: String,
    /// The answer for an object that is no placeholder.
    pub(crate) own: String,
}

/// The shapes whose erased origin `target`'s `SmeltFromUnknown` takes back as
/// the same object: each implementor's handle type with the conversion of the
/// recovered `smelt_subclass_origin` (`reference_origin`), and the static side of each
/// class a value without a type may be.
///
/// A generic target takes back the implementors that are its instance at the
/// arguments it is recovered at, which only the running program knows: the
/// view is kept when its type is the one asked for. A generic implementor
/// whose arguments the target's do not spell is not asked for.
pub(crate) fn implementor_origins(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    target: Symbol,
) -> Result<Vec<crate::class_polymorphism::SubclassOrigin>, crate::EmitError> {
    let views = context.structural_views();
    let mut origins = Vec::new();
    for implementor in views.implementors(target) {
        if is_generic(mir, *implementor) {
            continue;
        }
        let handle = context.names().type_name(*implementor)?.as_str().to_owned();
        let upcast = upcast_handle_expr(
            mir,
            context,
            (*implementor, target),
            &instance_args_text(mir, context, *implementor, target)?,
            &RustExpr::bound(crate::class_polymorphism::SUBCLASS_ORIGIN_BINDER),
        )?;
        origins.push(crate::class_polymorphism::SubclassOrigin {
            handle,
            upcast,
            is_checked: is_generic(mir, target),
        });
    }
    let target_type = context.names().type_name(target)?.as_str().to_owned();
    for (class, _) in views.static_sides_of(mir, target) {
        if views.untyped_sides().contains(&class) {
            let side = static_side_name(context.names().type_name(class)?.as_str());
            let binder = crate::class_polymorphism::SUBCLASS_ORIGIN_BINDER;
            let held = if views.is_closed(target) {
                cases::case_text(&target_type, &side, binder)
            } else {
                binder.to_owned()
            };
            origins.push(crate::class_polymorphism::SubclassOrigin {
                handle: format!("::std::rc::Rc<{side}>"),
                upcast: format!("{target_type}({held})"),
                is_checked: is_generic(mir, target),
            });
        }
    }
    Ok(origins)
}
