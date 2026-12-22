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
//!   the target declares it wider ([`widens`]: `unknown`, an optional of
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
//! does not widen to (a different type, or a widening other than the three
//! above), `T` declares an optional property `S` lacks, a class as the
//! TARGET (a class slot is nominal), a class source whose instances do not
//! store `T`'s properties as data fields (a method, a `get`/`set` accessor,
//! a generic class, a subclass redeclaring the property narrower), a generic,
//! callable or accessor-backed shape. Those keep the field-wise conversion
//! of `record_adapter`.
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
//! # Class values as sources
//!
//! A class itself handed to an object type's slot
//! (`const o: { version: number } = Config`, an interface with a static method
//! plus a field) is the class in JavaScript: its statics are the object's
//! properties. The class implements the target's trait through its statics
//! view (`emitter::statics_view`), whose accessors read and write each static
//! where it lives (a module-level class's globals, a per-evaluation class's
//! frame) and answer a function-typed property with a static method of that
//! exact signature ([`statics_property`]). Statics are no cell a view could
//! lend, so every property of such a target is converted ([`FieldAccess`]).
//! A property the statics answer without storage of their own (a method, a
//! constant static, a base's static) keeps the copy when some body writes it
//! through the target's type: the write would have nowhere to land.
#![expect(
    clippy::redundant_pub_crate,
    reason = "view planning is shared by classification, the storage emitters and the function emitter"
)]

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField, MirInterface};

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
/// over: a non-generic `interface` or object type literal that is not a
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
    (interface.type_params.is_empty()
        && crate::classes::find_class(mir, name).is_none()
        && !crate::classify::is_callable_shape(mir, interface)
        && !crate::classify::has_accessor_fields(mir, interface)
        // A field stored with its presence is no plain property a view's
        // accessor lends.
        && !crate::presence_storage::record_has_presence_fields(mir, name)
        && !crate::classify::class_has_index_store(mir, name))
    .then_some(interface)
}

