//! Which records the default value of a record is made of, and the fields that
//! have to be options for every default to end.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};

use crate::flow_graph::FlowGraph;
use crate::{Mir, MirField};

/// The records each field's default value makes, for every class and interface.
#[derive(Debug)]
pub(super) struct RecordDefaults {
    /// The classes, then the interfaces, in declaration order.
    records: Vec<Record>,
    /// The type parameters whose default a record's default makes, by position.
    needed_params: HashSet<(Symbol, usize)>,
}

/// A field, and the positions of the records its default value makes.
type RecordField = (Symbol, Vec<usize>);

/// One record: a node of the graph.
#[derive(Debug)]
struct Record {
    /// Its name.
    name: Symbol,
    /// Its own fields that make records, each with those records' positions.
    fields: Vec<RecordField>,
}

/// How far the walk of a record has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Walk {
    /// Not reached.
    New,
    /// Its default is being made.
    Open,
    /// Every default it makes ends.
    Done,
}

impl RecordDefaults {
    /// The graph of `mir`.
    pub(super) fn of(mir: &Mir) -> Self {
        let mut graph = Self {
            records: Vec::new(),
            needed_params: HashSet::new(),
        };
        while graph.add_needed_params(mir) {}
        let place: HashMap<Symbol, usize> = records(mir)
            .enumerate()
            .map(|(at, (name, _))| (name, at))
            .collect();
        graph.records = records(mir)
            .map(|(name, fields)| Record {
                name,
                fields: fields
                    .iter()
                    .map(|field| {
                        let made = graph.made_by(mir, field.ty);
                        let at = made.iter().filter_map(|record| place.get(record).copied());
                        (field.name, at.collect::<Vec<_>>())
                    })
                    .filter(|(_, made)| !made.is_empty())
                    .collect(),
            })
            .collect();
        graph
    }

    /// The records the default value of `ty` makes directly. A class makes the
    /// fields of its bases too, so they come with it.
    pub(super) fn made_by(&self, mir: &Mir, ty: TypeId) -> Vec<Symbol> {
        let mut made = Vec::new();
        self.walk_default(mir, ty, &mut |part| {
            if let Part::Record(name) = part {
                made.push(name);
            }
        });
        made
    }

    /// Reports the records and type parameters the default value of `ty` makes:
    /// a list, a map, a function or an optional makes none of them.
    fn walk_default(&self, mir: &Mir, ty: TypeId, visit: &mut dyn FnMut(Part)) {
        match mir.types.get(ty) {
            Some(Type::Class { name, args })
                if mir.has_class(*name) || mir.has_interface(*name) =>
            {
                for record in mir.class_mro(*name) {
                    visit(Part::Record(record));
                }
                for (at, arg) in args.iter().enumerate() {
                    if self.needed_params.contains(&(*name, at)) {
                        self.walk_default(mir, *arg, visit);
                    }
                }
            }
            Some(Type::Tuple(items)) => {
                for item in items {
                    self.walk_default(mir, *item, visit);
                }
            }
            Some(Type::Union(_)) => {
                if let Some(arm) = mir.types.default_arm(ty) {
                    self.walk_default(mir, arm, visit);
                }
            }
            Some(Type::Future(item) | Type::Mapped(item)) => self.walk_default(mir, *item, visit),
            Some(Type::TypeParam { name }) => visit(Part::Param(*name)),
            _ => {}
        }
    }

    /// Adds the type parameters found needed given those known so far; whether
    /// there was a new one.
    fn add_needed_params(&mut self, mir: &Mir) -> bool {
        let mut found = Vec::new();
        for (name, fields) in records(mir) {
            let class = mir.class_named(name);
            let params = class.map(|declared| &declared.type_params).or_else(|| {
                mir.interface_named(name)
                    .map(|declared| &declared.type_params)
            });
            let mut need = |part| {
                if let Part::Param(param) = part {
                    let mut declared = params.into_iter().flatten();
                    found.extend(
                        declared
                            .position(|own| own.name == param)
                            .map(|at| (name, at)),
                    );
                }
            };
            for field in fields {
                self.walk_default(mir, field.ty, &mut need);
            }
            if let Some(declared) = class
                && let Some(base) = declared.base
            {
                for (at, arg) in declared.base_args.iter().enumerate() {
                    if self.needed_params.contains(&(base, at)) {
                        self.walk_default(mir, *arg, &mut need);
                    }
                }
            }
        }
        let before = self.needed_params.len();
        self.needed_params.extend(found);
        self.needed_params.len() > before
    }

