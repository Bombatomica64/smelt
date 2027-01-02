//! A name of its own for every class of a program.
//!
//! ```py
//! # shop.py                      # stock.py
//! class Order: ...               from shop import Order as ShopOrder
//!                                class Order(ShopOrder): ...
//! ```
//!
//! The crate the program becomes has one struct per name, and everything that
//! is known of a class is known by its name. So where several modules declare a
//! class of one name, each of them but the last gets another
//! (`Order_1`, the rule TypeScript's classes follow in `manifest_type_renames`), and
//! the text of every module says so before anything reads it: the class, the
//! imports, `shop.Order`, quoted annotations. Type inference, the survey of the
//! program's classes and the lowering then all see two different names.
//!
//! What a reader sees is what was written: positions go back through
//! [`ModuleText::written_range`], and names through [`DistinctClasses::shown_name`].

#![expect(
    clippy::redundant_pub_crate,
    reason = "the lowering reads the texts through the types of this private module"
)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use ruff_python_ast::visitor::{
    Visitor, walk_except_handler, walk_expr, walk_pattern, walk_stmt, walk_type_param,
};
use ruff_python_ast::{
    Comprehension, ExceptHandler, Expr, ExprContext, ModModule, Parameters, Pattern, Stmt,
    StmtClassDef, StmtFunctionDef, StmtImportFrom, StringLiteral, TypeParam, TypeParams,
};
use ruff_text_size::{Ranged, TextRange, TextSize};

/// The new name of each class that a module declares and another one too.
type ClassRenames = HashMap<String, String>;

/// One module of a program.
#[derive(Debug, Clone)]
pub struct ProgramModule<'source> {
    /// Its path.
    pub path: String,
    /// The name it is imported by, when it has one.
    pub name: Option<String>,
    /// Its text.
    pub source: &'source str,
}

/// The classes the module `source` declares at its top level, in source order.
fn declared_class_names(source: &str) -> Vec<String> {
    let Ok(parsed) = ruff_python_parser::parse_module(source) else {
        return Vec::new();
    };
    let mut declared = Vec::new();
    top_level_classes(&parsed.syntax().body, &mut declared);
    let mut seen = HashSet::new();
    declared.retain(|name| seen.insert(name.clone()));
    declared
}

/// The new names of the classes of `modules`, module by module. The last module
/// that declares a class keeps its name, the ones before it get a number; the
/// name so made is one that no module has in its text. A name in `taken` is a
/// type's of another language, which keeps it, as a builtin exception does: what
/// the runtime raises has that name.
fn renames_of(modules: &[ProgramModule<'_>], taken: &HashSet<String>) -> Vec<ClassRenames> {
    let declared = modules
        .iter()
        .map(|module| declared_class_names(module.source))
        .collect::<Vec<_>>();
    let is_taken = |name: &str| {
        taken.contains(name) || smelt_stdlib::py_exceptions::builtin_exception_chain(name).is_some()
    };
    let mut totals = HashMap::<&str, usize>::new();
    for name in declared.iter().flatten() {
        let total = totals
            .entry(name)
            .or_insert_with(|| usize::from(is_taken(name)));
        *total = total.saturating_add(1);
    }
    let mut seen = HashMap::<&str, usize>::new();
    let mut renames = Vec::new();
    for names in &declared {
        let mut own = ClassRenames::new();
        for name in names {
            let total = totals.get(name.as_str()).copied().unwrap_or_default();
            let ordinal = seen.entry(name).or_default();
            *ordinal = ordinal.saturating_add(1);
            if total == 1 {
                continue;
            }
            let mut given = name.clone();
            if *ordinal < total {
                given = format!("{name}_{ordinal}");
                while is_taken(&given)
                    || modules.iter().any(|module| module.source.contains(&given))
                {
                    given.push('_');
                }
            }
            own.insert(name.clone(), given);
        }
        renames.push(own);
    }
    renames
}

/// Adds the classes of `stmts` and of the branches among them.
fn top_level_classes(stmts: &[Stmt], declared: &mut Vec<String>) {
    for stmt in stmts {
        match stmt {
            Stmt::ClassDef(class) => declared.push(class.name.to_string()),
            Stmt::If(branch) => {
                top_level_classes(&branch.body, declared);
                for clause in &branch.elif_else_clauses {
                    top_level_classes(&clause.body, declared);
                }
            }
            Stmt::Try(attempt) => {
                top_level_classes(&attempt.body, declared);
                for ExceptHandler::ExceptHandler(handler) in &attempt.handlers {
                    top_level_classes(&handler.body, declared);
                }
                top_level_classes(&attempt.orelse, declared);
            }
            _ => {}
        }
    }
}

/// `range` of a text that starts at `base`.
fn shifted(range: TextRange, base: TextSize) -> TextRange {
    range.checked_add(base).unwrap_or(range)
}

/// `name` of `name` and of `module.name`.
fn last_part(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Name(name) => Some(name.id.as_str()),
        Expr::Attribute(attribute) => Some(attribute.attr.as_str()),
        _ => None,
    }
}

