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
//! can be reached from. Nothing is followed through a value that a place cannot
//! be named for (an item of a list, an untyped call): a place that such a value
//! reaches has no answer.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ruff_db::files::File;
use ruff_db::parsed::parsed_module;
use ruff_db::source::source_text;
use ruff_python_ast::visitor::{Visitor, walk_expr, walk_pattern, walk_stmt};
use ruff_python_ast::{
    AnyNodeRef, ArgOrKeyword, ExceptHandler, Expr, ExprCall, ExprContext, Pattern, Stmt,
    StmtClassDef, StmtFunctionDef, TypeParams,
};
use ruff_text_size::Ranged;
use ty_python_semantic::types::Type;
use ty_python_semantic::types::ide_support::call_signature_details;
use ty_python_semantic::{
    HasType, ImportAliasResolution, ProgramEnvironment, ResolvedDefinition, SemanticModel,
    definitions_for_attribute, definitions_for_name,
};

use crate::db::SmeltTyDb;

/// Where something stands in the program: its file and the offset in it.
type Position = (usize, u32);

/// The types that reach each place annotated as an abstract collection, by the
/// offset of that annotation, in the order the program writes them.
pub(crate) type SlotTypes = HashMap<u32, Vec<String>>;

/// What a place is given.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    /// A value of this type.
    Type(String),
    /// What the place defined at this position holds, and the arguments of the
    /// abstract collection that it is read as (`int` of an `Iterable[int]`).
    Place(Position, String),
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

/// An abstract collection as it is written.
#[derive(Debug, Clone)]
struct Collection {
    /// The container it stands for where nothing says what it is.
    container: &'static str,
    /// Its arguments: `K, V` of a `Mapping[K, V]`.
    arguments: String,
}

impl Collection {
    /// The one that `spelling` is, if it is one.
    fn of(spelling: &str) -> Option<Self> {
        let (name, rest) = spelling
            .split_once('[')
            .map_or((spelling, ""), |parts| parts);
        let container = match name.rsplit_once('.').map_or(name, |(_, last)| last) {
            "Iterable" | "Collection" | "Container" | "Reversible" | "Sequence"
            | "MutableSequence" => "list",
            "AbstractSet" | "Set" | "MutableSet" => "set",
            "Mapping" | "MutableMapping" => "dict",
            _ => return None,
        };
        Some(Self {
            container,
            arguments: rest.strip_suffix(']').unwrap_or(rest).to_owned(),
        })
    }

    /// The type that a value of type `given` has here. Where its items are those of a
    /// class with type parameters they are `items`, what the class says of them: a
    /// `list[str]` that a `Bag[T]` was made of is its `list[T]`. A tuple of a written
    /// length is one of any length.
    fn holding(&self, given: &str, items: Option<&str>) -> String {
        let (name, rest) = given.split_once('[').map_or((given, ""), |parts| parts);
        let own = top_level_parts(rest.strip_suffix(']').unwrap_or(rest), ',');
        if name == "tuple" && (items.is_some() || own.last() != Some(&"...")) {
            return format!("tuple[{}, ...]", items.unwrap_or(&self.arguments));
        }
        // A container without items is one of those of the place.
        let is_empty =
            !given.contains('[') && matches!(name, "list" | "dict" | "set" | "frozenset");
        let Some(items) = items.or_else(|| is_empty.then_some(self.arguments.as_str())) else {
            return given.to_owned();
        };
        let is_mapping = self.container == "dict";
        match (name, own.as_slice()) {
            ("list" | "set" | "frozenset" | "deque" | "Iterator", _) => format!("{name}[{items}]"),
            ("dict" | "defaultdict" | "OrderedDict", _) if is_mapping => format!("{name}[{items}]"),
            ("dict" | "defaultdict" | "OrderedDict" | "dict_keys" | "odict_keys", [_, value]) => {
                format!("{name}[{items}, {value}]")
            }
            ("dict_values" | "odict_values", [key, _]) => format!("{name}[{key}, {items}]"),
            ("Counter", _) => format!(
                "{name}[{}]",
                top_level_parts(items, ',').first().unwrap_or(&items)
            ),
            // Any other is copied into the container the annotation stands for.
            ("dict" | "range" | "str" | "bytes" | "dict_items" | "odict_items", _) => {
                format!("{}[{items}]", self.container)
            }
            _ => given.to_owned(),
        }
    }
}

/// A parameter, a variable, an attribute, or the result of a function.
#[derive(Debug, Default)]
struct Place {
    /// Its annotation, when that is an abstract collection.
    slot: Option<Slot>,
    /// What it is given, each with where that is written.
    given: BTreeSet<(Position, Source)>,
    /// The places of the methods this one overrides or implements.
    same: Vec<Position>,
    /// Whether the function is copied for the types it is called with, so that
    /// this parameter has the type of each call.
    is_copied: bool,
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
pub(crate) struct Flow {
    /// Its places by where they are defined.
    places: BTreeMap<Position, Place>,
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
pub(crate) fn flow_of(db: &SmeltTyDb, files: &[File]) -> Flow {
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
    flow
}

impl Flow {
    /// The place defined at `position`.
    fn place(&mut self, position: Position) -> &mut Place {
        self.places.entry(position).or_default()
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
                place.same.push(to);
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
        match &place.slot {
            Some(own) => self.is_generic(&own.collection.arguments),
            None => place.given.iter().any(|(_, source)| match source {
                Source::Type(of) | Source::Place(_, of) => of.contains('@'),
                Source::Unknown => false,
            }),
        }
    }

