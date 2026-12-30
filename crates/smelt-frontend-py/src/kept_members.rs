//! The slots declared `str` or `float` that keep the object put in them.
//!
//! ```python
//! class Color(StrEnum):
//!     RED = "red"
//!
//! def told(value: str) -> bool:
//!     return isinstance(value, Color)
//!
//! told(Color.RED)
//! ```
//!
//! A member of a `StrEnum` is a `str`, so a slot for a `str` takes one, as its text.
//! That is all `value.upper()` asks. `isinstance(value, Color)` asks for the object,
//! which the text does not say. So a slot that such a member can reach, and that
//! something asks about, is declared as what it holds: `value: str | Color`. An `int`
//! in a slot for a `float` that is asked for its class is the same. A slot for an
//! `int` needs none of this: a Python `int` holds the member itself.
//!
//! Both halves are read off the source of the whole program before anything is
//! lowered: which values go where, as a graph between the slots, and which slots are
//! asked. A slot is known by the name of its function or attribute, whatever class
//! has it: two that share a name are one here, which can only keep an object that
//! nothing asks for.
//!
//! A container is one slot of the graph with its items, so a member is followed
//! through it, and each value says how many containers it is put in or taken out of
//! ([`Origin::level`]). A container is shared by every slot it goes to, so all of them
//! keep the same classes. What this misses is found on the finished program
//! (`smelt_codegen_rust::parted_classes`), and the containers then keep none.
//!
//! A variable with no annotation has the type of the first value put in it, so what
//! it keeps is said of each name it is stored by.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the lowering reads what this module finds"
)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ruff_python_ast::visitor::transformer::Transformer as _;
use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{CmpOp, Expr, ModModule, Parameters, Pattern, Stmt};
use ruff_text_size::Ranged;
use ruff_text_size::TextRange;

use crate::lowering::{
    ModuleBuilder, QuotedAnnotations, TypedDicts, typed_dict_names,
    with_functional_typed_dicts_written,
};

/// The class of a value that is an `int` and in a slot for a `float`.
const INT: &str = "int";

/// The functions of Python that answer their arguments or the items of them.
const PASSING: &[&str] = &[
    "list",
    "tuple",
    "set",
    "frozenset",
    "sorted",
    "reversed",
    "iter",
    "next",
    "max",
    "min",
    "dict",
    "deque",
    "copy",
    "deepcopy",
    "zip",
    "enumerate",
    "cast",
];

/// Those of [`PASSING`] that make a container.
const CONTAINERS: &[&str] = &[
    "list",
    "tuple",
    "set",
    "frozenset",
    "sorted",
    "dict",
    "deque",
];

/// What is written around a type and is no container of it.
const NO_CONTAINERS: &[&str] = &[
    "Optional",
    "Union",
    "Annotated",
    "ClassVar",
    "Final",
    "NotRequired",
    "ReadOnly",
    "Required",
];

/// The methods of a container that answer an item of it, or a copy.
const READING: &[&str] = &[
    "get",
    "pop",
    "popleft",
    "values",
    "items",
    "keys",
    "copy",
    "setdefault",
];

/// The methods of a container that put their arguments in it.
const STORING: &[&str] = &[
    "append",
    "appendleft",
    "add",
    "insert",
    "extend",
    "update",
    "setdefault",
];

/// A place of the program that holds values.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Slot {
    /// A parameter of the functions with this name, or of the class.
    Param(String, String),
    /// A positional parameter, by its place, counted without `self`.
    Position(String, usize),
    /// What the functions with this name answer.
    Return(String),
    /// What is given to the functions with this name some other way.
    Given(String, Passing),
    /// An attribute.
    Attribute(String),
    /// A local, by the function that has it.
    Local(usize, String),
    /// A variable of a module.
    Global(String),
    /// What the type alias with this name stands for: one type wherever it is named.
    Alias(String),
}

/// How an argument is given that no one parameter is named for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Passing {
    /// By its place, maybe past the last parameter.
    Placed,
    /// By a name, maybe that of no parameter.
    Named,
    /// As an item of `*items`.
    Starred,
    /// As a value of `**items`.
    Spread,
}

/// Where a value comes from.
#[derive(Clone, Debug)]
struct Origin {
    /// What it is taken from.
    source: Source,
    /// How many containers it is put in, less those it is taken out of: 1 for `[x]` and
    /// -1 for `x[0]`, seen from `x`.
    level: i8,
}

impl Origin {
    /// This origin with `level` more containers around it.
    fn within(mut self, level: i8) -> Self {
        self.level = self.level.saturating_add(level);
        self
    }
}

impl From<Source> for Origin {
    fn from(source: Source) -> Self {
        Self { source, level: 0 }
    }
}

/// What a value is taken from.
#[derive(Clone, Debug)]
enum Source {
    /// What a slot holds.
    Slot(Slot),
    /// The items of a slot where it is a container: `xs + [1]`.
    Items(Slot),
    /// A member of this `Enum`, or an `int`.
    Class(String),
    /// The functions with this name.
    Function(String),
    /// Nothing that is followed: `[]` is a container of nothing known.
    New,
}

/// What is asked of a slot.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Asked {
    /// Whether it holds an instance of this class.
    Class(String),
    /// Which class it is of: `type(value)`.
    Type,
    /// Which object it holds, or its `repr`.
    Object,
    /// The text of its items, where it is a container.
    Items,
    /// The text it has as an item of a container.
    Item,
}

/// One annotation of a slot.
#[derive(Clone, Debug)]
struct Declared {
    /// The module it is written in.
    module: usize,
    /// Each `int`, `str` and `float` in it, by name and place.
    names: Vec<(String, TextRange)>,
    /// The `Enum` classes it names.
    classes: Vec<String>,
    /// How many containers it nests: 2 for `dict[str, list[int]]`.
    depth: i8,
    /// Whether it may be a container of more than it says: `Any`, a type parameter.
    is_open: bool,
    /// The other names in it, which may be those of aliases, each with the containers
    /// around it.
    named: Vec<(String, i8)>,
}

/// The slots of a program and what happens to them.
#[derive(Default)]
struct Slots {
    /// The `Enum` classes whose members are also `int`s or `str`s, by their qualified
    /// names, with that type.
    enums: HashMap<String, &'static str>,
    /// How the slots are declared.
    declared: BTreeMap<Slot, Vec<Declared>>,
    /// What is put in each slot.
    flows: Vec<(Origin, Slot)>,
    /// What is an item of what is put in each slot: `names = [color, "a"]`.
    items: Vec<(Origin, Slot)>,
    /// What is asked of the slots.
    asked: BTreeSet<(Slot, Asked)>,
    /// The names each slot with no annotation is stored by, with their modules.
    stores: BTreeMap<Slot, Vec<(usize, TextRange)>>,
    /// How the instances of the classes with each name are made.
    classes: BTreeMap<String, Vec<Constructed>>,
    /// The names of the program's functions.
    functions: HashSet<String>,
    /// The keys that the `TypedDict`s of the program declare, each an attribute here.
    keys: HashSet<String>,
    /// How many containers each slot nests, none for one that holds no container.
    depths: BTreeMap<Slot, i8>,
}

/// How the instances of a class are made.
#[derive(Default)]
struct Constructed {
    /// The names of its bases.
    bases: Vec<String>,
    /// The parameters its body writes: the fields it annotates, or what its `__init__`
    /// takes.
    params: Vec<String>,
    /// Whether it writes `__init__`.
    has_init: bool,
}

/// The types that are no container, beside those in [`Declared::names`].
const SCALARS: &[&str] = &["bool", "bytes", "complex"];

/// The most containers a slot is taken to nest: `x = [x]` has no end.
const DEEPEST: i8 = 6;

/// The most parameters of a function that is called through a variable.
const CALLED_THROUGH: usize = 8;

/// The function whose body is read.
struct Scope {
    /// Its number.
    id: usize,
    /// Its name.
    name: String,
    /// The names it binds.
    bound: HashSet<String>,
}

/// Reads one module into [`Slots`].
struct Reader<'program> {
    /// The program's slots.
    slots: &'program mut Slots,
    /// The module's number.
    module: usize,
    /// The functions around what is read.
    scopes: Vec<Scope>,
    /// The names the module's `import .. as ..` give, each with the one it stands for.
    aliases: HashMap<String, String>,
    /// The classes around it, by name.
    classes: Vec<String>,
    /// The class whose method is read.
    method_of: Option<String>,
    /// How many functions the program has so far.
    functions: usize,
}