/// The text of a module with the new names in it.
#[derive(Debug, Clone, Default)]
pub(crate) struct ModuleText {
    /// The text.
    text: String,
    /// The names replaced, in order.
    changes: Vec<Change>,
}

/// One name replaced by another.
#[derive(Debug, Clone, Copy)]
struct Change {
    /// The new name's range in the new text.
    range: TextRange,
    /// The written name's range in the source.
    written: TextRange,
}

impl ModuleText {
    /// `source` with each range of `edits` replaced.
    fn new(source: &str, edits: &BTreeMap<TextSize, (TextRange, String)>) -> Self {
        let mut text = String::with_capacity(source.len());
        let mut changes = Vec::new();
        let mut copied = TextSize::default();
        for (written, name) in edits.values() {
            text.push_str(&source[TextRange::new(copied, written.start())]);
            let start = TextSize::of(text.as_str());
            text.push_str(name);
            changes.push(Change {
                range: TextRange::at(start, TextSize::of(name.as_str())),
                written: *written,
            });
            copied = written.end();
        }
        text.push_str(&source[usize::from(copied)..]);
        Self { text, changes }
    }

    /// The range of the source that `range` of the new text stands for.
    pub(crate) fn written_range(&self, range: TextRange) -> TextRange {
        let start = self.written_offset(range.start());
        TextRange::new(start, self.written_offset(range.end()).max(start))
    }

    /// The place in the source of `offset` in the new text: inside a new name,
    /// the end of the written one at most.
    fn written_offset(&self, offset: TextSize) -> TextSize {
        let before = self
            .changes
            .partition_point(|change| change.range.start() <= offset);
        let Some(change) = before
            .checked_sub(1)
            .and_then(|index| self.changes.get(index))
        else {
            return offset;
        };
        // Past the new name the texts are the same.
        let (from, given) = match offset.checked_sub(change.range.end()) {
            Some(beyond) => return change.written.end().checked_add(beyond).unwrap_or(offset),
            None => (change.written.start(), change.range.start()),
        };
        offset
            .checked_sub(given)
            .and_then(|inside| from.checked_add(inside))
            .map_or(from, |place| place.min(change.written.end()))
    }
}

/// The new names of a program's classes and the texts that use them. Empty for
/// a program without two classes of one name.
#[derive(Debug, Default)]
pub struct DistinctClasses {
    /// The source and the new text of each module that names such a class, by
    /// its path.
    texts: BTreeMap<String, (String, ModuleText)>,
    /// The written name of each new one.
    written: BTreeMap<String, String>,
}

