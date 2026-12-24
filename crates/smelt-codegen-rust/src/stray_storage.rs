//! Properties a view may leave holding a value of another type.
//!
//! ```ts
//! interface Num { v: number }
//! interface Wide { v: number | string }
//! function rename(o: Wide): void { o.v = "s"; }
//! const n: Num = { v: 1 }; rename(n);
//! ```
//!
//! TypeScript accepts the write, and `n.v` is then the string `"s"` in
//! JavaScript. The record's own field is an `f64`. A property is *stray-capable*
//! when a view declares it wider than its record stores it and the program writes
//! it through that type: only then can the object hold such a value. A view is a
//! record type (`crate::structural_views`) or a typed dictionary, which is what
//! an object type written in place is (`emitter::live_view`).
//!
//! So is a property whose type is only an absence (`error?: undefined`), on a
//! record an erased value reaches (`crate::absent_properties`).
//!
//! And so is a property a record does not declare, on an object seen as a type
//! that declares it optional (`{ name: string }` as `{ name: string; size?:
//! number }`): there is no field at all. The object has one when the program
//! writes the property through such a view, or when code without static types
//! may have given it one ([`StrayPlan::keep_undeclared`]). A write this module
//! does not see would find no place, so what it cannot follow counts as a write
//! of every property ([`Written`]).
//!
//! An `int32` property seen as a `number` is one of them: `1.5` is a `number`
//! its `i32` does not have, and is not cut to fit.
//!
//! # The representation
//!
//! The field keeps its type. A value it cannot hold is kept beside the object's
//! cell, where its erased views already keep one
//! (`smelt-runtime/src/runtime/stray.rs`), so nothing of the record is erased
//! and a record no program writes this way has no trace of it.
//!
//! # Requirements
//!
//! For a stray-capable property `v` of an object `o`, after a write of `x`
//! through a view:
//!
//! - a view whose type for `v` admits `x` reads `x`, and so does every
//!   whole-object read (keys, JSON, inspection, erasure);
//! - when the record's own type admits `x`, the field holds it and nothing is
//!   kept beside the cell;
//! - otherwise a read of `v` at the record's own type throws a `TypeError`. This
//!   is where the program differs from JavaScript, which hands the string on as
//!   the `number` its type says: no Rust value of that type is `x`;
//! - an assignment at the record's own type puts `v` back in its field;
//! - a deleted property is missing, not `undefined` and not `null`.
//!
//! A view whose type does not admit what is kept throws as the record's own type
//! does.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the plan is shared by classification, the storage emitters and the function emitter"
)]

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Absence, Symbol, Type, TypeArgumentValue, TypeId};
use smelt_mir::stray_properties::{PropertyKey, StrayProperties, only_absence, property_writes};
use smelt_mir::{Callee, Mir, MirField, Operand, Place, Terminator};

use crate::{
    generic_bindings::{CalleeTypeParamBindings, substituted_type_id_interning, visit_type_params},
    presence_storage,
    structural_views::{self, FieldAccess, StructuralViews},
    undeclared_spreads::SpreadPlan,
};

/// The properties written or deleted through a record type. A key computed at run
/// time may name any property, and a type parameter may stand for any record.
#[derive(Default)]
struct Written {
    /// By record and name.
    of_records: HashSet<(Symbol, Symbol)>,
    /// Those written through a type parameter.
    of_params: HashSet<Symbol>,
    /// Whether one is written through a type parameter at a computed key.
    any: bool,
}

impl Written {
    /// Those `mir` writes.
    fn of(mir: &Mir) -> Self {
        let mut written = Self::default();
        for (through, key) in property_writes(mir) {
            match (mir.types.get(through), key) {
                (Some(Type::Class { name, .. }), PropertyKey::Field(field)) => {
                    written.of_records.insert((*name, field));
                }
                (Some(Type::Class { name, .. }), PropertyKey::Named(text)) => {
                    written.of_records.extend(
                        crate::classify::record_property(mir, *name, text)
                            .map(|field| (*name, field.name)),
                    );
                }
                (Some(Type::Class { name, .. }), PropertyKey::Computed) => {
                    written.of_records.extend(
                        structural_views::view_source_fields(mir, *name)
                            .into_iter()
                            .flatten()
                            .map(|field| (*name, field.name)),
                    );
                }
                (Some(Type::TypeParam { .. }), PropertyKey::Field(field)) => {
                    written.of_params.insert(field);
                }
                (Some(Type::TypeParam { .. }), PropertyKey::Named(_) | PropertyKey::Computed) => {
                    written.any = true;
                }
                _ => {}
            }
        }
        written
    }

    /// Whether the property `field` may be written through a `record`.
    fn reaches(&self, record: Symbol, field: Symbol) -> bool {
        self.any || self.of_params.contains(&field) || self.of_records.contains(&(record, field))
    }
}

/// The properties the program writes or deletes through typed dictionaries.
#[derive(Default)]
struct WrittenKeys {
    /// Those named in the source.
    named: HashSet<String>,
    /// The dictionary types written at a key computed at run time.
    computed: HashSet<TypeId>,
}

