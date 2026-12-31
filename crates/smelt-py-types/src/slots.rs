//! What reaches each place of a program that is annotated as an abstract
//! collection.
//!
//! `items: Iterable[int]` says how a value is used, not what it is: the checker
//! gives `self.items` that type back wherever it is read. What the values are is
//! known where they are made, and from there they go through parameters,
//! attributes, results and names. This module follows them:
//!
//! ```python
//! class Holder:
//!     def __init__(self, items: Iterable[int]) -> None:
//!         self.items: Iterable[int] = items
//!
//! Holder([1]); Holder({2})
//! ```
//!
//! The parameter gets a `list[int]` and a `set[int]`, the attribute gets the
//! parameter, so both hold one of the two. A place is a node of a graph and what
//! it is given an edge; the types that reach a node are those of every node it
//! can be reached from. A place that a value of no known type reaches (what an
//! untyped call gives) has no answer.
//!
//! The items of a container are a place of their own: in
//! `groups: dict[str, Iterable[int]]` the values are what displays, stores and
//! methods put there. Whoever has the container can put one in, so its items are
//! one place with those of every place it goes to and comes from.

mod collector;
mod reader;
mod spelling;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ruff_db::files::File;
use ruff_db::parsed::parsed_module;
use ruff_db::source::source_text;
use ruff_python_ast::visitor::Visitor;
use ty_python_semantic::{ProgramEnvironment, SemanticModel};

use self::collector::{FlowCollector, Step};
pub use self::reader::Reader;
pub use self::spelling::end_of_part;
use self::spelling::{Collection, container_arguments, holds_abstract, item_types, union_members};
use crate::db::SmeltTyDb;

/// Where something stands in the program: its file and the offset in it.
type Position = (usize, u32);

/// A place: where its variable, attribute, parameter or function is defined, and, for
/// the items of the container it holds, which type argument of that they are (`[1]`
/// for the values of a dictionary, `[1, 0]` for the items of those).
type Node = (Position, Vec<u8>);

/// The place of the items of the container at `node`: those of its type argument `step`.
fn item_of(node: &Node, step: u8) -> Node {
    let mut steps = node.1.clone();
    steps.push(step);
    (node.0, steps)
}

/// The types that reach a place, each with where the program writes it.
type Reached = BTreeSet<(Position, String)>;

/// How deep in a container the items of a place are followed. What goes deeper is a type
/// with itself in it (`xs.append(xs)`), which no annotation spells.
const DEEPEST: usize = 8;

/// The types that reach each place annotated as an abstract collection, by the
/// offset of that annotation, in the order the program writes them.
pub type SlotTypes = HashMap<u32, Vec<String>>;

/// What a place is given.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    /// A value of this type.
    Type(String),
    /// What the place defined at this position holds, and the arguments of the
    /// abstract collection that it is read as (`int` of an `Iterable[int]`).
    Place(Node, String),
    /// A value nothing says the type of.
    Unknown,
}

/// The annotation of a place.
#[derive(Debug)]
struct Slot {
    /// Where the abstract collection stands in it.
    annotation: Position,
    /// That collection.
    collection: Collection,
    /// The other types it admits, as they are written.
    beside: Vec<String>,
}

/// A parameter, a variable, an attribute, or the result of a function.
#[derive(Debug, Default)]
struct Place {
    /// Its annotation, when that is an abstract collection.
    slot: Option<Slot>,
    /// What it is given, each with where that is written.
    given: BTreeSet<(Position, Source)>,
    /// The places of the methods this one overrides or implements.
    same: Vec<Node>,
    /// Whether the function is copied for the types it is called with, so that
    /// this parameter has the type of each call.
    is_copied: bool,
    /// Whether it is annotated, as any type.
    is_annotated: bool,
    /// Where what it is given is a new container, whose items are given to its own.
    made: BTreeSet<Position>,
}

/// A method of a class.
#[derive(Debug, Clone)]
struct Method {
    /// Where its result is a place.
    result: Position,
    /// Its parameters by name.
    parameters: Vec<(String, Position)>,
}

/// A class of the program.
#[derive(Debug, Default)]
struct Class {
    /// Its bases.
    bases: Vec<Position>,
    /// Whether it is a `Protocol`, which classes implement without naming it.
    is_protocol: bool,
    /// Its methods by name.
    methods: BTreeMap<String, Method>,
    /// The attributes that its body annotates, by name.
    attributes: BTreeMap<String, Position>,
}