    /// The types that reach `start`, read as `collection`, in the order they are
    /// written. `None` where a value of no known type does.
    fn reaching(
        &self,
        start: Position,
        collection: &Collection,
    ) -> Option<BTreeSet<(Position, String)>> {
        let mut found = BTreeSet::new();
        // What is read of a place whose items are of a type parameter has the items
        // that the reading says.
        let items = |at: Position, known: Option<String>, read: &str| {
            let place = self.places.get(&at);
            known.or_else(|| {
                place
                    .filter(|place| self.is_of_type_param(place))
                    .map(|_| read.to_owned())
            })
        };
        let first = (start, items(start, None, &collection.arguments));
        let mut seen = HashSet::from([first.clone()]);
        let mut pending = vec![first];
        while let Some((at, known)) = pending.pop() {
            let place = self.places.get(&at)?;
            let mut next = place
                .same
                .iter()
                .map(|other| (*other, items(*other, known.clone(), &collection.arguments)))
                .collect::<Vec<_>>();
            for (written, source) in &place.given {
                match source {
                    Source::Type(spelling) => {
                        found.insert((*written, collection.holding(spelling, known.as_deref())));
                    }
                    Source::Place(other, read) => {
                        next.push((*other, items(*other, known.clone(), read)))
                    }
                    Source::Unknown => return None,
                }
            }
            pending.extend(next.into_iter().filter(|step| seen.insert(step.clone())));
        }
        Some(found)
    }