/// Whether a value of shape `source` can be viewed as shape `target` in
/// place: they are two distinct viewable shapes, and every property `target`
/// declares is declared by `source` at the same type or at a narrower one
/// the view converts ([`widens`]).
///
/// At the same type an accessor lends the source's own field
/// (`Ref<'_, F>`). At a wider type (`{ n: number }` as
/// `{ n: number | string }` or `{ n: unknown }`) the accessor answers the
/// field converted to the target's type and writes a value back into the
/// source's field (`SmeltFieldRead`/`SmeltFieldWrite`, the guards
/// `crate::class_widening` introduced): the object stays one object.
pub(crate) fn shares(mir: &Mir, source: Symbol, target: Symbol) -> bool {
    if source == target {
        return false;
    }
    let (Some(source_fields), Some(target_shape)) = (
        view_source_fields(mir, source),
        is_viewable_shape(mir, target),
    ) else {
        return false;
    };
    let target_fields = crate::classes::effective_interface_fields(mir, target_shape);
    !target_fields.is_empty()
        && target_fields.iter().all(|wanted| {
            source_fields.iter().any(|held| {
                held.name == wanted.name
                    && (held.ty == wanted.ty || widens(mir, held.ty, wanted.ty))
            })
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
/// - not a statics frame, and no index-signature store or call signature
///   (the same storage reasons as [`is_viewable_shape`]).
pub(crate) fn is_viewable_class(mir: &Mir, name: Symbol) -> Option<&smelt_mir::MirClass> {
    let class = crate::classes::find_class(mir, name)?;
    let callable = mir
        .interfaces
        .iter()
        .find(|interface| interface.name == name)
        .is_some_and(|interface| crate::classify::is_callable_shape(mir, interface));
    (class.type_params.is_empty()
        && class.statics_of.is_none()
        && !callable
        && !crate::classify::class_has_index_store(mir, name))
    .then_some(class)
}

/// How the value of a class answers one property of a view target from the
/// class's statics ([`statics_property`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StaticsProperty {
    /// A static data field stored at `held`; `writable` when a write through
    /// the view has storage to land in (the class's own mutable static, or an
    /// inherited one through its setter).
    Data {
        /// The static's stored type.
        held: TypeId,
        /// Whether a write has storage to land in.
        writable: bool,
    },
    /// A static method, seen as a function value of the property's type.
    Method(smelt_mir::FuncId),
}

/// The source spelling of `symbol`.
fn source_name(mir: &Mir, symbol: Symbol) -> Option<&str> {
    mir.names.get(symbol).or_else(|| mir.symbols.get(symbol))
}

/// What the statics of `class` answer the property `wanted` with: a class
/// whose statics live in the program's statics storage, or the statics frame
/// of a per-evaluation class (`MirClass::statics_of`), whose stored fields
/// are the statics and whose methods the static methods.
///
/// Looked up as JavaScript does on a constructor: the class's own statics,
/// then each base's. A static field answers at its stored type when the
/// property's type is that type or one it [`widens`] to; a static method
/// answers when its signature is exactly the property's function type
/// ([`method_answers`]). `None` when neither does.
pub(crate) fn statics_property(
    mir: &Mir,
    class: Symbol,
    wanted: &MirField,
) -> Option<StaticsProperty> {
    let key = source_name(mir, wanted.name)?;
    let found = crate::classes::find_class(mir, class)?;
    if found.statics_of.is_some() {
        // A frame is a record: its data fields are stored, its own.
        if let Some(stored) = crate::classes::effective_class_fields(mir, found)
            .into_iter()
            .find(|field| {
                field.visibility.is_own_property() && source_name(mir, field.name) == Some(key)
            })
        {
            return field_access(mir, stored.ty, wanted.ty).map(|_| StaticsProperty::Data {
                held: stored.ty,
                writable: true,
            });
        }
        for id in &found.methods {
            let method = usize::try_from(id.0)
                .ok()
                .and_then(|index| mir.functions.get(index))?;
            if let smelt_mir::HirOrigin::ClassMethod { method: own, .. } = method.origin
                && source_name(mir, own) == Some(key)
            {
                return method_answers(mir, method, 1, wanted.ty)
                    .then_some(StaticsProperty::Method(*id));
            }
        }
        return None;
    }
    for (depth, name) in mir.class_mro(class).into_iter().enumerate() {
        let level = crate::classes::find_class(mir, name)?;
        for declared in &level.static_fields {
            if source_name(mir, declared.name) != Some(key) {
                continue;
            }
            let own = depth == 0;
            let writable = if declared.inherited.is_some() {
                if !own {
                    continue;
                }
                true
            } else if declared.global.is_some() || declared.value.is_some() {
                own && declared.mutable && declared.global.is_some()
            } else {
                continue;
            };
            return field_access(mir, declared.ty, wanted.ty).map(|_| StaticsProperty::Data {
                held: declared.ty,
                writable,
            });
        }
        for id in &level.static_methods {
            let method = usize::try_from(id.0)
                .ok()
                .and_then(|index| mir.functions.get(index))?;
            if let smelt_mir::HirOrigin::ClassStaticMethod { method: own, .. } = method.origin
                && source_name(mir, own) == Some(key)
            {
                return method_answers(mir, method, 0, wanted.ty)
                    .then_some(StaticsProperty::Method(*id));
            }
        }
    }
    None
}

/// Whether a function value of type `wanted` can be the static method
/// `method` itself (whose first `receiver` parameters are its receiver, not
/// arguments), called with the value's arguments as they are: the same
/// parameter types and count, no rest, callback or `&mut` parameter (each is
/// passed in an ABI of its own) and the same return type. A throw crosses
/// either way, as a `Result` or as the unwinding a non-throwing callback
/// type carries.
fn method_answers(
    mir: &Mir,
    method: &smelt_mir::MirFunction,
    receiver: usize,
    wanted: TypeId,
) -> bool {
    let Some(Type::Function(function)) = mir.types.get(wanted) else {
        return false;
    };
    let params = method.params.get(receiver..).unwrap_or_default();
    let param_tys: Vec<TypeId> = params
        .iter()
        .filter_map(|param| {
            usize::try_from(param.0)
                .ok()
                .and_then(|index| method.locals.get(index))
                .map(|decl| decl.ty)
        })
        .collect();
    method.type_params.is_empty()
        && !method.is_generator
        && method.rest.is_none()
        && function.rest.is_none()
        && function.mutable_params.is_empty()
        && param_tys.len() == params.len()
        && param_tys == function.params
        && !param_tys
            .iter()
            .any(|ty| matches!(mir.types.get(*ty), Some(Type::Function(_))))
        && method.return_ty == function.return_ty
        && method.is_async == function.is_async
}

/// Every property of an object shape some body writes through a place of
/// that shape's type (`holder.property = value`), as `(shape, property)`.
fn written_properties(mir: &Mir) -> HashSet<(Symbol, Symbol)> {
    let mut written = HashSet::new();
    let bodies = mir
        .functions
        .iter()
        .map(|function| (&function.locals, &function.blocks))
        .chain(
            mir.closures
                .iter()
                .map(|closure| (&closure.locals, &closure.blocks)),
        );
    for (locals, blocks) in bodies {
        for statement in blocks.iter().flat_map(|block| &block.statements) {
            let smelt_mir::Statement::AssignPlace {
                place: smelt_mir::Place::Field { base, field },
                ..
            } = statement
            else {
                continue;
            };
            let mut holder = usize::try_from(base.0)
                .ok()
                .and_then(|index| locals.get(index))
                .map(|decl| decl.ty);
            while let Some(Type::Optional(inner, _)) = holder.and_then(|held| mir.types.get(held)) {
                holder = Some(*inner);
            }
            if let Some(Type::Class { name, .. }) = holder.and_then(|held| mir.types.get(held)) {
                written.insert((*name, *field));
            }
        }
    }
    written
}

/// Whether the value of the class `class` can be viewed in place as the
/// object shape `target`: `class` is a class whose statics live in the
/// program's statics storage or a per-evaluation class's statics frame, and
/// its statics answer every property `target` declares
/// ([`statics_property`]).
/// A property answered without storage of its own (a static method, a
/// constant static, a base's static the class does not shadow) must never be
/// written through `target`: the write would have nowhere to land.
fn statics_share(
    mir: &Mir,
    written: &HashSet<(Symbol, Symbol)>,
    class: Symbol,
    target: Symbol,
) -> bool {
    let (Some(found), Some(shape)) = (
        crate::classes::find_class(mir, class),
        is_viewable_shape(mir, target),
    ) else {
        return false;
    };
    let fields = crate::classes::effective_interface_fields(mir, shape);
    found.type_params.is_empty()
        && (found.statics_of.is_some()
            || !mir
                .classes
                .iter()
                .any(|frame| frame.statics_of == Some(class)))
        && !fields.is_empty()
        && fields
            .iter()
            .all(|wanted| match statics_property(mir, class, wanted) {
                Some(StaticsProperty::Data { writable: true, .. }) => true,
                Some(StaticsProperty::Data { .. } | StaticsProperty::Method(_)) => {
                    !written.contains(&(target, wanted.name))
                }
                None => false,
            })
}

/// The subclass relation of a program's classes, indexed once so the
/// descendants of a class are found by walking down from it rather than up
/// from every class.
struct Subclasses<'mir> {
    /// The program, for declaration order.
    mir: &'mir Mir,
    /// Each base class name with the classes that name it as their base.
    direct: HashMap<Symbol, Vec<Symbol>>,
}

impl<'mir> Subclasses<'mir> {
    /// Index the `base` links of `mir`'s classes.
    fn of(mir: &'mir Mir) -> Self {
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
    fn descendants(&self, class: Symbol) -> Vec<Symbol> {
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
fn lends_as_base(mir: &Mir, cell: Symbol, base: Symbol, target: Symbol) -> bool {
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
            at(&cell_fields).is_some() && at(&cell_fields) == at(&base_fields)
        })
}

/// Whether a property stored at type `held` can be seen at the wider type
/// `wanted` through a view that converts each access ([`field_access`]).
///
/// The widenings the generated Rust converts both ways without a copy of the
/// object: to `unknown` (the erased carrier, which every stored value
/// erases into), to an optional of the stored type (`n?: number` over
/// `n: number`), and to a concrete union that has the stored type as an arm
/// (`number | string` over `number`). The stored type is a plain value type:
/// an optional or union `held` keeps the copying conversion.
pub(crate) fn widens(mir: &Mir, held: TypeId, wanted: TypeId) -> bool {
    if held == wanted
        || matches!(
            mir.types.get(held),
            Some(Type::Optional(..) | Type::Union(_) | Type::Unknown | Type::TypeParam { .. })
                | None
        )
    {
        return false;
    }
    match mir.types.get(wanted) {
        Some(Type::Unknown) => true,
        Some(Type::Optional(inner, _)) => *inner == held || widens(mir, held, *inner),
        Some(Type::Union(items)) => items.contains(&held),
        _ => false,
    }
}

/// How a view of the target property `wanted` reaches a concrete record's
/// field stored at `held`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldAccess {
    /// The same type: the field is lent in place (`Ref::map`).
    Lent,
    /// A wider type ([`widens`]): each access converts.
    Converted,
}

/// The [`FieldAccess`] of a property stored at `held` seen at `wanted`;
/// `None` when the view cannot reach it.
pub(crate) fn field_access(mir: &Mir, held: TypeId, wanted: TypeId) -> Option<FieldAccess> {
    if held == wanted {
        Some(FieldAccess::Lent)
    } else if widens(mir, held, wanted) {
        Some(FieldAccess::Converted)
    } else {
        None
    }
}

/// The declared type of the property `field` of the shape `shape`.
fn stored_field_type(mir: &Mir, shape: Symbol, field: Symbol) -> Option<TypeId> {
    view_source_fields(mir, shape)?
        .into_iter()
        .find(|candidate| candidate.name == field)
        .map(|candidate| candidate.ty)
}

/// Call `pair(source, target)` for every record type of `source` that sits at
/// the position of another record type in `slot`: the two types themselves,
/// or the same position inside matching `Optional`, array, tuple and
/// dictionary-value types.
fn for_each_record_pair(
    mir: &Mir,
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
        (
            Some(Type::Class { name: from, args }),
            Some(Type::Class {
                name: to,
                args: to_args,
            }),
        ) if args.is_empty() && to_args.is_empty() => {
            pair(*from, *to);
        }
        (Some(Type::List(from)), Some(Type::List(to))) => {
            for_each_record_pair(mir, *from, *to, deeper, pair);
        }
        (Some(Type::Dict(_, from)), Some(Type::Dict(_, to))) => {
            for_each_record_pair(mir, *from, *to, deeper, pair);
        }
        (Some(Type::Tuple(from)), Some(Type::Tuple(to))) if from.len() == to.len() => {
            for (from_item, to_item) in from.iter().zip(to) {
                for_each_record_pair(mir, *from_item, *to_item, deeper, pair);
            }
        }
        _ => {}
    }
}