/// The graph of a program.
#[derive(Debug, Default)]
pub struct Flow {
    /// Its places by where they are defined.
    places: BTreeMap<Node, Place>,
    /// The places that are given what each one holds.
    given_to: BTreeMap<Node, Vec<Node>>,
    /// Whether items of a container are annotated as an abstract collection.
    has_items: bool,
    /// Its functions by where their name is: the parameters.
    functions: BTreeMap<Position, Vec<Position>>,
    /// Its classes by where their name is.
    classes: BTreeMap<Position, Class>,
    /// The functions and classes used as values, which anything may call.
    escaped: BTreeSet<Position>,
    /// The attributes and methods used on a value of no type.
    untyped_names: BTreeSet<String>,
    /// Whether a name that is no constant is stored by `setattr`.
    stores_any_name: bool,
    /// The names of its type parameters.
    type_params: BTreeSet<String>,
}

/// What reaches the abstract collections of the program made of `files`.
pub fn flow_of(db: &SmeltTyDb, files: &[File]) -> Flow {
    let environment = ProgramEnvironment::from_program(db.program());
    let mut flow = Flow::default();
    // Every annotation first: what a definition of a variable is given goes to the
    // one that is annotated.
    for step in [Step::Declarations, Step::Values] {
        for (index, &file) in files.iter().enumerate() {
            let program_file = db.program().program_file(db, file);
            let model = SemanticModel::new(db, program_file);
            let parsed = parsed_module(db, program_file.python_file(db)).load(db);
            let text = source_text(db, file);
            let mut collector = FlowCollector {
                reader: Reader {
                    db,
                    environment: &environment,
                    model: &model,
                    files,
                    file: index,
                },
                text: text.as_str(),
                class: None,
                step,
                flow: &mut flow,
            };
            collector.visit_body(&parsed.syntax().body);
        }
        if flow.places.values().all(|place| place.slot.is_none()) {
            return Flow::default();
        }
    }
    flow.link_methods();
    flow.mark_unknown();
    flow.record_receivers();
    flow
}

impl Flow {
    /// The place defined at `position`.
    fn place(&mut self, position: Position) -> &mut Place {
        self.node((position, Vec::new()))
    }

    /// The place `node`.
    fn node(&mut self, node: Node) -> &mut Place {
        self.places.entry(node).or_default()
    }

    /// Record which places each one is given to.
    fn record_receivers(&mut self) {
        if !self.has_items {
            return;
        }
        for (node, place) in &self.places {
            for (_, source) in &place.given {
                if let Source::Place(from, _) = source {
                    self.given_to
                        .entry(from.clone())
                        .or_default()
                        .push(node.clone());
                }
            }
        }
    }

    /// Make a method and the one it overrides, or the member of a `Protocol` that it
    /// may implement, one place each for a parameter and for the result: a caller
    /// does not know which one it calls.
    fn link_methods(&mut self) {
        let mut same = Vec::new();
        let protocols = self
            .classes
            .iter()
            .filter(|(_, class)| class.is_protocol)
            .map(|(at, _)| *at)
            .collect::<Vec<_>>();
        for class in self.classes.values() {
            let mut above = protocols.clone();
            let mut pending = class.bases.clone();
            while let Some(base) = pending.pop() {
                if !above.contains(&base)
                    && let Some(found) = self.classes.get(&base)
                {
                    above.push(base);
                    pending.extend(&found.bases);
                }
            }
            for base in above.iter().filter_map(|base| self.classes.get(base)) {
                for (name, method) in &class.methods {
                    // An `__init__` is called for the class it makes.
                    let Some(other) = base.methods.get(name).filter(|_| name != "__init__") else {
                        continue;
                    };
                    same.push((method.result, other.result));
                    for (index, (parameter, at)) in method.parameters.iter().enumerate() {
                        let named = other
                            .parameters
                            .iter()
                            .find(|(known, _)| known == parameter);
                        if let Some((_, there)) = named.or_else(|| other.parameters.get(index)) {
                            same.push((*at, *there));
                        }
                    }
                }
                for (name, attribute) in &class.attributes {
                    if let Some(other) = base.attributes.get(name) {
                        same.push((*attribute, *other));
                    }
                }
            }
        }
        for (one, other) in same.into_iter().filter(|(one, other)| one != other) {
            for (from, to) in [(one, other), (other, one)] {
                let place = self.place(from);
                place.same.push((to, Vec::new()));
                place.is_copied = false;
            }
        }
    }