impl WrittenKeys {
    /// Those `mir` writes.
    fn of(mir: &Mir) -> Self {
        let mut written = Self::default();
        for (through, key) in property_writes(mir) {
            if !crate::classify::is_typed_dictionary(mir, through) {
                continue;
            }
            match key {
                PropertyKey::Field(field) => {
                    let name = mir.names.get(field).or_else(|| mir.symbols.get(field));
                    written.named.extend(name.map(str::to_owned));
                }
                PropertyKey::Named(name) => {
                    written.named.insert(name.clone());
                }
                PropertyKey::Computed => {
                    written.computed.insert(through);
                }
            }
        }
        written
    }

    /// Whether the property `key` may be written through a dictionary of type
    /// `dictionary`.
    fn reaches(&self, dictionary: TypeId, key: &str) -> bool {
        self.named.contains(key) || self.computed.contains(&dictionary)
    }
}

/// Call `flow(record, declared, value)` for every record handed to a typed
/// dictionary: the slot's `declared` type, and the type of its values where the
/// record is handed over.
fn for_each_dictionary_view(mir: &Mir, mut flow: impl FnMut(Symbol, TypeId, TypeId)) {
    let payload = |ty| peel_optional(&mir.types, ty).0;
    let mut see = |source: TypeId, declared: TypeId, at: TypeId| {
        let slot = payload(declared);
        if let (Some(Type::Class { name, .. }), Some(Type::Dict(_, value))) =
            (mir.types.get(payload(source)), mir.types.get(payload(at)))
            && crate::classify::is_typed_dictionary(mir, slot)
        {
            flow(*name, slot, *value);
        }
    };
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| see(source, slot, slot));
    for body in mir.bodies() {
        for block in body.blocks {
            let Some(Terminator::Call { callee, args, .. }) = &block.terminator else {
                continue;
            };
            for (index, declared, at) in stated_parameters(mir, callee) {
                if let Some(Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) =
                    args.get(index)
                    && let Some(decl) = body.local_decl(*local)
                {
                    see(decl.ty, declared, at);
                }
            }
        }
    }
}

/// The parameters of the function `callee` names: index, declared type, and the
/// type the call's own type arguments give it.
fn stated_parameters(mir: &Mir, callee: &Callee) -> Vec<(usize, TypeId, TypeId)> {
    let Callee::Static(function, stated) = callee else {
        return Vec::new();
    };
    let Some(target) = mir.function(*function) else {
        return Vec::new();
    };
    let names = target.type_params.iter().map(|param| param.name);
    let mut bindings = CalleeTypeParamBindings::unbound(names.clone());
    for name in names {
        if let Some(TypeArgumentValue::Resolved(ty)) = stated.of(name) {
            bindings.state(name, ty);
        }
    }
    target
        .params
        .iter()
        .enumerate()
        .filter_map(|(index, param)| {
            let declared = target.locals.get(usize::try_from(param.0).ok()?)?.ty;
            let at = substituted_type_id_interning(mir, declared, &bindings)?;
            Some((index, declared, at))
        })
        .collect()
}

/// Each generic record with the concrete type arguments the program sees it at:
/// those a type names, and those a call's type arguments give a parameter of
/// its callee.
fn instances(mir: &Mir) -> HashMap<Symbol, Vec<Vec<TypeId>>> {
    let mut found: HashMap<Symbol, Vec<Vec<TypeId>>> = HashMap::new();
    let mut see = |ty: TypeId| {
        let payload = peel_optional(&mir.types, ty).0;
        if let Some(Type::Class { name, args }) = mir.types.get(payload)
            && !args.is_empty()
            && !args
                .iter()
                .any(|arg| visit_type_params(mir, *arg, &mut |_| true))
        {
            let seen = found.entry(*name).or_default();
            if !seen.contains(args) {
                seen.push(args.clone());
            }
        }
    };
    for index in 0..mir.types.all().len() {
        if let Ok(id) = u32::try_from(index) {
            see(TypeId(id));
        }
    }
    for body in mir.bodies() {
        for block in body.blocks {
            if let Some(Terminator::Call { callee, .. }) = &block.terminator {
                for (_, _, at) in stated_parameters(mir, callee) {
                    see(at);
                }
            }
        }
    }
    found
}

/// `ty` with the type parameters `params` replaced by `args`.
fn at_arguments(mir: &Mir, ty: TypeId, params: &[Symbol], args: &[TypeId]) -> Option<TypeId> {
    let mut bindings = CalleeTypeParamBindings::unbound(params.iter().copied());
    for (param, arg) in params.iter().zip(args) {
        bindings.state(*param, *arg);
    }
    substituted_type_id_interning(mir, ty, &bindings)
}

/// The stray-capable properties of a program.
#[derive(Clone, Debug, Default)]
pub(crate) struct StrayPlan {
    /// By the record that stores the property, its name. A class stands for its
    /// hierarchy: they are types of one object.
    stored: BTreeSet<(u32, u32)>,
    /// By the view target whose accessors may be handed such a value.
    seen: BTreeSet<(u32, u32)>,
    /// Whether some view reads a property at a type that is no wider one than its
    /// record stores ([`FieldAccess::Apart`]).
    apart: bool,
    /// What typed spreads copy beyond the declared properties.
    spreads: SpreadPlan,
}

