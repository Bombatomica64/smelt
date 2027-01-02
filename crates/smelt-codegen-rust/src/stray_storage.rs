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
//! So is an optional property that a view declares and the record does not, when
//! the record is untyped (`crate::untyped_records`): `{ a: number }` read from an
//! `any` and seen as `{ a: number; b?: string }` may have a `b` of any type
//! ([`StrayPlan::may_be_undeclared`]). So is the `message` of an `Error`, once the
//! program writes one through an object without a type, or asserts a value without a
//! type to be an error.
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
//! A class read as an object has no cell. A property it has no static for is kept by
//! its class value, the one object of the class that code without types has. A static
//! is a variable of its type, which typed code reads directly, so a value it cannot be
//! is refused with a `TypeError` where a view assigns it. JavaScript stores it.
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
//! - otherwise a use of `v` that takes any value, or a wider type that has `x`,
//!   reads `x` through the erased object ([`smelt_mir::read_kept_values`]), and one
//!   that needs the record's own type throws a `TypeError`. This is where the
//!   program differs from JavaScript, which hands the string on as the `number`
//!   its type says: no Rust value of that type is `x`. A record in place of
//!   another record has such a value, a stand-in ([`records`]);
//! - an assignment at the record's own type puts `v` back in its field;
//! - a deleted property is missing, not `undefined` and not `null`.
//!
//! A view whose type does not admit what is kept throws as the record's own type
//! does.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the plan is shared by classification, the storage emitters and the function emitter"
)]

pub(crate) mod records;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Absence, AsyncOp, Symbol, Type, TypeArgumentValue, TypeId};
use smelt_mir::stray_properties::{
    OpenKeys, PropertyKey, StrayProperties, instance_writes, only_absence, property_writes,
};
use smelt_mir::{Callee, Mir, MirBody, MirField, Operand, Place, Rvalue, Statement, Terminator};

use crate::{
    EmitError,
    emitter::{EmitContext, FunctionEmitter},
    generic_bindings::{CalleeTypeParamBindings, substituted_type_id_interning, visit_type_params},
    generic_lifting::holds_bare_function,
    presence_storage,
    rust::RustExpr,
    structural_views::{
        self, FieldAccess, SideHolds, StructuralViews,
        cases::{Method, ViewedCell},
    },
    viewed_handles::viewed_handles,
};

/// Whether `class` is `Error` or another error class of the language.
fn is_error(mir: &Mir, class: Symbol) -> bool {
    crate::stdlib::stdlib_class_of_class_symbol(mir, class)
        == Some(smelt_stdlib::StdlibClass::Error)
}

/// Whether the program takes a value without a type to be an error: it asserts one
/// (`e as Error`) where no `instanceof` found it to be, or gives what a promise rejects
/// with to a function of an error.
fn asserts_errors(mir: &Mir) -> bool {
    let holds_error = |ty: TypeId| {
        crate::untyped_records::records_within(mir, std::iter::once(ty))
            .into_iter()
            .any(|class| is_error(mir, class))
    };
    let has_type = |body: MirBody<'_>, operand: &Operand, holds: &dyn Fn(TypeId) -> bool| {
        operand
            .place()
            .map_or_default(|place| crate::untyped_records::place_type(mir, body.locals, place))
            .into_iter()
            .any(holds)
    };
    let from_untyped = |body: MirBody<'_>, value: &Operand, target: TypeId| {
        holds_error(target)
            && has_type(body, value, &|ty| {
                mir.types.get(peel_optional(&mir.types, ty).0) == Some(&Type::Unknown)
            })
    };
    let extends_error =
        |class: Symbol| (mir.class_mro(class).into_iter()).any(|base| is_error(mir, base));
    if smelt_mir::asserts_class(mir, &from_untyped, &extends_error) {
        return true;
    }
    mir.bodies().any(|body| {
        let takes_error = |reaction: &Operand| {
            has_type(body, reaction, &|ty| {
                matches!(mir.types.get(ty), Some(Type::Function(function))
                    if function.params.first().is_some_and(|given| holds_error(*given)))
            })
        };
        let is_moved = |statement: &Statement| {
            matches!(statement, Statement::Assign { dest, value: Rvalue::Use(value) }
                if crate::classify::declared_local_type(body.locals, *dest)
                    .is_some_and(|target| from_untyped(body, value, target)))
        };
        body.blocks.iter().any(|block| {
            block.statements.iter().any(is_moved)
                || block.values().any(|computed| {
                    matches!(computed, Rvalue::AsyncOp { op: AsyncOp::Then | AsyncOp::Catch, args }
                        if args.iter().any(takes_error))
                })
        })
    })
}

