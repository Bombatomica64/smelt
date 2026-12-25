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
//! What a hand-porting team writes for "any object that has these properties"
//! is a trait with one accessor pair per property, implemented by every record
//! that is used as one, and a handle holding a trait object. That is what a
//! *view target* becomes:
//!
//! ```text
//! struct Named(Rc<dyn NamedSmeltView>);          // any object used as a Named
//! struct NamedInner { label: JsString }          // a Named built as one
//! trait NamedSmeltView {
//!     fn label(&self) -> Ref<'_, JsString>;       // one pair per declared property,
//!     fn label_mut(&self) -> RefMut<'_, JsString>; // at the property's own type
//!     fn smelt_any(self: Rc<Self>) -> Rc<dyn Any>;       // checked casts back
//!     fn smelt_debug(&self, ..) -> fmt::Result;
//!     fn into_smelt_unknown_as_concrete(self: Rc<Self>) -> SmeltUnknown; // erasure (when the crate erases)
//!     fn smelt_as_Other(self: Rc<Self>) -> Rc<dyn OtherSmeltView>; // one per view target this one converts to
//! }
//! impl NamedSmeltView for RefCell<NamedInner> { .. }
//! impl NamedSmeltView for RefCell<PointInner> { .. }   // projects `&inner.label`
//! ```
//!
//! - **A conversion is an unsizing coercion** of the very same `Rc`
//!   (`Named(point.0.clone())`): one allocation, so identity (the cell
//!   address), every write in either direction and the object's open shape
//!   (`smelt-runtime/src/runtime/live_view.rs`, keyed by that address) hold
//!   through either handle. A view converted on to a further view goes
//!   through its trait's `smelt_as_<Target>` method.
//! - **The source keeps its concrete type** and its direct field access
//!   (`point.0.borrow().x`). Only a type that some OTHER record is converted
//!   to pays for dynamic dispatch on its property accesses, exactly as only a
//!   class with subclasses does (`crate::class_polymorphism`).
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
//! at a type a view reaches ([`FieldAccess`]). `T` is then a view target, every shape that reaches it
//! through such conversions implements its trait, and both are reference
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
//! does not widen to and holds no record that is seen as `T`'s (a list or a
//! dictionary of records is another container), a class as the
//! TARGET (a class slot is nominal), a class source whose instances do not
//! store `T`'s properties as data fields (a method, a `get`/`set` accessor,
//! a generic class, a subclass redeclaring the property narrower), a callable
//! or accessor-backed shape. Those keep the field-wise conversion of
//! `record_adapter`.
//!
//! # Properties that hold records
//!
//! `{ next: A | null }` is seen as `{ next: B | null }` when an `A` is seen as a
//! `B`: `crate::seen_records` judges the pairs together. A read answers the stored
//! object, unsized to the view's type. A write casts the value back to the stored
//! type: where the pair is written it is planned the other way round too, so a `B`
//! built as one goes into an `A`'s property as itself. An object that is none of the
//! stored type's (a plain object in a property of a class type) is kept beside the
//! cell, as any value the field cannot hold.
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
//! [`view_source_fields`]): its cell implements the target's trait from its
//! own stored data fields, so `rename(new Pt(..))` through a `Labeled`
//! parameter writes the `Pt`. A class with subclasses is converted through
//! its polymorphic cell trait's `smelt_as_<Target>` method, which every
//! concrete cell of the hierarchy implements (`crate::class_polymorphism`).
//! `docs/design/record-identity.md` states the requirements.
//!
//! # A class used as an object
//!
//! `const o: { version: number } = Config` holds the class itself: its
//! statics are the properties. They live in the class's own storage
//! (`crate::globals`), so what implements the target's trait is a unit struct
//! per class, `ConfigSmeltStaticSide`, whose accessors read and store that
//! storage through the converting guards. The frontend lowers the class name
//! at the slot's type; [`static_side_shares`] says when every property of the
//! target is such a static. A target naming a static method, a `readonly`
//! static or a getter keeps the field-wise conversion.
#![expect(
    clippy::redundant_pub_crate,
    reason = "view planning is shared by classification, the storage emitters and the function emitter"
)]

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::record_views::{
    counts_as_number, holds_callable, property_widens, seen_in_place, widened_arm,
};
use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField, MirInterface};