impl StrayPlan {
    /// The stray-capable properties of `mir`, whose views are `views`.
    pub(crate) fn of(mir: &Mir, views: &StructuralViews) -> Self {
        let mut plan = Self::default();
        let targets: BTreeSet<u32> = views
            .participants()
            .filter(|name| views.is_target(*name))
            .map(|name| name.0)
            .collect();
        if !targets.is_empty() && views.has_converted_fields() {
            let written = Written::of(mir);
            let named = instances(mir);
            for target in targets.into_iter().map(Symbol) {
                let at = named.get(&target).map_or(&[][..], Vec::as_slice);
                plan.find(mir, views, target, &written, (at, &named));
            }
        }
        plan.find_in_dictionaries(mir, views);
        plan.keep_undeclared(mir, views);
        for (record, absent) in crate::absent_properties::kept_absences(mir) {
            plan.stored
                .extend(absent.into_iter().map(|field| (record.0, field.0)));
        }
        let stored: Vec<(u32, u32)> = plan.stored.iter().copied().collect();
        for (record, field) in stored {
            plan.stored.extend(
                hierarchy(mir, Symbol(record))
                    .into_iter()
                    .map(|class| (class.0, field)),
            );
        }
        plan.assert_reads_are_caught(mir);
        plan
    }

    /// A `try` catches the throw of a read of each of these: lowering, which knows
    /// no views, gave every read it names an unwind edge.
    fn assert_reads_are_caught(&self, mir: &Mir) {
        if cfg!(debug_assertions) && !self.stored.is_empty() {
            let known = StrayProperties::of(mir);
            for (record, field) in &self.stored {
                debug_assert!(
                    known.stores(Symbol(*record), Symbol(*field)),
                    "a `try` would not catch a read of {:?}.{:?}",
                    mir.symbols.get(Symbol(*record)),
                    mir.symbols.get(Symbol(*field))
                );
            }
        }
    }

    /// Add those `target` leaves, being seen at the type arguments `seen_at`;
    /// `named` answers those of its sources.
    fn find(
        &mut self,
        mir: &Mir,
        views: &StructuralViews,
        target: Symbol,
        written: &Written,
        (seen_at, named): (&[Vec<TypeId>], &HashMap<Symbol, Vec<Vec<TypeId>>>),
    ) {
        let Some(shape) = structural_views::is_viewable_shape(mir, target) else {
            return;
        };
        let params = structural_views::record_type_params(mir, target);
        let instances: Vec<_> = views
            .implementors(target)
            .iter()
            .filter_map(|source| {
                Some((
                    *source,
                    structural_views::view_instance(mir, *source, target)?,
                ))
            })
            .collect();
        for own in crate::classes::effective_interface_fields(mir, shape) {
            if !written.reaches(target, own.name) {
                continue;
            }
            let elsewhere: Vec<TypeId> = seen_at
                .iter()
                .filter_map(|args| at_arguments(mir, own.ty, &params, args))
                .collect();
            let wider = |held: TypeId, wanted: TypeId| {
                structural_views::stored_access(mir, held, wanted) == FieldAccess::Converted
            };
            let mut sources: Vec<Symbol> = instances
                .iter()
                .filter_map(|(source, instance)| {
                    let field = instance
                        .fields
                        .iter()
                        .find(|found| found.name == own.name)?;
                    let access = structural_views::field_access(mir, field);
                    let Some(own_type) = field.held.filter(|_| access != FieldAccess::Apart) else {
                        return Some(*source);
                    };
                    // A generic source stores the property at each of its own
                    // type arguments.
                    let own_params = structural_views::record_type_params(mir, *source);
                    let held = named
                        .get(source)
                        .into_iter()
                        .flatten()
                        .filter_map(|args| at_arguments(mir, own_type, &own_params, args));
                    (access == FieldAccess::Converted
                        || std::iter::once(own_type)
                            .chain(held)
                            .any(|stored| elsewhere.iter().any(|wanted| wider(stored, *wanted))))
                    .then_some(*source)
                })
                .collect();
            // An object built as the target itself, seen at wider arguments.
            if views.retargets(target)
                && elsewhere
                    .iter()
                    .any(|held| elsewhere.iter().any(|wanted| wider(*held, *wanted)))
            {
                sources.push(target);
            }
            if !sources.is_empty() {
                self.seen.insert((target.0, own.name.0));
            }
            self.stored
                .extend(sources.into_iter().map(|source| (source.0, own.name.0)));
        }
    }