impl DistinctClasses {
    /// Give each class of the program `modules`, in the order they are lowered,
    /// a name no other one has, nor a type of another language, whose names are
    /// `taken`. A module that does not parse stays as it is:
    /// its lowering reports the error.
    #[must_use]
    pub fn of_program(modules: &[ProgramModule<'_>], taken: &HashSet<String>) -> Self {
        let renames = renames_of(modules, taken);
        if renames.iter().all(HashMap::is_empty) {
            return Self::default();
        }
        let program = ProgramNames::read(modules, &renames);
        let mut texts = BTreeMap::new();
        for (place, module) in modules.iter().enumerate() {
            let edits = program.edits_of(place);
            if !edits.is_empty() {
                let text = ModuleText::new(module.source, &edits);
                texts.insert(module.path.clone(), (module.source.to_owned(), text));
            }
        }
        let written = renames
            .iter()
            .flatten()
            .filter(|(source_name, name)| source_name != name)
            .map(|(source_name, name)| (name.clone(), source_name.clone()))
            .collect();
        Self { texts, written }
    }

    /// The text to read for the module at `path`, whose source is `source`.
    #[must_use]
    pub fn text_of<'text>(&'text self, path: &str, source: &'text str) -> &'text str {
        self.changed_text(path, source)
            .map_or(source, |text| text.text.as_str())
    }

    /// The new text of the module at `path`, when it is not its source.
    pub(crate) fn changed_text(&self, path: &str, source: &str) -> Option<&ModuleText> {
        self.texts
            .get(path)
            .filter(|(known, _)| known == source)
            .map(|(_, text)| text)
    }

    /// The name that the source gives the class `class`, without the classes
    /// around it.
    pub(crate) fn shown_name<'name>(&'name self, class: &'name str) -> &'name str {
        let bare = class.rsplit('.').next().unwrap_or(class);
        self.written.get(bare).map_or(bare, String::as_str)
    }

    /// The `__name__` of the class `class`, or its `__qualname__` when
    /// `qualified`.
    pub(crate) fn printed_name(&self, class: &str, qualified: bool) -> String {
        if qualified {
            self.qualified_name(class)
        } else {
            self.shown_name(class).to_owned()
        }
    }

    /// The qualified name that the source gives the class `class`, when it has
    /// a new one.
    pub(crate) fn written_name(&self, class: &str) -> Option<String> {
        let (outer, inner) = class
            .split_once('.')
            .map_or((class, None), |(outer, inner)| (outer, Some(inner)));
        let written = self.written.get(outer)?;
        Some(inner.map_or_else(|| written.clone(), |rest| format!("{written}.{rest}")))
    }

    /// The qualified name that the source gives the class `class`.
    pub(crate) fn qualified_name(&self, class: &str) -> String {
        self.written_name(class).unwrap_or_else(|| class.to_owned())
    }

    /// `message` with the names that the source has.
    pub(crate) fn shown_message(&self, message: &str) -> Option<String> {
        let mut shown = message.to_owned();
        // `Order_10` before `Order_1`, which starts it.
        for (name, written) in self.written.iter().rev() {
            shown = shown.replace(name.as_str(), written);
        }
        (shown != message).then_some(shown)
    }
}

/// What a name stands for.
#[derive(Debug, Clone)]
enum Target {
    /// The class with this new name.
    Class(String),
    /// `name` of the module `module`.
    Member {
        /// The module.
        module: String,
        /// The name there.
        name: String,
    },
    /// A module.
    Module(String),
    /// Anything else.
    Other,
}

/// What a name stands for once the imports are followed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Meaning {
    /// The class with this new name.
    Class(String),
    /// A module.
    Module(String),
}

/// How the names of a scope are seen from inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScopeKind {
    /// The module.
    Module,
    /// A function: it runs later, when the names around it are all bound.
    Function,
    /// A class body: the functions in it do not see its names.
    Class,
    /// A comprehension, or the type parameters of a definition.
    Inner,
}

/// The names of one scope.
#[derive(Debug)]
pub(crate) struct Scope {
    /// How it is seen.
    kind: ScopeKind,
    /// What each name stands for from an offset on.
    bound: HashMap<String, Vec<(TextSize, Target)>>,
    /// The modules whose names a `from m import *` binds.
    stars: Vec<String>,
    /// The names that `global` says are the module's.
    globals: HashSet<String>,
}

impl Scope {
    /// An empty scope.
    fn new(kind: ScopeKind) -> Self {
        Self {
            kind,
            bound: HashMap::new(),
            stars: Vec::new(),
            globals: HashSet::new(),
        }
    }

    /// The names that `body` binds, in a scope of its own.
    pub(crate) fn of_body(body: &[Stmt]) -> Self {
        let mut binder = Binder {
            scope: Self::new(ScopeKind::Inner),
            renames: None,
            module: &ModuleNames::default(),
        };
        binder.visit_body(body);
        binder.scope
    }

    /// Bind the names in the targets that `generators` walk.
    pub(crate) fn bind_targets(&mut self, generators: &[Comprehension]) {
        let mut binder = Binder {
            scope: Self::new(self.kind),
            renames: None,
            module: &ModuleNames::default(),
        };
        for generator in generators {
            binder.visit_expr(&generator.target);
        }
        for name in binder.scope.bound.into_keys() {
            self.bind(&name, TextSize::default(), Target::Other);
        }
    }