/// Every property written or deleted through a record type, by record and name.
/// A key computed at run time may name any property.
fn written_properties(mir: &Mir) -> HashSet<(Symbol, Symbol)> {
    let mut written = HashSet::new();
    for (through, key) in property_writes(mir) {
        let Some(Type::Class { name, .. }) = mir.types.get(through) else {
            continue;
        };
        match key {
            PropertyKey::Field(field) => {
                written.insert((*name, field));
            }
            PropertyKey::Named(text) => written.extend(
                crate::classify::record_property(mir, *name, text).map(|field| (*name, field.name)),
            ),
            PropertyKey::Computed => written.extend(
                structural_views::view_source_fields(mir, *name)
                    .into_iter()
                    .flatten()
                    .map(|field| (*name, field.name)),
            ),
        }
    }
    written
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
/// those a type names, those a call's type arguments give a parameter of its callee, and
/// those of a slot over type parameters that the callee erases.
fn instances(mir: &Mir, views: &StructuralViews) -> HashMap<Symbol, Vec<Vec<TypeId>>> {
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
    views.erased_instances().for_each(see);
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

/// Which records of a program are seen as others, and what that leaves in their
/// properties: planned once and shared by everything that asks about one program.
#[derive(Clone)]
pub(crate) struct PlannedViews {
    /// Which records are seen as which others.
    pub(crate) views: Rc<StructuralViews>,
    /// The properties that may hold a value their type does not have.
    pub(crate) strays: Rc<StrayPlan>,
}

impl PlannedViews {
    /// The views of the records of `mir`.
    pub(crate) fn of(mir: &Mir) -> Self {
        Self::with(mir, StructuralViews::plan(mir))
    }

    /// [`Self::of`], where `views` is the plan of `mir`.
    pub(crate) fn with(mir: &Mir, views: StructuralViews) -> Self {
        Self {
            strays: Rc::new(StrayPlan::of(mir, &views)),
            views: Rc::new(views),
        }
    }
}

/// The stray-capable properties of a program.
#[derive(Clone, Debug, Default)]
pub(crate) struct StrayPlan {
    /// By the record that stores the property, its name. A class stands for its
    /// hierarchy: they are types of one object.
    stored: BTreeSet<(u32, u32)>,
    /// By the view target whose accessors may be handed such a value.
    seen: BTreeSet<(u32, u32)>,
    /// By the view target, its optional properties that some object seen as it
    /// may hold at any type, its own type not declaring them.
    undeclared: BTreeSet<(u32, u32)>,
    /// The properties of classes read as objects that ask the runtime, by class, name
    /// and the shape they are seen through.
    sides: BTreeMap<(u32, u32), Side>,
    /// Whether a declared property may hold a value its type does not have.
    mistyped: bool,
    /// The classes that the program writes such a value through an instance of.
    through_instances: HashSet<Symbol>,
    /// The methods with a slot in their object that the program assigns, when it writes
    /// such a value through an instance: the slot may hold another function.
    assigned_slots: HashSet<Symbol>,
    /// The records some of these properties hold, and the types they are seen as
    /// ([`records`]).
    records: BTreeSet<u32>,
}

/// What becomes of a value assigned to a property of a class read as an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// The class has no such static field: its class value has it, seen at this type.
    Kept(TypeId),
    /// The static, of this type, is refused what its type does not have.
    Refused(TypeId),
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
            let written = written_properties(mir);
            let named = instances(mir, views);
            for target in targets.iter().copied().map(Symbol) {
                let at = named.get(&target).map_or(&[][..], Vec::as_slice);
                plan.find(mir, views, target, &written, (at, &named));
            }
        }
        plan.find_in_dictionaries(mir, views);
        plan.find_in_instances(mir, views);
        let keys = OpenKeys::of(mir);
        if plan.writes_through_instances() {
            let writes = property_writes(mir);
            plan.assigned_slots = mir
                .classes
                .iter()
                .flat_map(|class| crate::classes::own_virtual_slot_names(mir, class))
                .filter(|slot| keys.assign(*slot, &writes))
                .collect();
        }
        plan.find_in_open_records(mir, &keys);
        for (record, written) in &views.other_names().written {
            plan.stored
                .extend(written.iter().map(|field| (record.0, field.0)));
        }
        for (record, absent) in crate::absent_properties::kept_absences(mir) {
            plan.stored
                .extend(absent.into_iter().map(|field| (record.0, field.0)));
        }
        plan.mistyped = !plan.stored.is_empty();
        plan.keep_undeclared(mir, views, &targets);
        plan.keep_error_texts(mir, &keys);
        plan.find_in_sides(mir, views);
        let stored: Vec<(u32, u32)> = plan.stored.iter().copied().collect();
        for (record, field) in stored {
            plan.stored.extend(
                hierarchy(mir, Symbol(record))
                    .into_iter()
                    .map(|class| (class.0, field)),
            );
        }
        plan.find_records(mir, views);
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

    /// Adds the optional properties of each of `targets` that a source does not
    /// declare, when an object of that source is seen at an untyped record.
    fn keep_undeclared(&mut self, mir: &Mir, views: &StructuralViews, targets: &BTreeSet<u32>) {
        for target in targets.iter().copied().map(Symbol) {
            for source in views.implementors(target) {
                let Some(instance) = structural_views::view_instance(mir, *source, target) else {
                    continue;
                };
                let mut undeclared = instance
                    .fields
                    .iter()
                    .filter(|field| field.held.is_none() && field.code.is_none())
                    .peekable();
                if undeclared.peek().is_none()
                    || !std::iter::once(source)
                        .chain(views.targets(*source))
                        .any(|seen| views.untyped_records(mir).contains(seen))
                {
                    continue;
                }
                for field in undeclared {
                    self.undeclared.insert((target.0, field.name.0));
                    self.stored.insert((source.0, field.name.0));
                }
            }
        }
    }

    /// Adds the texts of the error classes of the language that may be something else:
    /// the program may overwrite one through an object without a type, or asserts a
    /// value without a type to be an error, which it need not be. Every value of such a
    /// class is that object.
    fn keep_error_texts(&mut self, mir: &Mir, keys: &OpenKeys<'_>) {
        let is_asserted = asserts_errors(mir);
        if !is_asserted && !keys.has_untyped_writes() {
            return;
        }
        let classes: Vec<Symbol> = (mir.types.all().iter())
            .filter_map(|ty| {
                let Type::Class { name, .. } = ty else {
                    return None;
                };
                is_error(mir, *name).then_some(*name)
            })
            .collect();
        let Some(text) = mir
            .types
            .lookup(&Type::String)
            .filter(|_| !classes.is_empty())
        else {
            return;
        };
        let texts = ["name", "message", "stack"]
            .into_iter()
            .filter_map(|name| mir.symbols.lookup_rendered(name, name))
            .filter(|field| is_asserted || keys.write_untyped(*field, text));
        for field in texts {
            self.undeclared
                .extend(classes.iter().map(|class| (class.0, field.0)));
        }
    }

    /// Adds what a program may assign to a class read as an object, besides values its
    /// statics store as they are.
    fn find_in_sides(&mut self, mir: &Mir, views: &StructuralViews) {
        if views.static_sides().next().is_none() {
            return;
        }
        let written = written_properties(mir);
        let untyped = |shape: &Symbol| views.untyped_records(mir).contains(shape);
        let handed_on = classes_without_view(mir, views);
        for (class, shapes) in views.static_sides() {
            // Code that has the class without a type may assign anything.
            let open = handed_on.contains(&class) || shapes.iter().any(untyped);
            for shape in shapes {
                let properties = structural_views::static_side_properties(mir, class, *shape);
                for (field, held) in properties.into_iter().flatten() {
                    let assigned = shapes
                        .iter()
                        .any(|through| written.contains(&(*through, field.name)));
                    let key = (class.0, field.name.0);
                    match held {
                        SideHolds::ClassValue | SideHolds::Accessor => {
                            self.sides.insert(key, Side::Kept(field.ty));
                        }
                        SideHolds::Nowhere if assigned || open => {
                            self.sides.insert(key, Side::Kept(field.ty));
                            if open {
                                self.undeclared.insert((shape.0, field.name.0));
                            }
                        }
                        SideHolds::Static(own) if assigned && own != field.ty => {
                            self.sides.insert(key, Side::Refused(own));
                        }
                        SideHolds::Static(_) | SideHolds::Nowhere | SideHolds::OutOfReach => {}
                    }
                }
            }
        }
    }

    /// Whether the class value of `class` may hold a property `field`, which is no
    /// static of the class.
    pub(crate) fn side_keeps(&self, class: Symbol, field: Symbol) -> bool {
        matches!(self.sides.get(&(class.0, field.0)), Some(Side::Kept(_)))
    }

    /// Whether [`Self::side_keeps`] holds of some property.
    pub(crate) fn side_keeps_any(&self, class: Symbol) -> bool {
        self.sides
            .range((class.0, 0)..=(class.0, u32::MAX))
            .any(|(_, side)| matches!(side, Side::Kept(_)))
    }

    /// Whether some class value keeps a property.
    pub(crate) fn sides_keep(&self) -> bool {
        self.sides
            .values()
            .any(|side| matches!(side, Side::Kept(_)))
    }

    /// Whether a view may assign the static `field` of `class` a value it cannot be.
    pub(crate) fn side_refuses(&self, class: Symbol, field: Symbol) -> bool {
        matches!(self.sides.get(&(class.0, field.0)), Some(Side::Refused(_)))
    }

    /// Whether [`Self::side_refuses`] holds of some class seen as `target`.
    pub(crate) fn sides_refuse(
        &self,
        views: &StructuralViews,
        target: Symbol,
        field: Symbol,
    ) -> bool {
        views
            .static_sides()
            .any(|(class, shapes)| shapes.contains(&target) && self.side_refuses(class, field))
    }

    /// Add those `target` leaves, being seen at the type arguments `seen_at`;
    /// `named` answers those of its sources.
    fn find(
        &mut self,
        mir: &Mir,
        views: &StructuralViews,
        target: Symbol,
        written: &HashSet<(Symbol, Symbol)>,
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
        for own in structural_views::viewed_properties(mir, shape) {
            if !written.contains(&(target, own.name)) {
                continue;
            }
            let elsewhere: Vec<TypeId> = seen_at
                .iter()
                .filter_map(|args| at_arguments(mir, own.ty, &params, args))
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
                    // Its own code decides what becomes of a value it is given.
                    if field.code.is_some() {
                        return None;
                    }
                    // A generic source stores the property at each of its own
                    // type arguments.
                    let own_params = structural_views::record_type_params(mir, *source);
                    let Some(declared) = field.held else {
                        // Nothing of the source can hold what is written.
                        return Some(*source);
                    };
                    let held = named
                        .get(source)
                        .into_iter()
                        .flatten()
                        .filter_map(|args| at_arguments(mir, declared, &own_params, args));
                    (wider(declared, field.wanted)
                        || std::iter::once(declared)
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

    /// Adds the properties of generic classes that a write through a view of another
    /// instantiation (`wide.value = "free"`) may leave without a value of their type.
    fn find_in_instances(&mut self, mir: &Mir, views: &StructuralViews) {
        let known = mir.types.all().len();
        let writes = instance_writes(mir, &mut mir.types.clone());
        let classes: HashSet<Symbol> = writes.iter().map(|write| write.class).collect();
        let viewed = viewed_handles(mir, &classes);
        let erased: HashSet<Symbol> = views.erased_classes(mir).collect();
        let left: Vec<_> = writes
            .iter()
            // A type that only a call states is that of a view the call makes.
            .filter(|write| {
                if write.if_erased {
                    return erased.contains(&write.class);
                }
                viewed.contains(&write.through)
                    || usize::try_from(write.through.0).is_ok_and(|index| index >= known)
            })
            .collect();
        self.through_instances = left.iter().map(|write| write.class).collect();
        let stored = left.iter().map(|write| (write.owner.0, write.property.0));
        self.stored.extend(stored);
    }

    /// Add the named properties of every record with an index signature that a key the
    /// program computes may leave without a value of their type.
    fn find_in_open_records(&mut self, mir: &Mir, keys: &OpenKeys<'_>) {
        for record in crate::classify::open_records(mir) {
            let Some(Type::Dict(_, value)) = mir
                .index_dictionary(record)
                .and_then(|index| mir.types.get(index))
            else {
                continue;
            };
            let named = crate::classify::record_fields(mir, record);
            self.stored.extend(
                named
                    .iter()
                    .filter(|field| {
                        field.visibility.is_own_property()
                            && keys.leave_stray(field.name, field.ty, *value)
                    })
                    .map(|field| (record.0, field.name.0)),
            );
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
                        && structural_views::field_access(mir, field.ty, value)
                            == Some(FieldAccess::Converted)
                    {
                        self.stored.insert((own.0, field.name.0));
                    }
                }
            }
        });
    }

    /// Whether a declared property may hold a value its type does not have: a
    /// dictionary view of the object then carries it.
    pub(crate) const fn mistypes(&self) -> bool {
        self.mistyped
    }

    /// Whether an object seen as `target` may hold a value of any type under its
    /// property `field`.
    pub(crate) fn may_be_undeclared(&self, target: Symbol, field: Symbol) -> bool {
        self.undeclared.contains(&(target.0, field.0))
    }

    /// The types of the properties a kept value is read, written or stored at.
    pub(crate) fn kept_types(&self, mir: &Mir) -> Vec<TypeId> {
        [&self.stored, &self.seen, &self.undeclared]
            .into_iter()
            .flatten()
            .filter_map(|(record, field)| {
                crate::classify::record_field_type(mir, Symbol(*record), Symbol(*field))
            })
            .chain(self.sides.values().filter_map(|side| match side {
                Side::Kept(ty) => Some(*ty),
                Side::Refused(_) => None,
            }))
            .collect()
    }

    /// Whether [`Self::may_be_undeclared`] holds of some property.
    pub(crate) fn has_undeclared(&self) -> bool {
        !self.undeclared.is_empty()
    }

    /// Whether the program has none.
    pub(crate) fn is_empty(&self) -> bool {
        self.stored.is_empty() && self.sides.is_empty()
    }

    /// Whether the property `field` stored by the record `owner` is one.
    pub(crate) fn stores(&self, owner: Symbol, field: Symbol) -> bool {
        self.stored.contains(&(owner.0, field.0))
    }

    /// Whether the slot of the method `slot` holds another function in some object, in a
    /// program that writes one through a view of an instance.
    pub(crate) fn replaces_method(&self, slot: Symbol) -> bool {
        self.assigned_slots.contains(&slot)
    }

    /// Whether the slot of any method does ([`Self::replaces_method`]).
    pub(crate) fn replaces_methods(&self) -> bool {
        !self.assigned_slots.is_empty()
    }

    /// Whether the program writes one through a view of an instance.
    pub(crate) fn writes_through_instances(&self) -> bool {
        !self.through_instances.is_empty()
    }

    /// Whether it writes one through a view of an instance of `class`, of a class above
    /// it or of one below: types of one object.
    pub(crate) fn writes_through(&self, mir: &Mir, class: Symbol) -> bool {
        self.writes_through_instances()
            && hierarchy(mir, class)
                .iter()
                .any(|member| self.through_instances.contains(member))
    }

    /// The classes it does so with an instance of.
    pub(crate) const fn written_instances(&self) -> &HashSet<Symbol> {
        &self.through_instances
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

    /// Whether a read of `field` through the record or view `record` may find
    /// another value than one of its type.
    pub(crate) fn keeps(&self, record: Symbol, field: Symbol) -> bool {
        self.stores(record, field) || self.leaves(record, field)
    }
}

/// The classes read as a value that is no view of them.
fn classes_without_view(mir: &Mir, views: &StructuralViews) -> HashSet<Symbol> {
    let mut found = HashSet::new();
    for body in mir.bodies() {
        for statement in body.blocks.iter().flat_map(|block| &block.statements) {
            if let Statement::Assign {
                dest,
                value: Rvalue::ClassValue { class, .. },
                ..
            } = statement
                && !body.local_decl(*dest).is_some_and(|held| {
                    matches!(
                        mir.types.get(held.ty),
                        Some(Type::Class { name, .. }) if views.views_static_side(*class, *name)
                    )
                })
            {
                found.insert(*class);
            }
        }
    }
    found
}

/// The classes some object of which is both one of them and a `record`: its
/// ancestors, itself and the subclasses of any of those. One the program does not
/// declare (`Error`) has no properties of its own to share.
fn hierarchy(mir: &Mir, record: Symbol) -> Vec<Symbol> {
    if crate::classes::find_class(mir, record).is_none() {
        return Vec::new();
    }
    let above: HashSet<Symbol> = mir
        .class_mro(record)
        .into_iter()
        .filter(|class| crate::classes::find_class(mir, *class).is_some())
        .collect();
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
    let absent: Vec<String> = structural_views::stored_properties(mir, class)?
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

/// `value` as a field stores it, with its presence when it is `keyed`.
fn presented(value: String, keyed: bool) -> String {
    if keyed {
        format!("{}::Present({value})", presence_storage::PRESENCE_TYPE)
    } else {
        value
    }
}

/// The address of a record's cell, `cell` being a reference to it.
fn address(cell: &str) -> String {
    format!("::std::ptr::from_ref({cell}).cast::<()>() as usize")
}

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
    let seen = |value: &str| kept_at_text(mir, &key_text(mir, field), value, wanted, take);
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

/// The arm of a match on `smelt_stray_get` for a value that the type `wanted`
/// (`text` as Rust) does not have, in the guard that assigns the property: the
/// old value is not asked for, and `placeholder` stands for it until the new one
/// is stored. An expression that uses the old value has read it before, and threw.
pub(crate) fn replaced_arm(
    mir: &Mir,
    (wanted, text): (TypeId, &str),
    placeholder: &str,
    keyed: bool,
) -> String {
    let undefineds = admits(mir, wanted, Absence::Undefined);
    let admitted = if holds_bare_function(mir, wanted) {
        kind_text(mir, "*smelt_kept", wanted)
    } else if let Some(test) = union_test(mir, "*smelt_kept", wanted) {
        test
    } else {
        format!(
            "smelt_stray_admits::<{text}>(smelt_kept, {}, {undefineds})",
            admits(mir, wanted, Absence::Null)
        )
    };
    // Deleted: a view that answers presence says so, another has `undefined`.
    let deleted = !keyed && !undefineds;
    format!(
        "Some(smelt_stray) if smelt_stray.as_ref().map_or({deleted}, |smelt_kept| !({admitted})) => {placeholder}, "
    )
}

/// `smelt_stray`, what an object keeps for its property `smelt_key`, at the type
/// `wanted` a copy of the object holds its values at. `take` makes a `wanted` of
/// the erased `smelt_present`; a value `wanted` does not have throws.
pub(crate) fn carried_text(mir: &Mir, wanted: TypeId, take: &str) -> String {
    kept_at_text(
        mir,
        "&smelt_key.to_string_lossy()",
        "smelt_stray",
        wanted,
        take,
    )
}

/// The erased `value` an object holds under its property `field`, at the type
/// `wanted` of the slot it goes to. `take` makes a `wanted` of the erased
/// `smelt_present`; a value `wanted` does not have throws.
pub(crate) fn held_text(
    mir: &Mir,
    field: Symbol,
    value: &str,
    wanted: TypeId,
    take: &str,
) -> String {
    kept_at_text(mir, &key_text(mir, field), value, wanted, take)
}

/// The erased `value`, kept for the property `key`, at the type `wanted`, which
/// `take` makes of `smelt_present`; a value `wanted` does not have throws.
pub(crate) fn kept_at_text(
    mir: &Mir,
    key: &str,
    value: &str,
    wanted: TypeId,
    take: &str,
) -> String {
    if holds_bare_function(mir, wanted) {
        return format!(
            "smelt_stray_seen_as({key}, {value}, |smelt_value| {}, |smelt_present| {take})",
            kind_text(mir, "*smelt_value", wanted)
        );
    }
    if let Some(test) = union_test(mir, "*smelt_value", wanted) {
        return format!(
            "smelt_stray_seen_as({key}, {value}, |smelt_value| {test}, |smelt_present| {take})"
        );
    }
    format!(
        "smelt_stray_seen({key}, {value}, {}, {}, |smelt_present| {take})",
        admits(mir, wanted, Absence::Null),
        admits(mir, wanted, Absence::Undefined)
    )
}

/// A test that the erased `value` is of the kind of the type `ty`, which holds a
/// bare function and so has no conversion of its own to ask: a set, a map and a
/// promise of functions are objects.
fn kind_text(mir: &Mir, value: &str, ty: TypeId) -> String {
    match mir.types.get(ty) {
        Some(Type::Optional(inner, absence)) => format!(
            "(matches!({value}, {}) || {})",
            absent_text(*absence),
            kind_text(mir, value, *inner)
        ),
        _ => admitted_text(mir, value, ty)
            .unwrap_or_else(|| format!("matches!({value}, SmeltUnknown::Object(_))")),
    }
}

/// How a value crosses between its type and what is kept beside a cell, in an
/// item that declares the type parameters `scope`.
///
/// A type converts by its impls. A function (`Rc<dyn Fn(..)>`) has none that
/// erases it, so the emitter writes the erasure of a type that holds one; and it
/// has one that reads it back, `emitter::emit_linked_function_impls`, unless it
/// is over a type parameter. Either way back gives the function an erased one was
/// made from.
pub(crate) struct Crossing<'text> {
    /// The program.
    pub(crate) mir: &'text Mir,
    /// Its emit context.
    pub(crate) context: &'text EmitContext,
    /// The type parameters in scope.
    pub(crate) scope: &'text HashSet<Symbol>,
}

impl Crossing<'_> {
    /// Whether an erased value becomes one of type `ty` through the emitter's
    /// adapters: it holds a function with no conversion of its own, or it is a
    /// dictionary, which only they read as a view of the object it was
    /// (`smelt_typed_view`).
    fn taken_by_adapter(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Dict(..)))
            || holds_bare_function(self.mir, ty)
                && !crate::list_links::function_types(self.mir, ty)
                    .is_subset(self.context.linked_functions())
    }

    /// An emitter for text of the item.
    fn emitter(&self) -> Result<FunctionEmitter<'_>, EmitError> {
        let host = self
            .mir
            .functions
            .first()
            .ok_or_else(|| EmitError::new("a kept function needs a function to render in"))?;
        FunctionEmitter::for_generated_item(self.mir, self.context, host, self.scope.clone())
    }

    /// `value`, a value of type `ty`, erased: each optional layer's `None` is the
    /// absence it stands for. A list or a record is kept as the object it is, so
    /// what a later write does to it is seen by everyone who holds it.
    pub(crate) fn erased(&self, ty: TypeId, value: &str) -> Result<String, EmitError> {
        Ok(match self.mir.types.get(ty) {
            Some(Type::Optional(inner, absence)) => format!(
                "match {value} {{ None => {}, Some(smelt_present) => {} }}",
                absent_text(*absence),
                self.erased(*inner, "smelt_present")?
            ),
            _ if holds_bare_function(self.mir, ty) => self
                .emitter()?
                .erased_value_text(&RustExpr::path(value), ty)?
                .into_string(),
            _ => {
                if crate::runtime_demand::can_hold_a_container(self.mir, ty) {
                    self.context
                        .note_emitted_need(crate::runtime_demand::Need::SharedContainers);
                }
                format!("SmeltFromUnknown::smelt_into_shared_unknown({value})")
            }
        })
    }

    /// `value`, an erased value of the type `ty` (`text` as Rust), as that type:
    /// in each optional layer the one value that is its absence is `None`, the
    /// other one is not. A record is the object kept, or a stand-in for it
    /// ([`records`]).
    pub(crate) fn taken(
        &self,
        (ty, text): (TypeId, &str),
        value: &str,
    ) -> Result<String, EmitError> {
        if !matches!(self.mir.types.get(ty), Some(Type::Optional(..)))
            && let Some(record) = records::Held::of(self.mir, self.context, (ty, text))?
        {
            return Ok(record.taken(value));
        }
        Ok(
            match (self.mir.types.get(ty), text.strip_prefix("Option<")) {
                (Some(Type::Optional(inner, absence)), Some(payload)) => format!(
                    "match {value} {{ {} => None, smelt_present => Some({}) }}",
                    absent_text(*absence),
                    self.taken(
                        (*inner, payload.strip_suffix('>').unwrap_or(payload)),
                        "smelt_present"
                    )?
                ),
                _ if self.taken_by_adapter(ty) => self
                    .emitter()?
                    .typed_value_text(&RustExpr::path(value), ty)?
                    .into_string(),
                _ => format!("smelt_view_store({value})"),
            },
        )
    }
}