    /// Add those a typed dictionary view of a record leaves.
    fn find_in_dictionaries(&mut self, mir: &Mir, views: &StructuralViews) {
        let written = WrittenKeys::of(mir);
        if written.named.is_empty() && written.computed.is_empty() {
            return;
        }
        for_each_dictionary_view(mir, |record, dictionary, value| {
            // The object may have been built as any record seen as this one.
            for own in views.implementors(record).iter().copied().chain([record]) {
                for field in structural_views::view_source_fields(mir, own)
                    .into_iter()
                    .flatten()
                {
                    let key = mir
                        .names
                        .get(field.name)
                        .or_else(|| mir.symbols.get(field.name));
                    if key.is_some_and(|name| written.reaches(dictionary, name))
                        && structural_views::stored_access(mir, field.ty, value)
                            == FieldAccess::Converted
                    {
                        self.stored.insert((own.0, field.name.0));
                    }
                }
            }
        });
    }

    /// Add those a record does not declare and some view of it does, where code
    /// without static types may have given its objects one: an erased value or a
    /// dictionary beside the record or a view of it, and a typed JSON decode.
    fn keep_undeclared(&mut self, mir: &Mir, views: &StructuralViews) {
        let mut undeclared: Vec<(Symbol, Symbol)> = Vec::new();
        let targets = views.participants().filter(|name| views.is_target(*name));
        for target in targets.collect::<HashSet<_>>() {
            for source in views.implementors(target) {
                let instance = structural_views::view_instance(mir, *source, target);
                for field in instance.into_iter().flat_map(|found| found.fields) {
                    match structural_views::field_access(mir, &field) {
                        FieldAccess::Missing => undeclared.push((*source, field.name)),
                        FieldAccess::Apart => self.apart = true,
                        FieldAccess::Lent | FieldAccess::Converted => {}
                    }
                }
            }
        }
        if undeclared.is_empty() {
            return;
        }
        let mut reached = crate::absent_properties::erased_records(mir);
        reached.extend(crate::absent_properties::dictionary_records(mir));
        for (record, field) in undeclared.iter().copied() {
            let open = crate::json_extras::keeps_extras(mir, record)
                || std::iter::once(&record)
                    .chain(views.targets(record))
                    .any(|name| reached.contains(name));
            if open {
                self.stored.insert((record.0, field.0));
            }
        }
        self.spreads = SpreadPlan::of(mir, views, &undeclared, &mut self.stored);
    }

    /// What the typed spreads of the program copy beyond the declared properties.
    pub(crate) const fn spreads(&self) -> &SpreadPlan {
        &self.spreads
    }

    /// Whether the program has none.
    pub(crate) fn is_empty(&self) -> bool {
        self.stored.is_empty() && !self.apart && self.spreads.is_empty()
    }

    /// Whether the property `field` stored by the record `owner` is one.
    pub(crate) fn stores(&self, owner: Symbol, field: Symbol) -> bool {
        self.stored.contains(&(owner.0, field.0))
    }

    /// Whether some property the record `owner` stores is one.
    pub(crate) fn stores_any(&self, owner: Symbol) -> bool {
        self.stored
            .range((owner.0, 0)..=(owner.0, u32::MAX))
            .next()
            .is_some()
    }

    /// Whether a write through the view target `target` may leave some property
    /// so.
    pub(crate) fn leaves_any(&self, target: Symbol) -> bool {
        self.seen
            .range((target.0, 0)..=(target.0, u32::MAX))
            .next()
            .is_some()
    }

    /// Whether a write through the view target `target` may leave its property
    /// `field` so: its accessor is then told the object's cell.
    pub(crate) fn leaves(&self, target: Symbol, field: Symbol) -> bool {
        self.seen.contains(&(target.0, field.0))
    }
}

/// The classes some object of which is both one of them and a `record`: its
/// ancestors, itself and the subclasses of any of those.
fn hierarchy(mir: &Mir, record: Symbol) -> Vec<Symbol> {
    if crate::classes::find_class(mir, record).is_none() {
        return Vec::new();
    }
    let above: HashSet<Symbol> = mir.class_mro(record).into_iter().collect();
    mir.classes
        .iter()
        .map(|class| class.name)
        .filter(|class| {
            mir.class_mro(*class)
                .iter()
                .any(|ancestor| above.contains(ancestor))
        })
        .collect()
}

/// The source spelling of the property `field`, as Rust text.
pub(crate) fn key_text(mir: &Mir, field: Symbol) -> String {
    let key = mir.names.get(field).or_else(|| mir.symbols.get(field));
    format!("{:?}", key.unwrap_or("field"))
}

/// Whether a property of type `ty` may be missing from its record.
fn may_be_missing(mir: &Mir, ty: TypeId) -> bool {
    matches!(
        mir.types.get(ty),
        Some(Type::Optional(_, Absence::Undefined))
    )
}

/// The stray-capable properties of the record `class` whose type is only an
/// absence, as the Rust slice `smelt_stray_keep` takes: each with whether that
/// type has `null` and `undefined`. `None` when it has none.
pub(crate) fn absent_fields_text(mir: &Mir, plan: &StrayPlan, class: Symbol) -> Option<String> {
    if !plan.stores_any(class) {
        return None;
    }
    let absent: Vec<String> = structural_views::view_source_fields(mir, class)?
        .into_iter()
        .filter(|field| plan.stores(class, field.name))
        .filter_map(|field| {
            let own = only_absence(&mir.types, field.ty)?;
            let (_, undefined, null) = peel_optional(&mir.types, field.ty);
            Some(format!(
                "({}, {}, {})",
                key_text(mir, field.name),
                null || own == Absence::Null,
                undefined || own == Absence::Undefined
            ))
        })
        .collect();
    (!absent.is_empty()).then(|| format!("&[{}]", absent.join(", ")))
}