    /// How many times the scope binds `name`.
    pub(crate) fn times_bound(&self, name: &str) -> usize {
        self.bound.get(name).map_or(0, Vec::len)
    }

    /// Bind `name` to `target` from `at` on.
    fn bind(&mut self, name: &str, at: TextSize, target: Target) {
        self.bound
            .entry(name.to_owned())
            .or_default()
            .push((at, target));
    }

    /// Bind the parameters of a function.
    pub(crate) fn bind_parameters(&mut self, parameters: &Parameters) {
        for parameter in parameters {
            self.bind(parameter.name(), TextSize::default(), Target::Other);
        }
    }

    /// Bind type parameters.
    pub(crate) fn bind_type_params(&mut self, params: &TypeParams) {
        for param in params.iter() {
            self.bind(param.name(), TextSize::default(), Target::Other);
        }
    }

    /// What `name` stands for at `at`, or at the end of the scope.
    fn meaning_at(&self, name: &str, at: Option<TextSize>) -> Option<&Target> {
        let bound = self.bound.get(name)?;
        let reached = at.and_then(|offset| bound.iter().rev().find(|(from, _)| *from <= offset));
        // A class body reads the name around it until it binds its own.
        if reached.is_none() && at.is_some() && self.kind == ScopeKind::Class {
            return None;
        }
        reached.or_else(|| bound.last()).map(|(_, target)| target)
    }
}

/// Collects what the statements of one scope bind.
struct Binder<'program> {
    /// The scope.
    scope: Scope,
    /// The new names of the module's classes; none below the module.
    renames: Option<&'program ClassRenames>,
    /// The module.
    module: &'program ModuleNames,
}

impl Binder<'_> {
    /// Bind the names of an import.
    fn import_from(&mut self, import: &StmtImportFrom) {
        let source = self.module.imported(import);
        for alias in &import.names {
            let name = alias.name.as_str();
            if name == "*" {
                self.scope.stars.push(source.clone());
                continue;
            }
            let local = alias.asname.as_ref().map_or(name, |local| local.as_str());
            let target = Target::Member {
                module: source.clone(),
                name: name.to_owned(),
            };
            self.scope.bind(local, import.range.end(), target);
        }
    }
}

impl<'a> Visitor<'a> for Binder<'_> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        let end = stmt.range().end();
        match stmt {
            Stmt::FunctionDef(function) => self.scope.bind(&function.name, end, Target::Other),
            Stmt::ClassDef(class) => {
                let target = self.renames.map_or(Target::Other, |renames| {
                    let name = class.name.as_str();
                    Target::Class(renames.get(name).map_or(name, String::as_str).to_owned())
                });
                self.scope.bind(&class.name, end, target);
            }
            Stmt::Import(import) => {
                for alias in &import.names {
                    let module = alias.name.as_str();
                    let first = module.split('.').next().unwrap_or(module);
                    let (local, bound) = alias
                        .asname
                        .as_ref()
                        .map_or((first, first), |local| (local.as_str(), module));
                    self.scope
                        .bind(local, end, Target::Module(bound.to_owned()));
                }
            }
            Stmt::ImportFrom(import) => self.import_from(import),
            Stmt::Global(global) => self
                .scope
                .globals
                .extend(global.names.iter().map(ToString::to_string)),
            _ => walk_stmt(self, stmt),
        }
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Name(name) if name.ctx != ExprContext::Load => {
                self.scope.bind(&name.id, name.range.end(), Target::Other);
            }
            Expr::Lambda(_) => {}
            _ => walk_expr(self, expr),
        }
    }

    /// What a comprehension walks is its own; a `:=` in it is not.
    fn visit_comprehension(&mut self, comprehension: &'a Comprehension) {
        self.visit_expr(&comprehension.iter);
        for test in &comprehension.ifs {
            self.visit_expr(test);
        }
    }

    fn visit_except_handler(&mut self, handler: &'a ExceptHandler) {
        let ExceptHandler::ExceptHandler(clause) = handler;
        if let Some(name) = &clause.name {
            self.scope.bind(name, name.range.end(), Target::Other);
        }
        walk_except_handler(self, handler);
    }

    fn visit_pattern(&mut self, pattern: &'a Pattern) {
        let name = match pattern {
            Pattern::MatchAs(capture) => capture.name.as_ref(),
            Pattern::MatchStar(capture) => capture.name.as_ref(),
            Pattern::MatchMapping(mapping) => mapping.rest.as_ref(),
            Pattern::MatchValue(_)
            | Pattern::MatchSingleton(_)
            | Pattern::MatchSequence(_)
            | Pattern::MatchClass(_)
            | Pattern::MatchOr(_) => None,
        };
        if let Some(captured) = name {
            self.scope
                .bind(captured, captured.range.end(), Target::Other);
        }
        walk_pattern(self, pattern);
    }
}