    /// The `(record, field)` pairs to store as options, given the fields each
    /// constructor settles.
    pub(super) fn fields_to_unset(
        &self,
        mir: &Mir,
        settled: &HashMap<Symbol, HashSet<Symbol>>,
    ) -> HashSet<(Symbol, Symbol)> {
        let mut chosen = self.unsettled_on_cycles(mir, settled);
        let mut walks = vec![Walk::New; self.records.len()];
        for start in 0..self.records.len() {
            self.close_cycles(start, &mut walks, &mut chosen);
        }
        spread_to_views(mir, &mut chosen);
        chosen
    }

    /// The class fields on a cycle that a constructor does not settle.
    fn unsettled_on_cycles(
        &self,
        mir: &Mir,
        settled: &HashMap<Symbol, HashSet<Symbol>>,
    ) -> HashSet<(Symbol, Symbol)> {
        let successors = self
            .records
            .iter()
            .map(|record| record.fields.iter().flat_map(|(_, made)| made).copied());
        let graph = FlowGraph::new(0, successors.map(Iterator::collect).collect());
        let cyclic = graph.on_cycle();
        let mut unsettled = HashSet::new();
        for (at, record) in self.records.iter().enumerate() {
            if !cyclic.get(at).copied().unwrap_or(false) || !mir.has_class(record.name) {
                continue;
            }
            for (field, made) in &record.fields {
                let known = settled
                    .get(&record.name)
                    .is_some_and(|fields| fields.contains(field));
                if !known && graph.post_order(made.iter().copied()).contains(&at) {
                    unsettled.insert((record.name, *field));
                }
            }
        }
        unsettled
    }

    /// Walks the defaults the record at `at` makes, and chooses each field that
    /// leads to a record whose default is being made.
    fn close_cycles(&self, at: usize, walks: &mut [Walk], chosen: &mut HashSet<(Symbol, Symbol)>) {
        let (Some(walk), Some(record)) = (walks.get_mut(at), self.records.get(at)) else {
            return;
        };
        if *walk != Walk::New {
            return;
        }
        *walk = Walk::Open;
        for (field, made) in &record.fields {
            if chosen.contains(&(record.name, *field)) {
                continue;
            }
            for next in made {
                if walks.get(*next) == Some(&Walk::Open) {
                    chosen.insert((record.name, *field));
                    break;
                }
                self.close_cycles(*next, walks, chosen);
            }
        }
        if let Some(done) = walks.get_mut(at) {
            *done = Walk::Done;
        }
    }
}

/// One thing a default value is made of.
#[derive(Debug, Clone, Copy)]
enum Part {
    /// The default of a class or interface.
    Record(Symbol),
    /// The default of a type parameter in scope.
    Param(Symbol),
}

/// Every class, then every interface, with its own fields.
fn records(mir: &Mir) -> impl Iterator<Item = (Symbol, &[MirField])> {
    let classes = mir
        .classes
        .iter()
        .map(|class| (class.name, class.fields.as_slice()));
    let interfaces = mir
        .interfaces
        .iter()
        .map(|interface| (interface.name, interface.fields.as_slice()));
    classes.chain(interfaces)
}

/// The fields a value of record `name` has, its bases' included.
fn all_fields(mir: &Mir, name: Symbol) -> Vec<&MirField> {
    let classes = mir.class_mro(name).into_iter();
    let own = classes.filter_map(|class| mir.class_named(class));
    let interface = mir.interface_named(name).into_iter();
    own.flat_map(|class| &class.fields)
        .chain(interface.flat_map(|found| &found.fields))
        .collect()
}

/// A record, its own fields, and the names of all it has.
type RecordShape<'a> = (Symbol, &'a [MirField], HashSet<Symbol>);

/// Adds the fields that show the same property as a chosen one, declared at the
/// same type, so that a view of an object finds the storage the object has:
///
/// - the property redeclared up or down the class hierarchy;
/// - the property of a record that declares nothing the chosen record lacks,
///   which an object of the chosen record can be used as;
/// - the property of another arm of a union.
fn spread_to_views(mir: &Mir, chosen: &mut HashSet<(Symbol, Symbol)>) {
    let mut open: Vec<(Symbol, Symbol)> = chosen.iter().copied().collect();
    if open.is_empty() {
        return;
    }
    let shapes: Vec<RecordShape<'_>> = records(mir)
        .map(|(name, own)| {
            let names = all_fields(mir, name).into_iter().map(|field| field.name);
            (name, own, names.collect())
        })
        .collect();
    let unions: Vec<Vec<Symbol>> = mir
        .types
        .all()
        .iter()
        .filter_map(|ty| arms(mir, ty))
        .collect();
    while let Some((record, name)) = open.pop() {
        let Some((_, own, has)) = shapes.iter().find(|(shape, ..)| *shape == record) else {
            continue;
        };
        let Some(held) = own.iter().find(|field| field.name == name) else {
            continue;
        };
        for (other, fields, wants) in &shapes {
            if *other == record || !fields.iter().any(|f| f.name == name && f.ty == held.ty) {
                continue;
            }
            let related = mir.class_derives_from(record, *other)
                || mir.class_derives_from(*other, record)
                || (mir.has_interface(*other) && wants.is_subset(has))
                || unions
                    .iter()
                    .any(|found| found.contains(&record) && found.contains(other));
            if related && chosen.insert((*other, name)) {
                open.push((*other, name));
            }
        }
    }
}

