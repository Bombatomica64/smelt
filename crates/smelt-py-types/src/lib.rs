//! Astral `ty`-backed Python type resolution for Smelt's Python frontend.
//!
//! # Why this crate exists
//!
//! Smelt's Python frontend (`smelt-frontend-py`) uses Ruff only as a *parser*.
//! Idiomatic Python omits most type annotations, so rather than build a bespoke
//! Python inference engine, this crate embeds **`ty`** (Astral's Rust type
//! checker) as a *library* and consumes the types it resolves. `ty` already
//! understands call-result types, unions/narrowing, generics, and — crucially —
//! types that live in the **vendored typeshed stubs** rather than user source.
//! The design record lives in `specs/python-type-checking-with-ty.md`.
//!
//! # The stable query surface
//!
//! `ty`'s internal `Type` lattice is large and almost entirely `pub(crate)` —
//! there is no public way to walk a function's inferred signature struct. The
//! one stable, public capability `ty` exposes is
//! [`ty_python_semantic::HasType::inferred_type`] on AST nodes, plus
//! `Type::display(db, environment)`, which renders a resolved type in **canonical Python
//! spelling** (`int`, `list[int]`, `int | float`, `str | None`, …). That
//! spelling is exactly the grammar the frontend's existing
//! `annotation_to_hir` already parses. So this crate's contract is
//! deliberately narrow: it hands the frontend *type strings*, not `ty`'s
//! internal types, insulating the frontend (and the rest of the workspace)
//! from `ty`'s unstable internal API.
//!
//! # Parameter types (a note on limits)
//!
//! `ty` resolves a parameter's type from its *annotation* (or a resolvable
//! binding); it reports an **unannotated** parameter as dynamic/`Unknown` — it
//! does not infer a parameter type from a default value or from call sites.
//! Such dynamic results are dropped by [`displayable_type`], so a genuinely
//! unannotated parameter stays an explicit boundary and the frontend keeps
//! requiring an annotation for it. The productive win from `ty` is therefore
//! **return-type resolution**, which is the dominant blocker family.
//!
//! # Return type: actual vs. declared
//!
//! A function's *actual returned* type may differ from its declared annotation,
//! and lowering should follow the accurate type. This crate therefore derives a
//! function's return type from the inferred types of its `return <expr>`
//! statements (unioned across all return sites), not from the annotation. A
//! function with no value-returning `return` is reported as `None`.
//!
//! # Batch model
//!
//! Smelt is a batch compiler; `ty` is incremental. The program's sources are laid
//! out in memory and asked about through one database per thread ([`db`]), so what
//! ty learns of typeshed, and of a program it checked, is not computed again.

#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "Ruff AST statement matches group all non-block variants in one fallback arm"
)]

use std::collections::{BTreeSet, HashMap, HashSet};

mod check;
pub(crate) mod db;
mod slots;
mod untyped;

pub use check::{
    CheckDiagnostic, CheckSeverity, CheckSource, check_sources, resolve_program_types,
};

use anyhow::{Context, Result};
use ruff_db::files::{File, system_path_to_file};
use ruff_db::parsed::parsed_module;
use ruff_db::system::SystemPathBuf;
use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{Expr, ExprContext, Stmt, StmtFunctionDef};
use ruff_text_size::{Ranged, TextRange};
use ty_python_core::semantic_index;
use ty_python_semantic::types::{Type, TypeDefinition, TypeDetail};
use ty_python_semantic::{HasType, ProgramEnvironment, SemanticModel};

use crate::db::SmeltTyDb;

/// Types resolved by `ty` for one Python module, keyed by AST byte offset.
///
/// Keys are the source byte offset of the *start* of the relevant AST node —
/// a `StmtFunctionDef` for a return type, or a `Parameter` for a parameter
/// type. Byte offsets are stable and unique within a parse, so the frontend
/// can look up a node's resolved type using the same Ruff AST it already
/// walks (via `ruff_text_size::Ranged::start`), without name-based matching
/// that would break on nesting, overloads, or shadowing.
///
/// Every stored value is a **canonical Python type string** as produced by
/// `ty`'s `Type::display` (e.g. `"int"`, `"list[int]"`, `"str | None"`). The
/// frontend feeds these back through its existing annotation parser.
#[derive(Debug, Clone, Default)]
pub struct ResolvedModuleTypes {
    /// Function-definition start offset → resolved return type spelling.
    return_types: HashMap<u32, String>,
    /// Parameter start offset → resolved parameter type spelling.
    param_types: HashMap<u32, String>,
    /// Module-level `NAME = value` or `NAME: T = value` statement start offset → resolved type
    /// spelling of `value`.
    module_bindings: HashMap<u32, String>,
    /// Attribute target start offset (`self.name = value`) → resolved type
    /// spelling of what it is given.
    attribute_stores: HashMap<u32, String>,
    /// Start offset of the arguments of a call that passes some by name → the
    /// resolved type spelling of the object called, or whose member is.
    keyword_receivers: HashMap<u32, String>,
    /// Start offset of a value put in a container, or of an item, a key or a value of a list, set, dict or tuple
    /// display that is neither a literal nor another display → its resolved
    /// type spelling.
    display_items: HashMap<u32, String>,
    /// Start offset of the name `rows` in `table.rows`, a container that is given something
    /// or another name → the resolved type spelling of `table`.
    attribute_owners: HashMap<u32, String>,
    /// Start offset of a dict display → the resolved spelling of its type, that of
    /// the slot it is written in where it fits there.
    dict_displays: HashMap<u32, String>,
    /// Start offset of an annotation that is an abstract collection → the types of
    /// all that reaches what it annotates ([`slots`]).
    slots: slots::SlotTypes,
    /// The names of the attributes that the module reads or stores by name on a value
    /// it has no type for, as `getattr` does.
    untyped_attributes: BTreeSet<String>,
    /// Those that only an `__eq__` asks its operand for.
    compared_attributes: BTreeSet<String>,
    /// Those it asks of a generic class at type arguments nobody knows.
    generic_attributes: BTreeSet<String>,
    /// The classes that a test or a pattern may find a value of no type to be of.
    found_classes: BTreeSet<String>,
    /// Those of which a pattern reads attributes without naming them.
    matched_classes: BTreeSet<String>,
    /// The classes of which the module compares instances at different type arguments,
    /// and `object` where it compares values it has no type for.
    compared_apart: BTreeSet<String>,
    /// What each call of a `Callable[..., R]` answers, by where the call stands.
    open_answers: HashMap<TextRange, String>,
}

