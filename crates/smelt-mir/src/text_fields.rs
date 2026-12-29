//! Which text properties of records are followed, and which of them are one variable.
//!
//! ```ts
//! type Mode = "fast" | "slow";
//! interface Car { mode: Mode; name: string }
//! interface Fast { mode: Mode }
//! function stop(it: Fast): void { it.mode = "slow"; }
//! stop(car);
//! ```
//!
//! `stop` writes the `mode` of a `Car`, so the two properties are one variable: whatever
//! is put in either is in both. That is so for each two records one object can be seen
//! as, which their types say ([`Seen::holds`]). And it is so for the `kind` of each record
//! of a union that the program reads the `kind` of: what tells them apart is one enum.
//!
//! A property is followed when its declaration states a union of string literals and so
//! does that of every other property it is one with; the variable has the texts of all
//! of them. One that something else than a property of a record gives or takes is not:
//! that of an object with a name of no type, one a key that is computed names, and one
//! that is stored as a function.

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::literal_texts::TextUnion;
use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Span, Symbol, Type, TypeId};

use crate::int_bools::field_ty;
use crate::stray_properties::{PropertyKey, Seen, StrayProperties, receiver_types};
use crate::{Mir, MirBody, Operand, Place, Statement};

/// A property of a record: the names of both.
pub(crate) type Field = (Symbol, Symbol);

/// The text properties that are followed.
#[derive(Debug, Default)]
pub(crate) struct TextFields {
    /// For each, the property that stands for all it is one variable with.
    variables: HashMap<Field, Field>,
    /// The texts that the declarations of each variable state.
    unions: HashMap<Field, TextUnion>,
}

impl TextFields {
    /// Those of `mir`. The objects of `untyped` records may have a name of no type.
    pub(crate) fn of(mir: &Mir, untyped: &HashSet<Symbol>) -> Self {
        let declared = declared_unions(mir);
        if declared.is_empty() {
            return Self::default();
        }
        let names: HashSet<Symbol> = declared.keys().map(|(_, field)| *field).collect();
        let mut groups = Groups::default();
        for (record, field) in declared.keys() {
            if untyped.contains(record) {
                groups.refuse((*record, *field));
            }
        }
        for field in &mir.accessor_fields {
            groups.refuse(*field);
        }
        join_heritage(mir, &names, &mut groups);
        join_views(&StrayProperties::of(mir), &names, &mut groups);
        for body in mir.bodies() {
            join_accesses(mir, body, &names, &mut groups);
        }
        groups.settle(&declared)
    }

    /// The variable that the property `field` of the record `record` is.
    pub(crate) fn variable(&self, record: Symbol, field: Symbol) -> Option<Field> {
        self.variables.get(&(record, field)).copied()
    }

    /// The variables that `field` of an object of type `ty` can be, or `None` when one
    /// is not followed.
    pub(crate) fn of_object(&self, mir: &Mir, ty: TypeId, field: Symbol) -> Option<Vec<Field>> {
        let records = receiver_types(&mir.types, ty).into_iter();
        records
            .map(|held| self.variable(record_name(mir, held)?, field))
            .collect()
    }

    /// Every property, with the variable it is.
    pub(crate) fn all(&self) -> impl Iterator<Item = (Field, Field)> + '_ {
        self.variables.iter().map(|(own, variable)| (*own, *variable))
    }

    /// The followed properties of the record `record`, with the variable of each.
    pub(crate) fn of_record(&self, record: Symbol) -> impl Iterator<Item = (Symbol, Field)> + '_ {
        self.all()
            .filter(move |((owner, _), _)| *owner == record)
            .map(|((_, field), variable)| (field, variable))
    }

    /// Each variable, with the texts it is declared to be one of.
    pub(crate) fn unions(&self) -> impl Iterator<Item = (Field, &TextUnion)> {
        self.unions.iter().map(|(variable, union)| (*variable, union))
    }
}

/// The name of the record type `ty`.
pub(crate) fn record_name(mir: &Mir, ty: TypeId) -> Option<Symbol> {
    match mir.types.get(ty) {
        Some(Type::Class { name, .. }) => Some(*name),
        _ => None,
    }
}

/// The union each text property of each record is declared with, inherited ones
/// included.
fn declared_unions(mir: &Mir) -> HashMap<Field, &TextUnion> {
    let noted: HashMap<Span, &TextUnion> = mir
        .literal_texts
        .iter()
        .filter_map(|(span, noted)| Some((*span, noted.own.as_ref()?)))
        .collect();
    let is_text = |ty| {
        let held = peel_optional(&mir.types, ty).0;
        mir.types.get(held).is_some_and(Type::is_text)
    };
    let mut found = HashMap::new();
    let mut add = |record: Symbol, fields: &[crate::MirField]| {
        for field in fields {
            if let Some(union) = noted.get(&field.span)
                && is_text(field.ty)
            {
                found.entry((record, field.name)).or_insert(*union);
            }
        }
    };
    // An interface lists the properties it inherits.
    for interface in &mir.interfaces {
        add(interface.name, &interface.fields);
    }
    for class in &mir.classes {
        for ancestor in mir.class_mro(class.name) {
            if let Some(own) = mir.class_named(ancestor) {
                add(class.name, &own.fields);
            }
        }
    }
    found
}