/// The annotations that keep more than they say, by module and place.
#[derive(Debug, Default)]
pub(crate) struct KeptMembers {
    /// The module that declares each `Enum` class whose members are also `int`s or
    /// `str`s.
    declared_in: HashMap<String, String>,
    /// The type each of these classes is made of, `int` or `str`.
    bases: HashMap<String, &'static str>,
    /// The classes beside the type each annotation names.
    beside: HashMap<String, HashMap<TextRange, Vec<String>>>,
    /// The classes that some container keeps.
    contained: BTreeSet<String>,
}

impl KeptMembers {
    /// Read the modules `sources`, each its path and its text. No container keeps the
    /// classes `left_out`.
    pub(crate) fn read<'source>(
        sources: impl IntoIterator<Item = (&'source str, &'source str)>,
        left_out: &BTreeSet<String>,
    ) -> Self {
        let modules = sources
            .into_iter()
            .filter_map(|(path, source)| {
                let parsed = ruff_python_parser::parse_module(source).ok()?;
                Some((path.to_owned(), parsed.into_syntax()))
            })
            .collect::<Vec<_>>();
        Self::of_modules(&modules, left_out)
    }

    /// Read the parsed `modules`. No container keeps the classes `left_out`.
    pub(crate) fn of_modules(modules: &[(String, ModModule)], left_out: &BTreeSet<String>) -> Self {
        let written = modules.iter().map(|(_, module)| {
            let functional = with_functional_typed_dicts_written(module, &typed_dict_names(module));
            let mut body = functional.unwrap_or_else(|| module.clone());
            for stmt in &mut body.body {
                QuotedAnnotations.visit_stmt(stmt);
            }
            body
        });
        let bodies = written.collect::<Vec<_>>();
        let mut slots = Slots {
            keys: TypedDicts::read(bodies.iter()).keys(),
            ..Slots::default()
        };
        let mut declared_in = HashMap::new();
        for (path, module) in modules {
            for class in slots.read_enums(&module.body, "") {
                declared_in.insert(class, path.clone());
            }
        }
        let mut functions = 0;
        for (index, module) in bodies.iter().enumerate() {
            let mut reader = Reader {
                slots: &mut slots,
                module: index,
                scopes: Vec::new(),
                aliases: aliases(&module.body),
                classes: Vec::new(),
                method_of: None,
                functions,
            };
            reader.visit_body(&module.body);
            functions = reader.functions;
        }
        slots.construct();
        let mut beside: HashMap<String, HashMap<TextRange, Vec<String>>> = HashMap::new();
        let (kept, contained) = slots.kept(left_out);
        for (module, range, classes) in kept {
            if let Some((path, _)) = modules.get(module) {
                let names = beside
                    .entry(path.clone())
                    .or_default()
                    .entry(range)
                    .or_default();
                names.extend(classes);
                names.sort();
                names.dedup();
            }
        }
        Self {
            declared_in,
            bases: slots.enums,
            beside,
            contained,
        }
    }

    /// Every annotation and name of the module at `path` that keeps more than it says.
    #[cfg(test)]
    pub(crate) fn of_module(&self, path: &str) -> impl Iterator<Item = (TextRange, &[String])> {
        let module = self.beside.get(path).into_iter().flatten();
        module.map(|(range, classes)| (*range, classes.as_slice()))
    }

    /// The classes that some container keeps, `int` among them for the numbers of a
    /// `float`.
    pub(crate) const fn contained(&self) -> &BTreeSet<String> {
        &self.contained
    }

    /// Whether the module at `path` declares the `Enum` class `class`.
    pub(crate) fn declares(&self, path: &str, class: &str) -> bool {
        self.declared_in
            .get(class)
            .is_some_and(|module| module == path)
    }

    /// The type the instances of `class` also are: `int` for a class made of it and
    /// for `int` itself, `str` for one made of that.
    pub(crate) fn base(&self, class: &str) -> Option<&'static str> {
        if class == INT {
            Some(INT)
        } else {
            self.bases.get(class).copied()
        }
    }

    /// Whether the annotation at `annotation` of the module at `path` keeps more than
    /// it says.
    pub(crate) fn keeps_within(&self, path: &str, annotation: TextRange) -> bool {
        let module = self.beside.get(path);
        module.is_some_and(|kept| kept.keys().any(|range| annotation.contains_range(*range)))
    }

    /// The classes that the type named at `range` of the module at `path` keeps the
    /// instances of.
    pub(crate) fn beside(&self, path: &str, range: TextRange) -> &[String] {
        self.beside
            .get(path)
            .and_then(|module| module.get(&range))
            .map_or(&[], Vec::as_slice)
    }
}

/// Whether `expr` writes a container with its items.
const fn is_container_display(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::List(_)
            | Expr::Tuple(_)
            | Expr::Set(_)
            | Expr::Dict(_)
            | Expr::ListComp(_)
            | Expr::SetComp(_)
            | Expr::DictComp(_)
    )
}

/// The last name of `Color` or `shop.Color`.
fn last_name(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Name(name) => Some(name.id.as_str()),
        Expr::Attribute(attribute) => Some(attribute.attr.as_str()),
        _ => None,
    }
}

impl Slot {
    /// The name a function held here is called by.
    fn called_as(&self) -> Option<&str> {
        match self {
            Self::Param(_, name)
            | Self::Attribute(name)
            | Self::Local(_, name)
            | Self::Global(name)
            | Self::Alias(name) => Some(name),
            Self::Position(..) | Self::Return(_) | Self::Given(..) => None,
        }
    }
}

/// The parameters and the answer of what is called by `name`, with those of `function`,
/// each from where a value comes to where it goes.
fn called_links(name: &str, function: &str) -> Vec<(Slot, Slot)> {
    let place = |of: &str, index| Slot::Position(of.to_owned(), index);
    let given = (0..CALLED_THROUGH).map(|index| (place(name, index), place(function, index)));
    let answer = [function, name].map(|of| Slot::Return(of.to_owned()));
    given.chain([answer.into()]).collect()
}

/// The names of `Outer.Color`, the outermost first.
fn path_of(expr: &Expr) -> Option<Vec<&str>> {
    match expr {
        Expr::Name(name) => Some(vec![name.id.as_str()]),
        Expr::Attribute(attribute) => {
            let mut path = path_of(&attribute.value)?;
            path.push(attribute.attr.as_str());
            Some(path)
        }
        _ => None,
    }
}