    /// Give a value of no known type to what the program reaches without saying so.
    fn mark_unknown(&mut self) {
        let mut unknown = BTreeSet::new();
        for escaped in &self.escaped {
            unknown.extend(self.functions.get(escaped).into_iter().flatten().copied());
        }
        for (at, class) in &self.classes {
            for (name, method) in &class.methods {
                let is_made = name == "__init__" && self.escaped.contains(at);
                if is_made || self.untyped_names.contains(name) {
                    unknown.extend(method.parameters.iter().map(|(_, parameter)| *parameter));
                }
            }
            let is_stored = |name: &String| {
                self.stores_any_name
                    || self.untyped_names.contains(name)
                    || self.escaped.contains(at)
            };
            unknown.extend(
                class
                    .attributes
                    .iter()
                    .filter(|(name, _)| is_stored(name))
                    .map(|(_, attribute)| *attribute),
            );
        }
        for at in unknown {
            self.place(at).given.insert((at, Source::Unknown));
        }
    }

    /// Whether `arguments` name a type parameter.
    fn is_generic(&self, arguments: &str) -> bool {
        let mut names =
            arguments.split(|letter: char| !(letter.is_alphanumeric() || letter == '_'));
        names.any(|name| self.type_params.contains(name))
    }

    /// Whether the items of `place` are of a type parameter: its annotation says so, or,
    /// without one, what it is given.
    fn is_of_type_param(&self, place: &Place) -> bool {
        if let Some(own) = &place.slot {
            return self.is_generic(&own.collection.arguments);
        }
        place.given.iter().any(|(_, source)| match source {
            Source::Type(of) | Source::Place(_, of) => of.contains('@'),
            Source::Unknown => false,
        })
    }

    /// The types that reach `start`, read as `collection`, in the order they are
    /// written. `None` where a value of no known type does.
    fn reaching(&self, start: &Node, collection: &Collection) -> Option<Reached> {
        let mut found = BTreeSet::new();
        // What is read of a place whose items are of a type parameter has the items
        // that the reading says.
        let items = |at: &Node, known: Option<String>, read: &str| {
            let place = self.places.get(at);
            known.or_else(|| {
                place
                    .filter(|place| self.is_of_type_param(place))
                    .map(|_| read.to_owned())
            })
        };
        let first = (start.clone(), items(start, None, &collection.arguments));
        let mut seen = HashSet::from([first.clone()]);
        let mut pending = vec![first];
        while let Some((at, known)) = pending.pop() {
            let mut next = Vec::new();
            let place = self.places.get(&at);
            if place.is_none() && at.1.is_empty() || at.1.len() > DEEPEST {
                return None;
            }
            for other in place.iter().flat_map(|place| &place.same) {
                next.push((
                    other.clone(),
                    items(other, known.clone(), &collection.arguments),
                ));
            }
            for (written, source) in place.iter().flat_map(|place| &place.given) {
                match source {
                    Source::Type(spelling) => {
                        found.insert((*written, collection.holding(spelling, known.as_deref())));
                    }
                    Source::Place(other, read) => {
                        next.push((other.clone(), items(other, known.clone(), read)));
                    }
                    Source::Unknown => return None,
                }
            }
            for (written, source) in self.beside_items(&at) {
                match source {
                    Source::Type(spelling) => {
                        found.insert((written, collection.holding(&spelling, known.as_deref())));
                    }
                    Source::Place(other, _) => {
                        let read = items(&other, known.clone(), &collection.arguments);
                        next.push((other, read));
                    }
                    Source::Unknown => return None,
                }
            }
            pending.extend(next.into_iter().filter(|step| seen.insert(step.clone())));
        }
        Some(found)
    }

