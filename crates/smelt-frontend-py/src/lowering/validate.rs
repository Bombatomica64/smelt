/// Collect items already present in the shared crate for cross-module references.
fn visible_items(ctx: &HirCtx) -> HashMap<String, ItemId> {
    let mut items = HashMap::new();
    for (idx, item) in ctx.krate.items.iter().enumerate() {
        let Ok(item_idx) = u32::try_from(idx) else {
            continue;
        };
        let item_id = ItemId(item_idx);
        let Some(name) = item_name(&ctx.krate, item) else {
            continue;
        };
        // What another module calls `len` is this one's only by an import.
        let is_class = matches!(item, Item::Class(_));
        if !is_class && ruff_python_stdlib::builtins::is_python_builtin(name, ruff_python_ast::PythonVersion::default().minor, false) {
            continue;
        }
        items.insert(name.to_owned(), item_id);
    }
    items
}

/// Collect class method items already present in the shared crate.
fn visible_class_methods(ctx: &HirCtx) -> HashMap<String, HashMap<String, ItemId>> {
    let mut class_methods: HashMap<String, HashMap<String, ItemId>> = HashMap::new();
    for (idx, item) in ctx.krate.items.iter().enumerate() {
        let Item::Function(function) = item else {
            continue;
        };
        let FunctionOwner::ClassMethod { class, method } = function.owner else {
            continue;
        };
        let Ok(item_idx) = u32::try_from(idx) else {
            continue;
        };
        let Some(class_name) = ctx.krate.symbols.source(class) else {
            continue;
        };
        let Some(method_name) = ctx.krate.symbols.source(method) else {
            continue;
        };
        class_methods
            .entry(class_name.to_owned())
            .or_default()
            .insert(method_name.to_owned(), ItemId(item_idx));
    }
    class_methods
}

/// Collect class `@staticmethod` items already present in the shared crate.
fn visible_class_static_methods(ctx: &HirCtx) -> HashMap<String, HashMap<String, ItemId>> {
    let mut class_static_methods: HashMap<String, HashMap<String, ItemId>> = HashMap::new();
    for (idx, item) in ctx.krate.items.iter().enumerate() {
        let Item::Function(function) = item else {
            continue;
        };
        let FunctionOwner::ClassStaticMethod { class, method } = function.owner else {
            continue;
        };
        let Ok(item_idx) = u32::try_from(idx) else {
            continue;
        };
        let Some(class_name) = ctx.krate.symbols.source(class) else {
            continue;
        };
        let Some(method_name) = ctx.krate.symbols.source(method) else {
            continue;
        };
        class_static_methods
            .entry(class_name.to_owned())
            .or_default()
            .insert(method_name.to_owned(), ItemId(item_idx));
    }
    class_static_methods
}

/// Return true for module-level `__all__` metadata assignments.
fn is_module_all_assignment(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Assign(assign) => {
            let [target] = assign.targets.as_slice() else {
                return false;
            };
            matches!(target, Expr::Name(name) if name.id.as_str() == "__all__")
        }
        Stmt::AnnAssign(assign) => {
            matches!(assign.target.as_ref(), Expr::Name(name) if name.id.as_str() == "__all__")
        }
        _ => false,
    }
}

/// Whether an assignment *declares a type parameter* rather than a runtime value.
///
/// `T = TypeVar("T")` (PEP 484), `P = ParamSpec("P")` (PEP 612), and
/// `Ts = TypeVarTuple("Ts")` (PEP 646) are declarations consumed by the type
/// system. Python *requires* the statement — a bare `Generic[T]` will not
/// compile without it — but it binds nothing the program ever reads at runtime.
///
/// Smelt resolves a type-parameter reference structurally instead: a
/// `Generic[T]` marker base supplies a class's parameters
/// (`generic_marker_type_params`), and an unresolved annotation name lowers to
/// a placeholder class type that later phases match against them. So the
/// declaration has nothing to lower, and treating it as an ordinary call is what
/// made the statement Python demands into a hard error.
///
/// The bare and `typing.`-qualified spellings are both recognized, and the alias
/// spelling (`from typing import TypeVar as TV`) is deliberately not: this keys
/// on the constructor name only, which is the general rule these three PEPs
/// define, not a per-library pattern.
///
/// Returns the name the declaration binds, or `None` for any other statement.
fn type_param_declaration_name(stmt: &Stmt) -> Option<&str> {
    const TYPE_PARAM_CONSTRUCTORS: [&str; 3] = ["TypeVar", "ParamSpec", "TypeVarTuple"];

    let Stmt::Assign(assign) = stmt else {
        return None;
    };
    let [Expr::Name(target)] = assign.targets.as_slice() else {
        return None;
    };
    let Expr::Call(call) = assign.value.as_ref() else {
        return None;
    };
    let constructor = match call.func.as_ref() {
        Expr::Name(name) => name.id.as_str(),
        // `typing.TypeVar("T")` / `typing_extensions.ParamSpec("P")`.
        Expr::Attribute(attribute) => attribute.attr.as_str(),
        _ => return None,
    };
    TYPE_PARAM_CONSTRUCTORS
        .contains(&constructor)
        .then(|| target.id.as_str())
}