/// The properties the record `class` does not declare and its objects may have, as
/// a Rust array of their names. `None` when it has none.
pub(crate) fn undeclared_keys_text(mir: &Mir, plan: &StrayPlan, class: Symbol) -> Option<String> {
    if !plan.stores_any(class) {
        return None;
    }
    let own: HashSet<Symbol> = structural_views::view_source_fields(mir, class)?
        .into_iter()
        .map(|field| field.name)
        .collect();
    let keys: Vec<String> = plan
        .stored
        .range((class.0, 0)..=(class.0, u32::MAX))
        .map(|(_, field)| Symbol(*field))
        .filter(|field| !own.contains(field))
        .map(|field| key_text(mir, field))
        .collect();
    (!keys.is_empty()).then(|| format!("[{}]", keys.join(", ")))
}

/// `cell`, the `Rc` of a record storing the property `field` at type `ty`, about
/// to be borrowed to read it, or to `write` it.
pub(crate) fn typed_cell(mir: &Mir, cell: &str, field: &MirField, write: bool) -> String {
    let key = key_text(mir, field.name);
    if write {
        format!("smelt_typed_write(&{cell}, {key})")
    } else {
        format!(
            "smelt_typed_read(&{cell}, {key}, {})",
            !may_be_missing(mir, field.ty)
        )
    }
}

/// The address of a record's cell, where `self` is that cell.
const OWN_ADDRESS: &str = "::std::ptr::from_ref(self).cast::<()>() as usize";

/// The name of the erased value a [`store_method`] tests.
const ERASED: &str = "smelt_erased";

/// The parameter an accessor of a property a view may leave stray takes, and
/// the method storing an erased value there.
pub(crate) const CELL_PARAM: &str = "smelt_cell: ::std::rc::Rc<dyn ::std::any::Any>";

/// The name of the method that stores an erased value, or `None` to delete the
/// property, through the view whose accessor is `get_mut`.
pub(crate) fn store_method(get_mut: &str) -> String {
    format!("smelt_store_{get_mut}")
}

/// [`store_method`]'s signature.
pub(crate) fn store_signature(get_mut: &str) -> String {
    format!(
        "fn {}(&self, {CELL_PARAM}, smelt_value: Option<SmeltUnknown>)",
        store_method(get_mut)
    )
}

/// `smelt_stray`, what the runtime keeps for the property `field` (`None` when
/// deleted), as an accessor answers it at type `wanted`: its presence too when
/// `keyed`. `take` makes a `wanted` of the erased `smelt_present`; a value
/// `wanted` does not have throws.
pub(crate) fn seen_text(
    mir: &Mir,
    field: Symbol,
    wanted: TypeId,
    take: &str,
    keyed: bool,
) -> String {
    let seen = |value: &str| {
        format!(
            "smelt_stray_seen({}, {value}, {}, {}, |smelt_present| {take})",
            key_text(mir, field),
            admits(mir, wanted, Absence::Null),
            admits(mir, wanted, Absence::Undefined)
        )
    };
    if keyed {
        format!(
            "smelt_stray.map_or({}, |smelt_kept| {}::Present({}))",
            presence_storage::ABSENT,
            presence_storage::PRESENCE_TYPE,
            seen("smelt_kept")
        )
    } else {
        seen("smelt_stray.unwrap_or(SmeltUnknown::Undefined)")
    }
}

/// [`seen_text`] at the type `wanted`, an id and its Rust text.
pub(crate) fn kept_text(mir: &Mir, field: Symbol, wanted: (TypeId, &str), keyed: bool) -> String {
    let take = taken_text(mir, wanted, "smelt_present");
    seen_text(mir, field, wanted.0, &take, keyed)
}

/// `smelt_stray`, what an object keeps for its property `smelt_key`, at the type
/// `wanted` a copy of the object holds its values at. `take` makes a `wanted` of
/// the erased `smelt_present`; a value `wanted` does not have throws.
pub(crate) fn carried_text(mir: &Mir, wanted: TypeId, take: &str) -> String {
    format!(
        "smelt_stray_seen(&smelt_key.to_string_lossy(), smelt_stray, {}, {}, |smelt_present| {take})",
        admits(mir, wanted, Absence::Null),
        admits(mir, wanted, Absence::Undefined)
    )
}

/// `.smelt_admitting(...)`, which tells a dictionary view of value type `item`
/// which of the values its object keeps are `item`'s. Empty when no property of
/// the program can hold another type's value, and for a type whose values only
/// its conversion can tell (an erased or generic one).
pub(crate) fn admitting_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    item: TypeId,
) -> String {
    if !context.demand().has(crate::runtime_demand::Need::Strays) {
        return String::new();
    }
    admitted_text(mir, "*smelt_value", item).map_or_else(String::new, |test| {
        format!(".smelt_admitting(|smelt_value: &SmeltUnknown| {test})")
    })
}