/// How a module is imported and how it imports.
#[derive(Debug, Default)]
struct ModuleNames {
    /// The name it is imported by.
    name: Option<String>,
    /// Whether it is a package's `__init__`.
    is_package: bool,
}

impl ModuleNames {
    /// The module that `import` reads.
    fn imported(&self, import: &StmtImportFrom) -> String {
        let written = import.module.as_ref().map_or("", |module| module.as_str());
        match &self.name {
            Some(within) if import.level > 0 => {
                crate::lowering::relative_module(within, self.is_package, written, import.level)
            }
            _ => written.to_owned(),
        }
    }
}

/// One module, read.
struct ReadModule {
    /// Its syntax; `None` when it does not parse.
    syntax: Option<ModModule>,
    /// Its text.
    source: String,
    /// Its names.
    names: ModuleNames,
    /// What its top level binds.
    scope: Scope,
}

/// What every module of a program binds.
struct ProgramNames {
    /// The modules.
    modules: Vec<ReadModule>,
    /// The place of each by the name it is imported by.
    places: HashMap<String, usize>,
    /// The new name of each class of each module.
    renames: Vec<ClassRenames>,
    /// The names that several classes have, and the new ones.
    clashing: HashSet<String>,
}

impl ProgramNames {
    /// Read `modules`.
    fn read(modules: &[ProgramModule<'_>], renames: &[ClassRenames]) -> Self {
        let mut read = Vec::new();
        let mut places = HashMap::new();
        for (place, (module, own)) in modules.iter().zip(renames).enumerate() {
            let names = ModuleNames {
                name: module.name.clone(),
                is_package: Path::new(&module.path)
                    .file_stem()
                    .is_some_and(|stem| stem == "__init__"),
            };
            let syntax = ruff_python_parser::parse_module(module.source)
                .ok()
                .map(ruff_python_parser::Parsed::into_syntax);
            let mut binder = Binder {
                scope: Scope::new(ScopeKind::Module),
                renames: Some(own),
                module: &names,
            };
            if let Some(parsed) = &syntax {
                binder.visit_body(&parsed.body);
            }
            let scope = binder.scope;
            if let Some(name) = &names.name {
                places.insert(name.clone(), place);
            }
            read.push(ReadModule {
                syntax,
                source: module.source.to_owned(),
                names,
                scope,
            });
        }
        let clashing = renames
            .iter()
            .flatten()
            .flat_map(|(written, name)| [written.clone(), name.clone()])
            .collect();
        Self {
            renames: renames.to_vec(),
            modules: read,
            places,
            clashing,
        }
    }

    /// What `target` is once its import is followed. `seen` are the names asked
    /// for on the way.
    fn follow(&self, target: &Target, seen: &mut HashSet<(String, String)>) -> Option<Meaning> {
        match target {
            Target::Class(name) => Some(Meaning::Class(name.clone())),
            Target::Module(name) => Some(Meaning::Module(name.clone())),
            Target::Member { module, name } => self.member(module, name, seen),
            Target::Other => None,
        }
    }

    /// What the attribute `name` of the module `module` is.
    fn member(
        &self,
        module: &str,
        name: &str,
        seen: &mut HashSet<(String, String)>,
    ) -> Option<Meaning> {
        if !seen.insert((module.to_owned(), name.to_owned())) {
            return None;
        }
        let inside = self
            .places
            .get(module)
            .and_then(|place| self.modules.get(*place))
            .and_then(|read| self.of_scope(&read.scope, name, None, seen));
        let below = format!("{module}.{name}");
        inside.or_else(|| self.is_module(&below).then_some(Meaning::Module(below)))
    }

    /// What `name` is in `scope`, by a binding or by a star import.
    fn of_scope(
        &self,
        scope: &Scope,
        name: &str,
        at: Option<TextSize>,
        seen: &mut HashSet<(String, String)>,
    ) -> Option<Meaning> {
        if let Some(target) = scope.meaning_at(name, at) {
            return self.follow(target, seen);
        }
        scope
            .stars
            .iter()
            .rev()
            .find_map(|module| self.member(module, name, seen))
    }

    /// Whether `name` is a module of the program or a package of one.
    fn is_module(&self, name: &str) -> bool {
        self.places.keys().any(|module| {
            module
                .strip_prefix(name)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
    }

    /// The names to replace in the module at `place`, by where each starts.
    fn edits_of(&self, place: usize) -> BTreeMap<TextSize, (TextRange, String)> {
        let Some(module) = self.modules.get(place) else {
            return BTreeMap::new();
        };
        let Some(syntax) = &module.syntax else {
            return BTreeMap::new();
        };
        let mut renamer = Renamer {
            program: self,
            place,
            module,
            inner: Vec::new(),
            edits: BTreeMap::new(),
            base: TextSize::default(),
            is_late: false,
            is_type: false,
        };
        renamer.visit_body(&syntax.body);
        renamer.edits
    }
}

/// Finds the names of a module that stand for a class with a new name.
struct Renamer<'program> {
    /// The program.
    program: &'program ProgramNames,
    /// The module's place in it.
    place: usize,
    /// The module.
    module: &'program ReadModule,
    /// The scopes around the walk below the module's, innermost last.
    inner: Vec<Scope>,
    /// What was found.
    edits: BTreeMap<TextSize, (TextRange, String)>,
    /// Where the text being read starts: that of a quoted annotation has
    /// offsets of its own.
    base: TextSize,
    /// Whether the names are read when all of them are bound, as those of an
    /// annotation are.
    is_late: bool,
    /// Whether a string is a type.
    is_type: bool,
}

impl Renamer<'_> {
    /// What `name`, read at `at`, stands for.
    fn meaning(&self, name: &str, at: TextSize) -> Option<Meaning> {
        let mut is_later = self.is_late;
        let mut is_hidden = false;
        let mut seen = HashSet::new();
        for scope in self.inner.iter().rev() {
            let asked = scope.kind != ScopeKind::Class || !is_hidden;
            let offset = (!is_later).then_some(at);
            if scope.globals.contains(name) {
                break;
            }
            if asked && let Some(target) = scope.meaning_at(name, offset) {
                return self.program.follow(target, &mut seen);
            }
            if scope.kind == ScopeKind::Function {
                is_later = true;
                is_hidden = true;
            }
        }
        let offset = (!is_later).then_some(at);
        self.program
            .of_scope(&self.module.scope, name, offset, &mut seen)
    }

    /// The module that `expr` is.
    fn module_of(&self, expr: &Expr) -> Option<String> {
        let meaning = match expr {
            Expr::Name(name) => self.meaning(&name.id, name.range.start())?,
            Expr::Attribute(attribute) => {
                let module = self.module_of(&attribute.value)?;
                self.program
                    .member(&module, &attribute.attr, &mut HashSet::new())?
            }
            _ => return None,
        };
        match meaning {
            Meaning::Module(module) => Some(module),
            Meaning::Class(_) => None,
        }
    }

    /// Write the class `class` where `written` stands at `range`, when one of
    /// the two names is of several classes.
    fn name_class(&mut self, range: TextRange, written: &str, meaning: Option<Meaning>) {
        let Some(Meaning::Class(class)) = meaning else {
            return;
        };
        let clashes = |name: &str| self.program.clashing.contains(name);
        if written != class && (clashes(written) || clashes(&class)) {
            let place = shifted(range, self.base);
            self.edits.insert(place.start(), (place, class));
        }
    }

    /// Walk with `scope` innermost.
    fn within(&mut self, scope: Scope, walk: impl FnOnce(&mut Self)) {
        self.inner.push(scope);
        walk(self);
        self.inner.pop();
    }

    /// Walk what is read when every name is bound; its strings are types.
    fn type_expression(&mut self, expr: &Expr) {
        let outer = (self.is_late, self.is_type);
        (self.is_late, self.is_type) = (true, true);
        self.visit_expr(expr);
        (self.is_late, self.is_type) = outer;
    }

    /// The names that `body` binds, in a scope of the kind `kind`.
    fn scope_of(&self, kind: ScopeKind, body: &[Stmt]) -> Scope {
        let mut binder = Binder {
            scope: Scope::new(kind),
            renames: None,
            module: &self.module.names,
        };
        binder.visit_body(body);
        binder.scope
    }

    /// Walk a function.
    fn function(&mut self, function: &StmtFunctionDef) {
        for decorator in &function.decorator_list {
            self.visit_expr(&decorator.expression);
        }
        let mut generic = Scope::new(ScopeKind::Inner);
        if let Some(params) = function.type_params.as_deref() {
            generic.bind_type_params(params);
        }
        let mut scope = self.scope_of(ScopeKind::Function, &function.body);
        scope.bind_parameters(&function.parameters);
        self.within(generic, |walk| {
            if let Some(params) = function.type_params.as_deref() {
                walk.visit_type_params(params);
            }
            walk.visit_parameters(&function.parameters);
            if let Some(returns) = function.returns.as_deref() {
                walk.type_expression(returns);
            }
            walk.within(scope, |inside| inside.visit_body(&function.body));
        });
    }

    /// Walk a class.
    fn class(&mut self, class: &StmtClassDef) {
        if self.inner.is_empty()
            && let Some(name) = self
                .program
                .renames
                .get(self.place)
                .and_then(|renames| renames.get(class.name.as_str()))
        {
            let own = Meaning::Class(name.clone());
            self.name_class(class.name.range, &class.name, Some(own));
        }
        for decorator in &class.decorator_list {
            self.visit_expr(&decorator.expression);
        }
        let mut generic = Scope::new(ScopeKind::Inner);
        if let Some(params) = class.type_params.as_deref() {
            generic.bind_type_params(params);
        }
        let scope = self.scope_of(ScopeKind::Class, &class.body);
        self.within(generic, |walk| {
            if let Some(params) = class.type_params.as_deref() {
                walk.visit_type_params(params);
            }
            if let Some(arguments) = class.arguments.as_deref() {
                walk.visit_arguments(arguments);
            }
            walk.within(scope, |inside| inside.visit_body(&class.body));
        });
    }

    /// Rename in `from m import a as b`. An alias of such a class goes: the
    /// class has one name in the whole program.
    fn import_from(&mut self, import: &StmtImportFrom) {
        let source = self.module.names.imported(import);
        for alias in &import.names {
            let imported = self
                .program
                .member(&source, &alias.name, &mut HashSet::new());
            let Some(Meaning::Class(class)) = &imported else {
                continue;
            };
            let clashes = |name: &str| self.program.clashing.contains(name);
            let local = alias.asname.as_ref();
            if clashes(class) || local.is_some_and(|name| clashes(name)) {
                self.edits
                    .insert(alias.name.range.start(), (alias.name.range, class.clone()));
                if let Some(name) = local {
                    self.edits
                        .insert(name.range.start(), (name.range, class.clone()));
                }
            }
        }
    }

    /// Walk the type that the string `text` is.
    fn quoted_type(&mut self, text: &StringLiteral) {
        let range = shifted(text.content_range(), self.base);
        let written = &self.module.source[range];
        if written.contains('\\') {
            return;
        }
        let Ok(parsed) = ruff_python_parser::parse_expression(written) else {
            return;
        };
        let outer = std::mem::replace(&mut self.base, range.start());
        self.visit_expr(parsed.expr());
        self.base = outer;
    }

    /// Walk a call: `cast` and `TypeVar` take types.
    fn call(&mut self, call: &ruff_python_ast::ExprCall) {
        self.visit_expr(&call.func);
        let typed = match last_part(&call.func) {
            Some("cast") => 0..1,
            Some("TypeVar" | "NewType") => 1..usize::MAX,
            _ => 0..0,
        };
        for (index, argument) in call.arguments.args.iter().enumerate() {
            if typed.contains(&index) {
                self.type_expression(argument);
            } else {
                self.visit_expr(argument);
            }
        }
        for keyword in &call.arguments.keywords {
            if keyword.arg.as_deref() == Some("bound") && !typed.is_empty() {
                self.type_expression(&keyword.value);
            } else {
                self.visit_expr(&keyword.value);
            }
        }
    }

    /// Walk the generators of a comprehension, then what it makes.
    fn comprehension(&mut self, generators: &[Comprehension], made: &[&Expr]) {
        let mut scope = Scope::new(ScopeKind::Inner);
        scope.bind_targets(generators);
        self.within(scope, |walk| {
            for generator in generators {
                walk.visit_comprehension(generator);
            }
            for expr in made {
                walk.visit_expr(expr);
            }
        });
    }

    /// Walk `value[slice]`: the strings of a `Literal` are values, and so are
    /// those behind the type of an `Annotated`.
    fn subscript(&mut self, subscript: &ruff_python_ast::ExprSubscript) {
        self.visit_expr(&subscript.value);
        let outer = self.is_type;
        match (last_part(&subscript.value), subscript.slice.as_ref()) {
            (Some("Literal"), _) => self.is_type = false,
            (Some("Annotated"), Expr::Tuple(parts)) => {
                for part in &parts.elts {
                    self.visit_expr(part);
                    self.is_type = false;
                }
                self.is_type = outer;
                return;
            }
            _ => {}
        }
        self.visit_expr(&subscript.slice);
        self.is_type = outer;
    }

    /// Rename in `__all__ = ["Order"]`.
    fn exported_names(&mut self, value: &Expr) {
        let (Expr::List(ruff_python_ast::ExprList { elts, .. })
        | Expr::Tuple(ruff_python_ast::ExprTuple { elts, .. })) = value
        else {
            return;
        };
        for name in elts {
            if let Expr::StringLiteral(text) = name
                && let [literal] = text.value.as_slice()
            {
                let mut seen = HashSet::new();
                let meaning =
                    self.program
                        .of_scope(&self.module.scope, &literal.value, None, &mut seen);
                self.name_class(literal.content_range(), &literal.value, meaning);
            }
        }
    }
}

impl<'a> Visitor<'a> for Renamer<'_> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::FunctionDef(function) => self.function(function),
            Stmt::ClassDef(class) => self.class(class),
            Stmt::ImportFrom(import) => self.import_from(import),
            Stmt::TypeAlias(alias) => {
                let mut generic = Scope::new(ScopeKind::Inner);
                if let Some(params) = alias.type_params.as_deref() {
                    generic.bind_type_params(params);
                }
                self.within(generic, |walk| walk.type_expression(&alias.value));
            }
            Stmt::Assign(assign) => {
                if matches!(assign.targets.as_slice(), [target] if last_part(target) == Some("__all__"))
                {
                    self.exported_names(&assign.value);
                }
                walk_stmt(self, stmt);
            }
            _ => walk_stmt(self, stmt),
        }
    }

    fn visit_annotation(&mut self, expr: &'a Expr) {
        self.type_expression(expr);
    }

    fn visit_type_param(&mut self, param: &'a TypeParam) {
        let outer = (self.is_late, self.is_type);
        (self.is_late, self.is_type) = (true, true);
        walk_type_param(self, param);
        (self.is_late, self.is_type) = outer;
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Name(name) => {
                let meaning = self.meaning(&name.id, name.range.start());
                self.name_class(name.range, &name.id, meaning);
            }
            Expr::Attribute(attribute) => {
                if let Some(module) = self.module_of(&attribute.value) {
                    let member = self
                        .program
                        .member(&module, &attribute.attr, &mut HashSet::new());
                    self.name_class(attribute.attr.range, &attribute.attr, member);
                } else {
                    self.visit_expr(&attribute.value);
                }
            }
            Expr::StringLiteral(text) if self.is_type => {
                if let [literal] = text.value.as_slice() {
                    self.quoted_type(literal);
                }
            }
            Expr::Subscript(subscript) => self.subscript(subscript),
            Expr::Call(call) => self.call(call),
            Expr::Lambda(lambda) => {
                let mut scope = Scope::new(ScopeKind::Function);
                if let Some(parameters) = lambda.parameters.as_deref() {
                    self.visit_parameters(parameters);
                    scope.bind_parameters(parameters);
                }
                self.within(scope, |walk| walk.visit_expr(&lambda.body));
            }
            Expr::ListComp(made) => self.comprehension(&made.generators, &[&made.elt]),
            Expr::SetComp(made) => self.comprehension(&made.generators, &[&made.elt]),
            Expr::Generator(made) => self.comprehension(&made.generators, &[&made.elt]),
            Expr::DictComp(made) => {
                let entry = made.key.iter().chain(Some(&made.value));
                let parts = entry.map(|part| &**part).collect::<Vec<_>>();
                self.comprehension(&made.generators, &parts);
            }
            _ => walk_expr(self, expr),
        }
    }
}