/// The structural views of a program (see the module docs).
#[derive(Debug, Default)]
pub(crate) struct StructuralViews {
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
    /// Each view target with the classes whose VALUE converts to it, a view
    /// of the class's statics ([`statics_share`]), in declaration order.
    statics_implementors: HashMap<Symbol, Vec<Symbol>>,
    /// Each class with every view target its value converts to (straight,
    /// or through other views), in declaration order.
    statics_targets: HashMap<Symbol, Vec<Symbol>>,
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
        let subclasses = Subclasses::of(mir);
        // A class value handed to an object shape's slot: the class itself
        // (`Rvalue::ClassValue`), or a per-evaluation class's statics frame.
        let mut statics_pairs: Vec<(Symbol, Symbol)> = Vec::new();
        crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
            for_each_record_pair(mir, source, slot, 0, &mut |from, to| {
                if !judged.insert((from, to)) {
                    return;
                }
                if crate::classes::find_class(mir, from)
                    .is_some_and(|class| class.statics_of.is_some())
                {
                    statics_pairs.push((from, to));
                    return;
                }
                // A value of a class with subclasses may be an instance of
                // any of them: each one's cell is viewed as `to` too.
                let cells = subclasses.descendants(from);
                if shares(mir, from, to)
                    && cells.iter().all(|cell| lends_as_base(mir, *cell, from, to))
                {
                    for cell in std::iter::once(from).chain(cells) {
                        if let (Some(from_index), Some(to_index)) =
                            (position.get(&cell), position.get(&to))
                        {
                            edges.insert((*from_index, *to_index));
                        }
                    }
                }
            });
        });
        let name_at = |index: usize| order.get(index).copied();
        let mut direct_sources: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
        for (from, to) in &edges {
            if let (Some(source), Some(target)) = (name_at(*from), name_at(*to)) {
                direct_sources.entry(target).or_default().push(source);
            }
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
        for (target, sources) in &implementors {
            for source in sources {
                targets.entry(*source).or_default().push(*target);
            }
        }
        for found in targets.values_mut() {
            found.sort_by_key(|name| position.get(name).copied());
        }
        // A class value handed to an object shape's slot is a view of the
        // class's statics: the class answers the shape and every view the
        // shape converts on to, or none of them.
        let written = written_properties(mir);
        let mut statics_targets: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
        crate::classify::for_each_class_value_flow(mir, |class, handed_to| {
            let mut slot = handed_to;
            while let Some(Type::Optional(inner, _)) = mir.types.get(slot) {
                slot = *inner;
            }
            if let Some(Type::Class { name: target, args }) = mir.types.get(slot)
                && args.is_empty()
            {
                statics_pairs.push((class, *target));
            }
        });
        let mut statics_judged: HashSet<(Symbol, Symbol)> = HashSet::new();
        for (class, target) in statics_pairs {
            if !statics_judged.insert((class, target)) {
                continue;
            }
            let reached: Vec<Symbol> = std::iter::once(target)
                .chain(targets.get(&target).into_iter().flatten().copied())
                .collect();
            if reached
                .iter()
                .all(|viewed| statics_share(mir, &written, class, *viewed))
            {
                let found = statics_targets.entry(class).or_default();
                for viewed in reached {
                    if !found.contains(&viewed) {
                        found.push(viewed);
                    }
                }
            }
        }
        let mut statics_implementors: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
        for (class, found) in &mut statics_targets {
            found.sort_by_key(|name| position.get(name).copied());
            for target in found.iter() {
                statics_implementors
                    .entry(*target)
                    .or_default()
                    .push(*class);
                direct_sources.entry(*target).or_default();
            }
        }
        for found in statics_implementors.values_mut() {
            found.sort_by_key(|name| position.get(name).copied());
        }
        let mut converted_fields = HashSet::new();
        // Statics are no cell a view could lend a property of: each access
        // converts.
        for target in statics_implementors.keys() {
            if let Some(shape) = is_viewable_shape(mir, *target) {
                for wanted in crate::classes::effective_interface_fields(mir, shape) {
                    converted_fields.insert((*target, wanted.name));
                }
            }
        }
        for (target, sources) in &implementors {
            let Some(shape) = is_viewable_shape(mir, *target) else {
                continue;
            };
            for wanted in crate::classes::effective_interface_fields(mir, shape) {
                let converted = sources.iter().any(|source| {
                    stored_field_type(mir, *source, wanted.name).is_some_and(|held| {
                        field_access(mir, held, wanted.ty) == Some(FieldAccess::Converted)
                    })
                });
                if converted {
                    converted_fields.insert((*target, wanted.name));
                }
            }
        }
        Self {
            direct_sources,
            implementors,
            targets,
            converted_fields,
            statics_implementors,
            statics_targets,
        }
    }

    /// Whether the value of the class `class` converts to the view target
    /// `target` as a view of its statics.
    pub(crate) fn statics_converts(&self, class: Symbol, target: Symbol) -> bool {
        self.statics_targets(class).contains(&target)
    }

    /// The classes whose value converts to the view target `target`, in
    /// declaration order.
    pub(crate) fn statics_implementors(&self, target: Symbol) -> &[Symbol] {
        self.statics_implementors
            .get(&target)
            .map_or(&[], Vec::as_slice)
    }

    /// Every view target the value of the class `class` converts to, in
    /// declaration order.
    pub(crate) fn statics_targets(&self, class: Symbol) -> &[Symbol] {
        self.statics_targets.get(&class).map_or(&[], Vec::as_slice)
    }

    /// Whether the view target `target` answers its property `field`
    /// through converting guards, because some implementor stores it at a
    /// narrower type.
    pub(crate) fn converts_field(&self, target: Symbol, field: Symbol) -> bool {
        self.converted_fields.contains(&(target, field))
    }

    /// Whether any view converts a property ([`Self::converts_field`]): the
    /// field guards and the erased carrier's checked store are then part of
    /// the runtime.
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