/// The names that the `import .. as ..` statements of `body` give, each with the last
/// name of what it stands for.
fn aliases(body: &[Stmt]) -> HashMap<String, String> {
    /// Collects the names.
    struct Aliases(HashMap<String, String>);
    impl<'a> Visitor<'a> for Aliases {
        fn visit_stmt(&mut self, stmt: &'a Stmt) {
            let names = match stmt {
                Stmt::Import(import) => &import.names,
                Stmt::ImportFrom(import) => &import.names,
                _ => return walk_stmt(self, stmt),
            };
            for name in names {
                if let Some(given) = &name.asname {
                    let path = name.name.as_str();
                    let last = path.rsplit('.').next().unwrap_or(path);
                    self.0.insert(given.to_string(), last.to_owned());
                }
            }
        }
        fn visit_expr(&mut self, _expr: &'a Expr) {}
    }
    let mut found = Aliases(HashMap::new());
    found.visit_body(body);
    found.0
}

impl Slots {
    /// Add the `Enum` classes that `body` declares, the body of the class `outer` or of
    /// a module, and answer their qualified names.
    fn read_enums(&mut self, body: &[Stmt], outer: &str) -> Vec<String> {
        /// Collects the names of the functions, nested ones among them.
        struct Functions<'names>(&'names mut HashSet<String>);
        impl<'a> Visitor<'a> for Functions<'_> {
            fn visit_stmt(&mut self, stmt: &'a Stmt) {
                if let Stmt::FunctionDef(function) = stmt {
                    self.0.insert(function.name.to_string());
                }
                walk_stmt(self, stmt);
            }
            fn visit_expr(&mut self, _expr: &'a Expr) {}
        }
        Functions(&mut self.functions).visit_body(body);
        let mut found = Vec::new();
        for statement in body {
            let Stmt::ClassDef(class) = statement else {
                continue;
            };
            let bases = class
                .bases()
                .iter()
                .filter_map(last_name)
                .collect::<Vec<_>>();
            let base = match bases.as_slice() {
                ["IntEnum"] | ["int", "Enum"] => Some("int"),
                ["StrEnum"] | ["str", "Enum"] => Some("str"),
                _ => None,
            };
            let qualified = match outer {
                "" => class.name.to_string(),
                around => format!("{around}.{}", class.name),
            };
            if let Some(data) = base {
                self.enums.insert(qualified.clone(), data);
                found.push(qualified.clone());
            }
            found.extend(self.read_enums(&class.body, &qualified));
        }
        found
    }

    /// The slot that `origin` reads values of.
    fn source<'slot>(&self, origin: &'slot Origin) -> Option<&'slot Slot> {
        match &origin.source {
            Source::Slot(slot) => Some(slot),
            Source::Items(slot) if self.is_container(slot) => Some(slot),
            Source::Items(_) | Source::Class(_) | Source::Function(_) | Source::New => None,
        }
    }

    /// Each slot declared by the name of an alias, with that of the alias and the
    /// containers around it.
    fn aliased(&self) -> Vec<(Slot, Slot, i8)> {
        let declared = self.declared.iter();
        let written = declared.flat_map(|(slot, each)| each.iter().map(move |one| (slot, one)));
        let named = written.flat_map(|(slot, one)| one.named.iter().map(move |name| (slot, name)));
        let aliases =
            named.map(|(slot, (name, around))| (slot.clone(), Slot::Alias(name.clone()), *around));
        aliases
            .filter(|(_, alias, _)| self.declared.contains_key(alias))
            .collect()
    }

    /// Find how many containers each slot nests: as its annotation says, or as many as
    /// what is put in one whose annotation does not say.
    fn measure(&mut self) {
        let written = self.declared.iter().map(|(slot, declared)| {
            let depths = declared.iter().map(|each| each.depth);
            (slot.clone(), depths.max().unwrap_or(0))
        });
        self.depths = written.filter(|(_, depth)| *depth > 0).collect();
        let aliased = self.aliased();
        loop {
            let mut changed = false;
            for (slot, alias, around) in &aliased {
                let held = self.depths.get(alias).copied().unwrap_or(0);
                let depth = held.saturating_add(*around).min(DEEPEST);
                if depth > self.depths.get(slot).copied().unwrap_or(0) {
                    self.depths.insert(slot.clone(), depth);
                    changed = true;
                }
            }
            for (origin, slot) in &self.flows {
                let mut declared = self.declared.get(slot).into_iter().flatten();
                if declared.any(|each| !each.is_open) {
                    continue;
                }
                let held = match &origin.source {
                    Source::Class(_) | Source::New => 0,
                    _ => match self.source(origin) {
                        Some(from) => self.depths.get(from).copied().unwrap_or(0),
                        None => continue,
                    },
                };
                let depth = held.saturating_add(origin.level).min(DEEPEST);
                if depth > self.depths.get(slot).copied().unwrap_or(0) {
                    self.depths.insert(slot.clone(), depth);
                    changed = true;
                }
            }
            if !changed {
                return;
            }
        }
    }

    /// The parameters of the constructor of each class named `class`, every one with the
    /// class that declares it: those of its bases come first.
    fn constructors(&self, class: &str, depth: usize) -> Vec<Vec<(String, String)>> {
        // A class of the program is not its own base, but a program may write it.
        let named = self
            .classes
            .get(class)
            .filter(|_| depth <= self.classes.len());
        let mut found = Vec::new();
        for made in named.into_iter().flatten() {
            let mut inherited: Vec<Vec<(String, String)>> = vec![Vec::new()];
            for base in made.bases.iter().filter(|_| !made.has_init) {
                let of_base = self.constructors(base, depth.saturating_add(1));
                if of_base.is_empty() {
                    continue;
                }
                inherited = inherited
                    .iter()
                    .flat_map(|before| {
                        of_base
                            .iter()
                            .map(|params| [before.as_slice(), params].concat())
                    })
                    .collect();
            }
            for mut params in inherited {
                for param in &made.params {
                    let own = (class.to_owned(), param.clone());
                    match params.iter_mut().find(|(_, name)| name == param) {
                        Some(replaced) => *replaced = own,
                        None => params.push(own),
                    }
                }
                found.push(params);
            }
        }
        found
    }

    /// Put what makes an instance of each class in the parameters of its constructor,
    /// which may be those of a base.
    fn construct(&mut self) {
        let classes = self.classes.keys().cloned().collect::<Vec<_>>();
        for class in classes {
            let makers = self.constructors(&class, 0).into_iter();
            for (index, (owner, param)) in makers.flat_map(|taken| taken.into_iter().enumerate()) {
                let place = Source::Slot(Slot::Position(class.clone(), index));
                let named = Source::Slot(Slot::Param(class.clone(), param.clone()));
                let slot = Slot::Param(owner.clone(), param);
                if owner != class {
                    self.flows.push((named.into(), slot.clone()));
                }
                self.flows.push((place.into(), slot));
            }
            // The text of an instance has that of its fields.
            let of_class = self.classes.get(&class).into_iter().flatten();
            let records = of_class.filter(|made| !made.has_init);
            for param in records.flat_map(|made| made.params.iter().cloned()) {
                let field = Source::Slot(Slot::Attribute(param));
                self.items.push((field.into(), Slot::Return(class.clone())));
            }
        }
    }

    /// The parameters and the answer of what each variable that holds functions is
    /// called by, with those of the functions: `handler(1)` calls what `handler` has.
    fn links(&self) -> Vec<(Slot, Slot)> {
        let mut held: BTreeMap<&Slot, BTreeSet<&str>> = BTreeMap::new();
        loop {
            let mut changed = false;
            for (origin, slot) in &self.flows {
                let given: Vec<&str> = match &origin.source {
                    Source::Function(function) => vec![function],
                    Source::Slot(_) | Source::Items(_) | Source::Class(_) | Source::New => {
                        let from = self.source(origin).and_then(|from| held.get(from));
                        from.into_iter().flatten().copied().collect()
                    }
                };
                for function in given {
                    changed |= held.entry(slot).or_default().insert(function);
                }
            }
            if !changed {
                break;
            }
        }
        let mut links = Vec::new();
        for (slot, functions) in held {
            let Some(name) = slot.called_as() else {
                continue;
            };
            for function in functions.into_iter().filter(|function| *function != name) {
                links.extend(called_links(name, function));
            }
        }
        links
    }

    /// The slots that have one type with that of an alias: each that names it, and what
    /// the functions held by the two take and answer.
    fn alias_links(&self) -> Vec<(Slot, Slot)> {
        let mut links = Vec::new();
        for (slot, alias, _) in self.aliased() {
            if let (Some(name), Some(other)) = (slot.called_as(), alias.called_as()) {
                links.extend(called_links(name, other));
            }
            links.push((slot, alias));
        }
        links
    }

    /// The slots each class of values can reach. What is put in a container is in it at
    /// every slot the container came from too: `fill(names)` puts items in `names`.
    fn reached(&self) -> BTreeMap<&Slot, BTreeSet<&str>> {
        let mut reached: BTreeMap<&Slot, BTreeSet<&str>> = BTreeMap::new();
        for (slot, declared) in &self.declared {
            let own = declared.iter().flat_map(|written| {
                let ints = written.names.iter().filter(|(name, _)| name == INT);
                let classes = written.classes.iter().map(String::as_str);
                ints.map(|_| INT).chain(classes)
            });
            reached.entry(slot).or_default().extend(own);
        }
        loop {
            let mut changed = false;
            for (origin, slot) in &self.flows {
                let given: Vec<&str> = match &origin.source {
                    Source::Class(class) => vec![class],
                    Source::Function(_) | Source::New => Vec::new(),
                    Source::Slot(_) | Source::Items(_) => {
                        let from = self.source(origin).and_then(|from| reached.get(from));
                        from.into_iter().flatten().copied().collect()
                    }
                };
                let held = reached.entry(slot).or_default();
                for class in given {
                    changed |= held.insert(class);
                }
                let shared = self
                    .source(origin)
                    .filter(|from| self.is_shared(from, slot));
                if let Some(from) = shared {
                    let put_in = held.clone();
                    let before = reached.entry(from).or_default();
                    changed |= !put_in.is_subset(before);
                    before.extend(put_in);
                }
            }
            if !changed {
                return reached;
            }
        }
    }

    /// What is asked of each slot, or of one that its values go on to. A question about a
    /// container is one about each name it has: `put(names, what)` puts `what` in it.
    fn asked_later(&self) -> BTreeMap<&Slot, BTreeSet<&Asked>> {
        let mut asked: BTreeMap<&Slot, BTreeSet<&Asked>> = BTreeMap::new();
        for (slot, question) in &self.asked {
            asked.entry(slot).or_default().insert(question);
        }
        // All that `print` is given is no one container: only what a function of the
        // program takes is.
        let sources = self
            .flows
            .iter()
            .filter_map(|(origin, _)| self.source(origin));
        let read: HashSet<&Slot> = sources.chain(self.declared.keys()).collect();
        loop {
            let mut changed = false;
            for (origin, slot) in &self.flows {
                let Some(from) = self.source(origin) else {
                    continue;
                };
                let mut sides = vec![(slot, from)];
                if read.contains(slot) && self.is_shared(from, slot) {
                    sides.push((from, slot));
                }
                for (one, other) in sides {
                    let questions = asked.get(one).cloned().unwrap_or_default();
                    let before = asked.entry(other).or_default();
                    for question in questions {
                        changed |= before.insert(question);
                    }
                }
            }
            for (origin, slot) in &self.items {
                let is_shown = asked.get(slot).is_some_and(|questions| {
                    [Asked::Items, Asked::Item, Asked::Object]
                        .iter()
                        .any(|shown| questions.contains(shown))
                });
                if let Some(from) = self.source(origin).filter(|_| is_shown) {
                    changed |= asked.entry(from).or_default().insert(&Asked::Item);
                }
            }
            if !changed {
                return asked;
            }
        }
    }

    /// Whether `slot` holds a container.
    fn is_container(&self, slot: &Slot) -> bool {
        self.depths.contains_key(slot)
    }

    /// Whether what goes from one slot to the other is a container, which is shared, not
    /// copied.
    fn is_shared(&self, from: &Slot, to: &Slot) -> bool {
        self.is_container(from) && self.is_container(to)
    }

    /// The classes each slot keeps the instances of.
    fn kept_by_slot<'slots>(
        &'slots self,
        links: &'slots [(Slot, Slot)],
    ) -> BTreeMap<&'slots Slot, BTreeSet<&'slots str>> {
        let (reached, asked) = (self.reached(), self.asked_later());
        let mut kept: BTreeMap<&Slot, BTreeSet<&str>> = BTreeMap::new();
        for (slot, classes) in &reached {
            let Some(questions) = asked.get(slot) else {
                continue;
            };
            let is_kept = |class: &&&str| {
                questions.iter().any(|question| match question {
                    Asked::Class(wanted) => wanted == **class,
                    Asked::Type => true,
                    Asked::Items => **class != INT && self.is_container(slot),
                    Asked::Object | Asked::Item => **class != INT,
                })
            };
            let found = classes
                .iter()
                .filter(is_kept)
                .copied()
                .collect::<BTreeSet<_>>();
            if !found.is_empty() {
                kept.insert(slot, found);
            }
        }
        // A function has one type whatever it is called by.
        let containers = self.flows.iter().filter_map(|(origin, to)| {
            let from = self.source(origin)?;
            self.is_shared(from, to).then_some((from, to))
        });
        let shared = containers
            .chain(links.iter().map(|(from, to)| (from, to)))
            .collect::<Vec<_>>();
        loop {
            let mut changed = false;
            for &(from, to) in &shared {
                let sides = [from, to].map(|slot| kept.get(slot).cloned().unwrap_or_default());
                let both = sides[0].union(&sides[1]).copied().collect::<BTreeSet<_>>();
                for (slot, side) in [from, to].into_iter().zip(&sides) {
                    if side.len() != both.len() {
                        kept.insert(slot, both.clone());
                        changed = true;
                    }
                }
            }
            if !changed {
                return kept;
            }
        }
    }

    /// Each annotation that keeps more than it says: its module, its place, and the
    /// classes beside the type it names. Then the classes that some container keeps, none
    /// of which is in `left_out`.
    fn kept(
        &mut self,
        left_out: &BTreeSet<String>,
    ) -> (Vec<(usize, TextRange, Vec<String>)>, BTreeSet<String>) {
        self.measure();
        let mut links = self.links();
        self.flows.extend(
            links
                .iter()
                .map(|(from, to)| (Source::Slot(from.clone()).into(), to.clone())),
        );
        self.measure();
        links.extend(self.alias_links());
        let mut found = Vec::new();
        let mut contained = BTreeSet::new();
        for (slot, mut classes) in self.kept_by_slot(&links) {
            if self.is_container(slot) {
                classes.retain(|class| !left_out.contains(*class));
                // An `int` holds the members of an `IntEnum` whatever is asked.
                let typed = classes.iter().filter(|class| {
                    **class == INT || self.enums.get(**class).is_some_and(|base| *base != INT)
                });
                contained.extend(typed.copied().map(str::to_owned));
            }
            // Two classes may share the name of an attribute, or of a method, that one of
            // them declares.
            let has_namesakes = matches!(slot, Slot::Attribute(_) | Slot::Return(_));
            if has_namesakes || !self.declared.contains_key(slot) {
                let names = self.stores.get(slot).into_iter().flatten();
                let every = classes
                    .iter()
                    .copied()
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                found.extend(names.map(|(module, range)| (*module, *range, every.clone())));
            }
            for declared in self.declared.get(slot).into_iter().flatten() {
                for (name, range) in &declared.names {
                    // An `int` is the member of an `IntEnum` that is put in it, so
                    // one keeps nothing more, and a `float` keeps the `int`.
                    let held = |class: &&str| {
                        let data = self.enums.get(*class).copied();
                        let is_int = *class == INT || data == Some(INT);
                        if declared.classes.iter().any(|known| known == class) {
                            return None;
                        }
                        match name.as_str() {
                            "float" => is_int.then(|| INT.to_owned()),
                            "str" => (data == Some("str")).then(|| (*class).to_owned()),
                            _ => None,
                        }
                    };
                    let beside = classes
                        .iter()
                        .filter_map(held)
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect::<Vec<_>>();
                    if !beside.is_empty() {
                        found.push((declared.module, *range, beside));
                    }
                }
            }
        }
        (found, contained)
    }
}