impl ResolvedModuleTypes {
    /// The type that the call at `range` answers, one of a function whose type says that
    /// and not what it takes.
    #[must_use]
    pub fn open_answer_at(&self, range: TextRange) -> Option<&str> {
        self.open_answers.get(&range).map(String::as_str)
    }

    /// The names of the attributes that the module asks of a value with no type of its
    /// own, an `Any` or an `object`.
    #[must_use]
    pub const fn untyped_attributes(&self) -> &BTreeSet<String> {
        &self.untyped_attributes
    }

    /// The names of the attributes that an `__eq__` of the module asks of an operand of
    /// no known type, and nothing else does.
    #[must_use]
    pub const fn compared_attributes(&self) -> &BTreeSet<String> {
        &self.compared_attributes
    }

    /// Whether the module may ask for the attribute `name` of an instance of the generic
    /// class `class` that it finds in a value of no type.
    #[must_use]
    pub fn asks_generic(&self, class: &str, name: &str) -> bool {
        self.matched_classes.contains(class)
            || (self.found_classes.contains(class) && self.generic_attributes.contains(name))
    }

    /// Whether the module compares instances of the generic class `name` with others at
    /// other type arguments, or values that may be such.
    #[must_use]
    pub fn compares_apart(&self, name: &str) -> bool {
        ["object", name]
            .iter()
            .any(|class| self.compared_apart.contains(*class))
    }

    /// Return the resolved return-type spelling for the function whose
    /// definition starts at byte `offset`, if `ty` resolved one.
    ///
    /// `offset` is a plain `u32` byte offset (the value of a Ruff `TextSize`,
    /// via `TextSize::to_u32`) rather than a `ruff_text_size::TextSize`. Keeping
    /// no Ruff type in this crate's public API keeps the frontend/type-resolver
    /// boundary independent of Ruff's implementation types and versions.
    #[must_use]
    pub fn return_type_at(&self, offset: u32) -> Option<&str> {
        self.return_types.get(&offset).map(String::as_str)
    }

    /// Return the resolved type spelling for the parameter whose declaration
    /// starts at byte `offset`, if `ty` resolved one.
    ///
    /// `offset` is a plain `u32` byte offset; see [`Self::return_type_at`] for
    /// why the boundary uses `u32` instead of a Ruff `TextSize`.
    #[must_use]
    pub fn param_type_at(&self, offset: u32) -> Option<&str> {
        self.param_types.get(&offset).map(String::as_str)
    }

    /// Return the resolved type spelling of the value of the module-level
    /// `NAME = value` assignment whose statement starts at byte `offset`
    /// (`x = float(text)` is `float`), if `ty` resolved one.
    ///
    /// `offset` is a plain `u32` byte offset; see [`Self::return_type_at`].
    #[must_use]
    pub fn module_binding_type_at(&self, offset: u32) -> Option<&str> {
        self.module_bindings.get(&offset).map(String::as_str)
    }

    /// Return the resolved type spelling of what the attribute target that
    /// starts at byte `offset` is given (`self.name = value`), if `ty`
    /// resolved one.
    ///
    /// `offset` is a plain `u32` byte offset; see [`Self::return_type_at`].
    #[must_use]
    pub fn attribute_store_type_at(&self, offset: u32) -> Option<&str> {
        self.attribute_stores.get(&offset).map(String::as_str)
    }

    /// Return the resolved type spelling of `t` for the call `t(..)` or
    /// `t.member(..)` whose arguments start at byte `offset`, if it passes some
    /// by name and `ty` resolved one.
    ///
    /// `offset` is a plain `u32` byte offset; see [`Self::return_type_at`].
    #[must_use]
    pub fn keyword_receiver_type_at(&self, offset: u32) -> Option<&str> {
        self.keyword_receivers.get(&offset).map(String::as_str)
    }

    /// Return the resolved type spelling of the item of a display that starts
    /// at byte `offset` (`Task(1)` in `[Task(1), 2]`), if it is neither a
    /// literal nor another display and `ty` resolved one.
    ///
    /// `offset` is a plain `u32` byte offset; see [`Self::return_type_at`].
    #[must_use]
    pub fn display_item_type_at(&self, offset: u32) -> Option<&str> {
        self.display_items.get(&offset).map(String::as_str)
    }

    /// Return the resolved type spelling of `table` in `table.rows`, whose name `rows`
    /// starts at byte `offset`, if something is put in that container or it is given
    /// another name, and `ty` resolved one.
    ///
    /// `offset` is a plain `u32` byte offset; see [`Self::return_type_at`].
    #[must_use]
    pub fn attribute_owner_type_at(&self, offset: u32) -> Option<&str> {
        self.attribute_owners.get(&offset).map(String::as_str)
    }