/// The trait methods every view trait declares besides its accessors.
const RESERVED_METHODS: &[&str] = &["smelt_any", "smelt_debug", "into_smelt_unknown_as_concrete"];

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
    });
    if clash { named("smelt_field_") } else { direct }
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
        methods.push(format!(
            "fn {}(&self) -> {write}<'_, {field_type}>;",
            accessors.get_mut
        ));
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
    for further in context.structural_views().targets(target) {
        let further_type = context.names().type_name(*further)?.as_str().to_owned();
        methods.push(format!(
            "fn {}(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn {}>;",
            upcast_method_name(&further_type),
            view_trait_name(&further_type)
        ));
    }
    Ok(format!(
        "#[allow(dead_code, non_snake_case)]\ntrait {} {{ {} }}",
        view_trait_name(&type_name),
        methods.join(" ")
    ))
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
    let names = accessor_names(mir, context, fields);
    let mut methods = Vec::new();
    for (field, field_type) in fields.iter().zip(field_types) {
        let Some(accessors) = names.get(&field.name) else {
            continue;
        };
        // One symbol is one planned field name, so the concrete record
        // stores this property under the same Rust field.
        let stored = context.names().field_text(mir, field.name);
        let lend_read = format!(
            "::std::cell::Ref::map(::std::cell::RefCell::borrow(self), |smelt_inner| &smelt_inner.{stored})"
        );
        let lend_write = format!(
            "::std::cell::RefMut::map(::std::cell::RefCell::borrow_mut(self), |smelt_inner| &mut smelt_inner.{stored})"
        );
        let (read, write) = guard_types(context, target, field.name);
        let held = if concrete == target {
            field.ty
        } else {
            stored_field_type(mir, concrete, field.name).ok_or_else(|| {
                crate::EmitError::new(
                    "a structural view's implementor lacks a property of its target",
                )
            })?
        };
        let (read_body, write_body) = match field_access(mir, held, field.ty) {
            Some(FieldAccess::Lent) if read == LENT_READ => (lend_read, lend_write),
            Some(FieldAccess::Lent) => (
                format!("SmeltFieldRead::Cell({lend_read})"),
                format!("SmeltFieldWrite::Cell({lend_write})"),
            ),
            Some(FieldAccess::Converted) => {
                let current = format!("::std::cell::RefCell::borrow(self).{stored}.clone()");
                (
                    format!(
                        "SmeltFieldRead::Owned({})",
                        widened_value_text(mir, context, &current, held, field.ty)?
                    ),
                    format!(
                        "SmeltFieldWrite::converted({}, move |smelt_value| {{ let smelt_stored = {}; ::std::cell::RefCell::borrow_mut(self).{stored} = smelt_stored; }})",
                        widened_value_text(mir, context, &current, held, field.ty)?,
                        narrowed_value_text(mir, context, "smelt_value", field.ty, held)?
                    ),
                )
            }
            None => {
                return Err(crate::EmitError::new(
                    "a structural view's implementor stores a property its target cannot view",
                ));
            }
        };
        methods.push(format!(
            "fn {}(&self) -> {read}<'_, {field_type}> {{ {read_body} }}",
            accessors.get
        ));
        methods.push(format!(
            "fn {}(&self) -> {write}<'_, {field_type}> {{ {write_body} }}",
            accessors.get_mut
        ));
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
    for further in context.structural_views().targets(target) {
        let further_type = context.names().type_name(*further)?.as_str().to_owned();
        methods.push(format!(
            "fn {}(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn {}> {{ self }}",
            upcast_method_name(&further_type),
            view_trait_name(&further_type)
        ));
    }
    Ok(format!(
        "#[allow(non_snake_case)]\nimpl {} for ::std::cell::RefCell<{concrete_type}Inner> {{ {} }}",
        view_trait_name(&target_type),
        methods.join(" ")
    ))
}

