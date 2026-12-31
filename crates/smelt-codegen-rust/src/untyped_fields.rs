//! The properties of records that code without types can write.
//!
//! ```text
//! class Field { say: Say = (text) => text; }
//! const one = new Field();
//! Object.assign(one, { say: other });                 // `other` is `one.say` now
//! function put(o: any, k: string, v: unknown) { o[k] = v; }
//! put(one, ["sa", "y"].join(""), other);              // and so it is here
//! ```
//!
//! No statement names `say` in such a write, so whoever collects the stores of a
//! field from the statements that name it (`emitter::slot_function_names`) has
//! to ask here first.
//!
//! # The rule
//!
//! A write without a type changes an object that a value without a type reaches.
//! [`crate::untyped_records`] says which record types have such objects. An
//! object has more types than one: the class it is made at, the classes above,
//! and each record type it is seen as. So the record types an object can go
//! between are one group: a class and its base, and the two sides of every
//! conversion of a record ([`crate::classify::for_each_value_flow_into_parts`],
//! an assertion), with those of the properties they share. When one of a group
//! is untyped, or some operation changes an object of it in place without naming
//! a property (`Object.assign(one, ..)`, `one[key] = ..`), every property that any
//! of the group declares can be written that way.
//!
//! The static fields of a class are properties of the class itself. They can be
//! written that way when the program has the class as a value.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the emitter asks for the fields when it follows a function value"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    BodyOwner, GlobalProjection, HirOrigin, LocalId, Mir, MirBody, Place, Rvalue, Statement,
};

use crate::classify::record_fields;

/// What code without types can write.
#[derive(Debug, Default)]
pub(crate) struct UntypedFields {
    /// The properties, by symbol, methods included.
    members: HashSet<Symbol>,
    /// The static fields, by index into `Mir::globals`.
    globals: HashSet<u32>,
}

impl UntypedFields {
    /// Those of `mir`, where `open` are the records some object of which code without
    /// types may have ([`crate::untyped_records`]).
    pub(crate) fn of(mir: &Mir, open: HashSet<Symbol>) -> Self {
        Self::unless_unread(mir, open, |_, _| false)
    }

    /// [`Self::of`], where no code sees the class values that `is_unread` names, by
    /// the body and the local it puts them in.
    pub(crate) fn unless_unread(
        mir: &Mir,
        mut open: HashSet<Symbol>,
        is_unread: impl Fn(BodyOwner, LocalId) -> bool,
    ) -> Self {
        let mut groups = Groups::default();
        for class in &mir.classes {
            if let Some(base) = class.base {
                groups.join(mir, class.name, base);
            }
        }
        crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
            groups.convert(mir, source, slot);
        });
        let named: Vec<Symbol> = mir
            .classes
            .iter()
            .map(|class| class.name)
            .chain(mir.interfaces.iter().map(|interface| interface.name))
            .collect();
        let mut fields = Self::default();
        for body in mir.bodies() {
            let statements = body.blocks.iter().flat_map(|block| &block.statements);
            let unread: HashSet<*const Rvalue> = statements
                .filter(|statement| {
                    let made = statement.defs();
                    made.is_some_and(|local| is_unread(body.owner, local))
                })
                .filter_map(|statement| statement.value().map(std::ptr::from_ref))
                .collect();
            let values = body.blocks.iter().flat_map(smelt_mir::BasicBlock::values);
            for value in values {
                if let Rvalue::ClassValue { class, .. } = value
                    && !unread.contains(&std::ptr::from_ref(value))
                {
                    fields.open_class(mir, *class);
                }
                if let Rvalue::UnknownCast {
                    value: cast,
                    target,
                } = value
                    && let Some(source) =
                        crate::record_identity::operand_type(mir, body.locals, cast)
                {
                    groups.convert(mir, source, *target);
                }
            }
            for changed in changed_objects(mir, body) {
                match changed {
                    Some(ty) => open.extend(records_in(mir, ty)),
                    None => open.extend(&named),
                }
            }
        }
        let reached: HashSet<Symbol> = open.iter().map(|record| groups.root(*record)).collect();
        fields.members = named
            .into_iter()
            .filter(|record| reached.contains(&groups.root(*record)))
            .flat_map(|record| member_names(mir, record))
            .collect();
        fields
    }

    /// Adds the static fields of `class`, which the program has as a value.
    pub(crate) fn open_class(&mut self, mir: &Mir, class: Symbol) {
        self.globals.extend(static_globals(mir, class));
    }

    /// Whether code without types can write the property `member` of some object.
    pub(crate) fn has_member(&self, member: Symbol) -> bool {
        self.members.contains(&member)
    }

    /// Whether code without types can write the global `global`, a static field.
    pub(crate) fn has_global(&self, global: u32) -> bool {
        self.globals.contains(&global)
    }
}