    /// Return the resolved type spelling of the dict display that starts at byte
    /// `offset` (`Row` for the display in `row: Row = {"id": 1}`), if `ty` resolved
    /// one.
    ///
    /// `offset` is a plain `u32` byte offset; see [`Self::return_type_at`].
    #[must_use]
    pub fn dict_display_type_at(&self, offset: u32) -> Option<&str> {
        self.dict_displays.get(&offset).map(String::as_str)
    }

    /// Return the spellings of the types that reach what the annotation at byte
    /// `offset` annotates, an abstract collection (`list[int]` and `set[int]` for an
    /// `Iterable[int]`), in the order the program writes them. Empty where one is
    /// not known.
    ///
    /// `offset` is a plain `u32` byte offset; see [`Self::return_type_at`].
    #[must_use]
    pub fn slot_types_at(&self, offset: u32) -> &[String] {
        self.slots.get(&offset).map_or(&[], Vec::as_slice)
    }
}

/// Resolve, via `ty`, the return and parameter types of every function/method
/// in `source`.
///
/// `module_stem` is the file stem used for the temporary `.py` file (e.g.
/// `"main"`); it only affects `ty`'s module naming, not the result keys.
///
/// A resolved type is recorded only
/// when `ty` produces a *representable, concrete* spelling — dynamic/unknown
/// results (`Unknown`, `Any`, `Never`, unresolved imports) are intentionally
/// dropped so the frontend keeps them as an explicit boundary rather than
/// silently widening to a catch-all.
///
/// # Errors
/// Returns an error if `ty` cannot open the file. A `ty` *checker* error on the
/// file is not fatal: it yields an empty result so the caller falls back to
/// annotation-based lowering.
pub fn resolve_module_types(source: &str, module_stem: &str) -> Result<ResolvedModuleTypes> {
    let stem = if module_stem.is_empty() {
        "smelt_module"
    } else {
        module_stem
    };
    let root = SystemPathBuf::from(check::PROGRAM_ROOT);
    let path = root.join(format!("{stem}.py"));
    let files = std::iter::once((path.clone(), source.to_owned())).collect();
    db::ask(files, vec![root], |db| {
        let found = all_types(db, std::slice::from_ref(&path))?;
        found.into_iter().next().context("the types of the module")
    })
}

/// The types ty finds in each of the files at `paths` of `db`, one program.
fn all_types(db: &SmeltTyDb, paths: &[SystemPathBuf]) -> Result<Vec<ResolvedModuleTypes>> {
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        files.push(system_path_to_file(db, path).context("resolve file in ty db")?);
    }
    let flow = slots::flow_of(db, &files);
    let modules = flow.solved(files.len()).into_iter().enumerate();
    Ok(modules
        .map(|(index, reaching)| {
            let mut found = file_types(db, &flow, (&files, index));
            found.slots = reaching;
            found
        })
        .collect())
}

/// The types ty finds in the file at `index` of the program made of `files`.
fn file_types(
    db: &SmeltTyDb,
    flow: &slots::Flow,
    (files, index): (&[File], usize),
) -> ResolvedModuleTypes {
    let Some(&file) = files.get(index) else {
        return ResolvedModuleTypes::default();
    };

    // Since ty 0.0.10 the semantic model and the parser are keyed on the
    // program-scoped views of a file rather than the bare `File`: a
    // `ProgramFile` (file + program) for the model, and the `PythonFile`
    // (file + Python version) it carries for the parse.
    let program_file = db.program().program_file(db, file);
    let model = SemanticModel::new(db, program_file);
    let parsed = parsed_module(db, program_file.python_file(db)).load(db);

    // Rendering a `Type` needs the program it was resolved in.
    let environment = ProgramEnvironment::from_program(db.program());

    let mut collector = TypeCollector {
        db,
        environment: &environment,
        model: &model,
        reader: slots::Reader {
            db,
            environment: &environment,
            model: &model,
            files,
            file: index,
        },
        flow,
        called: HashSet::new(),
        is_in_equality: false,
        resolved: ResolvedModuleTypes::default(),
    };
    collector.collect_stmts(&parsed.syntax().body);
    collector.collect_module_bindings(&parsed.syntax().body);
    collector.visit_body(&parsed.syntax().body);
    collector.resolved
}

/// Walks a module's statements, recording `ty`-resolved return/parameter types.
///
/// Nested functions and class methods are visited too, so closures/methods
/// defined inside other definitions are also resolved; but a function's return
/// type is derived only from the `return` statements in *its own* body, not
/// those of nested functions (see [`FunctionReturnVisitor`]).
struct TypeCollector<'a, 'db> {
    /// `ty` database used to display resolved types.
    db: &'db SmeltTyDb,
    /// Program context a resolved `Type` is rendered against (ty 0.0.10+).
    environment: &'a ProgramEnvironment<'db>,
    /// `ty` semantic model used to query inferred node types.
    model: &'a SemanticModel<'db>,
    /// The file, as what says the types of its expressions.
    reader: slots::Reader<'a, 'db>,
    /// What reaches the abstract collections of the program.
    flow: &'a slots::Flow,
    /// Where the attributes stand that the module calls.
    called: HashSet<TextRange>,
    /// Whether this is the body of an `__eq__`.
    is_in_equality: bool,
    /// Accumulated resolved return/parameter type spellings.
    resolved: ResolvedModuleTypes,
}