/// A test that the erased `value` is one of the type `ty`: for a union, one of
/// an arm's.
fn admitted_text(mir: &Mir, value: &str, ty: TypeId) -> Option<String> {
    match mir.types.get(ty) {
        Some(Type::Union(arms)) => arms
            .iter()
            .map(|arm| admitted_text(mir, value, *arm))
            .collect::<Option<Vec<_>>>()
            .map(|tests| tests.join(" || ")),
        Some(Type::Optional(inner, absence)) => admitted_text(mir, value, *inner)
            .map(|test| format!("matches!({value}, {}) || {test}", absent_text(*absence))),
        _ => crate::emitter::live_view::erased_value_is(mir, value, ty),
    }
}

/// Whether `absence` may be a value of type `ty`. Only an optional says no: the
/// Rust `None` of `T | undefined` would take a `null` for `undefined`.
fn admits(mir: &Mir, ty: TypeId, absence: Absence) -> bool {
    match mir.types.get(ty) {
        Some(Type::Optional(inner, own)) => {
            *own == absence
                || matches!(
                    mir.types.get(*inner),
                    Some(Type::Optional(..) | Type::Unknown | Type::TypeParam { .. })
                ) && admits(mir, *inner, absence)
        }
        _ => true,
    }
}

/// One stray-capable property of the cell of a record, seen by a view.
pub(crate) struct StrayField<'text> {
    /// The program.
    pub(crate) mir: &'text Mir,
    /// The property's name.
    pub(crate) name: Symbol,
    /// The type the record stores it at, and as Rust.
    pub(crate) held: (TypeId, &'text str),
    /// The type the view answers it at, and as Rust.
    pub(crate) wanted: (TypeId, &'text str),
    /// The Rust field.
    pub(crate) stored: &'text str,
    /// Whether the record stores its presence (`crate::presence_storage`).
    pub(crate) source_keyed: bool,
    /// Whether the view answers its presence.
    pub(crate) target_keyed: bool,
    /// The view's trait, which names the method when a record has several views.
    pub(crate) view_trait: &'text str,
}

impl StrayField<'_> {
    /// The statement before the field is lent as it is.
    pub(crate) fn before_lent(&self, write: bool) -> String {
        let key = key_text(self.mir, self.name);
        if write {
            format!("smelt_stray_clear({OWN_ADDRESS}, {key});")
        } else {
            format!(
                "smelt_stray_check({OWN_ADDRESS}, {key}, {});",
                !may_be_missing(self.mir, self.held.0)
            )
        }
    }

    /// The property as the view answers it: what is kept for it, else `seen`.
    pub(crate) fn current(&self, seen: &str) -> String {
        format!(
            "match smelt_stray_get({OWN_ADDRESS}, {}) {{ Some(smelt_stray) => {}, None => {seen} }}",
            key_text(self.mir, self.name),
            kept_text(self.mir, self.name, self.wanted, self.target_keyed)
        )
    }

    /// The assignment of `value`, a value of the stored type.
    fn assign(&self, value: &str) -> String {
        let present = if self.source_keyed {
            format!("{}::Present({value})", presence_storage::PRESENCE_TYPE)
        } else {
            value.to_owned()
        };
        format!(
            "smelt_stray_clear({OWN_ADDRESS}, {}); ::std::cell::RefCell::borrow_mut(self).{} = {present};",
            key_text(self.mir, self.name),
            self.stored
        )
    }

    /// The statements storing `smelt_value`, which the view was assigned:
    /// `fit` answers it as a `Result`, the stored type's value or the erased
    /// one its field cannot take as it is.
    pub(crate) fn written(&self, get_mut: &str, value: &str, fit: &str) -> String {
        let store = format!("{}::{}", self.view_trait, store_method(get_mut));
        let stored = format!(
            "let smelt_fit: Result<{}, SmeltUnknown> = {fit}; match smelt_fit {{ Ok(smelt_stored) => {{ {} }}, Err(smelt_other) => {store}(self, smelt_cell, Some(smelt_other)) }}",
            self.held.1,
            self.assign("smelt_stored")
        );
        if self.target_keyed {
            format!(
                "match smelt_value {{ {} => {store}(self, smelt_cell, None), {}::Present({value}) => {{ {stored} }} }}",
                presence_storage::ABSENT,
                presence_storage::PRESENCE_TYPE
            )
        } else {
            format!("let {value} = smelt_value; {stored}")
        }
    }

    /// The property as a view that declares it at an unrelated type answers it:
    /// what is kept for it, else the field's value. Either throws when the view's
    /// type does not have it.
    pub(crate) fn current_apart(&self) -> String {
        format!(
            "{{ let smelt_stray: Option<SmeltUnknown> = {}; {} }}",
            self.held_apart(),
            kept_text(self.mir, self.name, self.wanted, self.target_keyed)
        )
    }

    /// [`Self::current_apart`] where the view is about to assign the property.
    pub(crate) fn replaced_apart(&self) -> String {
        replaced_text(
            self.mir,
            self.name,
            self.wanted,
            self.target_keyed,
            &format!("Some({})", self.held_apart()),
        )
    }

    /// The property, erased: what is kept for it, else the field's value. `None`
    /// when it is absent.
    fn held_apart(&self) -> String {
        let key = key_text(self.mir, self.name);
        let field = format!("::std::cell::RefCell::borrow(self).{}.clone()", self.stored);
        let erased = |held: &str| erased_held_text(self.mir, self.held.0, held);
        let own = if self.source_keyed {
            format!(
                "match {field} {{ {} => None, {}::Present(smelt_held) => Some({}) }}",
                presence_storage::ABSENT,
                presence_storage::PRESENCE_TYPE,
                erased("smelt_held")
            )
        } else {
            format!("{{ let smelt_held = {field}; Some({}) }}", erased("smelt_held"))
        };
        format!("smelt_stray_get({OWN_ADDRESS}, {key}).unwrap_or_else(|| {own})")
    }

    /// The statements storing `smelt_value`, which such a view was assigned:
    /// `erased` is its value `smelt_held`, erased.
    pub(crate) fn written_beside(&self, get_mut: &str, erased: &str) -> String {
        written_beside(self.view_trait, self.target_keyed, get_mut, erased)
    }

    /// The [`store_method`] of the cell. `order` answers the object's own keys
    /// from `smelt_cell`.
    pub(crate) fn store_text(&self, get_mut: &str, order: &str) -> String {
        let key = key_text(self.mir, self.name);
        let (held, held_text) = self.held;
        let kept = taken_text(self.mir, self.held, ERASED);
        let removed = if self.source_keyed {
            format!(
                "smelt_stray_clear({OWN_ADDRESS}, {key}); ::std::cell::RefCell::borrow_mut(self).{} = {};",
                self.stored,
                presence_storage::ABSENT
            )
        } else if may_be_missing(self.mir, held) {
            self.assign("None")
        } else {
            format!("smelt_stray_remove(&smelt_cell, || {order}, {key});")
        };
        let fits = fits_text(self.mir, self.held);
        format!(
            "{} {{ match smelt_value {{ Some({ERASED}) if {fits} => {{ let smelt_stored: {held_text} = {kept}; {} }}, Some({ERASED}) => smelt_stray_put(&smelt_cell, || {order}, {key}, {ERASED}), None => {{ {removed} }} }} }}",
            store_signature(get_mut),
            self.assign("smelt_stored")
        )
    }
}

