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
//! when a view declares it wider than its record stores it
//! (`crate::structural_views`) and the program writes it through that type:
//! only then can the object hold such a value.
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
//! A view that narrows a stray to a type that does not admit it converts it, as
//! any erased value is.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the plan is shared by classification, the storage emitters and the function emitter"
)]

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::{Absence, Symbol, Type, TypeArgumentValue, TypeId};
use smelt_mir::{Callee, Constant, Mir, MirField, Operand, Place, Rvalue, Statement, Terminator};

use crate::{
    generic_bindings::{CalleeTypeParamBindings, substituted_type_id_interning, visit_type_params},
    presence_storage,
    structural_views::{self, FieldAccess, StructuralViews},
};

/// Every property written or deleted through a record type, by record and name.
fn written_properties(mir: &Mir) -> HashSet<(Symbol, Symbol)> {
    let mut written = HashSet::new();
    let record = |ty: TypeId| {
        let payload = smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
        match mir.types.get(payload) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        }
    };
    for body in mir.bodies() {
        let local = |id| body.local_decl(id).and_then(|decl| record(decl.ty));
        for statement in body.blocks.iter().flat_map(|block| &block.statements) {
            if let Statement::AssignPlace {
                place: Place::Field { base, field },
                ..
            } = statement
            {
                written.extend(local(*base).map(|name| (name, *field)));
            }
            if let Statement::Assign {
                value:
                    Rvalue::DictRemoveKey {
                        dict: Operand::Copy(Place::Local(base)) | Operand::Move(Place::Local(base)),
                        key: Operand::Const(Constant::String(key)),
                    },
                ..
            } = statement
                && let Some(name) = local(*base)
                && let Some(field) = crate::classify::record_property(mir, name, key)
            {
                written.insert((name, field.name));
            }
        }
    }
    written
}

/// Each generic record with the concrete type arguments the program sees it at:
/// those a type names, and those a call's type arguments give a parameter of
/// its callee.
fn instances(mir: &Mir) -> HashMap<Symbol, Vec<Vec<TypeId>>> {
    let mut found: HashMap<Symbol, Vec<Vec<TypeId>>> = HashMap::new();
    let mut see = |ty: TypeId| {
        let payload = smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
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
            let Some(Terminator::Call {
                callee: Callee::Static(function, stated),
                ..
            }) = &block.terminator
            else {
                continue;
            };
            let Some(target) = mir.function(*function) else {
                continue;
            };
            let names = target.type_params.iter().map(|param| param.name);
            let mut bindings = CalleeTypeParamBindings::unbound(names.clone());
            for name in names {
                if let Some(TypeArgumentValue::Resolved(ty)) = stated.of(name) {
                    bindings.state(name, ty);
                }
            }
            for param in &target.params {
                if let Some(decl) = usize::try_from(param.0)
                    .ok()
                    .and_then(|index| target.locals.get(index))
                    && let Some(at_call) = substituted_type_id_interning(mir, decl.ty, &bindings)
                {
                    see(at_call);
                }
            }
        }
    }
    found
}