/// Whether a class-body assignment is `CPython` metadata rather than a class
/// variable.
///
/// `__slots__` declares the instance attribute storage and `__match_args__` the
/// positional order used by structural pattern matching. Both describe a shape
/// Smelt already derives from the lowered class — fields and their declaration
/// order — so re-materializing them as class variables would duplicate the
/// class's own definition, and rejecting them (they are tuples, not literals)
/// blocked classes that merely declare their layout the idiomatic way.
///
/// This is the class-body counterpart to skipping `__all__` at module level.
fn is_class_metadata_assignment(assign: &StmtAssign) -> bool {
    const CLASS_METADATA_NAMES: [&str; 2] = ["__slots__", "__match_args__"];

    let [Expr::Name(target)] = assign.targets.as_slice() else {
        return false;
    };
    CLASS_METADATA_NAMES.contains(&target.id.as_str())
}

/// Derive a stable Python module name from a source path.
fn module_name_from_path(path: &str) -> String {
    let source_path = Path::new(path);
    if source_path.file_name().and_then(|name| name.to_str()) == Some("__init__.py")
        && let Some(parent) = source_path.parent().and_then(Path::file_name)
    {
        return parent.to_string_lossy().into_owned();
    }
    source_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "__main__".to_owned())
}

/// Derive all import keys that can refer to a Python source path.
fn module_names_from_path(path: &str) -> Vec<String> {
    let source_path = Path::new(path);
    let mut names = Vec::new();
    if source_path.file_name().and_then(|name| name.to_str()) == Some("__init__.py") {
        if let Some(package) = package_name_from_path(path) {
            names.push(package);
        }
    } else if let Some(dotted) = dotted_module_name_from_path(path) {
        names.push(dotted);
    }
    if let Some(stem) = source_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        && !names.iter().any(|name| name == &stem)
    {
        names.push(stem);
    }
    if names.is_empty() {
        names.push("__main__".to_owned());
    }
    names
}

/// Return the package key for a source path when it is inside a package.
fn package_name_from_path(path: &str) -> Option<String> {
    let source_path = Path::new(path);
    if source_path.file_name().and_then(|name| name.to_str()) == Some("__init__.py") {
        return source_path
            .parent()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned());
    }
    source_path
        .parent()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
}

/// Return a dotted `package.module` key for package member files.
fn dotted_module_name_from_path(path: &str) -> Option<String> {
    let source_path = Path::new(path);
    let package = source_path.parent().and_then(Path::file_name)?;
    let stem = source_path.file_stem()?;
    Some(format!(
        "{}.{}",
        package.to_string_lossy(),
        stem.to_string_lossy()
    ))
}

/// Return an item's source name when available.
///
/// The SOURCE spelling, not the Rust rendering: a TypeScript module's
/// `export const LIMIT` or `function addTwo` renders as `limit`/`add_two`,
/// and `from consts import LIMIT` names it by what the module wrote.
fn item_name<'a>(krate: &'a smelt_hir::Crate, hir_item: &Item) -> Option<&'a str> {
    let symbol = match hir_item {
        Item::Function(function) => function.name,
        Item::Class(class) => class.name,
        Item::Interface(interface) => interface.name,
        Item::TypeAlias(alias) => alias.name,
        Item::Const(const_item) => const_item.name,
        Item::MutableGlobal(global_item) => global_item.name,
    };
    krate.symbols.source(symbol)
}