/// `.smelt_admitting(...)`, which tells a dictionary view of value type `item`
/// which of the values its object keeps are `item`'s. Empty when no property of
/// the program can hold another type's value, and for a type whose values only
/// its conversion can tell (an erased or generic one).
pub(crate) fn admitting_text(mir: &Mir, context: &EmitContext, item: TypeId) -> String {
    if !context.strays().mistypes() {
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

/// [`admitted_text`] of a union, or one that may be absent. Its conversion takes
/// every value (an array becomes the text of a `number | string`), so it cannot
/// be asked. `None` for any other type, and for a union with an arm no test
/// tells.
fn union_test(mir: &Mir, value: &str, ty: TypeId) -> Option<String> {
    matches!(
        mir.types.get(peel_optional(&mir.types, ty).0),
        Some(Type::Union(_))
    )
    .then(|| admitted_text(mir, value, ty))
    .flatten()
    .map(|test| format!("({test})"))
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
    /// How its values cross.
    pub(crate) crossing: &'text Crossing<'text>,
    /// The cell, in the two accessors.
    pub(crate) cell: &'text ViewedCell,
    /// The property's name.
    pub(crate) name: Symbol,
    /// The type the record stores it at, and as Rust.
    pub(crate) held: (TypeId, &'text str),
    /// The type the view answers it at, and as Rust.
    pub(crate) wanted: (TypeId, &'text str),
    /// The Rust field.
    pub(crate) stored: &'text str,
    /// Whether it has a `Cell` of its own (`crate::record_cell`).
    pub(crate) own_cell: Option<&'text str>,
    /// Whether the record stores its presence (`crate::presence_storage`).
    pub(crate) source_keyed: bool,
    /// Whether the record is a class, whose instances have the property from the
    /// start, `undefined` or not, until it is deleted.
    pub(crate) always_owned: bool,
    /// Whether the view answers its presence.
    pub(crate) target_keyed: bool,
}

impl StrayField<'_> {
    /// The statement before the field is lent as it is.
    pub(crate) fn before_lent(&self, write: bool) -> String {
        let (own, key) = (
            address(self.cell.place),
            key_text(self.crossing.mir, self.name),
        );
        if write {
            format!("smelt_stray_clear({own}, {key});")
        } else {
            format!(
                "smelt_stray_check({own}, {key}, {});",
                !may_be_missing(self.crossing.mir, self.held.0)
            )
        }
    }

    /// The field lent to a view of its own type by `read`, or a stand-in for the
    /// object kept in its place ([`records`]). `None` when it holds no record.
    pub(crate) fn lent_or_stand_in(&self, read: &str) -> Result<Option<String>, EmitError> {
        let Crossing { mir, context, .. } = *self.crossing;
        if records::Held::of(mir, context, self.wanted)?.is_none() {
            return Ok(None);
        }
        let (own, key) = (address(self.cell.place), key_text(mir, self.name));
        Ok(Some(format!(
            "if let Some(Some(smelt_present @ SmeltUnknown::Object(_))) = smelt_stray_get({own}, {key}) {{ return SmeltFieldRead::Owned({}); }} {} {read}",
            presented(
                self.crossing.taken(self.wanted, "smelt_present")?,
                self.target_keyed
            ),
            self.before_lent(false)
        )))
    }

    /// The property as the view answers it, or as its guard to `write` it starts
    /// ([`replaced_arm`]): what is kept for it, else `seen`.
    pub(crate) fn current(&self, seen: &str, write: bool) -> Result<String, EmitError> {
        let replaced = if write {
            replaced_arm(self.crossing.mir, self.wanted, seen, self.target_keyed)
        } else {
            String::new()
        };
        Ok(format!(
            "match smelt_stray_get({}, {}) {{ {replaced}Some(smelt_stray) => {}, None => {seen} }}",
            address(self.cell.place),
            key_text(self.crossing.mir, self.name),
            seen_text(
                self.crossing.mir,
                self.name,
                self.wanted.0,
                &self.crossing.taken(self.wanted, "smelt_present")?,
                self.target_keyed
            )
        ))
    }

    /// The assignment of `value`, a value of the stored type, to the field of `cell`.
    fn assign(&self, cell: &ViewedCell, value: &str) -> String {
        if let Some(own) = self.own_cell {
            return format!(
                "smelt_stray_clear({}, {}); {}.{own}.set({value});",
                address(cell.place),
                key_text(self.crossing.mir, self.name),
                cell.object
            );
        }
        let present = presented(value.to_owned(), self.source_keyed);
        format!(
            "smelt_stray_clear({}, {}); {}.{} = {present};",
            address(cell.place),
            key_text(self.crossing.mir, self.name),
            cell.borrows.1,
            self.stored
        )
    }

    /// The statements storing `smelt_value`, which the view was assigned:
    /// `fit` answers it as a `Result`, the stored type's value or the erased
    /// one its field cannot take as it is.
    pub(crate) fn written(&self, get_mut: &str, value: &str, fit: &str) -> String {
        let store = |kept: &str| self.cell.store_call(&store_method(get_mut), kept);
        let stored = format!(
            "let smelt_fit: Result<{}, SmeltUnknown> = {fit}; match smelt_fit {{ Ok(smelt_stored) => {{ {} }}, Err(smelt_other) => {} }}",
            self.held.1,
            self.assign(self.cell, "smelt_stored"),
            store("Some(smelt_other)")
        );
        if self.target_keyed {
            format!(
                "match smelt_value {{ {} => {}, {}::Present({value}) => {{ {stored} }} }}",
                presence_storage::ABSENT,
                store("None"),
                presence_storage::PRESENCE_TYPE
            )
        } else {
            format!("let {value} = smelt_value; {stored}")
        }
    }

    /// The [`store_method`] of the cell. `order` answers the object's own keys
    /// from `smelt_cell`, and `cell` is how the method names the cell.
    pub(crate) fn store_method(
        &self,
        get_mut: &str,
        order: &str,
        cell: &ViewedCell,
    ) -> Result<Method, EmitError> {
        let Crossing { mir, context, .. } = *self.crossing;
        let (own, key) = (address(cell.place), key_text(mir, self.name));
        let (held, held_text) = self.held;
        let kept = self.crossing.taken(self.held, ERASED)?;
        let removed = if self.source_keyed {
            format!(
                "smelt_stray_clear({own}, {key}); {}.{} = {};",
                cell.borrows.1,
                self.stored,
                presence_storage::ABSENT
            )
        } else if may_be_missing(mir, held) && self.always_owned {
            // An instance has the key though its field is empty.
            format!(
                "{} smelt_stray_remove(&smelt_cell, || {order}, {key});",
                self.assign(cell, "None")
            )
        } else if may_be_missing(mir, held) {
            self.assign(cell, "None")
        } else {
            format!("smelt_stray_remove(&smelt_cell, || {order}, {key});")
        };
        let fits = fits_text(mir, context, self.held)?;
        Ok(Method::new(
            store_signature(get_mut),
            format!(
                "match smelt_value {{ Some({ERASED}) if {fits} => {{ let smelt_stored: {held_text} = {kept}; {} }}, Some({ERASED}) => smelt_stray_put(&smelt_cell, || {order}, {key}, {ERASED}), None => {{ {removed} }} }}",
                self.assign(cell, "smelt_stored")
            ),
        ))
    }
}

/// A property a view declares optional and the record of the cell does not
/// declare: what the object has of it is kept beside the cell.
pub(crate) struct AbsentField<'text> {
    /// How its values cross.
    pub(crate) crossing: &'text Crossing<'text>,
    /// What keeps it.
    pub(crate) keeper: Keeper<'text>,
    /// The property's name.
    pub(crate) name: Symbol,
    /// The type the view answers it at, and as Rust.
    pub(crate) wanted: (TypeId, &'text str),
    /// Whether the view answers its presence.
    pub(crate) keyed: bool,
}

/// What keeps a property its object does not declare.
#[derive(Clone, Copy)]
pub(crate) enum Keeper<'text> {
    /// The table beside this cell, in the two accessors.
    Cell(&'text ViewedCell),
    /// The value of the class that the struct of this name stands for: it is an
    /// object of its own, the one that code without types has.
    Class(&'text str),
}

impl AbsentField<'_> {
    /// The property as the view answers it, or as its guard to `write` it starts
    /// ([`replaced_arm`]); `kept` when the object may hold a value for it.
    pub(crate) fn current(&self, kept: bool, write: bool) -> Result<String, EmitError> {
        let absent = if self.keyed {
            presence_storage::ABSENT
        } else {
            "None"
        };
        if !kept {
            return Ok(absent.to_owned());
        }
        let key = key_text(self.crossing.mir, self.name);
        if let Keeper::Class(side) = self.keeper
            && !self.keyed
            && !may_be_missing(self.crossing.mir, self.wanted.0)
        {
            // The class has it, unless it was deleted.
            return Ok(format!(
                "{{ let smelt_stray = smelt_side_get(&{side}::class_value(), {key}).flatten(); {} }}",
                seen_text(
                    self.crossing.mir,
                    self.name,
                    self.wanted.0,
                    &self.crossing.taken(self.wanted, "smelt_present")?,
                    false
                )
            ));
        }
        let take = self.crossing.taken(self.wanted, "smelt_present")?;
        let replaced = if write {
            replaced_arm(self.crossing.mir, self.wanted, absent, self.keyed)
        } else {
            String::new()
        };
        Ok(format!(
            "match {} {{ {replaced}Some(smelt_stray) => {}, None => {absent} }}",
            match self.keeper {
                Keeper::Cell(cell) => format!("smelt_stray_get({}, {key})", address(cell.place)),
                Keeper::Class(side) => format!("smelt_side_get(&{side}::class_value(), {key})"),
            },
            seen_text(
                self.crossing.mir,
                self.name,
                self.wanted.0,
                &take,
                self.keyed
            )
        ))
    }

    /// The statements keeping `smelt_value`, which the view was assigned.
    /// Without `leaves` the program has no such write.
    pub(crate) fn written(&self, get_mut: &str, leaves: bool) -> Result<String, EmitError> {
        if !leaves {
            return Ok(format!(
                "let _ = smelt_value; unreachable!(\"no view writes {{}}\", {})",
                key_text(self.crossing.mir, self.name)
            ));
        }
        let store = |kept: &str| match self.keeper {
            Keeper::Cell(cell) => cell.store_call(&store_method(get_mut), kept),
            Keeper::Class(side) => self.put(side, kept),
        };
        let erased = self.crossing.erased(self.wanted.0, "smelt_value")?;
        Ok(if self.keyed {
            format!(
                "match smelt_value {{ {} => {}, {}::Present(smelt_value) => {} }}",
                presence_storage::ABSENT,
                store("None"),
                presence_storage::PRESENCE_TYPE,
                store(&format!("Some({erased})"))
            )
        } else {
            format!("{};", store(&format!("Some({erased})")))
        })
    }

    /// The statement assigning `smelt_value`, no read before it, in the class value.
    pub(crate) fn assigned(&self) -> Result<String, EmitError> {
        let Keeper::Class(side) = self.keeper else {
            return Err(EmitError::new("only a class value is assigned at once"));
        };
        let erased = self.crossing.erased(self.wanted.0, "smelt_value")?;
        Ok(format!("{};", self.put(side, &format!("Some({erased})"))))
    }

    /// The [`store_method`] of the cell. `order` answers the object's own keys
    /// from `smelt_cell`.
    pub(crate) fn store_method(&self, get_mut: &str, order: &str) -> Method {
        let key = key_text(self.crossing.mir, self.name);
        if let Keeper::Class(side) = self.keeper {
            let put = self.put(side, "smelt_value");
            return Method::new(
                store_signature(get_mut),
                format!("drop(smelt_cell); {put};"),
            );
        }
        Method::new(
            store_signature(get_mut),
            format!(
                "match smelt_value {{ Some({ERASED}) => smelt_stray_put(&smelt_cell, || {order}, {key}, {ERASED}), None => smelt_stray_remove(&smelt_cell, || {order}, {key}) }}"
            ),
        )
    }

    /// The call that keeps `kept`, or deletes the property, in the value of the class
    /// that `side` stands for.
    fn put(&self, side: &str, kept: &str) -> String {
        let key = key_text(self.crossing.mir, self.name);
        format!("smelt_side_put(&{side}::class_value(), {key}, {kept})")
    }
}

/// The store of a static that refuses what the static cannot be.
pub(crate) struct RefusedStore<'text> {
    /// How its values cross.
    pub(crate) crossing: &'text Crossing<'text>,
    /// The static's name.
    pub(crate) name: Symbol,
    /// Its type, and as Rust.
    pub(crate) held: (TypeId, &'text str),
    /// The statement that stores `smelt_stored` in it.
    pub(crate) store: &'text str,
}

impl RefusedStore<'_> {
    /// The statements storing `smelt_value`; `fit` answers it as a `Result`, the
    /// static's value or the erased one it is instead.
    pub(crate) fn written(&self, fit: &str) -> Result<String, EmitError> {
        Ok(format!(
            "let smelt_fit: Result<{}, SmeltUnknown> = {fit}; let smelt_stored = match smelt_fit {{ Ok(smelt_stored) => smelt_stored, Err({ERASED}) => {} }}; {};",
            self.held.1,
            self.checked()?,
            self.store
        ))
    }

    /// The erased value `smelt_erased` as the static's, or a throw.
    fn checked(&self) -> Result<String, EmitError> {
        let Crossing { mir, context, .. } = *self.crossing;
        Ok(format!(
            "if {} {{ {} }} else {{ smelt_stray_refuse({}, Some(&{ERASED})) }}",
            fits_text(mir, context, self.held)?,
            self.crossing.taken(self.held, ERASED)?,
            key_text(mir, self.name)
        ))
    }

    /// The throw for a deletion: a variable cannot be missing.
    pub(crate) fn deleted(&self) -> String {
        format!(
            "smelt_stray_refuse({}, None)",
            key_text(self.crossing.mir, self.name)
        )
    }

    /// The [`store_method`] of the static.
    pub(crate) fn store_method(&self, get_mut: &str) -> Result<Method, EmitError> {
        Ok(Method::new(
            store_signature(get_mut),
            format!(
                "drop(smelt_cell); let smelt_stored = match smelt_value {{ Some({ERASED}) => {}, None => {} }}; {};",
                self.checked()?,
                self.deleted(),
                self.store
            ),
        ))
    }
}

/// Whether the erased value `smelt_erased` is one of the type `held` (`held_text` as
/// Rust).
fn fits_text(
    mir: &Mir,
    context: &EmitContext,
    (held, held_text): (TypeId, &str),
) -> Result<String, EmitError> {
    Ok(records::instance_test(mir, context, (held, held_text))?
        .unwrap_or_else(|| kind_fits_text(mir, ERASED, (held, held_text))))
}

/// Whether the erased value `value`, a place, is of a kind the type `held` (`held_text`
/// as Rust) has. Any object is of the kind of a record type.
pub(crate) fn kind_fits_text(mir: &Mir, value: &str, (held, held_text): (TypeId, &str)) -> String {
    crate::emitter::live_view::erased_value_is(mir, value, held)
        .or_else(|| holds_bare_function(mir, held).then(|| kind_text(mir, value, held)))
        .or_else(|| union_test(mir, value, held))
        .unwrap_or_else(
            || match (mir.types.get(held), held_text.strip_prefix("Option<")) {
                (Some(Type::Optional(_, absence)), Some(payload)) => format!(
                    "(matches!({value}, {}) || smelt_stray_fits::<{payload}(&{value}))",
                    absent_text(*absence)
                ),
                _ => format!("smelt_stray_fits::<{held_text}>(&{value})"),
            },
        )
}

/// The erased value that is `absence`.
pub(crate) const fn absent_text(absence: Absence) -> &'static str {
    match absence {
        Absence::Null | Absence::Declined => "SmeltUnknown::Null",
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