/// The records that are arms of the union `ty`; `None` for any other type.
fn arms(mir: &Mir, ty: &Type) -> Option<Vec<Symbol>> {
    let Type::Union(items) = ty else {
        return None;
    };
    let named = items.iter().filter_map(|item| match mir.types.get(*item) {
        Some(Type::Class { name, .. }) => Some(*name),
        _ => None,
    });
    Some(named.flat_map(|name| mir.class_mro(name)).collect())
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a malformed shared case fails the test")]
mod tests {
    //! The shared cases of `proofs/src/Default.antt`, run on the Rust.

    use std::collections::HashSet;

    use smelt_hir::Symbol;

    use super::{Record, RecordDefaults, Walk};

    /// A field: its record, and the records its default value makes.
    type Field = (String, Vec<String>);

    /// The member `name` of `value`, read as a `T`.
    fn member<T: serde::de::DeserializeOwned>(value: &serde_json::Value, name: &str) -> T {
        let found = value.get(name).expect("the member is there").clone();
        serde_json::from_value(found).expect("the member has its shape")
    }

    /// The position of `name` in `names`.
    fn place(names: &[String], name: &str) -> usize {
        let found = names.iter().position(|known| known == name);
        found.expect("a record of the case")
    }

    /// The name of the field or record at `index`.
    fn symbol(index: usize) -> Symbol {
        Symbol(u32::try_from(index).expect("a small case"))
    }

    /// The numbers of the `fields` the walk stores as options.
    fn options(names: &[String], fields: &[Field]) -> HashSet<usize> {
        let mut records: Vec<Record> = (0..names.len())
            .map(|at| Record {
                name: symbol(at),
                fields: Vec::new(),
            })
            .collect();
        for (number, (source, made)) in fields.iter().enumerate() {
            let makes = made.iter().map(|name| place(names, name)).collect();
            let record = records.get_mut(place(names, source));
            let owner = record.expect("a record of the case");
            owner.fields.push((symbol(number), makes));
        }
        let mut walks = vec![Walk::New; records.len()];
        let graph = RecordDefaults {
            records,
            needed_params: HashSet::new(),
        };
        let mut chosen = HashSet::new();
        for start in 0..names.len() {
            graph.close_cycles(start, &mut walks, &mut chosen);
        }
        let numbers = chosen.into_iter().map(|(_, field)| field.0);
        numbers
            .map(|number| usize::try_from(number).expect("a small case"))
            .collect()
    }

    #[test]
    fn the_shared_cases_hold() {
        let text = include_str!("../../../../../../proofs/cases/defaults.json");
        let file: serde_json::Value = serde_json::from_str(text).expect("the cases are JSON");
        let cases: Vec<serde_json::Value> = member(&file, "cases");
        assert_ne!(cases, Vec::<serde_json::Value>::new());
        for case in &cases {
            let name: String = member(case, "name");
            let finished: Vec<String> = member(case, "finished");
            let fields: Vec<Field> = member(case, "fields");
            // The walk starts at the class of the first field.
            let mut names: Vec<String> = Vec::new();
            for record in fields.iter().map(|(source, _)| source).chain(&finished) {
                if !names.contains(record) {
                    names.push(record.clone());
                }
            }
            let chosen = options(&names, &fields);
            let asked: Field = member(case, "field");
            let stated: String = member(case, "answer");
            for (number, field) in fields.iter().enumerate() {
                let (source, made) = field;
                let own = place(&finished, source);
                let ends = made.iter().all(|record| place(&finished, record) < own);
                assert_eq!(chosen.contains(&number), !ends, "case {name}: {field:?}");
                if *field == asked {
                    let answer = if ends { "plain" } else { "option" };
                    assert_eq!(answer, stated, "case {name}");
                }
            }
        }
    }
}