impl TypeCollector<'_, '_> {
    /// Record the value type of every assignment to a name of the module's
    /// own code, in a loop or a branch too, so
    /// the frontend can type a module global whose value is not a literal; and
    /// what each decorated function is after its decorators.
    fn collect_module_bindings<'ast>(&mut self, stmts: impl IntoIterator<Item = &'ast Stmt>) {
        for stmt in stmts {
            if let Stmt::FunctionDef(func) = stmt {
                if !func.decorator_list.is_empty()
                    && let Some(ty) = func.inferred_type(self.model)
                    && let Some(spelling) = displayable_type(self.db, self.environment, ty)
                {
                    self.resolved
                        .module_bindings
                        .insert(stmt.start().to_u32(), spelling);
                }
                continue;
            }
            let value = match stmt {
                Stmt::Assign(assign) if assign.targets.iter().any(Expr::is_name_expr) => {
                    &assign.value
                }
                Stmt::AnnAssign(ruff_python_ast::StmtAnnAssign {
                    target,
                    value: Some(value),
                    ..
                }) if target.is_name_expr() => value,
                Stmt::Assign(_) => continue,
                _ => {
                    self.collect_module_bindings(child_stmts(stmt));
                    continue;
                }
            };
            if let Some(spelling) = self.reader.known_spelling(self.flow, value) {
                self.resolved
                    .module_bindings
                    .insert(stmt.start().to_u32(), spelling);
            }
        }
    }

    /// Record the type of each item of the display `expr`, for a name or an
    /// attribute whose type is that of the display it is given. A literal says
    /// its own type, and a display inside is visited in its turn.
    fn record_display_items(&mut self, expr: &Expr) {
        let items: Vec<&Expr> = match expr {
            Expr::List(list) if list.ctx == ExprContext::Load => list.elts.iter().collect(),
            Expr::Tuple(tuple) if tuple.ctx == ExprContext::Load => tuple.elts.iter().collect(),
            Expr::Set(set) => set.elts.iter().collect(),
            Expr::ListComp(made) => vec![&*made.elt],
            Expr::SetComp(made) => vec![&*made.elt],
            Expr::DictComp(made) => made
                .key
                .as_deref()
                .into_iter()
                .chain([&*made.value])
                .collect(),
            Expr::Dict(dict) => dict
                .items
                .iter()
                .flat_map(|item| item.key.iter().chain([&item.value]))
                .collect(),
            _ => return,
        };
        for item in items {
            self.record_item(item);
        }
    }

    /// Record the type of `item`, a value held in a container.
    fn record_item(&mut self, item: &Expr) {
        // `*rest` is any number of items, not one.
        let says_its_type = item.is_literal_expr()
            || matches!(
                item,
                Expr::List(_) | Expr::Tuple(_) | Expr::Set(_) | Expr::Dict(_)
            );
        if !says_its_type
            && !item.is_starred_expr()
            && let Some(spelling) = self.reader.known_spelling(self.flow, item)
        {
            self.resolved
                .display_items
                .insert(item.start().to_u32(), spelling);
        }
    }

    /// Record the type of each name in `target`, which is given a part of a value.
    fn record_parts(&mut self, target: &Expr) {
        match target {
            Expr::Name(_) => self.record_item(target),
            Expr::Tuple(tuple) => tuple.elts.iter().for_each(|each| self.record_parts(each)),
            Expr::List(list) => list.elts.iter().for_each(|each| self.record_parts(each)),
            Expr::Starred(rest) => self.record_parts(&rest.value),
            _ => {}
        }
    }

    /// Record the type of `expr`, a dict display, or of each dictionary that `expr`,
    /// a call, spreads or makes an instance of a class from (`Row(given, **more)`).
    fn record_dictionaries(&mut self, expr: &Expr) {
        match expr {
            Expr::Dict(_) => {
                if let Some(ty) = expr.inferred_type(self.model)
                    && let Some(spelling) = displayable_type(self.db, self.environment, ty)
                {
                    self.resolved
                        .dict_displays
                        .insert(expr.start().to_u32(), spelling);
                }
            }
            Expr::Call(call) => {
                for keyword in &call.arguments.keywords {
                    if keyword.arg.is_none() {
                        self.record_item(&keyword.value);
                    }
                }
                // `Row(given)`, and `dict.fromkeys(given)`.
                let called = match call.func.as_ref() {
                    Expr::Attribute(method) => &method.value,
                    class => class,
                };
                if !call.arguments.args.is_empty()
                    && matches!(
                        called.inferred_type(self.model),
                        Some(Type::ClassLiteral(_) | Type::GenericAlias(_))
                    )
                {
                    for given in &call.arguments.args {
                        self.record_item(given);
                    }
                }
            }
            _ => {}
        }
    }

    /// Record whose attribute the container is that `place` reads: `table` for
    /// `table.rows`, `table.rows[key]` and `table.rows.setdefault(key, [])`.
    fn record_owner(&mut self, place: &Expr) {
        match place {
            Expr::Subscript(part) => self.record_owner(&part.value),
            Expr::Call(call) => {
                if let Expr::Attribute(method) = call.func.as_ref() {
                    self.record_owner(&method.value);
                }
            }
            Expr::Attribute(attribute) => {
                if let Some(spelling) = self.reader.known_spelling(self.flow, &attribute.value) {
                    self.resolved
                        .attribute_owners
                        .insert(attribute.attr.start().to_u32(), spelling);
                }
            }
            _ => {}
        }
    }

    /// Record the types of what `expr` puts in a container it calls a method of
    /// (`names.append(line)`). What a generator gives is what each of its items is.
    fn record_put_items(&mut self, expr: &Expr) {
        let Expr::Call(call) = expr else { return };
        let Expr::Attribute(method) = call.func.as_ref() else {
            return;
        };
        if !matches!(
            method.attr.as_str(),
            "append"
                | "appendleft"
                | "add"
                | "insert"
                | "extend"
                | "extendleft"
                | "update"
                | "setdefault"
        ) {
            return;
        }
        self.record_owner(&method.value);
        for keyword in &call.arguments.keywords {
            self.record_item(&keyword.value);
        }
        for given in &call.arguments.args {
            match given {
                Expr::Generator(generator) => self.record_item(&generator.elt),
                _ => self.record_item(given),
            }
        }
    }

    /// Record every function/method reachable from `stmts`, descending into
    /// nested function, class, and control-flow blocks.
    fn collect_stmts(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            if let Stmt::FunctionDef(func) = stmt {
                self.record_function(func);
            }
            // Recurse into every block child so nested defs/methods are found.
            self.collect_stmts_of(stmt);
        }
    }

    /// Recurse into the block children of one statement, including the bodies
    /// of nested function/class definitions (unlike [`child_stmts`], which is
    /// used for a single function's own-return search).
    fn collect_stmts_of(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::FunctionDef(func) => self.collect_stmts(&func.body),
            Stmt::ClassDef(class) => self.collect_stmts(&class.body),
            other => {
                for child in child_stmts(other) {
                    if let Stmt::FunctionDef(func) = child {
                        self.record_function(func);
                    }
                    self.collect_stmts_of(child);
                }
            }
        }
    }

    /// Record `ty`'s resolved parameter and return types for one function.
    fn record_function(&mut self, func: &StmtFunctionDef) {
        // Parameters (including `*args` / `**kwargs`): use ty's binding type.
        // `AnyParameterRef::as_parameter` yields the underlying `Parameter` node
        // for both variadic and non-variadic parameters, and that node's start
        // offset is the key the frontend uses to look the type back up.
        for param in &func.parameters {
            let parameter = param.as_parameter();
            if let Some(ty) = parameter.inferred_type(self.model)
                && let Some(spelling) = displayable_type(self.db, self.environment, ty)
            {
                self.resolved
                    .param_types
                    .insert(parameter.start().to_u32(), spelling);
            }
        }

        // Return type: union of the inferred types of this body's own
        // value-returning `return` statements. No such statement => `None`.
        let mut returns = FunctionReturnVisitor {
            reader: self.reader,
            flow: self.flow,
            spellings: Vec::new(),
        };
        for statement in &func.body {
            returns.visit_body_stmt(statement);
        }
        if let Some(spelling) = returns.into_return_spelling() {
            self.resolved
                .return_types
                .insert(func.start().to_u32(), spelling);
        }
    }
}