    /// What the items at `node` are as well: those of each place that has the same
    /// container, or one around it.
    fn beside_items(&self, (at, steps): &Node) -> Vec<(Position, Source)> {
        let mut found = Vec::new();
        for depth in 0..steps.len() {
            let (outer, inner) = steps.split_at(depth);
            let container = (*at, outer.to_vec());
            let of = |other: &Node| {
                let items = other.1.iter().chain(inner).copied().collect();
                (*at, Source::Place((other.0, items), String::new()))
            };
            let place = self.places.get(&container);
            if let Some(place) = place {
                found.extend(place.same.iter().map(of));
                for (written, source) in &place.given {
                    match source {
                        _ if place.made.contains(written) => {}
                        Source::Place(other, _) => found.push(of(other)),
                        Source::Type(spelling) => {
                            found.extend(item_types(spelling, inner).into_iter().map(|item| {
                                (*written, item.map_or(Source::Unknown, Source::Type))
                            }));
                        }
                        Source::Unknown => found.push((*written, Source::Unknown)),
                    }
                }
            } else if depth == 0 {
                found.push((*at, Source::Unknown));
            }
            found.extend(self.given_to.get(&container).into_iter().flatten().map(of));
        }
        found
    }

    /// The annotation of what `node` holds: its own, or, for the items of a container,
    /// that of another place that has it.
    fn slot_of(&self, node: &Node) -> Option<&Slot> {
        let mut seen = HashSet::from([node.clone()]);
        let mut pending = vec![node.clone()];
        while let Some(at) = pending.pop() {
            if let Some(slot) = self.places.get(&at).and_then(|place| place.slot.as_ref()) {
                return Some(slot);
            }
            for (_, source) in self.beside_items(&at) {
                if let Source::Place(other, _) = source
                    && other.1.len() <= DEEPEST
                    && seen.insert(other.clone())
                {
                    pending.push(other);
                }
            }
        }
        None
    }

    /// `spelling`, the type of what `node` holds, with the types that its items have
    /// where they are annotated as an abstract collection. `None` where one of them is
    /// not known.
    fn with_items(&self, spelling: &str, (at, steps): &Node) -> Option<String> {
        let filled = union_members(spelling)
            .into_iter()
            .map(|member| {
                let Some((name, arguments)) =
                    container_arguments(member).filter(|_| holds_abstract(member))
                else {
                    return Some(member.to_owned());
                };
                let mut parts = Vec::with_capacity(arguments.len());
                for (step, argument) in (0_u8..).zip(arguments) {
                    let mut inner = steps.clone();
                    inner.push(step);
                    let node = (*at, inner);
                    parts.push(match Collection::of(argument) {
                        Some(collection) => {
                            let types = distinct(self.reaching(&node, &collection)?);
                            (!types.is_empty()).then(|| types.join(" | "))?
                        }
                        None => self.with_items(argument, &node)?,
                    });
                }
                Some(format!("{name}[{}]", parts.join(", ")))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(filled.join(" | "))
    }

    /// The types of every annotated place that has an answer, per file.
    pub(crate) fn solved(&self, files: usize) -> Vec<SlotTypes> {
        let mut solved = vec![SlotTypes::default(); files];
        for (at, place) in &self.places {
            // The items of a container are of one type for every call.
            let Some(slot) = place.slot.as_ref().filter(|_| !place.is_copied) else {
                continue;
            };
            // A function that gives back what it takes has the type of each call.
            let own = self.functions.get(&at.0).filter(|_| at.1.is_empty());
            let is_passed_on = own.is_some_and(|parameters| {
                place.same.is_empty()
                    && !place.given.is_empty()
                    && place.given.iter().all(|(_, source)| matches!(source, Source::Place(from, _) if from.1.is_empty() && parameters.contains(&from.0)))
            });
            let Some(reaching) = self
                .reaching(at, &slot.collection)
                .filter(|_| !is_passed_on)
            else {
                continue;
            };
            let mut types = distinct(reaching);
            types.retain(|spelling| spelling != "None" && !slot.beside.contains(spelling));
            if !types.is_empty()
                && let Some(of_file) = solved.get_mut(slot.annotation.0)
            {
                of_file.insert(slot.annotation.1, types);
            }
        }
        solved
    }
}

/// The types of `found`, each once.
fn distinct(found: BTreeSet<(Position, String)>) -> Vec<String> {
    let mut types: Vec<String> = Vec::new();
    for (_, spelling) in found {
        if !types.contains(&spelling) {
            types.push(spelling);
        }
    }
    types
}

#[cfg(test)]
mod tests;