    /// The types of every annotated place that has an answer, per file.
    pub(crate) fn solved(&self, files: usize) -> Vec<SlotTypes> {
        let mut solved = vec![SlotTypes::default(); files];
        for (at, place) in &self.places {
            let Some(slot) = place.slot.as_ref().filter(|_| !place.is_copied) else {
                continue;
            };
            // A function that gives back what it takes has the type of each call.
            let own = self.functions.get(at);
            let is_passed_on = own.is_some_and(|parameters| {
                place.same.is_empty()
                    && !place.given.is_empty()
                    && place.given.iter().all(|(_, source)| matches!(source, Source::Place(from, _) if parameters.contains(from)))
            });
            let Some(reaching) = self
                .reaching(*at, &slot.collection)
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

/// What is read of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Its classes, its functions and what is annotated.
    Declarations,
    /// What each place is given.
    Values,
}

/// Says what the expressions of a file are.
#[derive(Clone, Copy)]
pub(crate) struct Reader<'a, 'db> {
    /// The database of `ty`.
    pub(crate) db: &'db SmeltTyDb,
    /// What a type is shown in.
    pub(crate) environment: &'a ProgramEnvironment<'db>,
    /// The types of the file.
    pub(crate) model: &'a SemanticModel<'db>,
    /// The files of the program.
    pub(crate) files: &'a [File],
    /// Which of them this one is.
    pub(crate) file: usize,
}

/// Reads the places of a file and what they are given.
struct FlowCollector<'a, 'db> {
    /// The file.
    reader: Reader<'a, 'db>,
    /// Its text.
    text: &'a str,
    /// The class whose body is read.
    class: Option<Position>,
    /// What is read of it.
    step: Step,
    /// The graph.
    flow: &'a mut Flow,
}

/// The parts of `spelling` between the `separator`s that no brackets enclose.
fn top_level_parts(spelling: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0_usize, 0_usize);
    let mut quote = None;
    for (at, letter) in spelling.char_indices() {
        match letter {
            _ if quote.is_some() => {
                if quote == Some(letter) {
                    quote = None;
                }
            }
            '"' | '\'' => quote = Some(letter),
            '[' | '(' => depth = depth.saturating_add(1),
            ']' | ')' => depth = depth.saturating_sub(1),
            _ if letter == separator && depth == 0 => {
                parts.extend(spelling.get(start..at));
                start = at.saturating_add(1);
            }
            _ => {}
        }
    }
    parts.extend(spelling.get(start..));
    parts.into_iter().map(str::trim).collect()
}

/// Where the first type of `spelling`, a part of an intersection, ends.
pub(crate) fn end_of_part(spelling: &str) -> usize {
    let mut depth = 0_usize;
    let mut quote = None;
    for (at, letter) in spelling.char_indices() {
        match letter {
            _ if quote.is_some() => {
                if quote == Some(letter) {
                    quote = None;
                }
            }
            '"' | '\'' => quote = Some(letter),
            '[' | '(' => depth = depth.saturating_add(1),
            ']' | ')' | ' ' | ',' if depth == 0 => return at,
            ']' | ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    spelling.len()
}

/// `part` without brackets around it: `(str)` is what is left of a
/// `(str & ~Literal["a"]) | None`.
fn without_brackets(part: &str) -> &str {
    let inner = part
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'));
    inner.unwrap_or(part)
}

/// The parts of `spelling`, a union, or `spelling` alone.
fn union_members(spelling: &str) -> Vec<&str> {
    top_level_parts(spelling, '|')
        .into_iter()
        .map(without_brackets)
        .collect()
}

/// Whether `spelling` is an abstract collection.
fn is_abstract(spelling: &str) -> bool {
    Collection::of(spelling).is_some()
}

/// Whether `spelling`, no abstract collection itself, holds one: `list[Iterable[int]]`.
/// Its items are no places, so what they are is not known.
fn holds_abstract(spelling: &str) -> bool {
    let names = spelling.split(|letter: char| !(letter.is_alphanumeric() || letter == '_'));
    names.into_iter().any(is_abstract)
}

/// The arms of `annotation`: those of `A | B`, `Optional[A]`, `Union[A, B]`, and what
/// `Final[A]`, `ClassVar[A]` and `Annotated[A, ..]` qualify.
fn annotation_arms(annotation: &Expr) -> Vec<&Expr> {
    match annotation {
        Expr::BinOp(either) => [&either.left, &either.right]
            .into_iter()
            .flat_map(|side| annotation_arms(side))
            .collect(),
        Expr::Subscript(subscript) => {
            let name = match subscript.value.as_ref() {
                Expr::Name(name) => name.id.as_str(),
                Expr::Attribute(attribute) => attribute.attr.as_str(),
                _ => "",
            };
            let written = match subscript.slice.as_ref() {
                Expr::Tuple(tuple) => tuple.elts.iter().collect(),
                one => vec![one],
            };
            match name {
                "Optional" | "Union" | "Final" | "ClassVar" => {
                    written.into_iter().flat_map(annotation_arms).collect()
                }
                "Annotated" => written
                    .into_iter()
                    .take(1)
                    .flat_map(annotation_arms)
                    .collect(),
                _ => vec![annotation],
            }
        }
        _ => vec![annotation],
    }
}

/// What `func`, called, names: `Box` in `Box[int](1)`.
fn called_name(func: &Expr) -> &Expr {
    match func {
        Expr::Subscript(subscript) => &subscript.value,
        named => named,
    }
}

/// The class of `expr`, a new container without items, whose types it does not say.
fn empty_container(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::List(list) if list.elts.is_empty() => Some("list"),
        Expr::Dict(dict) if dict.items.is_empty() => Some("dict"),
        Expr::Call(call) if call.arguments.is_empty() => match call.func.as_ref() {
            Expr::Name(name) => Some(name.id.as_str())
                .filter(|class| matches!(*class, "list" | "dict" | "set" | "tuple" | "frozenset")),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `annotation` names an abstract collection.
fn is_abstract_annotation(annotation: &Expr) -> bool {
    let named = match annotation {
        Expr::Subscript(subscript) => subscript.value.as_ref(),
        bare => bare,
    };
    match named {
        Expr::Name(name) => is_abstract(name.id.as_str()),
        Expr::Attribute(attribute) => is_abstract(attribute.attr.as_str()),
        _ => false,
    }
}

/// Finds what a function's own body does.
#[derive(Default)]
struct OwnBody<'ast> {
    /// The values it returns.
    returned: Vec<&'ast Expr>,
    /// Whether it is a generator.
    yields: bool,
}

impl<'ast> Visitor<'ast> for OwnBody<'ast> {
    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        match stmt {
            Stmt::FunctionDef(_) | Stmt::ClassDef(_) => {}
            Stmt::Return(given) => {
                self.returned.extend(given.value.as_deref());
                walk_stmt(self, stmt);
            }
            _ => walk_stmt(self, stmt),
        }
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        match expr {
            Expr::Lambda(_) => {}
            Expr::Yield(_) | Expr::YieldFrom(_) => self.yields = true,
            _ => walk_expr(self, expr),
        }
    }
}

impl Reader<'_, '_> {
    /// `offset` in this file.
    fn here(&self, ranged: &impl Ranged) -> Position {
        (self.file, ranged.start().to_u32())
    }

    /// Where the first of `definitions` that has an annotation is, or the first of
    /// all: the one place that every definition of a variable is.
    fn place_of(&self, flow: &Flow, definitions: &[ResolvedDefinition<'_>]) -> Option<Position> {
        let mut places = Vec::with_capacity(definitions.len());
        for definition in definitions {
            let range = definition.focus_range(self.db);
            let file = self.files.iter().position(|file| *file == range.file())?;
            places.push((file, range.range().start().to_u32()));
        }
        places.sort_unstable();
        let is_annotated = |at: &&Position| {
            flow.places
                .get(at)
                .is_some_and(|place| place.slot.is_some())
        };
        places
            .iter()
            .find(is_annotated)
            .or_else(|| places.first())
            .copied()
    }

    /// Where the variable, attribute or function that `expr` names is defined. `None`
    /// for one that is not the program's.
    fn named_place(&self, flow: &Flow, expr: &Expr) -> Option<Position> {
        let definitions = match expr {
            Expr::Name(name) => definitions_for_name(
                self.model,
                name.id.as_str(),
                AnyNodeRef::from(name),
                ImportAliasResolution::ResolveAliases,
            ),
            Expr::Attribute(attribute) => definitions_for_attribute(self.model, attribute),
            _ => return None,
        };
        self.place_of(flow, &definitions)
    }

    /// The type of `expr` as `ty` shows it.
    pub(crate) fn spelling(&self, expr: &Expr) -> Option<String> {
        crate::displayable_type(self.db, self.environment, expr.inferred_type(self.model)?)
    }

    /// Where a value of the abstract type that `expr` has comes from.
    fn origin(&self, flow: &Flow, expr: &Expr) -> Option<Position> {
        match expr {
            Expr::Name(_) | Expr::Attribute(_) => self.named_place(flow, expr),
            Expr::Call(call) => {
                let called = call_signature_details(self.model, call);
                let [only] = called.as_slice() else {
                    return None;
                };
                self.place_of(flow, &[ResolvedDefinition::Definition(only.definition?)])
            }
            _ => None,
        }
    }

    /// What `expr` gives, each with where it is written.
    fn sources(&self, flow: &Flow, expr: &Expr) -> Vec<(Position, Source)> {
        let of_each = |sides: &[&Expr]| {
            sides
                .iter()
                .flat_map(|side| self.sources(flow, side))
                .collect()
        };
        match expr {
            Expr::If(either) => return of_each(&[&either.body, &either.orelse]),
            Expr::BoolOp(either) => return of_each(&either.values.iter().collect::<Vec<_>>()),
            Expr::Named(named) => return self.sources(flow, &named.value),
            Expr::BinOp(both) => {
                if let Some(made) = self.spelling(expr).as_deref().and_then(Collection::of) {
                    let left = self.sources(flow, &both.left);
                    return self.combined_set(self.here(expr), &made.arguments, left);
                }
            }
            _ => {}
        }
        let written = self.here(expr);
        // Nothing comes from what never runs.
        if matches!(expr.inferred_type(self.model), Some(Type::Never)) {
            return Vec::new();
        }
        let Some(spelling) = self.spelling(expr) else {
            let source =
                empty_container(expr).map_or(Source::Unknown, |name| Source::Type(name.to_owned()));
            return vec![(written, source)];
        };
        let source = |member: &str| {
            let source = if let Some(read) = Collection::of(member) {
                self.origin(flow, expr)
                    .map_or(Source::Unknown, |at| Source::Place(at, read.arguments))
            } else if let Some(steps) = member.strip_prefix("GeneratorType[") {
                // What a generator expression makes is used as an iterator.
                let item = steps.split(", None, None]").next().unwrap_or(steps);
                Source::Type(format!("Iterator[{item}]"))
            } else if holds_abstract(member) {
                Source::Unknown
            } else {
                Source::Type(member.to_owned())
            };
            (written, source)
        };
        union_members(&spelling).into_iter().map(source).collect()
    }

    /// What a set operator with items of type `items`, written at `written`, gives where
    /// its first operand is one of `left`: a set of the class of that one, and a
    /// `set` for a view of a dictionary.
    fn combined_set(
        &self,
        written: Position,
        items: &str,
        left: Vec<(Position, Source)>,
    ) -> Vec<(Position, Source)> {
        let plain = Source::Type(format!("set[{items}]"));
        left.into_iter()
            .flat_map(|(_, operand)| match operand {
                Source::Type(spelling) if spelling.starts_with("frozenset") => {
                    vec![Source::Type(format!("frozenset[{items}]"))]
                }
                Source::Type(_) => vec![plain.clone()],
                Source::Place(at, read) if read == items => {
                    vec![Source::Place(at, read), plain.clone()]
                }
                Source::Place(..) | Source::Unknown => vec![Source::Unknown],
            })
            .map(|source| (written, source))
            .collect()
    }

    /// The type of `expr` as `ty` shows it, or, for an abstract collection, the types
    /// of what reaches it where those are known. A parameter that has the type of each
    /// call is what it is declared.
    pub(crate) fn known_spelling(&self, flow: &Flow, expr: &Expr) -> Option<String> {
        let shown = self.spelling(expr)?;
        let Some(collection) = union_members(&shown).into_iter().find_map(Collection::of) else {
            return Some(shown);
        };
        let mut found = BTreeSet::new();
        for (written, source) in self.sources(flow, expr) {
            match source {
                Source::Type(spelling) => {
                    found.insert((written, spelling));
                }
                Source::Place(at, _)
                    if !flow.places.get(&at).is_some_and(|place| place.is_copied) =>
                {
                    match flow.reaching(at, &collection) {
                        Some(types) => found.extend(types),
                        None => return Some(shown),
                    }
                }
                Source::Place(..) | Source::Unknown => return Some(shown),
            }
        }
        let types = distinct(found);
        Some(if types.is_empty() {
            shown
        } else {
            types.join(" | ")
        })
    }
}

impl FlowCollector<'_, '_> {
    /// Record that the place at `position` is given `expr`.
    fn give(&mut self, position: Position, expr: &Expr) {
        let given = self.reader.sources(self.flow, expr);
        self.flow.place(position).given.extend(given);
    }

    /// Record that the place at `position` is given a value of no known type.
    fn give_unknown(&mut self, position: Position) {
        self.flow
            .place(position)
            .given
            .insert((position, Source::Unknown));
    }

    /// Record `annotation` for the place at `position`.
    fn annotate(&mut self, position: Position, annotation: &Expr) {
        let (collections, others): (Vec<_>, Vec<_>) = annotation_arms(annotation)
            .into_iter()
            .partition(|arm| is_abstract_annotation(arm));
        // Which of two collections a value goes to, no type here says.
        let [collection] = collections.as_slice() else {
            return;
        };
        let beside = others
            .iter()
            .filter_map(|arm| self.text.get(arm.range().to_std_range()).map(str::to_owned))
            .collect();
        let written = self
            .text
            .get(collection.range().to_std_range())
            .and_then(Collection::of);
        self.flow.place(position).slot = written.map(|read| Slot {
            annotation: self.reader.here(*collection),
            collection: read,
            beside,
        });
    }

    /// Record that `target` is given `value`, or a value nothing says the type of.
    fn store(&mut self, target: &Expr, value: Option<&Expr>) {
        match target {
            Expr::Tuple(tuple) => tuple.elts.iter().for_each(|part| self.store(part, None)),
            Expr::List(list) => list.elts.iter().for_each(|part| self.store(part, None)),
            Expr::Starred(starred) => self.store(&starred.value, None),
            Expr::Name(_) | Expr::Attribute(_) => {
                let Some(position) = self.reader.named_place(self.flow, target) else {
                    if let Expr::Attribute(attribute) = target {
                        self.flow.untyped_names.insert(attribute.attr.to_string());
                    }
                    return;
                };
                match value {
                    Some(given) => self.give(position, given),
                    None => self.give_unknown(position),
                }
            }
            _ => {}
        }
    }

    /// Record the names of type parameters.
    fn declare_type_params(&mut self, written: Option<&TypeParams>) {
        self.flow.type_params.extend(
            written
                .into_iter()
                .flatten()
                .map(|param| param.name().to_string()),
        );
    }

    /// Record the parameters and the result of `function`.
    fn declare_function(&mut self, function: &StmtFunctionDef) {
        let result = self.reader.here(&function.name);
        let mut parameters = Vec::new();
        for parameter in &function.parameters {
            let written = parameter.as_parameter();
            let at = self.reader.here(&written.name);
            parameters.push((written.name.to_string(), at));
            if let Some(annotation) = &written.annotation {
                self.annotate(at, annotation);
            }
            self.flow.place(at).is_copied =
                self.class.is_none() || function.name.as_str() != "__init__";
        }
        if let Some(annotation) = &function.returns {
            self.annotate(result, annotation);
        }
        self.flow
            .functions
            .insert(result, parameters.iter().map(|(_, at)| *at).collect());
        if let Some(class) = self.class {
            let method = Method { result, parameters };
            self.flow
                .classes
                .entry(class)
                .or_default()
                .methods
                .insert(function.name.to_string(), method);
        }
    }

    /// Record what the body of `function` returns, and the defaults of its parameters.
    fn record_function(&mut self, function: &StmtFunctionDef) {
        let result = self.reader.here(&function.name);
        // What a decorator makes of a function, its callers call.
        let is_plain = function.decorator_list.iter().all(|decorator| {
            let name = match &decorator.expression {
                Expr::Name(name) => name.id.as_str(),
                Expr::Attribute(attribute) => attribute.attr.as_str(),
                _ => "",
            };
            matches!(
                name,
                "property"
                    | "staticmethod"
                    | "classmethod"
                    | "abstractmethod"
                    | "override"
                    | "final"
            )
        });
        for parameter in &function.parameters {
            let at = self.reader.here(&parameter.as_parameter().name);
            if let Some(default) = parameter.default() {
                self.give(at, default);
            }
            if parameter.is_variadic() || !is_plain {
                self.give_unknown(at);
            }
        }
        let mut body = OwnBody::default();
        body.visit_body(&function.body);
        if function.is_async || !is_plain {
            self.give_unknown(result);
        } else if body.yields {
            self.yield_from(result, function.returns.as_deref());
        }
        for returned in body.returned {
            self.give(result, returned);
        }
    }

    /// Record that the function at `result` is a generator, which makes an iterator
    /// whatever its annotation says.
    fn yield_from(&mut self, result: Position, annotation: Option<&Expr>) {
        self.flow.place(result).slot = None;
        let item = match annotation {
            Some(Expr::Subscript(subscript)) => match subscript.slice.as_ref() {
                Expr::Tuple(parts) => parts.elts.first(),
                one => Some(one),
            },
            _ => None,
        };
        let made = item.and_then(|written| self.text.get(written.range().to_std_range()));
        let source = made.map_or(Source::Unknown, |written| {
            Source::Type(format!("Iterator[{written}]"))
        });
        self.flow.place(result).given.insert((result, source));
    }

    /// Record the class `written`.
    fn declare_class(&mut self, written: &StmtClassDef) -> Position {
        let at = self.reader.here(&written.name);
        let bases = written
            .arguments
            .iter()
            .flat_map(|arguments| &arguments.args);
        let mut class = Class::default();
        for base in bases {
            let named = match base {
                Expr::Subscript(subscript) => subscript.value.as_ref(),
                bare => bare,
            };
            class.is_protocol |= matches!(named, Expr::Name(name) if name.id.as_str() == "Protocol")
                || matches!(named, Expr::Attribute(name) if name.attr.as_str() == "Protocol");
            // A display makes a `TypedDict`, whose items it does not name.
            if matches!(named, Expr::Name(name) if name.id.as_str() == "TypedDict")
                || matches!(named, Expr::Attribute(name) if name.attr.as_str() == "TypedDict")
            {
                self.flow.escaped.insert(at);
            }
            class
                .bases
                .extend(self.reader.named_place(self.flow, named));
        }
        self.flow.classes.insert(at, class);
        at
    }

    /// Record what `call` gives the parameters of what it calls.
    fn record_call(&mut self, call: &ExprCall) {
        let called = call_signature_details(self.reader.model, call);
        let named = match call.func.as_ref() {
            Expr::Attribute(attribute) => Some(attribute.attr.as_str()),
            Expr::Name(name) => Some(name.id.as_str()),
            _ => None,
        };
        if called.is_empty() {
            self.flow.untyped_names.extend(named.map(str::to_owned));
        }
        if named == Some("setattr") {
            match call.arguments.args.get(1) {
                Some(Expr::StringLiteral(name)) => {
                    self.flow
                        .untyped_names
                        .insert(name.value.to_str().to_owned());
                }
                _ => self.flow.stores_any_name = true,
            }
        }
        for signature in called {
            for (argument, taken) in call
                .arguments
                .iter_source_order()
                .zip(&signature.argument_to_displayed_parameter_mapping)
            {
                let definition = taken
                    .and_then(|index| signature.parameters.get(index))
                    .and_then(|parameter| parameter.definition);
                let place = definition.and_then(|found| {
                    self.reader
                        .place_of(self.flow, &[ResolvedDefinition::Definition(found)])
                });
                match (place, argument) {
                    (Some(at), ArgOrKeyword::Arg(value)) if !value.is_starred_expr() => {
                        self.give(at, value)
                    }
                    (Some(at), ArgOrKeyword::Keyword(keyword)) if keyword.arg.is_some() => {
                        self.give(at, &keyword.value)
                    }
                    (Some(at), _) => self.give_unknown(at),
                    // `replace(holder, items=xs)` stores an attribute of that name.
                    (None, ArgOrKeyword::Keyword(keyword)) => self
                        .flow
                        .untyped_names
                        .extend(keyword.arg.as_ref().map(ToString::to_string)),
                    // A class whose parameters are not written, as a `NamedTuple`.
                    (None, ArgOrKeyword::Arg(_)) => self
                        .flow
                        .escaped
                        .extend(self.reader.named_place(self.flow, called_name(&call.func))),
                }
            }
        }
    }
}

impl<'ast> Visitor<'ast> for FlowCollector<'_, '_> {
    fn visit_annotation(&mut self, _annotation: &'ast Expr) {}

    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        let is_declared = self.step == Step::Declarations;
        match stmt {
            Stmt::FunctionDef(function) => {
                if is_declared {
                    self.declare_type_params(function.type_params.as_deref());
                    self.declare_function(function);
                } else {
                    self.record_function(function);
                }
                let class = self.class.take();
                walk_stmt(self, stmt);
                self.class = class;
                return;
            }
            Stmt::ClassDef(written) => {
                self.declare_type_params(written.type_params.as_deref());
                let at = if is_declared {
                    self.declare_class(written)
                } else {
                    self.reader.here(&written.name)
                };
                let class = self.class.replace(at);
                self.visit_body(&written.body);
                self.class = class;
                return;
            }
            Stmt::AnnAssign(assign) if is_declared => {
                let at = self.reader.here(assign.target.as_ref());
                self.annotate(at, &assign.annotation);
                if let (Some(class), Expr::Name(name)) = (self.class, assign.target.as_ref()) {
                    self.flow
                        .classes
                        .entry(class)
                        .or_default()
                        .attributes
                        .insert(name.id.to_string(), at);
                }
            }
            Stmt::Assign(assign) if is_declared => {
                if let (Expr::Call(call), [Expr::Name(name)]) =
                    (assign.value.as_ref(), assign.targets.as_slice())
                    && matches!(called_name(&call.func), Expr::Name(made) if made.id.as_str() == "TypeVar")
                {
                    self.flow.type_params.insert(name.id.to_string());
                }
            }
            _ if is_declared => {}
            Stmt::Assign(assign) => assign
                .targets
                .iter()
                .for_each(|target| self.store(target, Some(&assign.value))),
            Stmt::AnnAssign(assign) => {
                if let Some(value) = &assign.value {
                    self.store(&assign.target, Some(value));
                }
            }
            Stmt::For(each) => self.store(&each.target, None),
            Stmt::With(with) => with
                .items
                .iter()
                .filter_map(|item| item.optional_vars.as_deref())
                .for_each(|target| self.store(target, None)),
            _ => {}
        }
        walk_stmt(self, stmt);
    }

    // The class that a pattern or an `except` asks about is no value.
    fn visit_pattern(&mut self, pattern: &'ast Pattern) {
        if let Pattern::MatchClass(asked) = pattern {
            asked
                .arguments
                .patterns
                .iter()
                .chain(
                    asked
                        .arguments
                        .keywords
                        .iter()
                        .map(|keyword| &keyword.pattern),
                )
                .for_each(|part| self.visit_pattern(part));
        } else {
            walk_pattern(self, pattern);
        }
    }

    fn visit_except_handler(&mut self, handler: &'ast ExceptHandler) {
        let ExceptHandler::ExceptHandler(taken) = handler;
        self.visit_body(&taken.body);
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        if self.step == Step::Declarations {
            return;
        }
        match expr {
            Expr::Named(named) => self.store(&named.target, Some(&named.value)),
            Expr::Call(call) => {
                self.record_call(call);
                // What is called, and what a value is asked to be, is no value.
                match called_name(&call.func) {
                    Expr::Name(_) => {}
                    Expr::Attribute(attribute) => self.visit_receiver(&attribute.value),
                    other => self.visit_expr(other),
                }
                let is_test = matches!(call.func.as_ref(), Expr::Name(name) if matches!(name.id.as_str(), "isinstance" | "issubclass"));
                for argument in
                    call.arguments
                        .args
                        .iter()
                        .take(if is_test { 1 } else { usize::MAX })
                {
                    self.visit_expr(argument);
                }
                call.arguments
                    .keywords
                    .iter()
                    .for_each(|keyword| self.visit_expr(&keyword.value));
                return;
            }
            Expr::Attribute(attribute) => {
                if attribute.ctx == ExprContext::Load
                    && let Some(at) = self.reader.named_place(self.flow, expr)
                {
                    self.flow.escaped.insert(at);
                }
                self.visit_receiver(&attribute.value);
                return;
            }
            Expr::Name(name) if name.ctx == ExprContext::Load => {
                if let Some(at) = self.reader.named_place(self.flow, expr) {
                    self.flow.escaped.insert(at);
                }
            }
            _ => {}
        }
        walk_expr(self, expr);
    }
}

impl FlowCollector<'_, '_> {
    /// Read `receiver`, whose attribute is read or called: a class there is no value.
    fn visit_receiver(&mut self, receiver: &Expr) {
        if !receiver.is_name_expr() {
            self.visit_expr(receiver);
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result, ensure};

    /// The types that reach the annotation of `source` written as `annotated`, whose
    /// type is what follows its last colon or arrow.
    fn reaching(source: &str, annotated: &str) -> Result<Vec<String>> {
        let text = format!(
            "from collections.abc import Collection, Iterable, Iterator, Mapping, Sequence\nfrom dataclasses import dataclass, field, replace\nfrom typing import Protocol\n{source}"
        );
        let at = text
            .find(annotated)
            .with_context(|| format!("no {annotated} in the source"))?;
        let start = annotated
            .rfind([':', '>'])
            .map_or(0, |colon| colon.saturating_add(2));
        let offset = u32::try_from(at.saturating_add(start))?;
        Ok(crate::resolve_module_types(&text, "main")?
            .slot_types_at(offset)
            .to_vec())
    }

    /// Checks what reaches several annotations of `source`.
    fn check(source: &str, expected: &[(&str, &[&str])]) -> Result<()> {
        for (annotated, types) in expected {
            let found = reaching(source, annotated)?;
            ensure!(found == *types, "{annotated}: {found:?} for {types:?}");
        }
        Ok(())
    }

    #[test]
    fn an_attribute_holds_what_its_parameter_is_given() -> Result<()> {
        let source = "class Holder:\n    def __init__(self, items: Iterable[int]) -> None:\n        self.items: Iterable[int] = items\n\nd = {1: 'a'}\nHolder([1])\nHolder(d.keys())\nHolder([2])\nHolder(items=(1, 2))\n";
        let types: &[&str] = &["list[int]", "dict_keys[int, str]", "tuple[int, ...]"];
        check(
            source,
            &[
                ("(self, items: Iterable[int]", types),
                ("self.items: Iterable[int]", types),
            ],
        )
    }

    #[test]
    fn a_name_an_attribute_and_a_result_hold_what_they_are_given() -> Result<()> {
        check(
            "xs: Iterable[int] = [1]\nxs = {1}\n",
            &[("xs: Iterable[int]", &["list[int]", "set[int]"])],
        )?;
        check(
            "def pick(b: bool) -> Iterable[int]:\n    if b:\n        return (1,) if b else [1]\n    return range(3)\n",
            &[(
                "-> Iterable[int]",
                &["tuple[int, ...]", "list[int]", "range"],
            )],
        )?;
        check(
            "class A:\n    def __init__(self) -> None:\n        self.xs: Iterable[int] = [1]\n\na = A()\na.xs = {2}\n",
            &[("self.xs: Iterable[int]", &["list[int]", "set[int]"])],
        )?;
        // What one place gives another goes through a call, a name and an attribute.
        let chain = "def one() -> Iterable[int]:\n    return [1]\ndef two() -> Iterable[int]:\n    held = one()\n    return held\nclass A:\n    def __init__(self) -> None:\n        self.xs = two()\nlast: Iterable[int] = A().xs\n";
        check(
            chain,
            &[
                ("two() -> Iterable[int]", &["list[int]"]),
                ("last: Iterable[int]", &["list[int]"]),
            ],
        )
    }

    #[test]
    fn an_override_is_the_place_of_what_it_overrides() -> Result<()> {
        let source = "class Base:\n    def items(self) -> Iterable[int]:\n        return [1]\n    def take(self, xs: Iterable[int]) -> int:\n        return sum(xs)\nclass Child(Base):\n    def items(self) -> Iterable[int]:\n        return {2}\n    def take(self, xs: Iterable[int]) -> int:\n        return max(xs)\nBase().take([1])\nChild().take((1, 2))\n";
        check(
            source,
            &[
                ("items(self) -> Iterable[int]", &["list[int]", "set[int]"]),
                ("xs: Iterable[int]", &["list[int]", "tuple[int, ...]"]),
            ],
        )?;
        // A class implements a protocol without naming it.
        let protocol = "class Source(Protocol):\n    def items(self) -> Iterable[int]: ...\nclass A:\n    def items(self) -> Iterable[int]:\n        return {2}\ndef use(s: Source) -> None: ...\nuse(A())\n";
        check(protocol, &[("items(self) -> Iterable[int]", &["set[int]"])])
    }

    #[test]
    fn a_subclass_gives_the_parameter_of_its_base() -> Result<()> {
        let source = "class Base:\n    def __init__(self, xs: Iterable[int]) -> None:\n        self.xs = xs\nclass Child(Base):\n    def __init__(self, ys: Iterable[int]) -> None:\n        super().__init__(ys)\nBase([1])\nChild({2})\n";
        check(
            source,
            &[
                ("(self, xs: Iterable[int]", &["list[int]", "set[int]"]),
                ("ys: Iterable[int]", &["set[int]"]),
            ],
        )
    }

    #[test]
    fn a_field_of_a_dataclass_is_given_by_its_construction() -> Result<()> {
        let source = "@dataclass\nclass P:\n    xs: Sequence[int]\n    ys: Sequence[int] = ()\nP([1])\nP((1,), ys=[2])\n";
        check(
            source,
            &[
                ("xs: Sequence[int]", &["list[int]", "tuple[int, ...]"]),
                ("ys: Sequence[int]", &["tuple[int, ...]", "list[int]"]),
            ],
        )?;
        check(
            &format!("{source}replace(P([1]), xs=range(3))\n"),
            &[("xs: Sequence[int]", &[])],
        )
    }

    #[test]
    fn a_value_of_no_known_type_leaves_a_place_without_an_answer() -> Result<()> {
        let holder = "from typing import Any\nclass Holder:\n    def __init__(self, items: Iterable[int]) -> None:\n        self.items = items\nHolder([1])\n";
        for unknown in [
            "def f(x: Any) -> None:\n    Holder(x)\n",
            "held = list(map(Holder, [[1], [2]]))\n",
            "groups: list[Iterable[int]] = [[1], {2}]\nfor group in groups:\n    Holder(group)\n",
            "args = ({1},)\nHolder(*args)\n",
        ] {
            check(
                &format!("{holder}{unknown}"),
                &[("items: Iterable[int]", &[])],
            )
            .with_context(|| unknown.to_owned())?;
        }
        // A class that is asked about, or whose method is called, is not called.
        check(
            &format!("{holder}h: object = 1\nprint(isinstance(h, Holder))\n"),
            &[("items: Iterable[int]", &["list[int]"])],
        )
    }

    #[test]
    fn places_that_give_each_other_have_one_answer() -> Result<()> {
        let source = "class A:\n    def __init__(self, xs: Iterable[int], n: int) -> None:\n        self.xs: Iterable[int] = xs\n        if n:\n            self.next = A(self.xs, n - 1)\nA({1}, 2)\n";
        check(
            source,
            &[
                ("(self, xs: Iterable[int]", &["set[int]"]),
                ("self.xs: Iterable[int]", &["set[int]"]),
            ],
        )?;
        // The items of a list are no place of their own.
        let holds_itself = "class A:\n    def __init__(self) -> None:\n        self.xs: Iterable[object] = [1]\n    def wrap(self) -> None:\n        self.xs = [self.xs]\n";
        check(holds_itself, &[("self.xs: Iterable[object]", &[])])
    }

    #[test]
    fn the_other_types_of_an_annotation_keep_their_values() -> Result<()> {
        check(
            "xs: Iterable[int] | None = None\nxs = [1]\n",
            &[("xs: Iterable[int]", &["list[int]"])],
        )?;
        check(
            "xs: str | Iterable[str] = 'a'\nxs = ['b']\n",
            &[("Iterable[str] =", &["list[str]"])],
        )
    }

    #[test]
    fn a_container_without_items_is_one_of_the_place() -> Result<()> {
        check(
            "def pick(given: dict[str, int] | None) -> Mapping[str, int]:\n    return given or {}\n",
            &[("-> Mapping[str, int]", &["dict[str, int]"])],
        )?;
        check(
            "xs: Collection[str] = []\nxs = set()\nxs = ()\n",
            &[(
                "xs: Collection[str]",
                &["list[str]", "set[str]", "tuple[str, ...]"],
            )],
        )
    }

    #[test]
    fn a_set_operator_gives_the_class_of_its_first_operand() -> Result<()> {
        let source = "from collections.abc import Set\ndef both(b: bool) -> Set[int]:\n    return frozenset({1}) if b else {2}\nmore: Set[int] = both(True) | {3}\nd = {1: 2}\nkeys: Set[int] = d.keys()\nkept: Set[int] = frozenset({1}) - both(True)\n";
        check(
            source,
            &[
                ("more: Set[int]", &["frozenset[int]", "set[int]"]),
                ("keys: Set[int]", &["dict_keys[int, int]"]),
                ("kept: Set[int]", &["frozenset[int]"]),
            ],
        )
    }

    #[test]
    fn what_a_test_excludes_does_not_reach_a_place() -> Result<()> {
        check(
            "def rows(kind: str) -> Sequence[str]:\n    match kind:\n        case 'a':\n            return ['b']\n        case _:\n            return kind\n",
            &[("-> Sequence[str]", &["list[str]", "str"])],
        )
    }

    #[test]
    fn items_of_a_type_parameter_are_those_of_the_reader() -> Result<()> {
        let source = "class Bag[T]:\n    def __init__(self, items: Collection[T]) -> None:\n        self.items = items\nBag([1])\nBag({'a'})\nheld: Collection[int] = Bag([1]).items\n";
        check(
            source,
            &[
                ("items: Collection[T]", &["list[T]", "set[T]"]),
                ("held: Collection[int]", &["list[int]", "set[int]"]),
            ],
        )
    }

    #[test]
    fn a_generator_gives_its_result() -> Result<()> {
        check(
            "def numbers(b: bool) -> Iterable[int]:\n    if b:\n        yield 1\nxs: Iterable[int] = numbers(True)\nns = [1]\nxs = (n for n in ns)\n",
            &[("xs: Iterable[int]", &["Iterator[int]"])],
        )
    }
}