/// Records what every attribute target of the module is given, what each
/// call that passes arguments by name is made of, and what the items of each
/// display are. An augmented
/// assignment's target is read first, so its type is not that of a new value.
impl<'ast> Visitor<'ast> for TypeCollector<'_, '_> {
    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        // `sizes[name] = size` puts both in `sizes`.
        let (targets, value) = match stmt {
            Stmt::Assign(assign) => (assign.targets.as_slice(), Some(&assign.value)),
            Stmt::AugAssign(aug) => (std::slice::from_ref(aug.target.as_ref()), Some(&aug.value)),
            _ => (&[][..], None),
        };
        for target in targets {
            if let Expr::Subscript(place) = target {
                self.record_item(&place.slice);
            }
            self.record_owner(target);
            if !target.is_name_expr() {
                self.record_parts(target);
            }
        }
        match stmt {
            Stmt::For(each) => self.record_parts(&each.target),
            Stmt::With(with) => {
                for target in with
                    .items
                    .iter()
                    .filter_map(|item| item.optional_vars.as_deref())
                {
                    self.record_parts(target);
                }
            }
            _ => {}
        }
        if let Some(stored) = value {
            self.record_item(stored);
            self.record_owner(stored);
        }
        self.record_matched_classes(stmt);
        let was_in_equality = self.is_in_equality;
        if let Stmt::FunctionDef(function) = stmt {
            self.is_in_equality = function.name.as_str() == "__eq__";
        }
        if let Stmt::AugAssign(aug) = stmt {
            self.visit_expr(&aug.value);
        } else {
            walk_stmt(self, stmt);
        }
        self.is_in_equality = was_in_equality;
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        if let Expr::Attribute(attribute) = expr
            && attribute.ctx == ExprContext::Store
            && let Some(spelling) = self.reader.known_spelling(self.flow, expr)
        {
            self.resolved
                .attribute_stores
                .insert(expr.start().to_u32(), spelling);
        }
        self.record_untyped_attribute(expr);
        self.record_comparison(expr);
        self.record_open_answer(expr);
        if let Expr::Named(named) = expr {
            self.record_parts(&named.target);
        }
        if let Expr::Call(call) = expr
            && let Expr::Attribute(called) = call.func.as_ref()
        {
            self.called.insert(called.range());
        }
        if let Expr::Call(call) = expr
            && !call.arguments.keywords.is_empty()
        {
            let called = call.func.inferred_type(self.model);
            let receiver = match call.func.as_ref() {
                Expr::Attribute(member) if matches!(called, Some(Type::BoundMethod(_))) => {
                    member.value.inferred_type(self.model)
                }
                _ => called,
            };
            if let Some(ty) = receiver
                && let Some(spelling) = displayable_type(self.db, self.environment, ty)
            {
                self.resolved
                    .keyword_receivers
                    .insert(call.arguments.start().to_u32(), spelling);
            }
        }
        self.record_display_items(expr);
        self.record_dictionaries(expr);
        self.record_put_items(expr);
        walk_expr(self, expr);
    }
}