/// The shared-borrow guard type of a property lent in place.
const LENT_READ: &str = "::std::cell::Ref";

/// The guard types the view trait of `target` answers its property `field`
/// with: the cell's own `Ref`/`RefMut` when every implementor stores the
/// property at the target's type, the converting `SmeltFieldRead`/
/// `SmeltFieldWrite` when one stores it narrower (which on a cell of the
/// target's type are those same borrows).
fn guard_types(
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
/// `wanted` ([`widens`]): erased, wrapped in `Some`, or injected into the
/// union arm `held` is.
pub(crate) fn widened_value_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    value: &str,
    held: TypeId,
    wanted: TypeId,
) -> Result<String, crate::EmitError> {
    Ok(match mir.types.get(wanted) {
        _ if held == wanted => value.to_owned(),
        Some(Type::Optional(inner, _)) => {
            format!(
                "Some({})",
                widened_value_text(mir, context, value, held, *inner)?
            )
        }
        Some(Type::Union(items)) if !renders_erased(mir, context, wanted)? => {
            let arm = items.iter().position(|item| *item == held).ok_or_else(|| {
                crate::EmitError::new("a widened property is no arm of its union")
            })?;
            format!(
                "{}::M{arm}({value})",
                crate::emitter::union::union_name(wanted)
            )
        }
        // `unknown`, or a union the generated crate stores erased.
        _ => format!("IntoSmeltUnknown::into_smelt_unknown({value})"),
    })
}