/// The stray-capable properties of a program.
#[derive(Clone, Debug, Default)]
pub(crate) struct StrayPlan {
    /// By the record that stores the property, its name. A class stands for its
    /// hierarchy: they are types of one object.
    stored: BTreeSet<(u32, u32)>,
    /// By the view target whose accessors may be handed such a value.
    seen: BTreeSet<(u32, u32)>,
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
        if targets.is_empty() || !views.has_converted_fields() {
            return plan;
        }
        let written = written_properties(mir);
        let named = instances(mir);
        for target in targets.into_iter().map(Symbol) {
            let at = named.get(&target).map_or(&[][..], Vec::as_slice);
            plan.find(mir, views, target, &written, at);
        }
        let stored: Vec<(u32, u32)> = plan.stored.iter().copied().collect();
        for (record, field) in stored {
            plan.stored.extend(
                hierarchy(mir, Symbol(record))
                    .into_iter()
                    .map(|class| (class.0, field)),
            );
        }
        plan
    }

    /// Add those `target` leaves, being seen at the type arguments `seen_at`.
    fn find(
        &mut self,
        mir: &Mir,
        views: &StructuralViews,
        target: Symbol,
        written: &HashSet<(Symbol, Symbol)>,
        seen_at: &[Vec<TypeId>],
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
            if !written.contains(&(target, own.name)) {
                continue;
            }
            let elsewhere: Vec<TypeId> = seen_at
                .iter()
                .filter_map(|args| {
                    let mut bindings = CalleeTypeParamBindings::unbound(params.iter().copied());
                    for (param, arg) in params.iter().zip(args) {
                        bindings.state(*param, *arg);
                    }
                    substituted_type_id_interning(mir, own.ty, &bindings)
                })
                .collect();
            let wider = |held: TypeId, wanted: TypeId| {
                structural_views::field_access(mir, held, wanted) == Some(FieldAccess::Converted)
            };
            let mut sources: Vec<Symbol> = instances
                .iter()
                .filter_map(|(source, instance)| {
                    let field = instance
                        .fields
                        .iter()
                        .find(|found| found.name == own.name)?;
                    (wider(field.held, field.wanted)
                        || elsewhere.iter().any(|wanted| wider(field.held, *wanted)))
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

    /// Whether the program has none.
    pub(crate) fn is_empty(&self) -> bool {
        self.stored.is_empty()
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
fn key_text(mir: &Mir, field: Symbol) -> String {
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

/// `smelt_stray`, what the runtime keeps for a property (`None` when deleted),
/// as an accessor answering its presence when `keyed`.
pub(crate) fn seen_text(keyed: bool) -> String {
    if keyed {
        format!(
            "smelt_stray.map_or({}, |smelt_kept| {}::Present(smelt_view_store(smelt_kept)))",
            presence_storage::ABSENT,
            presence_storage::PRESENCE_TYPE
        )
    } else {
        "smelt_view_store(smelt_stray.unwrap_or(SmeltUnknown::Undefined))".to_owned()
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
    /// The Rust field.
    pub(crate) stored: &'text str,
    /// Whether the record stores its presence (`crate::presence_storage`).
    pub(crate) source_keyed: bool,
    /// Whether the view answers its presence.
    pub(crate) target_keyed: bool,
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
            seen_text(self.target_keyed)
        )
    }

    /// The assignment of `value`, a value of the stored type.
    fn assign(&self, value: &str) -> String {
        let value = if self.source_keyed {
            format!("{}::Present({value})", presence_storage::PRESENCE_TYPE)
        } else {
            value.to_owned()
        };
        format!(
            "smelt_stray_clear({OWN_ADDRESS}, {}); ::std::cell::RefCell::borrow_mut(self).{} = {value};",
            key_text(self.mir, self.name),
            self.stored
        )
    }

    /// The statements storing `smelt_value`, which the view was assigned:
    /// `fit` answers it as a `Result`, the stored type's value or the erased
    /// one its field cannot take as it is.
    pub(crate) fn written(&self, get_mut: &str, value: &str, fit: &str) -> String {
        let store = store_method(get_mut);
        let stored = format!(
            "let smelt_fit: Result<{}, SmeltUnknown> = {fit}; match smelt_fit {{ Ok(smelt_stored) => {{ {} }}, Err(smelt_other) => self.{store}(smelt_cell, Some(smelt_other)) }}",
            self.held.1,
            self.assign("smelt_stored")
        );
        if self.target_keyed {
            format!(
                "match smelt_value {{ {} => self.{store}(smelt_cell, None), {}::Present({value}) => {{ {stored} }} }}",
                presence_storage::ABSENT,
                presence_storage::PRESENCE_TYPE
            )
        } else {
            format!("let {value} = smelt_value; {stored}")
        }
    }

    /// The [`store_method`] of the cell. `order` answers the object's own keys
    /// from `smelt_cell`.
    pub(crate) fn store_text(&self, get_mut: &str, order: &str) -> String {
        let key = key_text(self.mir, self.name);
        let (held, held_text) = self.held;
        let kept = stored_erased(self.mir, held, held_text);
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
        let fits =
            crate::emitter::live_view::erased_value_is(self.mir, held).unwrap_or_else(|| {
                match (self.mir.types.get(held), held_text.strip_prefix("Option<")) {
                    (Some(Type::Optional(_, absence)), Some(payload)) => format!(
                        "(matches!(value, {}) || smelt_stray_fits::<{payload}(&value))",
                        absent_text(*absence)
                    ),
                    _ => format!("smelt_stray_fits::<{held_text}>(&value)"),
                }
            });
        format!(
            "{} {{ match smelt_value {{ Some(value) if {fits} => {{ let smelt_stored: {held_text} = {kept}; {} }}, Some(value) => smelt_stray_put(&smelt_cell, || {order}, {key}, value), None => {{ {removed} }} }} }}",
            store_signature(get_mut),
            self.assign("smelt_stored")
        )
    }
}

/// `value`, an erased value of the stored type `held`, as that type: the one
/// value that is an optional's absence is `None`, the other one is not.
fn stored_erased(mir: &Mir, held: TypeId, held_text: &str) -> String {
    match (mir.types.get(held), held_text.strip_prefix("Option<")) {
        (Some(Type::Optional(_, absence)), Some(_)) => format!(
            "match value {{ {} => None, smelt_present => Some(smelt_view_store(smelt_present)) }}",
            absent_text(*absence)
        ),
        _ => "smelt_view_store(value)".to_owned(),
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