use crate::generic_lifting::holds_bare_function;
use crate::seen_records::{Pair, Part, SeenRecords};
use crate::stray_storage::Crossing;
use crate::union_arm_fit::RecordFacts;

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
/// class, not a callable object, has no accessor-backed property and no
/// index-signature store.
///
/// The same shapes `emitter::live_view` makes live records, for the same
/// reasons: each of the excluded kinds has storage or an erased form the
/// shared cell does not spell.
pub(crate) fn is_viewable_shape(mir: &Mir, name: Symbol) -> Option<&MirInterface> {
    let interface = mir
        .interfaces
        .iter()
        .find(|interface| interface.name == name)?;
    (crate::classes::find_class(mir, name).is_none()
        && !crate::classify::is_callable_shape(mir, interface)
        && !crate::classify::has_accessor_fields(mir, interface)
        && !crate::classify::class_has_index_store(mir, name))
    .then_some(interface)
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
///
/// A property of a record type may also be seen as another record type, `seen`
/// saying which pairs of them share.
pub(crate) fn shares(mir: &Mir, seen: &SeenRecords, source: Symbol, target: Symbol) -> bool {
    view_instance(mir, seen, source, target).is_some()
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
}

impl ViewedField {
    /// How the view reaches it.
    pub(crate) fn access(&self, mir: &Mir, seen: &SeenRecords) -> Option<FieldAccess> {
        self.held.map_or(Some(FieldAccess::Absent), |held| {
            field_access(mir, seen, held, self.wanted)
        })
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
pub(crate) fn view_instance(
    mir: &Mir,
    seen: &SeenRecords,
    source: Symbol,
    target: Symbol,
) -> Option<ViewInstance> {
    matched_fields(mir, source, target).filter(|instance| {
        instance
            .fields
            .iter()
            .all(|field| field.access(mir, seen).is_some())
    })
}

/// The instance of `target` that the properties of `source` name, whether or not a
/// view reaches each of them.
pub(crate) fn matched_fields(mir: &Mir, source: Symbol, target: Symbol) -> Option<ViewInstance> {
    use crate::generic_bindings::{TypeParamBinding, type_param_occurs};
    if source == target {
        return None;
    }
    let source_fields = view_source_fields(mir, source)?;
    let target_fields =
        crate::classes::effective_interface_fields(mir, is_viewable_shape(mir, target)?);
    let params = record_type_params(mir, target);
    let pairs: Vec<(MirField, Option<TypeId>)> = target_fields
        .into_iter()
        .map(|wanted| {
            let held = source_fields
                .iter()
                .find(|candidate| candidate.name == wanted.name)
                .map(|candidate| candidate.ty);
            (held.is_some() || may_lack(mir, source, &wanted)).then_some((wanted, held))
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
    let args = params
        .iter()
        .map(|param| match bindings.get(*param)? {
            TypeParamBinding::Concrete(bound) => Some(bound),
            // The source stores `unknown` there.
            TypeParamBinding::Erased => mir.types.lookup(&Type::Unknown),
            TypeParamBinding::Unbound
            | TypeParamBinding::Conflict { .. }
            | TypeParamBinding::Unsupported(_) => None,
        })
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
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(ViewInstance { args, fields })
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

/// The optional properties that must be stored with their presence because
/// their record is seen as one whose property is (`crate::presence_storage`):
/// `"v" in slot` asks the object, which was built as another record type.
pub(crate) fn presence_of_sources(mir: &Mir) -> Vec<(Symbol, Symbol)> {
    if mir.presence_fields.is_empty() {
        return Vec::new();
    }
    let views = StructuralViews::plan(mir);
    let mut found = BTreeSet::new();
    for (target, sources) in &views.implementors {
        for source in sources {
            let Some(shape) = is_viewable_shape(mir, *source) else {
                continue;
            };
            for field in crate::classes::effective_interface_fields(mir, shape) {
                let optional = field.optional
                    && matches!(
                        mir.types.get(field.ty),
                        Some(Type::Optional(_, smelt_hir::Absence::Undefined))
                    );
                if optional
                    && crate::presence_storage::is_presence_field(mir, *target, field.name)
                    && !crate::presence_storage::is_presence_field(mir, *source, field.name)
                {
                    found.insert((source.0, field.name.0));
                }
            }
        }
    }
    found
        .into_iter()
        .map(|(record, field)| (Symbol(record), Symbol(field)))
        .collect()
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
    if let Some(shape) = is_viewable_shape(mir, name) {
        return Some(crate::classes::effective_interface_fields(mir, shape));
    }
    let class = is_viewable_class(mir, name)?;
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
/// - not generic (a generic class's cell is `RefCell<NameInner<T>>`, one
///   type per instantiation, and a widened one is a placeholder,
///   `crate::class_widening`);
/// - a class with subclasses qualifies when each of them does and stores the
///   viewed properties at the base's types ([`StructuralViews::plan`]): its
///   handle is polymorphic (`Rc<dyn NameSmeltCell>`), every concrete cell of
///   the hierarchy implements the target's trait, and the conversion goes
///   through the cell trait's `smelt_as_<Target>` method. A subclass's cell
///   is `RefCell<SubInner>`, which dereferences to its base's fields;
/// - no index-signature store or call signature (the same storage reasons as
///   [`is_viewable_shape`]).
///
/// The statics frame of a class a function evaluates per call qualifies too:
/// it is the class value, and its cell holds the statics a view shares.
pub(crate) fn is_viewable_class(mir: &Mir, name: Symbol) -> Option<&smelt_mir::MirClass> {
    let class = crate::classes::find_class(mir, name)?;
    let callable = mir
        .interfaces
        .iter()
        .find(|interface| interface.name == name)
        .is_some_and(|interface| crate::classify::is_callable_shape(mir, interface));
    (class.type_params.is_empty()
        && !callable
        && !crate::classify::class_has_index_store(mir, name))
    .then_some(class)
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
/// the type `base` declares. A subclass redeclaring one narrower stores it
/// at the declaring level's type
/// (`class_polymorphism::redeclared_field_storage`), which a lent accessor
/// cannot answer, so the conversion keeps copying.
pub(crate) fn lends_as_base(mir: &Mir, cell: Symbol, base: Symbol, target: Symbol) -> bool {
    let (Some(cell_fields), Some(base_fields), Some(target_shape)) = (
        view_source_fields(mir, cell),
        view_source_fields(mir, base),
        is_viewable_shape(mir, target),
    ) else {
        return false;
    };
    crate::classes::effective_interface_fields(mir, target_shape)
        .iter()
        .all(|wanted| {
            let at = |fields: &[MirField]| {
                fields
                    .iter()
                    .find(|field| field.name == wanted.name)
                    .map(|field| field.ty)
            };
            at(&cell_fields) == at(&base_fields)
                && (at(&cell_fields).is_some() || may_lack(mir, cell, wanted))
        })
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
    /// A wider type ([`property_widens`]): each access converts.
    Converted,
    /// A type that differs in the records it holds, each seen as the other one
    /// (`crate::seen_records`): a read answers the stored object at the view's type.
    Viewed,
    /// The record does not declare it: what is kept beside the object's cell
    /// (`crate::stray_storage`), else the absence.
    Absent,
}

/// The [`FieldAccess`] of a property stored at `held` seen at `wanted`;
/// `None` when the view cannot reach it.
pub(crate) fn field_access(
    mir: &Mir,
    seen: &SeenRecords,
    held: TypeId,
    wanted: TypeId,
) -> Option<FieldAccess> {
    if held == wanted {
        Some(FieldAccess::Lent)
    } else if property_widens(&mir.types, held, wanted) {
        Some(FieldAccess::Converted)
    } else if seen.sees(mir, held, wanted) {
        Some(FieldAccess::Viewed)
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
/// paired with itself.
fn for_each_record_pair(
    mir: &Mir,
    facts: &RecordFacts,
    source: TypeId,
    slot: TypeId,
    depth: u8,
    pair: &mut impl FnMut(Symbol, Symbol),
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
        // A slot naming a type parameter is bound from the value instead.
        (Some(Type::Class { name, .. }), Some(Type::Class { args, .. }))
            if !args.iter().any(|arg| {
                crate::generic_bindings::visit_type_params(mir, *arg, &mut |_| true)
            }) =>
        {
            pair(*name, *name);
        }
        (Some(Type::List(from)), Some(Type::List(to))) => {
            for_each_record_pair(mir, facts, *from, *to, deeper, pair);
        }
        (Some(Type::Dict(_, from)), Some(Type::Dict(_, to))) => {
            for_each_record_pair(mir, facts, *from, *to, deeper, pair);
        }
        (Some(Type::Tuple(from)), Some(Type::Tuple(to))) if from.len() == to.len() => {
            for (from_item, to_item) in from.iter().zip(to) {
                for_each_record_pair(mir, facts, *from_item, *to_item, deeper, pair);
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
                    for_each_record_pair(mir, facts, *arm, fit.arm, deeper, pair);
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

/// Whether the class `class`, as an object, can be viewed as the shape
/// `target`: every property `target` declares is a static field of the class
/// that a view reaches ([`static_side_fields`]), at the same type or a
/// narrower one ([`seen_in_place`]).
pub(crate) fn static_side_shares(mir: &Mir, class: Symbol, target: Symbol) -> bool {
    let Some(shape) = is_viewable_shape(mir, target) else {
        return false;
    };
    let held = static_side_fields(mir, class);
    let wanted = crate::classes::effective_interface_fields(mir, shape);
    let properties = wanted
        .iter()
        .map(|field| (held.get(&field.name).copied(), field.ty));
    seen_in_place(&mir.types, properties)
}

/// Call `found(class, target)` for every place a class is read as an object of
/// the shape `target`.
fn for_each_static_side_view(mir: &Mir, mut found: impl FnMut(Symbol, Symbol)) {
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
                && let Some(Type::Class { name, .. }) = type_of(*dest)
                && static_side_shares(mir, *class, *name)
            {
                found(*class, *name);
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
    /// The generic pairs whose conversion stays a copy ([`Self::copies`]).
    copies: HashSet<(Symbol, Symbol)>,
    /// The generic targets that can be seen at other type arguments than their
    /// object has ([`crate::view_retarget`]).
    retargets: HashSet<Symbol>,
    /// The pairs of records that share, with what their properties need.
    seen: SeenRecords,
    /// The classes of the instances a view answers as ones of an ancestor.
    upcast: HashSet<Symbol>,
    /// Whether some access of a view converts its value through the erased
    /// carrier.
    erases: bool,
}

/// Whether the record `name` declares type parameters.
fn is_generic(mir: &Mir, name: Symbol) -> bool {
    !record_type_params(mir, name).is_empty()
}

/// Move into `edges` every open pair one of whose records is shared for another
/// reason, or through a pair already in `edges`, and every one that the views of
/// `edges` need for their properties; the others are answered as copies.
fn settle_open_edges(
    mir: &Mir,
    seen: &SeenRecords,
    edges: &mut BTreeSet<(usize, usize)>,
    mut open: BTreeSet<(usize, usize)>,
    name_at: &impl Fn(usize) -> Option<Symbol>,
) -> HashSet<(Symbol, Symbol)> {
    if open.is_empty() {
        return HashSet::new();
    }
    let mut shared = crate::classify::references_besides_views(mir);
    for (from, to) in edges.iter() {
        shared.extend([name_at(*from), name_at(*to)].into_iter().flatten());
    }
    loop {
        let needed = property_pairs(seen, edges, name_at);
        let (views, rest): (BTreeSet<_>, BTreeSet<_>) = open.into_iter().partition(|(from, to)| {
            let (Some(source), Some(target)) = (name_at(*from), name_at(*to)) else {
                return false;
            };
            shared.contains(&source)
                || shared.contains(&target)
                || needed.contains(&(source, target))
        });
        open = rest;
        if views.is_empty() {
            break;
        }
        for (from, to) in views {
            shared.extend([name_at(from), name_at(to)].into_iter().flatten());
            edges.insert((from, to));
        }
    }
    open.into_iter()
        .filter_map(|(from, to)| Some((name_at(from)?, name_at(to)?)))
        .collect()
}

/// Every pair of records that the views of `edges` see through their properties: a
/// record is seen as each one its conversions lead to.
fn property_pairs(
    seen: &SeenRecords,
    edges: &BTreeSet<(usize, usize)>,
    name_at: &impl Fn(usize) -> Option<Symbol>,
) -> HashSet<Pair> {
    if !seen.has_parts() {
        return HashSet::new();
    }
    led_to(edges, name_at)
        .into_iter()
        .flat_map(|pair| seen.parts(pair))
        .filter_map(|part| match part {
            Part::Seen(other) => Some(*other),
            Part::Upcast(_) | Part::Rearmed => None,
        })
        .collect()
}

/// Every pair of records the conversions of `edges` lead from and to.
fn led_to(
    edges: &BTreeSet<(usize, usize)>,
    name_at: &impl Fn(usize) -> Option<Symbol>,
) -> Vec<Pair> {
    let mut targets: HashMap<usize, Vec<usize>> = HashMap::new();
    for (from, to) in edges {
        targets.entry(*from).or_default().push(*to);
    }
    targets
        .keys()
        .copied()
        .collect::<BTreeSet<usize>>()
        .into_iter()
        .flat_map(|from| {
            reachable([from], &targets)
                .into_iter()
                .filter(move |to| *to != from)
                .map(move |to| (from, to))
        })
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
/// - no class is seen as one of those records and lacks a static `b`: the view of a
///   static side has no object to keep the property beside;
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
    seen_records: &SeenRecords,
    edges: &BTreeSet<(usize, usize)>,
    name_at: &impl Fn(usize) -> Option<Symbol>,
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
        let absent: Vec<ViewedField> = view_instance(mir, seen_records, from, to)
            .into_iter()
            .flat_map(|instance| instance.fields)
            .filter(|field| field.held.is_none())
            .collect();
        if absent.is_empty() && seen_records.parts((from, to)).is_empty() {
            continue;
        }
        let (built, seen) = known.entry(edge.0).or_insert_with(|| {
            let built = reachable([edge.0], &sources);
            let seen = reachable(built.iter().copied(), &targets);
            (records(built), records(seen))
        });
        let fits = |other: Symbol| {
            absent.iter().all(|field| {
                crate::classify::record_field_type(mir, other, field.name).is_none_or(|ty| {
                    field_access(mir, seen_records, ty, field.wanted).is_some()
                        || field_access(mir, seen_records, field.wanted, ty).is_some()
                })
            })
        };
        let class_lacks = statics
            .iter()
            .any(|(class, shape)| built.contains(shape) && !static_side_shares(mir, *class, to));
        if class_lacks
            || built
                .iter()
                .any(|own| *own != to && !shares(mir, seen_records, *own, to))
            || seen.iter().any(|other| !fits(*other))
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

/// Call `flow(source, slot)` for every value handed to a slot: those of
/// [`crate::classify::for_each_value_flow_into_parts`], and an argument of a generic
/// function against its parameter at the type arguments the call states. A generic
/// closure states none: a value handed to its `T` reaches what the other arguments
/// hold at `T` ([`for_each_generic_closure_flow`]).
fn for_each_record_flow(mir: &Mir, mut flow: impl FnMut(TypeId, TypeId)) {
    crate::classify::for_each_value_flow_into_parts(mir, &mut flow);
    for_each_generic_closure_flow(mir, &mut flow);
    for body in mir.bodies() {
        for block in body.blocks {
            let Some(smelt_mir::Terminator::Call { callee, args, .. }) = &block.terminator else {
                continue;
            };
            for (index, declared, at) in crate::stray_storage::stated_parameters(mir, callee) {
                if at != declared
                    && let Some(
                        smelt_mir::Operand::Copy(smelt_mir::Place::Local(local))
                        | smelt_mir::Operand::Move(smelt_mir::Place::Local(local)),
                    ) = args.get(index)
                    && let Some(decl) = body.local_decl(*local)
                {
                    flow(decl.ty, at);
                }
            }
        }
    }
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

/// Add to `open` the pairs of records that the views of `edges` and `open` see
/// through their properties, and through the properties of those. A property that is
/// written takes a value of the view's type, so its pair is there the other way
/// round too, where that one shares.
fn add_property_edges(
    mir: &Mir,
    subclasses: &Subclasses<'_>,
    seen: &mut SeenRecords,
    edges: &BTreeSet<(usize, usize)>,
    open: &mut BTreeSet<(usize, usize)>,
    name_at: &impl Fn(usize) -> Option<Symbol>,
    edges_of: &impl Fn(Pair) -> Vec<(usize, usize)>,
) {
    let written = crate::stray_storage::written_names(mir);
    loop {
        let all: BTreeSet<(usize, usize)> = edges.union(open).copied().collect();
        // What a record is seen as after two conversions.
        let views = led_to(&all, name_at);
        seen.ask(mir, subclasses, views.iter().copied());
        let mut wanted: BTreeSet<(usize, usize)> = BTreeSet::new();
        for pair in views {
            let Some(instance) = view_instance(mir, seen, pair.0, pair.1) else {
                continue;
            };
            for field in instance.fields {
                let Some(parts) = field
                    .held
                    .filter(|held| *held != field.wanted)
                    .and_then(|held| seen.crossing(mir, held, field.wanted))
                else {
                    continue;
                };
                for part in parts {
                    let Part::Seen((from, to)) = part else {
                        continue;
                    };
                    wanted.extend(edges_of((from, to)));
                    if written.contains(&field.name) && is_viewable_shape(mir, from).is_some() {
                        seen.ask(mir, subclasses, [(to, from)]);
                        if seen.shares((to, from)) {
                            wanted.extend(edges_of((to, from)));
                        }
                    }
                }
            }
        }
        let before = open.len();
        open.extend(wanted.difference(edges));
        if open.len() == before {
            return;
        }
    }
}

impl StructuralViews {
    /// Plan the views of `mir`: one `source -> target` conversion per value
    /// flow between two shapes that [`shares`].
    pub(crate) fn plan(mir: &Mir) -> Self {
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
        let mut flows: Vec<Pair> = Vec::new();
        // Pairs with a generic record, a view only where someone could tell it
        // from a copy (the module docs, "Generic records"), and those that only a
        // property of another pair needs.
        let mut open_edges: BTreeSet<(usize, usize)> = BTreeSet::new();
        let subclasses = Subclasses::of(mir);
        let facts = RecordFacts::default();
        for_each_record_flow(mir, |source, slot| {
            for_each_record_pair(mir, &facts, source, slot, 0, &mut |from, to| {
                if !judged.insert((from, to)) {
                    return;
                }
                // One record at other type arguments: its handle is wrapped
                // (`crate::view_retarget`).
                if from == to {
                    if crate::view_retarget::wrappable(mir, to)
                        && let Some(index) = position.get(&to)
                    {
                        open_edges.insert((*index, *index));
                    }
                    return;
                }
                flows.push((from, to));
            });
        });
        let mut seen = SeenRecords::default();
        seen.ask(mir, &subclasses, flows.iter().copied());
        // A value of a class with subclasses may be an instance of any of them:
        // each one's cell is viewed as the target too.
        let edges_of = |(from, to): Pair| {
            let target = position.get(&to).copied();
            std::iter::once(from)
                .chain(subclasses.descendants(from))
                .filter_map(|cell| Some((position.get(&cell).copied()?, target?)))
                .collect::<Vec<_>>()
        };
        for pair in flows {
            if !seen.shares(pair) {
                continue;
            }
            if is_generic(mir, pair.0) || is_generic(mir, pair.1) {
                open_edges.extend(edges_of(pair));
            } else {
                edges.extend(edges_of(pair));
            }
        }
        let name_at = |index: usize| order.get(index).copied();
        if seen.has_parts() {
            add_property_edges(
                mir,
                &subclasses,
                &mut seen,
                &edges,
                &mut open_edges,
                &name_at,
                &edges_of,
            );
        }
        loop {
            let refused = absent_edges_refused(
                mir,
                &seen,
                &edges.union(&open_edges).copied().collect(),
                &name_at,
            );
            let mut gone: Vec<Pair> = Vec::new();
            for edge in &refused {
                trace_refused(mir, name_at(edge.0), name_at(edge.1));
                edges.remove(edge);
                open_edges.remove(edge);
                gone.extend(name_at(edge.0).zip(name_at(edge.1)));
            }
            if !seen.has_parts() || refused.is_empty() {
                break;
            }
            // Those that needed them.
            for pair in seen.remove(gone) {
                for edge in edges_of(pair) {
                    edges.remove(&edge);
                    open_edges.remove(&edge);
                }
            }
        }
        let copies = settle_open_edges(mir, &seen, &mut edges, open_edges, &name_at);
        let upcast: HashSet<Symbol> = led_to(&edges, &name_at)
            .into_iter()
            .flat_map(|pair| seen.parts(pair))
            .filter_map(|part| match part {
                Part::Upcast((from, to)) => Some([*from, *to]),
                Part::Seen(_) | Part::Rearmed => None,
            })
            .flatten()
            .collect();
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
        for_each_static_side_view(mir, |class, target| {
            direct_sources.entry(target).or_default();
            static_sides.entry(class).or_default().push(target);
        });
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
        for (target, sources) in &implementors {
            for source in sources {
                targets.entry(*source).or_default().push(*target);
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
        let mut erases = !static_sides.is_empty();
        // A static is no field of a cell to lend, so every access converts.
        for target in static_sides.values().flatten() {
            let shape = is_viewable_shape(mir, *target);
            converted_fields.extend(
                shape
                    .into_iter()
                    .flat_map(|found| crate::classes::effective_interface_fields(mir, found))
                    .map(|field| (*target, field.name)),
            );
        }
        for (target, sources) in &implementors {
            let Some(shape) = is_viewable_shape(mir, *target) else {
                continue;
            };
            for wanted in crate::classes::effective_interface_fields(mir, shape) {
                let keyed = crate::presence_storage::is_presence_field(mir, *target, wanted.name);
                let converted = sources.iter().any(|source| {
                    (keyed
                        && !crate::presence_storage::is_presence_field(mir, *source, wanted.name))
                        || view_instance(mir, &seen, *source, *target).is_some_and(|instance| {
                            instance.fields.iter().any(|field| {
                                let access = field.access(mir, &seen);
                                erases |= field.name == wanted.name
                                    && access == Some(FieldAccess::Converted);
                                field.name == wanted.name && access != Some(FieldAccess::Lent)
                            })
                        })
                });
                if converted {
                    converted_fields.insert((*target, wanted.name));
                }
            }
        }
        let mut retargets: HashSet<Symbol> = direct_sources
            .keys()
            .copied()
            .filter(|target| crate::view_retarget::wrappable(mir, *target))
            .collect();
        let mut views = Self {
            static_sides,
            direct_sources,
            implementors,
            targets,
            converted_fields,
            copies,
            retargets: HashSet::new(),
            seen,
            upcast,
            erases,
        };
        crate::view_retarget::settle(mir, &views, &mut retargets);
        for target in &retargets {
            for property in crate::view_retarget::converted_properties(mir, *target) {
                views.converted_fields.insert((*target, property));
                views.erases = true;
            }
        }
        views.retargets = retargets;
        views
    }

    /// Whether a handle of the view target `name` may wrap one at other type
    /// arguments ([`crate::view_retarget`]).
    pub(crate) fn retargets(&self, name: Symbol) -> bool {
        self.retargets.contains(&name)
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

    /// The pairs of records that share.
    pub(crate) const fn seen(&self) -> &SeenRecords {
        &self.seen
    }

    /// Whether the access of some view converts its value through the erased
    /// carrier, whose checked store is then part of the runtime.
    pub(crate) const fn erases_values(&self) -> bool {
        self.erases
    }

    /// Whether every value of type `wanted` written through a view goes back into
    /// a property stored at `held`, seen as `wanted` ([`FieldAccess::Viewed`]), as
    /// the object it is.
    pub(crate) fn takes_back(&self, mir: &Mir, held: TypeId, wanted: TypeId) -> bool {
        if held == wanted {
            return true;
        }
        match (mir.types.get(held), mir.types.get(wanted)) {
            (Some(Type::Optional(stored, _)), Some(Type::Optional(seen, _))) => {
                self.takes_back(mir, *stored, *seen)
            }
            (Some(Type::Class { name: own, .. }), Some(Type::Class { name: seen, .. })) => {
                self.converts(*seen, *own)
            }
            (_, Some(Type::Union(_))) => {
                let (Some(own), Some(seen)) = (stored_arms(mir, &held), stored_arms(mir, &wanted))
                else {
                    return false;
                };
                seen.iter().all(|arm| {
                    own.contains(arm)
                        || own.iter().any(|stored| {
                            self.seen.entered(mir, *stored, seen) == [*arm]
                                && self.takes_back(mir, *stored, *arm)
                        })
                })
            }
            _ => false,
        }
    }

    /// Whether any view converts a property ([`Self::converts_field`]): the
    /// field guards are then part of the runtime.
    pub(crate) fn has_converted_fields(&self) -> bool {
        !self.converted_fields.is_empty()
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
}

impl AccessorNames {
    /// The mutable borrow of the property through the handle `base`, which
    /// passes the object's cell when a write may `leave` a value there that
    /// its field cannot hold (`crate::stray_storage`).
    pub(crate) fn write_call(&self, base: &str, leave: bool) -> String {
        let cell = if leave {
            format!("::std::rc::Rc::clone(&{base}.0).smelt_any()")
        } else {
            String::new()
        };
        format!("(*{base}.0.{}({cell}))", self.get_mut)
    }
}

/// The trait methods every view trait declares besides its accessors.
const RESERVED_METHODS: &[&str] = &[
    "smelt_any",
    "smelt_debug",
    "smelt_identity",
    "smelt_root",
    "into_smelt_unknown_as_concrete",
];

/// The accessor names of the properties `fields` of one view target, by
/// field symbol.
///
/// A property `label` is read through `label()` and written through
/// `label_mut()`. When two of those names would meet (a record declaring both
/// `label` and `label_mut`, or a property named like one of the trait's own
/// methods) every accessor of that trait takes the `smelt_field_` prefix
/// instead, which no planned field name carries.
pub(crate) fn accessor_names(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    fields: &[MirField],
) -> HashMap<Symbol, AccessorNames> {
    let plain = |field: &MirField| context.names().field_text(mir, field.name);
    let named = |prefix: &str| -> HashMap<Symbol, AccessorNames> {
        fields
            .iter()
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
                        get,
                    },
                )
            })
            .collect()
    };
    let direct = named("");
    let mut seen: HashSet<&str> = RESERVED_METHODS.iter().copied().collect();
    let clash = direct.values().any(|names| {
        !seen.insert(names.get.strip_prefix("r#").unwrap_or(&names.get))
            || !seen.insert(names.get_mut.as_str())
            || names.get.starts_with("smelt_as_")
            || names.get.starts_with("r#smelt_as_")
            || names.get.starts_with("smelt_store_")
    });
    if clash { named("smelt_field_") } else { direct }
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
/// `None` when `source` does not have the properties of it.
pub(crate) fn instance_args(mir: &Mir, source: Symbol, target: Symbol) -> Option<Vec<TypeId>> {
    if source != target {
        return matched_fields(mir, source, target).map(|instance| instance.args);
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
fn scoped_type_text(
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

/// The declaration of `target`'s view trait (see the module docs).
///
/// `field_types` gives each of `target`'s properties its rendered Rust type,
/// in declaration order. `erases` is whether the crate carries the erased
/// runtime, so the trait declares the erasure method.
pub(crate) fn view_trait_declaration(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    target: Symbol,
    fields: &[MirField],
    field_types: &[String],
    erases: bool,
) -> Result<String, crate::EmitError> {
    let type_name = context.names().type_name(target)?.as_str().to_owned();
    let generics = own_generics_text(mir, context, target)?;
    let names = accessor_names(mir, context, fields);
    let mut methods = Vec::new();
    for (field, field_type) in fields.iter().zip(field_types) {
        let Some(accessors) = names.get(&field.name) else {
            continue;
        };
        let (read, write) = guard_types(context, target, field.name);
        methods.push(format!(
            "fn {}(&self) -> {read}<'_, {field_type}>;",
            accessors.get
        ));
        let leaves = context.strays().leaves(target, field.name);
        methods.push(format!(
            "fn {}(&self{}) -> {write}<'_, {field_type}>;",
            accessors.get_mut,
            cell_param(leaves)
        ));
        if leaves {
            let store = crate::stray_storage::store_signature(&accessors.get_mut);
            methods.push(format!("{store};"));
        }
    }
    methods.push(
        "fn smelt_any(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn ::std::any::Any>;".to_owned(),
    );
    methods.push(
        "fn smelt_debug(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result;"
            .to_owned(),
    );
    if erases {
        methods.push(
            "fn into_smelt_unknown_as_concrete(self: ::std::rc::Rc<Self>) -> SmeltUnknown;"
                .to_owned(),
        );
    }
    if wrapped(context, target, erases) {
        methods.extend(
            crate::view_retarget::TRAIT_METHODS
                .iter()
                .map(|text| (*text).to_owned()),
        );
    }
    for further in context.structural_views().targets(target) {
        let further_type = context.names().type_name(*further)?.as_str().to_owned();
        methods.push(format!(
            "fn {}(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn {}{}>;",
            upcast_method_name(&further_type),
            view_trait_name(&further_type),
            instance_args_text(mir, context, target, *further)?
        ));
    }
    Ok(format!(
        "#[allow(dead_code, non_snake_case)]\ntrait {}{generics} {{ {} }}",
        view_trait_name(&type_name),
        methods.join(" ")
    ))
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

/// `impl <Target>SmeltView for RefCell<<Concrete>Inner>`: the cell of the
/// shape `concrete` (the target itself, or a shape that converts to it)
/// answering `target`'s properties from its own fields.
pub(crate) fn view_impl_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    target: Symbol,
    concrete: Symbol,
    fields: &[MirField],
    field_types: &[String],
    erases: bool,
) -> Result<String, crate::EmitError> {
    let target_type = context.names().type_name(target)?.as_str().to_owned();
    let concrete_type = context.names().type_name(concrete)?.as_str().to_owned();
    let concrete_generics = own_generics_text(mir, context, concrete)?;
    let scope: HashSet<Symbol> = record_type_params(mir, concrete).into_iter().collect();
    let instance = view_instance(mir, context.structural_views().seen(), concrete, target);
    let names = accessor_names(mir, context, fields);
    let view_trait = view_trait_name(&target_type);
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
        // One symbol is one planned field name, so the concrete record
        // stores this property under the same Rust field.
        let stored = context.names().field_text(mir, field.name);
        let slot = ViewedSlot {
            stored: &stored,
            source_keyed: crate::presence_storage::is_presence_field(mir, concrete, field.name),
            target_keyed: crate::presence_storage::is_presence_field(mir, target, field.name),
        };
        let (lend_read, lend_write) = slot.lent();
        let (read, write) = guard_types(context, target, field.name);
        let (held, wanted) = if concrete == target {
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
        let leaves = context.strays().leaves(target, field.name);
        let strays = context.strays().stores(concrete, field.name);
        let order = own_keys_text(context, concrete, &concrete_type, &concrete_generics);
        let Some(held) = held else {
            let wanted_text = scoped_type_text(mir, context, wanted, &scope)?;
            let absent = crate::stray_storage::AbsentField {
                crossing: &crossing,
                name: field.name,
                wanted: (wanted, &wanted_text),
                keyed: slot.target_keyed,
                view_trait: &view_trait,
            };
            let current = absent.current(strays, false)?;
            let replaced = absent.current(strays, true)?;
            let on_write = absent.written(&accessors.get_mut, leaves)?;
            methods.push(format!(
                "fn {}(&self) -> {read}<'_, {answered}> {{ SmeltFieldRead::Owned({current}) }}",
                accessors.get
            ));
            methods.push(format!(
                "fn {}(&self{}) -> {write}<'_, {answered}> {{ SmeltFieldWrite::converted({replaced}, move |smelt_value| {{ {on_write} }}) }}",
                accessors.get_mut,
                cell_param(leaves)
            ));
            if leaves {
                methods.push(absent.store_text(&accessors.get_mut, &order));
            }
            continue;
        };
        let access =
            field_access(mir, context.structural_views().seen(), held, wanted).map(|found| {
                // A property with no presence of its own is present in the view.
                if slot.target_keyed && !slot.source_keyed && found == FieldAccess::Lent {
                    FieldAccess::Converted
                } else {
                    found
                }
            });
        let held_text = scoped_type_text(mir, context, held, &scope)?;
        let wanted_text = scoped_type_text(mir, context, wanted, &scope)?;
        let stray = crate::stray_storage::StrayField {
            crossing: &crossing,
            name: field.name,
            held: (held, &held_text),
            wanted: (wanted, &wanted_text),
            stored: &stored,
            source_keyed: slot.source_keyed,
            target_keyed: slot.target_keyed,
            view_trait: &view_trait,
        };
        let (read_body, write_body) = match access {
            Some(FieldAccess::Lent) if read == LENT_READ => (lend_read, lend_write),
            Some(FieldAccess::Lent) => (
                format!("SmeltFieldRead::Cell({lend_read})"),
                format!("SmeltFieldWrite::Cell({lend_write})"),
            ),
            Some(FieldAccess::Converted) if strays => {
                let seen =
                    slot.seen(&|value| widened_value_text(&crossing, value, held, wanted))?;
                let current = stray.current(&seen, false)?;
                let replaced = stray.current(&seen, true)?;
                let on_write = if leaves {
                    let fit = fitting_value_text(&crossing, "smelt_held", wanted, held)?;
                    stray.written(
                        &accessors.get_mut,
                        "smelt_held",
                        &fit,
                        &crate::stray_storage::OtherValue::Erased,
                    )
                } else {
                    // Nothing in the program writes it through this view.
                    slot.kept(&|value| narrowed_value_text(&crossing, value, wanted, held))?
                };
                (
                    format!("SmeltFieldRead::Owned({current})"),
                    format!(
                        "SmeltFieldWrite::converted({replaced}, move |smelt_value| {{ {on_write} }})"
                    ),
                )
            }
            Some(FieldAccess::Converted) => {
                let seen =
                    slot.seen(&|value| widened_value_text(&crossing, value, held, wanted))?;
                let kept =
                    slot.kept(&|value| narrowed_value_text(&crossing, value, wanted, held))?;
                (
                    format!("SmeltFieldRead::Owned({seen})"),
                    format!("SmeltFieldWrite::converted({seen}, move |smelt_value| {{ {kept} }})"),
                )
            }
            Some(FieldAccess::Viewed) => {
                let read_as = |value: &str| crossing.converted(value, held, wanted);
                let seen = slot.seen(&read_as)?;
                let (current, replaced) = if strays {
                    (stray.current(&seen, false)?, stray.current(&seen, true)?)
                } else {
                    (seen.clone(), seen)
                };
                let on_write = if leaves {
                    let back = restored_value_text(&crossing, "smelt_held", wanted, held)?;
                    let other = crossing.erased(wanted, "smelt_whole")?;
                    let fit = format!(
                        "{{ let smelt_whole = smelt_held.clone(); match {back} {{ Some(smelt_own) => Ok(smelt_own), None => Err({other}) }} }}"
                    );
                    let not_held = crate::stray_storage::OtherValue::NotHeld { order: &order };
                    stray.written(&accessors.get_mut, "smelt_held", &fit, &not_held)
                } else {
                    slot.kept(&|value| {
                        Ok(format!(
                            "match {} {{ Some(smelt_own) => smelt_own, None => unreachable!(\"no view writes another record\") }}",
                            restored_value_text(&crossing, value, wanted, held)?
                        ))
                    })?
                };
                (
                    format!("SmeltFieldRead::Owned({current})"),
                    format!(
                        "SmeltFieldWrite::converted({replaced}, move |smelt_value| {{ {on_write} }})"
                    ),
                )
            }
            Some(FieldAccess::Absent) | None => {
                return Err(crate::EmitError::new(
                    "a structural view's implementor stores a property its target cannot view",
                ));
            }
        };
        let (before_read, before_write) = if strays && access == Some(FieldAccess::Lent) {
            (
                format!("{} ", stray.before_lent(false)),
                format!("{} ", stray.before_lent(true)),
            )
        } else {
            (String::new(), String::new())
        };
        methods.push(format!(
            "fn {}(&self) -> {read}<'_, {answered}> {{ {before_read}{read_body} }}",
            accessors.get
        ));
        methods.push(format!(
            "fn {}(&self{}) -> {write}<'_, {answered}> {{ {before_write}{write_body} }}",
            accessors.get_mut,
            cell_param(leaves)
        ));
        if leaves {
            methods.push(stray.store_text(&accessors.get_mut, &order)?);
        }
    }
    methods.push(
        "fn smelt_any(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn ::std::any::Any> { self }"
            .to_owned(),
    );
    methods.push(
        "fn smelt_debug(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { ::std::fmt::Debug::fmt(&*::std::cell::RefCell::borrow(self), formatter) }"
            .to_owned(),
    );
    if erases {
        // The object erases as the record it was built as: that record's own
        // erased view, with all of its properties. A view target's own cell
        // erases through its inherent method, never back through the trait.
        let erase = if context.structural_views().is_target(concrete) {
            format!("{concrete_type}(self).{OWN_ERASURE_METHOD}()")
        } else {
            format!("IntoSmeltUnknown::into_smelt_unknown({concrete_type}(self))")
        };
        methods.push(format!(
            "fn into_smelt_unknown_as_concrete(self: ::std::rc::Rc<Self>) -> SmeltUnknown {{ {erase} }}"
        ));
    }
    if wrapped(context, target, erases) {
        methods.extend(
            crate::view_retarget::CELL_METHODS
                .iter()
                .map(|text| (*text).to_owned()),
        );
    }
    for further in context.structural_views().targets(target) {
        let further_type = context.names().type_name(*further)?.as_str().to_owned();
        methods.push(format!(
            "fn {}(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn {}{}> {{ self }}",
            upcast_method_name(&further_type),
            view_trait_name(&further_type),
            instance_args_text(mir, context, concrete, *further)?
        ));
    }
    Ok(format!(
        "#[allow(non_snake_case)]\nimpl{} {}{} for ::std::cell::RefCell<{concrete_type}Inner{concrete_generics}> {{ {} }}",
        own_impl_generics_text(mir, context, concrete)?,
        view_trait_name(&target_type),
        instance_args_text(mir, context, concrete, target)?,
        methods.join(" ")
    ))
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

/// The static side of `class` as an object of the shape `target`: the unit
/// struct (with the first of the class's targets) and its implementation of
/// the target's trait. `erased` is the class value it erases to.
pub(crate) fn static_side_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    (class, declares): (Symbol, bool),
    target: Symbol,
    (fields, field_types): (&[MirField], &[String]),
    statics: &[StaticSideField],
    erased: Option<&str>,
) -> Result<String, crate::EmitError> {
    let target_type = context.names().type_name(target)?.as_str().to_owned();
    let side = static_side_name(context.names().type_name(class)?.as_str());
    let names = accessor_names(mir, context, fields);
    // A static property has no type parameter in scope.
    let scope = HashSet::new();
    let crossing = Crossing {
        mir,
        context,
        scope: &scope,
    };
    let mut methods = Vec::new();
    for (field, field_type) in fields.iter().zip(field_types) {
        let (Some(accessors), Some(held)) = (
            names.get(&field.name),
            statics
                .iter()
                .find(|candidate| candidate.name == field.name),
        ) else {
            return Err(crate::EmitError::new(
                "a class viewed as an object lacks a property of the view",
            ));
        };
        let current = widened_value_text(&crossing, &held.read, held.ty, field.ty)?;
        let stored = narrowed_value_text(&crossing, "smelt_value", field.ty, held.ty)?;
        methods.push(format!(
            "fn {}(&self) -> SmeltFieldRead<'_, {field_type}> {{ SmeltFieldRead::Owned({current}) }}",
            accessors.get
        ));
        methods.push(format!(
            "fn {}(&self) -> SmeltFieldWrite<'_, {field_type}> {{ SmeltFieldWrite::converted({current}, |smelt_value| {{ let smelt_stored = {stored}; {}; }}) }}",
            accessors.get_mut, held.store
        ));
    }
    methods.push(
        "fn smelt_any(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn ::std::any::Any> { self }"
            .to_owned(),
    );
    methods.push(
        "fn smelt_debug(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { ::std::fmt::Debug::fmt(self, formatter) }"
            .to_owned(),
    );
    if let Some(class_value) = erased {
        methods.push(format!(
            "fn into_smelt_unknown_as_concrete(self: ::std::rc::Rc<Self>) -> SmeltUnknown {{ {class_value} }}"
        ));
    }
    for further in context.structural_views().targets(target) {
        let further_type = context.names().type_name(*further)?.as_str().to_owned();
        methods.push(format!(
            "fn {}(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn {}> {{ self }}",
            upcast_method_name(&further_type),
            view_trait_name(&further_type)
        ));
    }
    let class_name = mir.symbols.source(class).unwrap_or_default();
    let declaration = if declares {
        format!(
            "/// The class `{class_name}` itself, as an object whose properties are its statics.\n#[derive(Debug)]\nstruct {side};\nimpl {side} {{ fn of_class() -> ::std::rc::Rc<Self> {{ ::std::thread_local! {{ static SMELT_SIDE: ::std::rc::Rc<{side}> = ::std::rc::Rc::new({side}); }} SMELT_SIDE.with(::std::rc::Rc::clone) }} }}\n"
        )
    } else {
        String::new()
    };
    Ok(format!(
        "{declaration}#[allow(non_snake_case)]\nimpl {} for {side} {{ {} }}",
        view_trait_name(&target_type),
        methods.join(" ")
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
    /// The Rust field.
    stored: &'text str,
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
        let stored = self.stored;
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
                "::std::cell::Ref::map(::std::cell::RefCell::borrow(self), |smelt_inner| {shared})"
            ),
            format!(
                "::std::cell::RefMut::map(::std::cell::RefCell::borrow_mut(self), |smelt_inner| {mutable})"
            ),
        )
    }

    /// The property as the target sees it, its value converted by `widen`.
    fn seen(&self, widen: &Convert<'_>) -> Result<String, crate::EmitError> {
        let held = format!("::std::cell::RefCell::borrow(self).{}", self.stored);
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
        let stored = format!("::std::cell::RefCell::borrow_mut(self).{}", self.stored);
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
/// target's type are those same borrows).
pub(crate) fn guard_types(
    context: &crate::emitter::EmitContext,
    target: Symbol,
    field: Symbol,
) -> (&'static str, &'static str) {
    if context.structural_views().converts_field(target, field) {
        ("SmeltFieldRead", "SmeltFieldWrite")
    } else {
        (LENT_READ, "::std::cell::RefMut")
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
        Some(Type::Union(items)) if !renders_erased(mir, context, wanted)? => {
            let arms = context.arms_as_stored(mir, wanted, items);
            let arm = widened_arm(&mir.types, arms, held).ok_or_else(|| {
                crate::EmitError::new("a widened property is no arm of its union")
            })?;
            format!(
                "{}::M{arm}({})",
                context.union_name(mir, wanted),
                match arms.get(arm) {
                    Some(own) if counts_as_number(&mir.types, held, *own) =>
                        format!("{value} as f64"),
                    _ => value.to_owned(),
                }
            )
        }
        Some(Type::Float) if counts_as_number(&mir.types, held, wanted) => {
            format!("({value} as f64)")
        }
        // `unknown`, or a union the generated crate stores erased.
        _ if holds_bare_function(mir, held) => crossing.erased(held, value)?,
        _ => format!("IntoSmeltUnknown::into_smelt_unknown({value})"),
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
        Some(Type::Union(items)) if !renders_erased(mir, context, wanted)? => {
            let arms = context.arms_as_stored(mir, wanted, items);
            let arm = widened_arm(&mir.types, arms, held).ok_or_else(|| {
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
        _ => taken(value)?,
    })
}

/// `value`, an owned value of the type `wanted` that a view answers a property
/// stored at `held` at ([`FieldAccess::Viewed`]), as an `Option` of the stored type:
/// the same object, `None` for one that is no `held`.
fn restored_value_text(
    crossing: &Crossing<'_>,
    value: &str,
    wanted: TypeId,
    held: TypeId,
) -> Result<String, crate::EmitError> {
    let Crossing { mir, context, .. } = *crossing;
    let views = context.structural_views();
    Ok(match (mir.types.get(held), mir.types.get(wanted)) {
        _ if held == wanted => format!("Some({value})"),
        (Some(Type::Optional(stored, _)), Some(Type::Optional(seen, _))) => format!(
            "match {value} {{ None => Some(None), Some(smelt_present) => ({}).map(Some) }}",
            restored_value_text(crossing, "smelt_present", *seen, *stored)?
        ),
        (_, Some(Type::Optional(seen, _))) => format!(
            "match {value} {{ None => None, Some(smelt_present) => {} }}",
            restored_value_text(crossing, "smelt_present", *seen, held)?
        ),
        (Some(Type::Class { name: own, .. }), Some(Type::Class { name: seen, .. })) => {
            if views.converts(*seen, *own) {
                format!("Some({})", crossing.converted(value, wanted, held)?)
            } else {
                crossing.cast(value, wanted, held)?
            }
        }
        (_, Some(Type::Union(items))) => {
            let seen_arms = context.arms_as_stored(mir, wanted, items);
            let own_arms = match mir.types.get(held) {
                Some(Type::Union(own)) => context.arms_as_stored(mir, held, own),
                _ => std::slice::from_ref(&held),
            };
            // The value `smelt_own` of the stored arm `index` at the stored type.
            let entered = |index: usize| match mir.types.get(held) {
                Some(Type::Union(_)) => {
                    format!("{}::M{index}(smelt_own)", context.union_name(mir, held))
                }
                _ => "smelt_own".to_owned(),
            };
            let mut arms = Vec::new();
            for (seen_index, seen) in seen_arms.iter().enumerate() {
                let mut found = Vec::new();
                for (index, own) in own_arms.iter().enumerate() {
                    let exact = own == seen;
                    if exact || views.seen().entered(mir, *own, seen_arms).contains(seen) {
                        let text = if exact {
                            "Some(smelt_arm.clone())".to_owned()
                        } else {
                            restored_value_text(crossing, "smelt_arm.clone()", *seen, *own)?
                        };
                        found.push(format!("({text}).map(|smelt_own| {})", entered(index)));
                    }
                }
                let Some((first, others)) = found.split_first() else {
                    continue;
                };
                let rest = others
                    .iter()
                    .map(|other| format!(".or_else(|| {other})"))
                    .collect::<Vec<_>>()
                    .concat();
                arms.push(format!(
                    "{}::M{seen_index}(smelt_arm) => {first}{rest}, ",
                    context.union_name(mir, wanted)
                ));
            }
            if arms.len() < seen_arms.len() {
                arms.push("_ => None, ".to_owned());
            }
            format!("match {value} {{ {}}}", arms.concat())
        }
        _ => {
            return Err(crate::EmitError::new(
                "a view answers a property it cannot store",
            ));
        }
    })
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
        Some(Type::Union(items)) if !renders_erased(mir, context, wanted)? => {
            let arms = context.arms_as_stored(mir, wanted, items);
            let arm = widened_arm(&mir.types, arms, held).ok_or_else(|| {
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
) -> String {
    if context.is_live_record(concrete) || context.is_map_viewed_class(concrete) {
        format!(
            "::std::rc::Rc::clone(&smelt_cell).downcast::<::std::cell::RefCell<{type_name}Inner{generics}>>().map_or_else(|_| Vec::new(), |smelt_own| smelt_stray_order(&{type_name}(smelt_own)))"
        )
    } else {
        "Vec::new()".to_owned()
    }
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
    context: &crate::emitter::EmitContext,
    source: Symbol,
    target: Symbol,
    args: &str,
    value: &str,
) -> Result<String, crate::EmitError> {
    let target_type = context.names().type_name(target)?.as_str().to_owned();
    let constructor = if args.is_empty() {
        target_type.clone()
    } else {
        format!("{target_type}::{args}")
    };
    Ok(
        if context.structural_views().is_target(source)
            || context.polymorphic_classes().contains(&source)
        {
            format!(
                "{constructor}({value}.0.clone().{}())",
                upcast_method_name(&target_type)
            )
        } else {
            format!("{constructor}({value}.0.clone())")
        },
    )
}

/// The shapes whose erased origin `target`'s `SmeltFromUnknown` takes back as
/// the same object: each implementor's handle type with the conversion of the
/// recovered `smelt_subclass_origin` (`reference_origin`).
///
/// A generic target takes back the implementors that are its instance at the
/// arguments it is recovered at, which only the running program knows: the
/// view is kept when its type is the one asked for. A generic implementor
/// whose arguments the target's do not spell is not asked for.
pub(crate) fn implementor_origins(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    target: Symbol,
) -> Result<Vec<(String, String)>, crate::EmitError> {
    let views = context.structural_views();
    let mut origins = Vec::new();
    for implementor in views.implementors(target) {
        if is_generic(mir, *implementor) {
            continue;
        }
        let handle = context.names().type_name(*implementor)?.as_str().to_owned();
        let view = upcast_handle_expr(
            context,
            *implementor,
            target,
            &instance_args_text(mir, context, *implementor, target)?,
            crate::class_polymorphism::SUBCLASS_ORIGIN_BINDER,
        )?;
        origins.push((handle, view));
    }
    Ok(origins)
}
