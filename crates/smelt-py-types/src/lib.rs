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
//! [`displayable_type`] drops dynamic results. The frontend can specialize a
//! function separately for each concrete set of arguments at its call sites.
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
//! Smelt is a batch compiler; `ty` is incremental. The simplest correct
//! integration is a fresh [`db::SmeltTyDb`] per resolved module. The source is
//! materialized into a temporary directory and checked through an `OsSystem`;
//! default analysis settings and ty's vendored typeshed provide the remainder
//! of the environment. Reuse/caching is a later optimization, not a correctness
//! concern.

#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "Ruff AST statement matches group all non-block variants in one fallback arm"
)]

use std::collections::HashMap;

mod check;
mod constructors;
pub(crate) mod db;

pub use check::{
    CheckDiagnostic, CheckSeverity, CheckSource, check_sources, resolve_program_types,
};

use anyhow::{Context, Result, anyhow};
use ruff_db::files::system_path_to_file;
use ruff_db::parsed::parsed_module;
use ruff_db::system::{OsSystem, SystemPathBuf};
use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{Expr, ExprContext, Stmt, StmtFunctionDef};
use ruff_text_size::Ranged;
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
    /// Module-level `NAME = value` statement start offset → resolved type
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
    /// Start offset of a dict display → the resolved spelling of its type, that of
    /// the slot it is written in where it fits there.
    dict_displays: HashMap<u32, String>,
}

impl ResolvedModuleTypes {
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

    /// Return the resolved type spelling of the dict display that starts at byte
    /// `offset` (`Row` for the display in `row: Row = {"id": 1}`), if `ty` resolved
    /// one.
    ///
    /// `offset` is a plain `u32` byte offset; see [`Self::return_type_at`].
    #[must_use]
    pub fn dict_display_type_at(&self, offset: u32) -> Option<&str> {
        self.dict_displays.get(&offset).map(String::as_str)
    }
}

/// Resolve, via `ty`, the return and parameter types of every function/method
/// in `source`.
///
/// `module_stem` is the file stem used for the temporary `.py` file (e.g.
/// `"main"`); it only affects `ty`'s module naming, not the result keys.
///
/// The source is written into a fresh temporary directory and checked with a
/// local ty database over an `OsSystem`. A resolved type is recorded only
/// when `ty` produces a *representable, concrete* spelling — dynamic/unknown
/// results (`Unknown`, `Any`, `Never`, unresolved imports) are intentionally
/// dropped so the frontend keeps them as an explicit boundary rather than
/// silently widening to a catch-all.
///
/// # Errors
/// Returns an error if the temporary project cannot be created or `ty` cannot
/// open the file. A `ty` *checker* error on the file is not fatal: it yields an
/// empty result so the caller falls back to annotation-based lowering.
pub fn resolve_module_types(source: &str, module_stem: &str) -> Result<ResolvedModuleTypes> {
    let dir = unique_temp_dir();
    std::fs::create_dir_all(&dir).context("create ty resolution project dir")?;
    // Clean up defensively even if a later step fails; ignore removal errors.
    // Constructed before any fallible step so the directory is always removed.
    let guard = TempDirGuard(dir.clone());

    let stem = if module_stem.is_empty() {
        "smelt_module"
    } else {
        module_stem
    };
    let file_path = dir.join(format!("{stem}.py"));
    std::fs::write(&file_path, source).context("write ty resolution source")?;

    let root = SystemPathBuf::from_path_buf(dir)
        .map_err(|original| anyhow!("non-UTF-8 temp dir path: {}", original.display()))?;
    let system = OsSystem::new(&root);
    let db = SmeltTyDb::new(system, root)?;

    let file_system_path = SystemPathBuf::from_path_buf(file_path)
        .map_err(|original| anyhow!("non-UTF-8 source path: {}", original.display()))?;
    let resolved = program_types(&db, std::slice::from_ref(&file_system_path))?
        .pop()
        .context("missing module")?;
    drop(guard);
    Ok(resolved)
}

/// Collect class bindings before visiting calls, independently of import order.
fn program_types(db: &SmeltTyDb, paths: &[SystemPathBuf]) -> Result<Vec<ResolvedModuleTypes>> {
    let mut constructors = constructors::Constructors::default();
    for (index, path) in paths.iter().enumerate() {
        let file = system_path_to_file(db, path).context("resolve file in ty db")?;
        let program_file = db.program().program_file(db, file);
        let parsed = parsed_module(db, program_file.python_file(db)).load(db);
        constructors.index(
            index,
            &SemanticModel::new(db, program_file),
            &parsed.syntax().body,
        );
    }
    let mut modules = paths
        .iter()
        .map(|path| file_types(db, path, &mut constructors))
        .collect::<Result<Vec<_>>>()?;
    constructors.finish(db, &mut modules);
    Ok(modules)
}