/// A test that the value [`ERASED`] is one of the type `ty`, `text` as Rust.
fn fits_text(mir: &Mir, (ty, text): (TypeId, &str)) -> String {
    crate::emitter::live_view::erased_value_is(mir, ERASED, ty).unwrap_or_else(|| {
        match (mir.types.get(ty), text.strip_prefix("Option<")) {
            (Some(Type::Optional(_, absence)), Some(payload)) => format!(
                "(matches!({ERASED}, {}) || smelt_stray_fits::<{payload}(&{ERASED}))",
                absent_text(*absence)
            ),
            _ => format!("smelt_stray_fits::<{text}>(&{ERASED})"),
        }
    })
}

/// `kept`, an `Option<Option<SmeltUnknown>>` for the property `field`, as the
/// guard of an assignment starts from it: a value the type `wanted` does not have
/// is about to be replaced, and counts as an absent one.
fn replaced_text(
    mir: &Mir,
    field: Symbol,
    wanted: (TypeId, &str),
    keyed: bool,
    kept: &str,
) -> String {
    let absences = [Absence::Null, Absence::Undefined]
        .into_iter()
        .filter(|absence| !admits(mir, wanted.0, *absence))
        .map(|absence| format!("!matches!({ERASED}, {}) && ", absent_text(absence)))
        .collect::<String>();
    format!(
        "match {kept} {{ Some(Some({ERASED})) if {absences}({}) => {{ let smelt_stray = Some({ERASED}); {} }}, _ => {} }}",
        fits_text(mir, wanted),
        kept_text(mir, field, wanted, keyed),
        absent_value(keyed)
    )
}

/// What a view answers for a property its object lacks: with its presence when
/// `keyed`.
const fn absent_value(keyed: bool) -> &'static str {
    if keyed { presence_storage::ABSENT } else { "None" }
}

/// `value`, an owned value of the type `ty`, erased, each `None` of an optional
/// being the absence that optional has.
pub(crate) fn erased_held_text(mir: &Mir, ty: TypeId, value: &str) -> String {
    match mir.types.get(ty) {
        Some(Type::Optional(inner, absence)) => format!(
            "match {value} {{ None => {}, Some(smelt_present) => {} }}",
            absent_text(*absence),
            erased_held_text(mir, *inner, "smelt_present")
        ),
        _ => format!("IntoSmeltUnknown::into_smelt_unknown({value})"),
    }
}