/// `value`, an owned value of the wider type `wanted`, stored back at the
/// narrower type `held`.
///
/// A value of `held` itself goes in as it is (the `Some` payload, the union
/// arm, the erased value's checked extraction). Any other value is one the
/// stored field cannot hold: TypeScript accepted the write through the
/// wider type, the object's own type cannot represent it. As for a write
/// through a widened class handle (`crate::class_widening`), the value is
/// converted to the stored type (`smelt_view_store`, the erased carrier's
/// checked extraction) and the property keeps its declared type; the
/// original field is never erased.
pub(crate) fn narrowed_value_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    value: &str,
    wanted: TypeId,
    held: TypeId,
) -> Result<String, crate::EmitError> {
    let held_text = crate::emitter::FunctionEmitter::type_text_for_with_scoped_type_params(
        mir,
        context,
        held,
        &crate::type_substitution::TypeSubstitution::lexical(&HashSet::new()),
    )?;
    Ok(match mir.types.get(wanted) {
        _ if held == wanted => value.to_owned(),
        Some(Type::Optional(inner, _)) => format!(
            "match {value} {{ Some(smelt_present) => {}, None => smelt_view_store::<{held_text}>(SmeltUnknown::Undefined) }}",
            narrowed_value_text(mir, context, "smelt_present", *inner, held)?
        ),
        Some(Type::Union(items)) if !renders_erased(mir, context, wanted)? => {
            let arm = items.iter().position(|item| *item == held).ok_or_else(|| {
                crate::EmitError::new("a widened property is no arm of its union")
            })?;
            format!(
                "match {value} {{ {}::M{arm}(smelt_present) => smelt_present, smelt_other => smelt_view_store::<{held_text}>(IntoSmeltUnknown::into_smelt_unknown(smelt_other)) }}",
                crate::emitter::union::union_name(wanted)
            )
        }
        _ => format!("smelt_view_store::<{held_text}>({value})"),
    })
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
/// a view target itself).
pub(crate) fn upcast_handle_expr(
    context: &crate::emitter::EmitContext,
    source: Symbol,
    target: Symbol,
    value: &str,
) -> Result<String, crate::EmitError> {
    let target_type = context.names().type_name(target)?.as_str().to_owned();
    Ok(
        if context.structural_views().is_target(source)
            || context.polymorphic_classes().contains(&source)
        {
            format!(
                "{target_type}({value}.0.clone().{}())",
                upcast_method_name(&target_type)
            )
        } else {
            format!("{target_type}({value}.0.clone())")
        },
    )
}

/// The shapes whose erased origin `target`'s `SmeltFromUnknown` takes back as
/// the same object: each implementor's handle type with the conversion of the
/// recovered `smelt_subclass_origin` (`reference_origin`).
pub(crate) fn implementor_origins(
    context: &crate::emitter::EmitContext,
    target: Symbol,
) -> Result<Vec<(String, String)>, crate::EmitError> {
    let views = context.structural_views();
    let mut origins = Vec::new();
    for implementor in views.implementors(target) {
        let handle = context.names().type_name(*implementor)?.as_str().to_owned();
        origins.push((
            handle,
            upcast_handle_expr(
                context,
                *implementor,
                target,
                crate::class_polymorphism::SUBCLASS_ORIGIN_BINDER,
            )?,
        ));
    }
    Ok(origins)
}