/// The globals that hold the static fields of `class`.
fn static_globals(mir: &Mir, class: Symbol) -> impl Iterator<Item = u32> {
    mir.class_named(class)
        .into_iter()
        .flat_map(|found| &found.static_fields)
        .filter_map(|field| field.global)
}

/// The names an object of the record type `record` answers: its properties, and
/// its methods, which a write of that name hides.
fn member_names(mir: &Mir, record: Symbol) -> Vec<Symbol> {
    let methods = mir
        .class_named(record)
        .into_iter()
        .flat_map(|class| &class.methods)
        .filter_map(|id| match mir.function(*id)?.origin {
            HirOrigin::ClassMethod { method, .. } => Some(method),
            HirOrigin::ClassConstructor { .. }
            | HirOrigin::ClassStaticMethod { .. }
            | HirOrigin::Body(_) => None,
        });
    let fields = record_fields(mir, record)
        .into_iter()
        .map(|field| field.name);
    methods.chain(fields).collect()
}

/// The type of each object that `body` changes in place without naming the
/// property as a field, `None` where nothing says it.
fn changed_objects(mir: &Mir, body: MirBody<'_>) -> Vec<Option<TypeId>> {
    let of_local = |local| body.local_decl(local).map(|decl| decl.ty);
    let mut changed = Vec::new();
    for block in body.blocks {
        for value in block.values() {
            if let Some(receiver) = value.mutated_receiver() {
                changed.push(crate::record_identity::operand_type(
                    mir,
                    body.locals,
                    receiver,
                ));
            }
        }
        for statement in &block.statements {
            match statement {
                Statement::AssignPlace {
                    place: Place::Index { base, .. },
                    ..
                }
                | Statement::DictEntryUpdate { base, .. } => changed.push(of_local(*base)),
                Statement::AssignPlace {
                    place:
                        Place::Global {
                            base,
                            projection: GlobalProjection::Index { .. },
                        },
                    ..
                } => {
                    let global = usize::try_from(*base).ok();
                    let found = global.and_then(|index| mir.globals.get(index));
                    changed.push(found.map(|held| held.ty));
                }
                // The others name the field, or change no object.
                Statement::AssignPlace { .. }
                | Statement::Assign { .. }
                | Statement::StorageLive(_) => {}
            }
        }
    }
    changed
}

/// Every record a value of type `ty` can be: itself, or an arm of it.
fn records_in(mir: &Mir, ty: TypeId) -> impl Iterator<Item = Symbol> {
    smelt_mir::stray_properties::receiver_types(&mir.types, ty)
        .into_iter()
        .filter_map(|held| match mir.types.get(held) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        })
}

/// Record types in groups.
#[derive(Default)]
struct Groups {
    /// The next record of the way to the one that stands for the group.
    above: HashMap<Symbol, Symbol>,
    /// The conversions read so far.
    seen: HashSet<(TypeId, TypeId)>,
}

impl Groups {
    /// The record that stands for the group of `record`.
    fn root(&self, record: Symbol) -> Symbol {
        let mut found = record;
        while let Some(above) = self.above.get(&found) {
            found = *above;
        }
        found
    }

    /// Makes one group of those of `one` and `other`, and of the properties the
    /// two have in common.
    fn join(&mut self, mir: &Mir, one: Symbol, other: Symbol) {
        let (left, right) = (self.root(one), self.root(other));
        if left != right {
            self.above.insert(left, right);
        }
        if one == other {
            return;
        }
        let there = record_fields(mir, other);
        for field in record_fields(mir, one) {
            if let Some(same) = there.iter().find(|found| found.name == field.name) {
                self.convert(mir, field.ty, same.ty);
            }
        }
    }

    /// Joins the records that a value of type `source` and one of type `slot`
    /// hold, where the first is used as the second.
    fn convert(&mut self, mir: &Mir, source: TypeId, slot: TypeId) {
        if source == slot || !self.seen.insert((source, slot)) {
            return;
        }
        let mut held = records_held(mir, source);
        held.extend(records_held(mir, slot));
        if let Some((first, others)) = held.split_first() {
            for other in others {
                self.join(mir, *first, *other);
            }
        }
    }
}

/// The records named in the type `ty`.
fn records_held(mir: &Mir, ty: TypeId) -> Vec<Symbol> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut pending = vec![ty];
    while let Some(next) = pending.pop() {
        let Some(kind) = mir.types.get(next).filter(|_| seen.insert(next)) else {
            continue;
        };
        if let Type::Class { name, .. } = kind {
            found.push(*name);
        }
        pending.extend(kind.children());
    }
    found
}