/// Collects the inferred spellings of the value-returning `return` statements
/// belonging to a single function body.
///
/// It deliberately does **not** descend into nested function or lambda bodies:
/// those returns belong to the inner callable, which is recorded separately by
/// the enclosing [`TypeCollector`].
struct FunctionReturnVisitor<'a, 'db> {
    /// The file, as what says the types of its expressions.
    reader: slots::Reader<'a, 'db>,
    /// What reaches the abstract collections of the program.
    flow: &'a slots::Flow,
    /// Canonical spelling gathered from each `return` site, in order; `None`
    /// for a return whose value type could not be represented.
    spellings: Vec<Option<String>>,
}

impl<'db> FunctionReturnVisitor<'_, 'db> {
    /// Visit one statement of the owning function body without crossing into a
    /// nested function/class scope.
    fn visit_body_stmt(&mut self, stmt: &'db Stmt) {
        match stmt {
            // Do not descend into nested callables: their `return`s are not ours.
            Stmt::FunctionDef(_) | Stmt::ClassDef(_) => {}
            Stmt::Return(ret) => {
                if let Some(value) = ret.value.as_deref() {
                    // A return whose value type we cannot represent (`None`)
                    // makes the whole return type unresolved; it is recorded
                    // so a partial union is never trusted.
                    self.spellings
                        .push(self.reader.known_spelling(self.flow, value));
                } else {
                    self.spellings.push(Some("None".to_owned()));
                }
            }
            other => self.walk_children(other),
        }
    }

    /// Recurse into the control-flow children of `stmt` (if/for/while/with/try/
    /// match blocks) so nested `return`s are found, still without entering a
    /// nested function scope.
    fn walk_children(&mut self, stmt: &'db Stmt) {
        for child in child_stmts(stmt) {
            self.visit_body_stmt(child);
        }
    }

    /// Fold the collected return spellings into one canonical return type, or
    /// `None` when the function has no value-returning `return` (a bare `pass`
    /// / fall-through function), or when any return was unrepresentable.
    fn into_return_spelling(self) -> Option<String> {
        if self.spellings.is_empty() {
            // No `return <expr>` at all — the function returns `None`.
            return Some("None".to_owned());
        }
        // Any unrepresentable return makes the whole return type unresolved.
        let spellings = self
            .spellings
            .into_iter()
            .collect::<Option<Vec<String>>>()?;
        let mut unique: Vec<String> = Vec::new();
        for spelling in spellings {
            if !unique.contains(&spelling) {
                unique.push(spelling);
            }
        }
        if unique.len() == 1 {
            return unique.into_iter().next();
        }
        // Multiple distinct return types → a PEP 604 union spelling, which the
        // frontend's `annotation_to_hir` already understands.
        Some(unique.join(" | "))
    }
}

/// Return the direct control-flow child statements of `stmt`, excluding the
/// bodies of nested function/class definitions.
///
/// This is a small, explicit traversal (rather than the generic AST visitor)
/// so it is obvious that lambda/def scopes are never crossed while searching
/// for a function's own `return` statements.
fn child_stmts(stmt: &Stmt) -> Vec<&Stmt> {
    let mut out: Vec<&Stmt> = Vec::new();
    match stmt {
        Stmt::If(node) => {
            out.extend(&node.body);
            for clause in &node.elif_else_clauses {
                out.extend(&clause.body);
            }
        }
        Stmt::For(node) => {
            out.extend(&node.body);
            out.extend(&node.orelse);
        }
        Stmt::While(node) => {
            out.extend(&node.body);
            out.extend(&node.orelse);
        }
        Stmt::With(node) => out.extend(&node.body),
        Stmt::Try(node) => {
            out.extend(&node.body);
            for handler in &node.handlers {
                let ruff_python_ast::ExceptHandler::ExceptHandler(except) = handler;
                out.extend(&except.body);
            }
            out.extend(&node.orelse);
            out.extend(&node.finalbody);
        }
        Stmt::Match(node) => {
            for case in &node.cases {
                out.extend(&case.body);
            }
        }
        _ => {}
    }
    out
}

/// Render `ty`'s resolved `Type` to a canonical Python type spelling, or
/// `None` if the type is dynamic/unrepresentable and should be left as an
/// explicit frontend boundary.
///
/// Dynamic (`Unknown`/`Any`), `Never`, and other non-value forms are dropped
/// on purpose: per Smelt's `SmeltUnknown` philosophy, unresolved cases must stay
/// an explicit boundary rather than be routed through a catch-all. Everything
/// else is displayed and lightly normalized into the annotation subset the
/// frontend understands.
fn displayable_type<'db>(
    db: &'db SmeltTyDb,
    environment: &ProgramEnvironment<'db>,
    ty: Type<'db>,
) -> Option<String> {
    // Drop dynamic / bottom types outright: these are genuine boundaries.
    if matches!(ty, Type::Dynamic(_) | Type::Never | Type::Divergent(_)) {
        return None;
    }
    normalize_spelling(&whole_spelling(db, environment, ty))
}

/// How `ty` displays a type, one that is no annotation included, without what a test
/// proved the value is not.
fn whole_spelling<'db>(
    db: &'db SmeltTyDb,
    environment: &ProgramEnvironment<'db>,
    ty: Type<'db>,
) -> String {
    without_exclusions(&spelling_with_class_paths(db, environment, ty))
}

/// `spelling` without what a test proved a value is not (`list[str] & ~AlwaysFalsy`
/// after `if names:`, `str & ~Literal["a"]` where it is no `"a"`), which says which
/// values are left and not of what type they are.
fn without_exclusions(spelling: &str) -> String {
    let mut kept = String::with_capacity(spelling.len());
    let mut rest = spelling;
    while let Some((before, excluded)) = rest.split_once(" & ~") {
        kept.push_str(before);
        rest = excluded
            .get(slots::end_of_part(excluded)..)
            .unwrap_or_default();
    }
    kept.push_str(rest);
    kept
}