impl Reader<'_> {
    /// What `name` stands for: another name where the module imports it as this one.
    fn unaliased<'name>(&'name self, name: &'name str) -> &'name str {
        let is_local = self.scopes.iter().any(|scope| scope.bound.contains(name));
        let known = self.aliases.get(name).filter(|_| !is_local);
        known.map_or(name, String::as_str)
    }

    /// The last name of `Color` or `shop.Color`, as the program declares it.
    fn declared_name<'name>(&'name self, expr: &'name Expr) -> Option<&'name str> {
        match expr {
            Expr::Name(name) => Some(self.unaliased(name.id.as_str())),
            other => last_name(other),
        }
    }

    /// The name `callee` is called by: that of a function, or of the variable or the
    /// container that holds one. A lambda has the one its place gives it.
    fn called_name(&self, callee: &Expr) -> Option<String> {
        match callee {
            Expr::Subscript(subscript) => self.called_name(&subscript.value),
            Expr::Lambda(lambda) => {
                let start = lambda.range.start().to_u32();
                Some(format!("<lambda {}:{start}>", self.module))
            }
            named => self.declared_name(named).map(str::to_owned),
        }
    }

    /// The `Enum` classes that `expr` may name: one, but where a class inherits what it
    /// is read from and several have such a class in them.
    fn enums_named(&self, expr: &Expr) -> Vec<String> {
        let Some(mut path) = path_of(expr) else {
            return Vec::new();
        };
        if let [head, ..] = path.as_mut_slice() {
            *head = self.unaliased(head);
        }
        // A class body sees what it declares itself.
        let around = (0..=self.classes.len()).rev().filter_map(|depth| {
            let outer = self.classes.get(..depth)?.iter().map(String::as_str);
            Some(
                outer
                    .chain(path.iter().copied())
                    .collect::<Vec<_>>()
                    .join("."),
            )
        });
        // The first names may be those of modules.
        let within = (1..path.len()).filter_map(|first| Some(path.get(first..)?.join(".")));
        if let Some(found) = around
            .chain(within)
            .find(|name| self.slots.enums.contains_key(name))
        {
            return vec![found];
        }
        let [_, .., last] = path.as_slice() else {
            return Vec::new();
        };
        let names = self.slots.enums.keys();
        names
            .filter(|name| name.rsplit('.').next() == Some(*last))
            .cloned()
            .collect()
    }

    /// What `annotation` declares.
    fn annotation(&self, annotation: &Expr) -> Declared {
        let mut declared = Declared {
            module: self.module,
            names: Vec::new(),
            classes: Vec::new(),
            depth: 0,
            is_open: false,
            named: Vec::new(),
        };
        let mut pending = vec![(annotation, 0_i8)];
        while let Some((expr, around)) = pending.pop() {
            match expr {
                Expr::Name(name) if matches!(name.id.as_str(), "int" | "str" | "float") => {
                    declared.names.push((name.id.to_string(), name.range));
                }
                Expr::Subscript(subscript) => {
                    let is_around = last_name(&subscript.value)
                        .is_some_and(|name| NO_CONTAINERS.contains(&name));
                    let depth = around.saturating_add(i8::from(!is_around));
                    declared.depth = declared.depth.max(depth.min(DEEPEST));
                    let named = self.declared_name(&subscript.value).map(str::to_owned);
                    declared.named.extend(named.map(|name| (name, around)));
                    // A callable's own parameters are no items of it.
                    if last_name(&subscript.value) != Some("Callable") {
                        pending.push((&subscript.slice, depth));
                    }
                }
                Expr::BinOp(union) => {
                    pending.extend([
                        (union.left.as_ref(), around),
                        (union.right.as_ref(), around),
                    ]);
                }
                Expr::Tuple(tuple) => {
                    pending.extend(tuple.elts.iter().map(|each| (each, around)));
                }
                other => {
                    let named = self.declared_name(other).map(str::to_owned);
                    let class = named.filter(|name| !SCALARS.contains(&name.as_str()));
                    declared.is_open |= class.is_some();
                    declared.named.extend(class.map(|name| (name, around)));
                }
            }
            declared.classes.extend(self.enums_named(expr));
        }
        declared
    }

    /// `Rows = Table[int]`, where `Table` is an alias.
    fn alias_of_alias<'a>(&self, stmt: &'a Stmt) -> Option<(&'a str, &'a Expr)> {
        let assign = stmt.as_assign_stmt()?;
        let [Expr::Name(target)] = assign.targets.as_slice() else {
            return None;
        };
        let base = self.declared_name(&assign.value.as_subscript_expr()?.value)?;
        let is_alias = self
            .slots
            .declared
            .contains_key(&Slot::Alias(base.to_owned()));
        is_alias.then(|| (target.id.as_str(), assign.value.as_ref()))
    }

    /// The slot of the entry `key` of a `TypedDict`, where one declares it.
    fn entry(&self, key: &Expr) -> Option<Slot> {
        let named = key.as_string_literal_expr()?.value.to_str();
        let is_declared = self.slots.keys.contains(named);
        is_declared.then(|| Slot::Attribute(named.to_owned()))
    }

    /// Where the entry `key` of a `TypedDict` comes from, seen from its value.
    fn entry_origin(&self, key: &Expr) -> Option<Origin> {
        self.entry(key).map(|slot| Source::Slot(slot).into())
    }

    /// The slot the name `name` reads.
    fn named(&self, name: &str) -> Slot {
        self.scopes
            .iter()
            .rev()
            .find(|scope| scope.bound.contains(name))
            .map_or_else(
                || Slot::Global(self.unaliased(name).to_owned()),
                |scope| Slot::Local(scope.id, name.to_owned()),
            )
    }

    /// Declare `slot` as `annotation` says.
    fn declare(&mut self, slot: Slot, annotation: &Expr) {
        if let Some(name) = slot.called_as() {
            self.declare_callables(name, annotation);
        }
        let declared = self.annotation(annotation);
        self.slots.declared.entry(slot).or_default().push(declared);
    }

    /// Declare what the functions that `annotation` holds take and answer, called by
    /// `name`: `handler: Callable[[int], bool]`.
    fn declare_callables(&mut self, name: &str, annotation: &Expr) {
        match annotation {
            Expr::Subscript(subscript) if last_name(&subscript.value) == Some("Callable") => {
                let Expr::Tuple(parts) = subscript.slice.as_ref() else {
                    return;
                };
                let [takes, answers] = parts.elts.as_slice() else {
                    return;
                };
                if let Expr::List(params) = takes {
                    for (index, param) in params.elts.iter().enumerate() {
                        self.declare(Slot::Position(name.to_owned(), index), param);
                    }
                }
                self.declare(Slot::Return(name.to_owned()), answers);
            }
            Expr::Subscript(subscript) => self.declare_callables(name, &subscript.slice),
            Expr::BinOp(union) => {
                self.declare_callables(name, &union.left);
                self.declare_callables(name, &union.right);
            }
            Expr::Tuple(tuple) => {
                for part in &tuple.elts {
                    self.declare_callables(name, part);
                }
            }
            _ => {}
        }
    }

    /// Put `value` in `slot`.
    fn store(&mut self, slot: &Slot, value: &Expr) {
        self.store_at(slot, value, 0);
    }

    /// Put `value` in `slot` within `level` more containers, or an item of it where that
    /// is negative.
    fn store_at(&mut self, slot: &Slot, value: &Expr, level: i8) {
        for origin in self.origins(value) {
            let flow = (origin.within(level), slot.clone());
            self.slots.flows.push(flow);
        }
        for item in self.shown_items(value) {
            self.slots.items.push((item, slot.clone()));
        }
    }

    /// Where the items come from that `expr` writes out: those of a display, and of what
    /// a function of Python makes of one.
    fn shown_items(&self, expr: &Expr) -> Vec<Origin> {
        let of_each = |exprs: &[Expr]| {
            let items = exprs.iter().flat_map(|item| self.shown_items(item));
            items.collect::<Vec<_>>()
        };
        match expr {
            Expr::List(_)
            | Expr::Tuple(_)
            | Expr::Set(_)
            | Expr::Dict(_)
            | Expr::ListComp(_)
            | Expr::SetComp(_)
            | Expr::DictComp(_)
            | Expr::Generator(_) => self.origins(expr),
            Expr::Call(call) => {
                let called = self.called_name(&call.func);
                let is_passing = called.is_some_and(|name| PASSING.contains(&name.as_str()));
                of_each(if is_passing {
                    &call.arguments.args
                } else {
                    &[]
                })
            }
            Expr::BinOp(operation) => [&operation.left, &operation.right]
                .into_iter()
                .flat_map(|side| self.shown_items(side))
                .collect(),
            Expr::If(choice) => [&choice.body, &choice.orelse]
                .into_iter()
                .flat_map(|side| self.shown_items(side))
                .collect(),
            Expr::BoolOp(either) => of_each(&either.values),
            Expr::Named(named) => self.shown_items(&named.value),
            _ => Vec::new(),
        }
    }

    /// Where the value of `expr` comes from.
    fn origins(&self, expr: &Expr) -> Vec<Origin> {
        let makes_container = match expr {
            Expr::Call(call) => {
                let made = self.called_name(&call.func);
                made.is_some_and(|name| CONTAINERS.contains(&name.as_str()))
            }
            other => is_container_display(other),
        };
        let new = makes_container.then(|| Origin::from(Source::New).within(1));
        self.followed_origins(expr).into_iter().chain(new).collect()
    }

    /// [`Self::origins`], less that of a new container.
    fn followed_origins(&self, expr: &Expr) -> Vec<Origin> {
        // The class itself stands for its members: it is called and iterated over.
        let classes = self.enums_named(expr);
        if !classes.is_empty() {
            return classes
                .into_iter()
                .map(|class| Source::Class(class).into())
                .collect();
        }
        match expr {
            Expr::NumberLiteral(number) if number.value.is_int() => {
                vec![Source::Class(INT.to_owned()).into()]
            }
            Expr::Name(name) => {
                let slot = self.named(name.id.as_str());
                let function = match &slot {
                    Slot::Global(called) if self.slots.functions.contains(called) => {
                        Some(Source::Function(called.clone()))
                    }
                    _ => None,
                };
                std::iter::once(Source::Slot(slot))
                    .chain(function)
                    .map(Origin::from)
                    .collect()
            }
            Expr::Lambda(_) => self
                .called_name(expr)
                .map(|name| Source::Function(name).into())
                .into_iter()
                .collect(),
            Expr::Attribute(attribute) => match self.enums_named(&attribute.value) {
                members if !members.is_empty() => members
                    .into_iter()
                    .map(|class| Source::Class(class).into())
                    .collect(),
                _ if matches!(attribute.attr.as_str(), "name" | "value")
                    && !self
                        .slots
                        .declared
                        .contains_key(&Slot::Attribute(attribute.attr.to_string())) =>
                {
                    Vec::new()
                }
                _ => {
                    let name = attribute.attr.to_string();
                    let function = self
                        .slots
                        .functions
                        .contains(&name)
                        .then(|| Source::Function(name.clone()));
                    std::iter::once(Source::Slot(Slot::Attribute(name)))
                        .chain(function)
                        .map(Origin::from)
                        .collect()
                }
            },
            Expr::Call(call) => self.call_origins(call),
            // `xs[1:]` is another container of the same items.
            Expr::Subscript(subscript) if subscript.slice.is_slice_expr() => {
                self.origins(&subscript.value)
            }
            Expr::Subscript(subscript) => {
                let items = self.origins_at(&subscript.value, -1).into_iter();
                items.chain(self.entry_origin(&subscript.slice)).collect()
            }
            Expr::If(choice) => [&choice.body, &choice.orelse]
                .into_iter()
                .flat_map(|side| self.origins(side))
                .collect(),
            Expr::BoolOp(either) => self.all_origins(&either.values),
            Expr::Named(named) => self.origins(&named.value),
            Expr::Starred(starred) => self.origins_at(&starred.value, -1),
            Expr::Await(awaited) => self.origins(&awaited.value),
            Expr::BinOp(operation) => [&operation.left, &operation.right]
                .into_iter()
                .flat_map(|side| self.item_origins(side))
                .collect(),
            Expr::List(list) => self.item_values(&list.elts),
            Expr::Tuple(tuple) => self.item_values(&tuple.elts),
            Expr::Set(set) => self.item_values(&set.elts),
            Expr::Dict(dict) => dict
                .items
                .iter()
                .flat_map(|item| {
                    let parts = item.key.iter().chain([&item.value]);
                    let entry = item.key.as_ref().and_then(|key| self.entry_origin(key));
                    let origins = parts.flat_map(|part| self.origins(part)).chain(entry);
                    origins.map(|origin| origin.within(1))
                })
                .collect(),
            Expr::ListComp(made) => self.origins_at(&made.elt, 1),
            Expr::SetComp(made) => self.origins_at(&made.elt, 1),
            Expr::Generator(made) => self.origins_at(&made.elt, 1),
            Expr::DictComp(made) => {
                let key = made.key.iter().flat_map(|key| self.origins_at(key, 1));
                key.chain(self.origins_at(&made.value, 1)).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Where the items of `expr` come from, where it is a container: an operator
    /// makes another number or text of two, and holds the items of two lists.
    fn item_origins(&self, expr: &Expr) -> Vec<Origin> {
        let origins = self.origins(expr).into_iter();
        if expr.is_name_expr() || expr.is_attribute_expr() || expr.is_call_expr() {
            let items = |origin: Origin| match origin.source {
                Source::Slot(slot) | Source::Items(slot) => Some(Origin {
                    source: Source::Items(slot),
                    level: origin.level,
                }),
                Source::Class(_) | Source::Function(_) | Source::New => None,
            };
            return origins.filter_map(items).collect();
        }
        let is_made = is_container_display(expr) || expr.is_bin_op_expr();
        origins.filter(|_| is_made).collect()
    }

    /// Where the value of `expr` comes from, within `level` more containers.
    fn origins_at(&self, expr: &Expr, level: i8) -> Vec<Origin> {
        let origins = self.origins(expr).into_iter();
        origins.map(|origin| origin.within(level)).collect()
    }

    /// Where a container of the values of `exprs` comes from.
    fn item_values(&self, exprs: &[Expr]) -> Vec<Origin> {
        let values = exprs.iter();
        values.flat_map(|expr| self.origins_at(expr, 1)).collect()
    }

    /// Where the values of `exprs` come from.
    fn all_origins(&self, exprs: &[Expr]) -> Vec<Origin> {
        exprs.iter().flat_map(|expr| self.origins(expr)).collect()
    }

    /// Where the answer of `call` comes from.
    fn call_origins(&self, call: &ruff_python_ast::ExprCall) -> Vec<Origin> {
        let Some(called) = self.called_name(&call.func) else {
            return Vec::new();
        };
        let name = called.as_str();
        let classes = self.enums_named(&call.func);
        if !classes.is_empty() {
            return classes
                .into_iter()
                .map(|class| Source::Class(class).into())
                .collect();
        }
        let given = &call.arguments.args;
        let mut origins = vec![Source::Slot(Slot::Return(name.to_owned())).into()];
        if name == "len" || name == INT {
            origins.push(Source::Class(INT.to_owned()).into());
        }
        if PASSING.contains(&name) {
            // These answer an item of what they are given, or items beside others.
            let level = match (name, given.len()) {
                ("next", _) | ("max" | "min", 1) => -1,
                ("zip" | "enumerate", _) => 1,
                _ => 0,
            };
            let values = given.iter();
            origins.extend(values.flat_map(|value| self.origins_at(value, level)));
        }
        // What a function that is passed answers.
        if matches!(name, "map" | "reduce" | "accumulate") {
            let level = i8::from(name != "reduce");
            let passed = given.iter().filter_map(|value| self.called_name(value));
            let answers = passed.map(|function| Origin::from(Source::Slot(Slot::Return(function))));
            origins.extend(answers.map(|answer| answer.within(level)));
        }
        if matches!(name, "filter" | "reduce" | "accumulate") {
            let level = i8::from(name != "reduce").saturating_sub(1);
            let values = given.iter();
            origins.extend(values.flat_map(|value| self.origins_at(value, level)));
        }
        if let Expr::Attribute(method) = call.func.as_ref()
            && READING.contains(&name)
        {
            let level = match name {
                "get" | "pop" | "popleft" | "setdefault" => -1,
                "items" => 1,
                _ => 0,
            };
            origins.extend(self.origins_at(&method.value, level));
            origins.extend(self.all_origins(given));
            origins.extend(given.first().and_then(|key| self.entry_origin(key)));
        }
        origins
    }

    /// Ask `question` of the slots that `expr` reads.
    fn ask(&mut self, expr: &Expr, question: &Asked) {
        for origin in self.origins(expr) {
            if let Source::Slot(slot) | Source::Items(slot) = origin.source {
                self.slots.asked.insert((slot, question.clone()));
            }
        }
        if *question == Asked::Items {
            for origin in self.shown_items(expr) {
                if let Source::Slot(slot) | Source::Items(slot) = origin.source {
                    self.slots.asked.insert((slot, Asked::Item));
                }
            }
        }
    }

    /// Ask whether `expr` is an instance of what `classes` names.
    fn ask_class(&mut self, expr: &Expr, classes: &Expr) {
        match classes {
            Expr::Tuple(tuple) => {
                for class in &tuple.elts {
                    self.ask_class(expr, class);
                }
            }
            Expr::BinOp(union) => {
                self.ask_class(expr, &union.left);
                self.ask_class(expr, &union.right);
            }
            class => {
                let int = (last_name(class) == Some(INT)).then(|| INT.to_owned());
                for name in self.enums_named(class).into_iter().chain(int) {
                    self.ask(expr, &Asked::Class(name));
                }
            }
        }
    }

    /// Ask what `pattern` asks of `subject`.
    fn ask_pattern(&mut self, subject: &Expr, pattern: &Pattern) {
        match pattern {
            Pattern::MatchClass(class) => self.ask_class(subject, &class.cls),
            Pattern::MatchAs(named) => {
                if let Some(inner) = &named.pattern {
                    self.ask_pattern(subject, inner);
                }
            }
            Pattern::MatchOr(either) => {
                for inner in &either.patterns {
                    self.ask_pattern(subject, inner);
                }
            }
            _ => {}
        }
    }

    /// Put `value` in what `target` names, within `level` more containers, or an item of
    /// it where that is negative.
    fn assign(&mut self, target: &Expr, value: &Expr, level: i8) {
        let slot = match target {
            Expr::Name(name) => self.named(name.id.as_str()),
            Expr::Attribute(attribute) => Slot::Attribute(attribute.attr.to_string()),
            Expr::Subscript(subscript) if subscript.slice.is_slice_expr() => {
                return self.assign(&subscript.value, value, level);
            }
            Expr::Subscript(subscript) => {
                if let Some(entry) = self.entry(&subscript.slice) {
                    self.store_at(&entry, value, level);
                }
                let around = level.saturating_add(1);
                self.assign(&subscript.value, value, around);
                self.put_item(&subscript.value, value);
                self.put_item(&subscript.value, &subscript.slice);
                // The key of a dict is an item of it.
                self.assign(&subscript.value, &subscript.slice, 1);
                return;
            }
            Expr::Starred(starred) => {
                return self.assign(&starred.value, value, level.saturating_add(1));
            }
            Expr::Tuple(tuple) => return self.assign_each(&tuple.elts, value, level),
            Expr::List(list) => return self.assign_each(&list.elts, value, level),
            _ => return,
        };
        self.store_at(&slot, value, level);
        let place = (self.module, target.range());
        self.slots.stores.entry(slot).or_default().push(place);
    }

    /// Put `value` in the container `target` names, as an item of it.
    fn put_item(&mut self, target: &Expr, value: &Expr) {
        let slot = match target {
            Expr::Name(name) => self.named(name.id.as_str()),
            Expr::Attribute(attribute) => Slot::Attribute(attribute.attr.to_string()),
            Expr::Subscript(inner) => {
                self.put_item(&inner.value, value);
                match self.entry(&inner.slice) {
                    Some(entry) => entry,
                    None => return,
                }
            }
            _ => return,
        };
        for origin in self.origins(value) {
            self.slots.items.push((origin, slot.clone()));
        }
    }

    /// Put the items of `value` in what `targets` name, each its own where `value`
    /// is written out.
    fn assign_each(&mut self, targets: &[Expr], value: &Expr, level: i8) {
        if level == 0
            && let Expr::Tuple(given) = value
            && given.elts.len() == targets.len()
            && !targets.iter().chain(&given.elts).any(Expr::is_starred_expr)
        {
            for (target, item) in targets.iter().zip(&given.elts) {
                self.assign(target, item, 0);
            }
            return;
        }
        for target in targets {
            self.assign(target, value, level.saturating_sub(1));
        }
    }

    /// Declare the parameters of the function `function`, whose body is the scope
    /// `id`, a method when `is_method`.
    fn parameters(
        &mut self,
        (function, id): (&str, usize),
        parameters: &Parameters,
        is_method: bool,
    ) {
        // A constructor is called by the name of its class.
        let called = match self.classes.last() {
            Some(class) if function == "__init__" => class.clone(),
            _ => function.to_owned(),
        };
        let positional = parameters.posonlyargs.iter().chain(&parameters.args);
        for (index, given) in positional.clone().chain(&parameters.kwonlyargs).enumerate() {
            let name = given.parameter.name.to_string();
            let local = Slot::Local(id, name.clone());
            let named = Slot::Param(called.clone(), name);
            let mut sides = vec![named];
            if index < positional.clone().count()
                && let Some(place) = index.checked_sub(usize::from(is_method))
            {
                sides.push(Slot::Position(called.clone(), place));
            }
            if let Some(annotation) = given.parameter.annotation.as_deref() {
                // One annotation declares the parameter and the local it is.
                for slot in sides.iter().chain([&local]) {
                    self.declare(slot.clone(), annotation);
                }
            }
            for way in [Passing::Starred, Passing::Spread] {
                let items = Origin::from(Source::Slot(Slot::Given(called.clone(), way)));
                self.slots.flows.push((items.within(-1), local.clone()));
            }
            for slot in &sides {
                let whole = Source::Slot(slot.clone()).into();
                self.slots.flows.push((whole, local.clone()));
                if let Some(default) = given.default.as_deref() {
                    self.store(slot, default);
                }
            }
        }
        let rests = [
            (&parameters.vararg, [Passing::Placed, Passing::Starred]),
            (&parameters.kwarg, [Passing::Named, Passing::Spread]),
        ];
        for (collector, ways) in rests {
            let Some(rest) = collector else {
                continue;
            };
            let local = Slot::Local(id, rest.name.to_string());
            if let Some(annotation) = rest.annotation.as_deref() {
                let mut declared = self.annotation(annotation);
                declared.depth = declared.depth.saturating_add(1);
                self.slots
                    .declared
                    .entry(local.clone())
                    .or_default()
                    .push(declared);
            }
            for (way, level) in ways.into_iter().zip([1, 0]) {
                let given = Origin::from(Source::Slot(Slot::Given(called.clone(), way)));
                self.slots.flows.push((given.within(level), local.clone()));
            }
        }
    }

    /// Put the arguments of `call` in the parameters of `name`.
    fn given_to(&mut self, name: &str, call: &ruff_python_ast::ExprCall) {
        for (index, argument) in call.arguments.args.iter().enumerate() {
            let way = if argument.is_starred_expr() {
                Passing::Starred
            } else {
                Passing::Placed
            };
            self.store(&Slot::Given(name.to_owned(), way), argument);
            self.store(&Slot::Position(name.to_owned(), index), argument);
        }
        for keyword in &call.arguments.keywords {
            if let Some(param) = &keyword.arg {
                self.store(
                    &Slot::Param(name.to_owned(), param.to_string()),
                    &keyword.value,
                );
            }
            let way = if keyword.arg.is_some() {
                Passing::Named
            } else {
                Passing::Spread
            };
            self.store(&Slot::Given(name.to_owned(), way), &keyword.value);
        }
    }

    /// Put the arguments of `call` where its function takes them.
    fn arguments(&mut self, call: &ruff_python_ast::ExprCall) {
        let Some(name) = self.called_name(&call.func) else {
            return;
        };
        self.passed_functions(&name, call);
        // `super().__init__(level)` makes the instance its bases make.
        let bases = self
            .method_of
            .as_ref()
            .filter(|_| name == "__init__")
            .and_then(|class| self.slots.classes.get(class))
            .and_then(|made| made.last());
        for base in bases.map_or_else(Vec::new, |made| made.bases.clone()) {
            self.given_to(&base, call);
        }
        self.given_to(&name, call);
        if let Expr::Attribute(method) = call.func.as_ref()
            && STORING.contains(&name.as_str())
        {
            let is_item = !matches!(name.as_str(), "extend" | "update");
            for argument in &call.arguments.args {
                self.assign(&method.value, argument, i8::from(is_item));
                if is_item {
                    self.put_item(&method.value, argument);
                }
            }
        }
        let first = call.arguments.args.first();
        match (name.as_str(), first, call.arguments.args.get(1)) {
            ("isinstance", Some(tested), Some(classes)) => self.ask_class(tested, classes),
            ("type", Some(asked), _) => self.ask(asked, &Asked::Type),
            ("repr" | "ascii" | "id", Some(asked), _) => self.ask(asked, &Asked::Object),
            ("print" | "str" | "format", _, _) => {
                for shown in &call.arguments.args {
                    self.ask(shown, &Asked::Items);
                }
            }
            _ => {}
        }
    }
}

impl Reader<'_> {
    /// Put the items a function of Python passes to the function it is given where
    /// that one takes them: `map(kind, values)`, `sorted(values, key=weight)`.
    fn passed_functions(&mut self, name: &str, call: &ruff_python_ast::ExprCall) {
        let given = &call.arguments.args;
        let key = call.arguments.keywords.iter().find(|keyword| {
            keyword
                .arg
                .as_ref()
                .is_some_and(|arg| arg.as_str() == "key")
        });
        if let Some(function) = key.and_then(|keyword| self.called_name(&keyword.value)) {
            let slot = Slot::Position(function, 0);
            match (name, call.func.as_ref()) {
                ("sort", Expr::Attribute(method)) => self.store_at(&slot, &method.value, -1),
                ("sorted" | "min" | "max" | "groupby", _) => {
                    for items in given {
                        self.store_at(&slot, items, -1);
                    }
                }
                _ => {}
            }
        }
        let [passed, items @ ..] = &**given else {
            return;
        };
        let Some(function) = self.called_name(passed) else {
            return;
        };
        match name {
            "map" | "filter" => {
                for (index, item) in items.iter().enumerate() {
                    self.store_at(&Slot::Position(function.clone(), index), item, -1);
                }
            }
            "reduce" => {
                let answer = Source::Slot(Slot::Return(function.clone())).into();
                let total = Slot::Position(function.clone(), 0);
                self.slots.flows.push((answer, total.clone()));
                for item in items {
                    self.store_at(&total, item, -1);
                    self.store_at(&Slot::Position(function.clone(), 1), item, -1);
                }
            }
            _ => {}
        }
    }

    /// Read the lambda `written`, a function whose body is its answer.
    fn lambda(&mut self, written: &ruff_python_ast::ExprLambda, name: String) {
        self.functions = self.functions.saturating_add(1);
        let id = self.functions;
        let mut bound = HashSet::new();
        for (index, param) in written
            .parameters
            .iter()
            .flat_map(|params| params.iter())
            .enumerate()
        {
            let local = param.name().to_string();
            let place = Source::Slot(Slot::Position(name.clone(), index));
            self.slots
                .flows
                .push((place.into(), Slot::Local(id, local.clone())));
            bound.insert(local);
        }
        self.scopes.push(Scope {
            id,
            name: name.clone(),
            bound,
        });
        self.store(&Slot::Return(name), &written.body);
        self.visit_expr(&written.body);
        self.scopes.pop();
    }
}

/// The field that `member`, a statement of a class, declares for its instances.
fn annotated_field(member: &Stmt) -> Option<String> {
    let Stmt::AnnAssign(field) = member else {
        return None;
    };
    let kind = match field.annotation.as_ref() {
        Expr::Subscript(subscript) => last_name(&subscript.value),
        named => last_name(named),
    };
    let name = field_name(&field.target)?;
    (kind != Some("ClassVar")).then(|| name.to_owned())
}

/// The name a class body gives the field it declares as `target`: a key of a
/// `TypedDict` made by a call is written as text.
fn field_name(target: &Expr) -> Option<&str> {
    match target {
        Expr::Name(name) => Some(name.id.as_str()),
        Expr::StringLiteral(key) => Some(key.value.to_str()),
        _ => None,
    }
}

/// The names `body` binds, those of the functions in it aside.
fn bound_names(parameters: &Parameters, body: &[Stmt]) -> HashSet<String> {
    /// Collects the names stored to.
    struct Bound(HashSet<String>, HashSet<String>);
    impl<'a> Visitor<'a> for Bound {
        fn visit_stmt(&mut self, stmt: &'a Stmt) {
            match stmt {
                Stmt::FunctionDef(_) | Stmt::ClassDef(_) => {}
                Stmt::Global(outer) => self.1.extend(outer.names.iter().map(ToString::to_string)),
                Stmt::Nonlocal(outer) => {
                    self.1.extend(outer.names.iter().map(ToString::to_string));
                }
                _ => walk_stmt(self, stmt),
            }
        }
        fn visit_expr(&mut self, expr: &'a Expr) {
            if let Expr::Name(name) = expr
                && name.ctx.is_store()
            {
                self.0.insert(name.id.to_string());
            }
            walk_expr(self, expr);
        }
    }
    let mut bound = Bound(HashSet::new(), HashSet::new());
    bound.visit_body(body);
    let names = parameters.iter().map(|param| param.name().to_string());
    names
        .chain(bound.0.into_iter().filter(|name| !bound.1.contains(name)))
        .collect()
}

impl<'a> Visitor<'a> for Reader<'_> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        let is_outermost = self.scopes.is_empty() && self.classes.is_empty();
        if let Some((name, value)) = ModuleBuilder::type_alias_parts(stmt)
            .or_else(|| self.alias_of_alias(stmt))
            .filter(|_| is_outermost)
        {
            self.declare(Slot::Alias(name.to_owned()), value);
        }
        match stmt {
            Stmt::ClassDef(class) => {
                let bases = class
                    .bases()
                    .iter()
                    .filter_map(|base| self.declared_name(base))
                    .map(str::to_owned)
                    .collect();
                let init = class.body.iter().find_map(|member| match member {
                    Stmt::FunctionDef(function) if function.name.as_str() == "__init__" => {
                        Some(function)
                    }
                    _ => None,
                });
                let params = init.map_or_else(
                    || class.body.iter().filter_map(annotated_field).collect(),
                    |function| {
                        let taken = function.parameters.iter_non_variadic_params().skip(1);
                        taken.map(|param| param.name().to_string()).collect()
                    },
                );
                let made = Constructed {
                    bases,
                    params,
                    has_init: init.is_some(),
                };
                self.slots
                    .classes
                    .entry(class.name.to_string())
                    .or_default()
                    .push(made);
                self.classes.push(class.name.to_string());
                walk_stmt(self, stmt);
                self.classes.pop();
                return;
            }
            Stmt::FunctionDef(function) => {
                let is_static = function
                    .decorator_list
                    .iter()
                    .any(|decorator| last_name(&decorator.expression) == Some("staticmethod"));
                let is_method = !self.classes.is_empty() && !is_static;
                self.functions = self.functions.saturating_add(1);
                let id = self.functions;
                let name = function.name.to_string();
                self.parameters((&name, id), &function.parameters, is_method);
                if let Some(annotation) = function.returns.as_deref() {
                    self.declare(Slot::Return(name.clone()), annotation);
                    // A property is read as an attribute.
                    self.declare(Slot::Attribute(name.clone()), annotation);
                } else {
                    let place = (self.module, function.name.range);
                    let answers = Slot::Return(name.clone());
                    self.slots.stores.entry(answers).or_default().push(place);
                }
                let answer = Source::Slot(Slot::Return(name.clone()));
                self.slots
                    .flows
                    .push((answer.into(), Slot::Attribute(name.clone())));
                let bound = bound_names(&function.parameters, &function.body);
                self.scopes.push(Scope { id, name, bound });
                let classes = std::mem::take(&mut self.classes);
                let nested_in = self.method_of.clone();
                if let Some(class) = classes.last() {
                    self.method_of = Some(class.clone());
                }
                self.visit_body(&function.body);
                self.method_of = nested_in;
                self.classes = classes;
                self.scopes.pop();
                return;
            }
            Stmt::Return(answer) => {
                if let (Some(value), Some(scope)) = (&answer.value, self.scopes.last()) {
                    let slot = Slot::Return(scope.name.clone());
                    self.store(&slot, value);
                }
            }
            Stmt::Assign(assign) => {
                for target in &assign.targets {
                    self.assign(target, &assign.value, 0);
                }
            }
            Stmt::AnnAssign(assign) => {
                let target = assign.target.as_ref();
                let slots = match (target, field_name(target), self.classes.last()) {
                    // A field of a class, and a parameter of a dataclass.
                    (_, Some(name), Some(class)) => vec![
                        Slot::Attribute(name.to_owned()),
                        Slot::Param(class.clone(), name.to_owned()),
                    ],
                    (_, Some(name), None) => vec![self.named(name)],
                    (Expr::Attribute(attribute), ..) => {
                        vec![Slot::Attribute(attribute.attr.to_string())]
                    }
                    _ => Vec::new(),
                };
                for slot in &slots {
                    self.declare(slot.clone(), &assign.annotation);
                    if let Some(value) = &assign.value {
                        self.store(slot, value);
                    }
                }
                if let [attribute, param] = slots.as_slice() {
                    let given = Source::Slot(param.clone());
                    self.slots.flows.push((given.into(), attribute.clone()));
                }
                if let Some(value) = &assign.value {
                    self.visit_expr(value);
                }
                return;
            }
            Stmt::AugAssign(assign) => self.assign(&assign.target, &assign.value, 0),
            Stmt::For(each) => self.assign(&each.target, &each.iter, -1),
            Stmt::Match(matched) => {
                for case in &matched.cases {
                    self.ask_pattern(&matched.subject, &case.pattern);
                }
            }
            _ => {}
        }
        walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Call(call) => {
                self.arguments(call);
            }
            Expr::Lambda(lambda) => {
                if let Some(name) = self.called_name(expr) {
                    self.lambda(lambda, name);
                }
                return;
            }
            Expr::Named(named) => self.assign(&named.target, &named.value, 0),
            Expr::Yield(given) => {
                if let (Some(value), Some(scope)) = (&given.value, self.scopes.last()) {
                    let slot = Slot::Return(scope.name.clone());
                    self.store_at(&slot, value, 1);
                }
            }
            Expr::YieldFrom(given) => {
                if let Some(scope) = self.scopes.last() {
                    let slot = Slot::Return(scope.name.clone());
                    self.store(&slot, &given.value);
                }
            }
            Expr::Compare(compared) => {
                if compared
                    .ops
                    .iter()
                    .any(|op| matches!(op, CmpOp::Is | CmpOp::IsNot))
                {
                    let sides =
                        std::iter::once(compared.first_operand()).chain(compared.comparators());
                    if !sides.clone().any(Expr::is_none_literal_expr) {
                        for side in sides {
                            self.ask(side, &Asked::Object);
                        }
                    }
                }
            }
            Expr::FString(text) => {
                for shown in text
                    .value
                    .elements()
                    .filter_map(|part| part.as_interpolation())
                {
                    let is_repr = !matches!(
                        shown.conversion,
                        ruff_python_ast::ConversionFlag::None
                            | ruff_python_ast::ConversionFlag::Str
                    );
                    let question = if is_repr { Asked::Object } else { Asked::Items };
                    self.ask(&shown.expression, &question);
                }
            }
            Expr::Dict(display) => {
                for item in &display.items {
                    let entry = item.key.as_ref().and_then(|key| self.entry(key));
                    if let Some(entry) = entry {
                        self.store(&entry, &item.value);
                    }
                }
            }
            Expr::ListComp(made) => self.comprehension(&made.generators),
            Expr::SetComp(made) => self.comprehension(&made.generators),
            Expr::DictComp(made) => self.comprehension(&made.generators),
            Expr::Generator(made) => self.comprehension(&made.generators),
            _ => {}
        }
        walk_expr(self, expr);
    }
}

impl Reader<'_> {
    /// Put the items each `for` of a comprehension walks in its target.
    fn comprehension(&mut self, generators: &[ruff_python_ast::Comprehension]) {
        for each in generators {
            self.assign(&each.target, &each.iter, -1);
        }
    }
}