/// The statements storing `smelt_value` beside the object, through the
/// [`store_method`] of `view_trait`: a missing one when the view keeps its
/// presence (`keyed`), else `erased`, its value `smelt_held` erased.
fn written_beside(view_trait: &str, keyed: bool, get_mut: &str, erased: &str) -> String {
    let store = format!("{view_trait}::{}", store_method(get_mut));
    if keyed {
        format!(
            "let smelt_kept = match smelt_value {{ {} => None, {}::Present(smelt_held) => Some({erased}) }}; {store}(self, smelt_cell, smelt_kept)",
            presence_storage::ABSENT,
            presence_storage::PRESENCE_TYPE
        )
    } else {
        format!(
            "let smelt_held = smelt_value; let smelt_kept = {erased}; {store}(self, smelt_cell, Some(smelt_kept))"
        )
    }
}

/// A property a view declares and the record of the cell does not.
pub(crate) struct UndeclaredField<'text> {
    /// The program.
    pub(crate) mir: &'text Mir,
    /// The property's name.
    pub(crate) name: Symbol,
    /// The type the view answers it at, and as Rust.
    pub(crate) wanted: (TypeId, &'text str),
    /// Whether the view answers its presence.
    pub(crate) target_keyed: bool,
    /// The view's trait, which names the method when a record has several views.
    pub(crate) view_trait: &'text str,
}

impl UndeclaredField<'_> {
    /// The property as the view answers it: what the object keeps for it when it
    /// may keep something (`kept`), else that it is absent.
    pub(crate) fn current(&self, kept: bool) -> String {
        let absent = absent_value(self.target_keyed);
        if !kept {
            return absent.to_owned();
        }
        format!(
            "match smelt_stray_get({OWN_ADDRESS}, {}) {{ Some(smelt_stray) => {}, None => {absent} }}",
            key_text(self.mir, self.name),
            kept_text(self.mir, self.name, self.wanted, self.target_keyed)
        )
    }

    /// [`Self::current`] where the view is about to assign the property.
    pub(crate) fn replaced(&self, kept: bool) -> String {
        if !kept {
            return absent_value(self.target_keyed).to_owned();
        }
        let held = format!("smelt_stray_get({OWN_ADDRESS}, {})", key_text(self.mir, self.name));
        replaced_text(self.mir, self.name, self.wanted, self.target_keyed, &held)
    }

    /// The statements storing `smelt_value`, which the view was assigned:
    /// `erased` is its value `smelt_held`, erased.
    pub(crate) fn written(&self, get_mut: &str, erased: &str) -> String {
        written_beside(self.view_trait, self.target_keyed, get_mut, erased)
    }

    /// The [`store_method`] of the cell. `order` answers the object's own keys
    /// from `smelt_cell`.
    pub(crate) fn store_text(&self, get_mut: &str, order: &str) -> String {
        let key = key_text(self.mir, self.name);
        format!(
            "{} {{ match smelt_value {{ Some({ERASED}) => smelt_stray_put(&smelt_cell, || {order}, {key}, {ERASED}), None => smelt_stray_remove(&smelt_cell, || {order}, {key}) }} }}",
            store_signature(get_mut)
        )
    }
}

/// `value`, an erased value of the type `ty` (`text` as Rust), as that type: in
/// each optional layer the one value that is its absence is `None`, the other
/// one is not.
fn taken_text(mir: &Mir, (ty, text): (TypeId, &str), value: &str) -> String {
    match (mir.types.get(ty), text.strip_prefix("Option<")) {
        (Some(Type::Optional(inner, absence)), Some(payload)) => format!(
            "match {value} {{ {} => None, smelt_present => Some({}) }}",
            absent_text(*absence),
            taken_text(
                mir,
                (*inner, payload.strip_suffix('>').unwrap_or(payload)),
                "smelt_present"
            )
        ),
        _ => format!("smelt_view_store({value})"),
    }
}

/// The erased value that is `absence`.
pub(crate) const fn absent_text(absence: Absence) -> &'static str {
    match absence {
        Absence::Null => "SmeltUnknown::Null",
        Absence::Undefined => "SmeltUnknown::Undefined",
    }
}

/// With `SMELT_STRUCT_VIEW_TRACE` set, print the stray-capable properties and
/// how many records are view targets and sources.
pub(crate) fn trace(mir: &Mir, views: &StructuralViews, strays: &StrayPlan) {
    if std::env::var_os("SMELT_STRUCT_VIEW_TRACE").is_none() {
        return;
    }
    let name = |symbol: u32| mir.symbols.get(Symbol(symbol)).unwrap_or("?");
    #[expect(
        clippy::print_stderr,
        reason = "SMELT_STRUCT_VIEW_TRACE is an opt-in developer trace"
    )]
    {
        let (targets, sources): (BTreeSet<u32>, BTreeSet<u32>) = views
            .participants()
            .map(|found| found.0)
            .partition(|found| views.is_target(Symbol(*found)));
        for (kind, records) in [("target", targets), ("source", sources)] {
            for record in records {
                eprintln!("struct-view-type {kind} {}", name(record));
            }
        }
        for (record, field) in &strays.stored {
            eprintln!("struct-view-stray {}.{}", name(*record), name(*field));
        }
    }
}