/// Makes one variable of a property and the one it is inherited from.
fn join_heritage(mir: &Mir, names: &HashSet<Symbol>, groups: &mut Groups) {
    let bases = mir.classes.iter().flat_map(|class| {
        let ancestors = mir.class_mro(class.name).into_iter();
        ancestors.map(|ancestor| (class.name, ancestor))
    });
    let parents = mir.interfaces.iter().flat_map(|interface| {
        let parents = interface.extends.iter();
        parents.map(|parent| (interface.name, parent.parent))
    });
    for (own, parent) in bases.chain(parents) {
        let fields = mir.class_named(parent).map(|class| &class.fields);
        let fields = fields.or_else(|| mir.interface_named(parent).map(|found| &found.fields));
        for field in fields.into_iter().flatten() {
            if names.contains(&field.name) {
                groups.join((own, field.name), (parent, field.name));
            }
        }
    }
}

/// Makes one variable of the properties `names` of each two records that one object can
/// be seen as.
fn join_views(strays: &StrayProperties, names: &HashSet<Symbol>, groups: &mut Groups) {
    let mut views = HashMap::<Symbol, Vec<&Seen>>::new();
    let mut dictionaries = Vec::new();
    let mut records = Vec::new();
    for seen in strays.views() {
        let Seen::Record(record, properties) = seen else {
            dictionaries.push(seen);
            continue;
        };
        records.push((*record, properties));
        for property in properties {
            if names.contains(&property.symbol) {
                views.entry(property.symbol).or_default().push(seen);
            }
        }
    }
    for (record, stored) in records {
        let is_seen_as = |view: &Seen| strays.shows(view, record, stored);
        let in_dictionary = std::cell::LazyCell::new(|| {
            let mut all = dictionaries.iter();
            all.any(|view| is_seen_as(view))
        });
        for name in names {
            let own = (record, *name);
            let has_it = stored.iter().any(|property| property.symbol == *name);
            // What another view adds is kept beside the object, with no type.
            if strays.stores(record, *name) || (has_it && *in_dictionary) {
                groups.refuse(own);
            }
            // It is not there, and no view adds it or finds a getter or a method.
            if !has_it && !strays.answers(record, *name) && !strays.stores(record, *name) {
                continue;
            }
            for view in views.get(name).into_iter().flatten() {
                if let Seen::Record(other, _) = view
                    && *other != record
                    && is_seen_as(view)
                {
                    if has_it {
                        groups.join(own, (*other, *name));
                    } else {
                        groups.refuse((*other, *name));
                    }
                }
            }
        }
    }
}

/// Makes one variable of the properties that one read or write in `body` can reach: that
/// of each record of a union. Refuses those it reaches in another way than by their name.
fn join_accesses(
    mir: &Mir,
    body: MirBody<'_>,
    names: &HashSet<Symbol>,
    groups: &mut Groups,
) {
    let mut see = |place: &Place| {
        let Some((object, key)) = PropertyKey::of_place(mir, body, place) else {
            return;
        };
        let objects = receiver_types(&mir.types, object);
        let records = objects.iter().filter_map(|ty| record_name(mir, *ty));
        let PropertyKey::Field(field) = key else {
            for record in records {
                for name in names {
                    groups.refuse((record, *name));
                }
            }
            return;
        };
        if objects.len() < 2 || !names.contains(&field) {
            return;
        }
        let types = objects.iter().map(|ty| field_ty(mir, *ty, field));
        let is_one_type = types.collect::<HashSet<_>>().len() == 1;
        let mut fields = records.map(|record| (record, field));
        let first = fields.next();
        for own in fields {
            groups.join(own, first.unwrap_or(own));
        }
        if let Some(own) = first
            && !is_one_type
        {
            groups.refuse(own);
        }
    };
    let mut read = |operand: &Operand| {
        if let Operand::Copy(place) | Operand::Move(place) = operand {
            see(place);
        }
    };
    for block in body.blocks {
        for statement in &block.statements {
            if let Some(value) = statement.value() {
                value.reads(&mut read);
            }
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(&mut read);
        }
    }
    for statement in body.blocks.iter().flat_map(|block| &block.statements) {
        if let Statement::AssignPlace { place, .. } = statement {
            see(place);
        }
    }
}

/// Properties put together to variables.
#[derive(Debug, Default)]
struct Groups {
    /// For each property that is one with others, one of those; the last of the chain
    /// stands for all.
    next: HashMap<Field, Field>,
    /// Those that are not followed.
    refused: HashSet<Field>,
}

impl Groups {
    /// The property that stands for `field`.
    fn root(&self, mut field: Field) -> Field {
        while let Some(next) = self.next.get(&field) {
            field = *next;
        }
        field
    }

    /// Makes one variable of `one` and `other`.
    fn join(&mut self, one: Field, other: Field) {
        let (from, to) = (self.root(one), self.root(other));
        if from != to {
            self.next.insert(from, to);
        }
    }

    /// Follows `field` no more, nor what it is one variable with.
    fn refuse(&mut self, field: Field) {
        self.refused.insert(field);
    }

    /// The variables, for the properties that are `declared` with a union.
    fn settle(self, declared: &HashMap<Field, &TextUnion>) -> TextFields {
        let joined = self.next.keys().filter(|field| !declared.contains_key(field));
        let undeclared = joined.map(|field| self.root(*field));
        let refused: HashSet<Field> = self
            .refused
            .iter()
            .map(|field| self.root(*field))
            .chain(undeclared)
            .collect();
        let mut variables = HashMap::new();
        let mut texts = HashMap::<Field, BTreeSet<&String>>::new();
        for (field, union) in declared {
            let root = self.root(*field);
            if !refused.contains(&root) && declared.contains_key(&root) {
                variables.insert(*field, root);
                texts.entry(root).or_default().extend(union.texts());
            }
        }
        let unions = texts
            .into_iter()
            .filter_map(|(root, texts)| {
                let texts = texts.into_iter().cloned().collect();
                Some((root, TextUnion::new(None, texts)?))
            })
            .collect();
        TextFields { variables, unions }
    }
}