/// The types ty finds in the file at `path` of `db`.
fn file_types<'db>(
    db: &'db SmeltTyDb,
    path: &SystemPathBuf,
    constructors: &mut constructors::Constructors<'db>,
) -> Result<ResolvedModuleTypes> {
    let file = system_path_to_file(db, path).context("resolve file in ty db")?;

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
        constructors,
        db,
        environment: &environment,
        model: &model,
        resolved: ResolvedModuleTypes::default(),
    };
    collector.collect_stmts(&parsed.syntax().body);
    collector.collect_module_bindings(&parsed.syntax().body);
    collector.visit_body(&parsed.syntax().body);
    Ok(collector.resolved)
}

/// Best-effort temporary directory removal on drop.
struct TempDirGuard(std::path::PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        // Best-effort cleanup; a leftover temp dir is harmless.
        drop(std::fs::remove_dir_all(&self.0));
    }
}

/// Build a unique temporary directory path for one resolution.
///
/// The process id plus a monotonic counter keeps concurrent resolutions (and
/// repeated runs in the same process) from colliding.
fn unique_temp_dir() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    std::env::temp_dir().join(format!("smelt-ty-resolve-{pid}-{seq}"))
}

/// Walks a module's statements, recording `ty`-resolved return/parameter types.
///
/// Nested functions and class methods are visited too, so closures/methods
/// defined inside other definitions are also resolved; but a function's return
/// type is derived only from the `return` statements in *its own* body, not
/// those of nested functions (see [`FunctionReturnVisitor`]).
struct TypeCollector<'a, 'db> {
    /// Call evidence for classes throughout the program.
    constructors: &'a mut constructors::Constructors<'db>,
    /// `ty` project database used to display resolved types.
    db: &'db SmeltTyDb,
    /// Program context a resolved `Type` is rendered against (ty 0.0.10+).
    environment: &'a ProgramEnvironment<'db>,
    /// `ty` semantic model used to query inferred node types.
    model: &'a SemanticModel<'db>,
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
            let Stmt::Assign(assign) = stmt else {
                self.collect_module_bindings(child_stmts(stmt));
                continue;
            };
            if !assign.targets.iter().any(Expr::is_name_expr) {
                continue;
            }
            if let Some(ty) = assign.value.inferred_type(self.model)
                && let Some(spelling) = displayable_type(self.db, self.environment, ty)
            {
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
            && let Some(ty) = item.inferred_type(self.model)
            && let Some(spelling) = displayable_type(self.db, self.environment, ty)
        {
            self.resolved
                .display_items
                .insert(item.start().to_u32(), spelling);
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
                if !call.arguments.args.is_empty()
                    && matches!(
                        call.func.inferred_type(self.model),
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
            db: self.db,
            environment: self.environment,
            model: self.model,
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
        }
        if let Some(stored) = value {
            self.record_item(stored);
        }
        if let Stmt::AugAssign(aug) = stmt {
            self.visit_expr(&aug.value);
        } else {
            walk_stmt(self, stmt);
        }
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        if let Expr::Attribute(attribute) = expr
            && attribute.ctx == ExprContext::Store
            && let Some(ty) = expr.inferred_type(self.model)
            && let Some(spelling) = displayable_type(self.db, self.environment, ty)
        {
            self.resolved
                .attribute_stores
                .insert(expr.start().to_u32(), spelling);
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
        if let Expr::Call(call) = expr {
            self.record_constructor(call);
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
    /// `ty` project database used to display resolved types.
    db: &'db SmeltTyDb,
    /// Program context a resolved `Type` is rendered against (ty 0.0.10+).
    environment: &'a ProgramEnvironment<'db>,
    /// `ty` semantic model used to query inferred expression types.
    model: &'a SemanticModel<'db>,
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
                    let spelling = value
                        .inferred_type(self.model)
                        .and_then(|ty| displayable_type(self.db, self.environment, ty));
                    self.spellings.push(spelling);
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
    let spelling = spelling_with_class_paths(db, environment, ty);
    normalize_spelling(&without_truthiness(&spelling))
}

/// `spelling` without what a test of truth proved (`list[str] & ~AlwaysFalsy` after
/// `if names:`), which says which values are left and not of what type they are.
fn without_truthiness(spelling: &str) -> String {
    spelling
        .replace(" & ~AlwaysFalsy", "")
        .replace(" & ~AlwaysTruthy", "")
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