/// `ty`'s display of a type, with each class defined in the body of another
/// spelled by its path (`Outer.Inner`), where `ty` writes `Inner` alone.
///
/// The bare name denotes nothing outside `Outer`, and `Other.Inner` has it too.
fn spelling_with_class_paths<'db>(
    db: &'db SmeltTyDb,
    environment: &ProgramEnvironment<'db>,
    ty: Type<'db>,
) -> String {
    let shown = ty.display(db, environment).to_string_parts();
    let mut spelling = shown.label;
    // From the last one, so that the earlier ranges stay right.
    let mut classes = shown
        .targets
        .into_iter()
        .zip(shown.details)
        .filter_map(|(range, detail)| match detail {
            TypeDetail::Type(class @ Type::ClassLiteral(_)) => {
                Some((range, nested_class_path(db, environment, class)?))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    classes.sort_by_key(|(range, _)| std::cmp::Reverse(range.start()));
    for (range, path) in classes {
        spelling.replace_range(range.to_std_range(), &path);
    }
    spelling
}

/// The path of a class defined in the body of another class, from the
/// outermost one: `Outer.Inner`. `None` for any other class.
fn nested_class_path<'db>(
    db: &'db SmeltTyDb,
    environment: &ProgramEnvironment<'db>,
    class: Type<'db>,
) -> Option<String> {
    let TypeDefinition::StaticClass(definition) = class.definition(db, environment)? else {
        return None;
    };
    let file = definition.program_file(db);
    let module = parsed_module(db, file.python_file(db)).load(db);
    let mut path = vec![definition.name(db)?];
    for (_, scope) in semantic_index(db, file).ancestor_scopes(definition.file_scope(db)) {
        let Some(enclosing) = scope.node().as_class() else {
            break;
        };
        path.push(enclosing.node(&module).name.to_string());
    }
    path.reverse();
    (path.len() > 1).then(|| path.join("."))
}

/// Normalize a `ty` display string into the type-annotation subset the Python
/// frontend can lower, or reject it (returning `None`) when it clearly falls
/// outside that subset.
///
/// `ty` displays a *value's* narrow type using literal spellings such as
/// `Literal[3]`, `Literal["hi"]`, or `bool`-narrowed `Literal[True]`. Smelt's
/// frontend widens those to the underlying primitive, so we do too. Anything
/// containing `ty`-internal markers (`Unknown`, `@Todo`, `<...>` special
/// forms) is treated as unresolved.
fn normalize_spelling(spelling: &str) -> Option<String> {
    let trimmed = spelling.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Reject clearly-dynamic or ty-internal renderings.
    if trimmed.contains("Unknown")
        || trimmed.contains("@Todo")
        || trimmed.contains('<')
        || trimmed.contains("Any")
    {
        return None;
    }
    // `ty` marks an instance of exactly `float` or `complex` with a trailing
    // `*` (`float*`), telling it apart from the `float` annotation, which
    // also admits an `int`. The frontend's `float` is that exact type.
    let exact = trimmed
        .replace("float*", "float")
        .replace("complex*", "complex");
    // Widen literal spellings to their underlying primitive.
    if let Some(widened) = widen_literal(&exact) {
        return Some(widened);
    }
    Some(exact)
}

/// Widen a `Literal[...]` (or `bool` literal) spelling to its primitive type.
///
/// `ty` reports the narrowest type it can prove (`Literal[3]` for the constant
/// `3`); the frontend's HIR carries primitive types (`int`), so a literal
/// spelling is widened to the matching primitive. Returns `None` when the
/// spelling is not a recognized literal form, or packs members of several
/// types, so the caller keeps it as-is and the frontend reads it member by
/// member.
fn widen_literal(spelling: &str) -> Option<String> {
    let inner = spelling.strip_prefix("Literal[")?.strip_suffix(']')?;
    // A comma inside a string literal splits it into parts with no known base,
    // which leaves the spelling to the frontend's parser.
    let mut bases = inner.split(',').map(|member| literal_base(member.trim()));
    let first = bases.next()??;
    bases
        .all(|base| base == Some(first))
        .then(|| first.to_owned())
}

/// The primitive type of one `Literal[...]` member, or `None` for a member that
/// has none (`bytes`, an enum member).
fn literal_base(member: &str) -> Option<&'static str> {
    if member == "True" || member == "False" {
        Some("bool")
    } else if member.starts_with('"') || member.starts_with('\'') {
        Some("str")
    } else if member.parse::<i128>().is_ok() {
        Some("int")
    } else if member.parse::<f64>().is_ok() {
        Some("float")
    } else {
        None
    }
}

#[cfg(test)]
#[expect(
    clippy::panic_in_result_fn,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "tests assert against fixed source and index known-good parse results"
)]
mod tests {
    use super::*;

    #[test]
    fn resolves_return_from_body_not_annotation() -> Result<()> {
        // No return annotation: ty infers `int` from `x + 1`.
        let resolved = resolve_module_types("def inc(x: int):\n    return x + 1\n", "m")?;
        let parsed = ruff_python_parser::parse_module("def inc(x: int):\n    return x + 1\n")?;
        let func = parsed.syntax().body[0].as_function_def_stmt().unwrap();
        assert_eq!(resolved.return_type_at(func.start().to_u32()), Some("int"));
        Ok(())
    }

    #[test]
    fn resolves_none_for_valueless_function() -> Result<()> {
        let resolved = resolve_module_types("def noop():\n    pass\n", "m")?;
        let parsed = ruff_python_parser::parse_module("def noop():\n    pass\n")?;
        let func = parsed.syntax().body[0].as_function_def_stmt().unwrap();
        assert_eq!(resolved.return_type_at(func.start().to_u32()), Some("None"));
        Ok(())
    }

    #[test]
    fn resolves_parameter_type() -> Result<()> {
        let src = "def f(x: int, y: str):\n    return x\n";
        let resolved = resolve_module_types(src, "m")?;
        let parsed = ruff_python_parser::parse_module(src)?;
        let func = parsed.syntax().body[0].as_function_def_stmt().unwrap();
        let x = func.parameters.iter().next().unwrap().as_parameter();
        assert_eq!(resolved.param_type_at(x.start().to_u32()), Some("int"));
        Ok(())
    }

    #[test]
    fn widens_literals() {
        assert_eq!(widen_literal("Literal[3]").as_deref(), Some("int"));
        assert_eq!(widen_literal("Literal[\"hi\"]").as_deref(), Some("str"));
        assert_eq!(widen_literal("Literal[True]").as_deref(), Some("bool"));
        assert_eq!(widen_literal("int"), None);
    }

    /// Members of several types are no one primitive, and neither is a text
    /// this split cannot read; the frontend lowers both from the spelling.
    #[test]
    fn keeps_literals_of_several_types() {
        assert_eq!(widen_literal("Literal[1, 2]").as_deref(), Some("int"));
        assert_eq!(widen_literal("Literal[1, \"a\"]"), None);
        assert_eq!(widen_literal("Literal[\"a, b\"]"), None);
    }

    #[test]
    fn rejects_dynamic_spellings() {
        assert_eq!(normalize_spelling("Unknown"), None);
        assert_eq!(normalize_spelling("int | Unknown"), None);
        assert_eq!(normalize_spelling("int"), Some("int".to_owned()));
        assert_eq!(
            normalize_spelling("str | None"),
            Some("str | None".to_owned())
        );
    }

    /// `ty`'s exact-`float` marker (`float*`) reads as the frontend's `float`.
    #[test]
    fn exact_float_marker_is_float() {
        assert_eq!(normalize_spelling("float*"), Some("float".to_owned()));
        assert_eq!(
            normalize_spelling("list[float*]"),
            Some("list[float]".to_owned())
        );
    }

    /// A top-level `NAME = call(...)` records the call's value type.
    #[test]
    fn resolves_module_binding_type() -> Result<()> {
        let src = "x = float(\"2.5\")\nlabel = str(3)\n";
        let resolved = resolve_module_types(src, "m")?;
        let parsed = ruff_python_parser::parse_module(src)?;
        let body = &parsed.syntax().body;
        assert_eq!(
            resolved.module_binding_type_at(body[0].start().to_u32()),
            Some("float")
        );
        assert_eq!(
            resolved.module_binding_type_at(body[1].start().to_u32()),
            Some("str")
        );
        Ok(())
    }

    /// What a test of truth proves is no part of the type of a returned value.
    #[test]
    fn a_tested_value_returns_its_type() -> Result<()> {
        let src = "def f(names: list[str]):\n    if names:\n        return 1, names\n    return 2, names\n";
        let resolved = resolve_module_types(src, "m")?;
        let spelling = resolved.return_type_at(0).context("the return type")?;
        assert!(!spelling.contains("Always"), "{spelling}");
        assert!(spelling.contains("list[str]"), "{spelling}");
        Ok(())
    }

    /// An item of a display records its type, unless it says it itself.
    #[test]
    fn resolves_display_item_types() -> Result<()> {
        let src = "table = {\"a\": float(\"1\"), \"b\": [str(2), 3]}\n";
        let resolved = resolve_module_types(src, "m")?;
        let at = |text: &str| -> Result<Option<&str>> {
            let offset = src.find(text).context("find the item")?;
            Ok(resolved.display_item_type_at(u32::try_from(offset)?))
        };
        assert_eq!(at("float(")?, Some("float"));
        assert_eq!(at("str(")?, Some("str"));
        assert_eq!(at("\"a\"")?, None);
        assert_eq!(at("[str")?, None);
        assert_eq!(at("3]")?, None);
        Ok(())
    }

    /// A dict display has the type of the `TypedDict` it is written for, and what
    /// it spreads its own.
    #[test]
    fn resolves_the_types_of_dictionaries() -> Result<()> {
        let src = "from typing import TypedDict\nclass Row(TypedDict, total=False):\n    a: int\ndef f(row: Row, plain: dict[str, int], key: str) -> Row:\n    one: Row = {**row, key: 1}\n    two = {**plain}\n    three = Row(**one)\n    return {\"a\": 2}\n";
        let resolved = resolve_module_types(src, "m")?;
        let offset = |text: &str| -> Result<u32> {
            Ok(u32::try_from(src.find(text).context("find the text")?)?)
        };
        assert_eq!(
            resolved.dict_display_type_at(offset("{**row")?),
            Some("Row")
        );
        assert_eq!(
            resolved.display_item_type_at(offset("row, key")?),
            Some("Row")
        );
        assert_eq!(
            resolved.dict_display_type_at(offset("{**plain")?),
            Some("dict[str, int]")
        );
        assert_eq!(
            resolved.display_item_type_at(offset("plain}")?),
            Some("dict[str, int]")
        );
        assert_eq!(resolved.display_item_type_at(offset("one)")?), Some("Row"));
        assert_eq!(
            resolved.dict_display_type_at(offset("{\"a\": 2")?),
            Some("Row")
        );
        Ok(())
    }
}
