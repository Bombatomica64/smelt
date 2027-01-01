//! Declaration stub emission for TypeScript and Python LSPs.
//!
//! Every lowered source module gets a `.d.ts` and a `.pyi` beside it, so an
//! editor resolving the module from either language sees its lowered surface.
//! Those files sit in the user's source tree, so writing one is guarded by
//! ownership: a stub is written only over nothing or over a file that starts
//! with Smelt's own stub header ([`ClaimedStub`]), never over a hand-written
//! declaration; it is rewritten only when its bytes change, so an editor or a
//! build tool watching mtimes sees no churn; and two sources whose stubs would
//! land on one path (`a.ts` and `a.mts` both declare `a.d.ts`) are refused
//! before anything is written.

use smelt_hir::{Crate, Function, Item, ModuleId, Step, Type};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::report::push_fmt;

/// The two stub languages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StubKind {
    /// A TypeScript declaration file (`.d.ts`).
    TypeScript,
    /// A Python stub (`.pyi`).
    Python,
}

impl StubKind {
    /// Both kinds, in the order they are written.
    const ALL: [Self; 2] = [Self::TypeScript, Self::Python];

    /// The extension replacing the source's.
    const fn extension(self) -> &'static str {
        match self {
            Self::TypeScript => "d.ts",
            Self::Python => "pyi",
        }
    }

    /// The first line of every stub of this kind; it marks the file as Smelt's.
    const fn header(self) -> &'static str {
        match self {
            Self::TypeScript => smelt_hir::TS_STUB_HEADER,
            Self::Python => smelt_hir::PY_STUB_HEADER,
        }
    }

    /// The stub of `module`, whose source is the file `source`, starting with
    /// [`Self::header`].
    fn render(self, krate: &Crate, module: ModuleId, source: &Path) -> String {
        match self {
            Self::TypeScript => typescript_declaration(krate, module),
            Self::Python => python_module_stub(krate, module, source)
                .unwrap_or_else(|| python_declaration(krate, module)),
        }
    }
}

/// The TypeScript declaration of `module`, as the TypeScript checker reads a
/// Python module that TypeScript imports.
pub(crate) fn typescript_stub(krate: &Crate, module: ModuleId) -> String {
    typescript_declaration(krate, module)
}

/// The Python stub of `module`, as ty reads a TypeScript module that Python imports.
pub(crate) fn python_stub(krate: &Crate, module: ModuleId) -> String {
    python_declaration(krate, module)
}

/// A stub destination Smelt may write: nothing is there, or the file there
/// carries Smelt's stub header of the same kind.
///
/// Only [`Self::claim`] builds one, and it reads the file to decide, so a
/// hand-written declaration can never be overwritten.
#[derive(Debug)]
struct ClaimedStub {
    /// Where the stub goes.
    path: PathBuf,
    /// What kind of stub may go there.
    kind: StubKind,
    /// The bytes there now, if any.
    existing: Option<String>,
}

impl ClaimedStub {
    /// Claims `path` for a `kind` stub, or answers `None` when the file there
    /// is not Smelt's.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be read.
    fn claim(path: PathBuf, kind: StubKind) -> io::Result<Option<Self>> {
        match fs::read(&path) {
            Ok(bytes) => Ok(String::from_utf8(bytes)
                .ok()
                .filter(|text| text.starts_with(kind.header()))
                .map(|existing| Self {
                    path,
                    kind,
                    existing: Some(existing),
                })),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Some(Self {
                path,
                kind,
                existing: None,
            })),
            Err(error) => Err(error),
        }
    }

    /// Writes the stub of `module`, the file `source`, here, unless the bytes
    /// are already there.
    fn write(self, krate: &Crate, module: ModuleId, source: &Path) -> io::Result<()> {
        let text = self.kind.render(krate, module, source);
        if self.existing.as_deref() == Some(text.as_str()) {
            return Ok(());
        }
        fs::write(&self.path, text)
    }
}

/// Emit `.d.ts` and `.pyi` files next to each lowered source module.
///
/// A module inside an installed package (a path with a `node_modules`
/// component) gets no stub: Smelt never writes into installed packages. Such a
/// module is a file a package's typed version lays over the installed package,
/// in memory only (see `crate::sound`), and its stub would overwrite the
/// package's own `index.d.ts` or add files to it. A declaration file gets none
/// either: it is already one.
///
/// A destination holding a file Smelt did not write is left alone, with a
/// warning; see the module docs.
///
/// # Errors
///
/// Returns an error, before writing anything, when two modules' stubs would
/// land on one path; or when a declaration file cannot be read or written.
pub fn emit_type_declarations(
    krate: &Crate,
    modules: &[(String, ModuleId)],
) -> Result<(), Box<dyn std::error::Error>> {
    let planned = plan_stubs(modules)?;
    for (destination, (kind, module, source)) in planned {
        match ClaimedStub::claim(destination.clone(), kind)? {
            Some(claimed) => claimed.write(krate, module, Path::new(source))?,
            None => {
                let _ignored = writeln!(
                    io::stderr().lock(),
                    "warning[stubs]: left `{}` alone: it was not written by smelt",
                    destination.display()
                );
            }
        }
    }
    Ok(())
}

/// Every stub to write, by destination: its kind, module and source path.
///
/// # Errors
///
/// Two sources whose stubs share a destination.
fn plan_stubs(
    modules: &[(String, ModuleId)],
) -> Result<BTreeMap<PathBuf, (StubKind, ModuleId, &str)>, String> {
    let mut planned = BTreeMap::new();
    for (path, module_id) in modules {
        if is_declaration_path(path) || is_installed_package_path(path) {
            continue;
        }
        for kind in StubKind::ALL {
            let mut destination = Path::new(path).to_path_buf();
            destination.set_extension(kind.extension());
            if let Some((_, _, other)) =
                planned.insert(destination.clone(), (kind, *module_id, path.as_str()))
            {
                return Err(format!(
                    "the declaration stubs of `{other}` and `{path}` would both be written to `{}`; \
                     rename one of the sources",
                    destination.display()
                ));
            }
        }
    }
    Ok(planned)
}

/// Return whether a path lies inside an installed package (`node_modules`).
fn is_installed_package_path(path: &str) -> bool {
    Path::new(path)
        .components()
        .any(|component| component.as_os_str() == "node_modules")
}

/// Return whether a path is already a declaration/stub file.
pub(crate) fn is_declaration_path(path: &str) -> bool {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|file_name| {
            let lower_name = file_name.to_ascii_lowercase();
            lower_name.ends_with(".d.ts")
                || lower_name.ends_with(".d.mts")
                || lower_name.ends_with(".d.cts")
        })
        || Path::new(path)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pyi"))
}

/// The module `module_id` names, if it exists.
fn module_of(krate: &Crate, module_id: ModuleId) -> Option<&smelt_hir::Module> {
    usize::try_from(module_id.0)
        .ok()
        .and_then(|index| krate.modules.get(index))
}

/// The item `item_id` names, if it exists.
fn item_of(krate: &Crate, item_id: smelt_hir::ItemId) -> Option<&Item> {
    usize::try_from(item_id.0)
        .ok()
        .and_then(|index| krate.items.get(index))
}

/// The function `item_id` names, if it is one.
fn function_of(krate: &Crate, item_id: smelt_hir::ItemId) -> Option<&Function> {
    match item_of(krate, item_id) {
        Some(Item::Function(function)) => Some(function),
        _ => None,
    }
}

/// The stub of the Python module `source`, from the text its author wrote.
/// `None` for a TypeScript module.
#[cfg(feature = "python")]
fn python_module_stub(krate: &Crate, module_id: ModuleId, source: &Path) -> Option<String> {
    if source.extension().is_none_or(|extension| extension != "py") {
        return None;
    }
    let text = fs::read_to_string(source).ok()?;
    let types = inferred_types(krate, module_of(krate, module_id)?);
    let declared = smelt_frontend_py::stub::python_stub(&text, &types)?;
    Some(format!("{}\n\n{declared}", smelt_hir::PY_STUB_HEADER))
}

/// See the variant with the Python frontend: without it no module is one of
/// Python's.
#[cfg(not(feature = "python"))]
const fn python_module_stub(
    _krate: &Crate,
    _module_id: ModuleId,
    _source: &Path,
) -> Option<String> {
    None
}

/// The types of what `module` declares, for what its source leaves out. A type
/// that only the program has (`__smelt`), or that is not known, is none.
#[cfg(feature = "python")]
fn inferred_types(
    krate: &Crate,
    module: &smelt_hir::Module,
) -> smelt_frontend_py::stub::InferredTypes {
    let spelled = |ty: smelt_hir::TypeId| {
        Some(py_type_as(krate, ty, PyDetail::Exact))
            .filter(|text| !text.contains("__smelt") && !text.contains("typing.Any"))
    };
    let answer = |function: &Function| match krate.types.get(function.return_ty) {
        Some(Type::Future(inner)) if function.is_async => spelled(*inner),
        _ => spelled(function.return_ty),
    };
    let mut types = smelt_frontend_py::stub::InferredTypes::default();
    for item in module
        .items
        .iter()
        .filter_map(|item_id| item_of(krate, *item_id))
    {
        match item {
            Item::Function(function) => {
                let name = symbol_name(krate, function.name).to_owned();
                types
                    .results
                    .extend(answer(function).map(|text| (name, text)));
            }
            Item::Const(constant) => {
                let name = symbol_name(krate, constant.name).to_owned();
                types
                    .variables
                    .extend(spelled(constant.ty).map(|text| (name, text)));
            }
            Item::MutableGlobal(global) => {
                let name = symbol_name(krate, global.name).to_owned();
                types
                    .variables
                    .extend(spelled(global.ty).map(|text| (name, text)));
            }
            Item::Class(class) => {
                let owner = symbol_name(krate, class.name);
                let fields = class.fields.iter().map(|field| {
                    let name = symbol_name(krate, field.name).to_owned();
                    let ty = spelled(field.ty).unwrap_or_else(|| "typing.Any".to_owned());
                    (name, ty)
                });
                types.attributes.insert(owner.to_owned(), fields.collect());
                let methods = class.methods.iter().chain(&class.static_methods);
                for method in methods.filter_map(|id| function_of(krate, *id)) {
                    let name = symbol_name(krate, method_source_name(method));
                    types
                        .results
                        .extend(answer(method).map(|text| (format!("{owner}.{name}"), text)));
                }
            }
            Item::Interface(_) | Item::TypeAlias(_) => {}
        }
    }
    types
}

/// A module's public surface: each of its own items under its own name, then
/// each item it re-exports under the name it exports it as.
fn module_surface(
    krate: &Crate,
    module: &smelt_hir::Module,
) -> Vec<(smelt_hir::Symbol, smelt_hir::ItemId)> {
    let own = module.items.iter().filter_map(|item_id| {
        let name = match item_of(krate, *item_id)? {
            Item::Function(function)
                if matches!(function.owner, smelt_hir::FunctionOwner::Module) =>
            {
                function.name
            }
            Item::Class(class) => class.name,
            Item::Interface(interface) => interface.name,
            Item::TypeAlias(alias) => alias.name,
            Item::Const(constant) => constant.name,
            Item::MutableGlobal(global) => global.name,
            Item::Function(_) => return None,
        };
        // A copy made for one call (`f$int`, `__smelt_of_`) is not the module's.
        // No name that Python code writes has a `$`.
        let is_copy = module.source.language == smelt_hir::Language::Python
            && symbol_name(krate, name).contains('$');
        (!is_copy && !is_synthesized(krate, name)).then_some((name, *item_id))
    });
    own.chain(module.reexports.iter().copied()).collect()
}

/// Whether the lowering made `name` up, so that no caller can write it.
fn is_synthesized(krate: &Crate, name: smelt_hir::Symbol) -> bool {
    krate.symbols.origin(name) == smelt_hir::SymbolOrigin::Synthesized
        || symbol_name(krate, name).contains("__smelt")
}

/// The name a method is called by: its owner records the source spelling.
const fn method_source_name(method: &Function) -> smelt_hir::Symbol {
    match method.owner {
        smelt_hir::FunctionOwner::ClassMethod { method: name, .. }
        | smelt_hir::FunctionOwner::ClassStaticMethod { method: name, .. } => name,
        smelt_hir::FunctionOwner::Module | smelt_hir::FunctionOwner::Constructor { .. } => {
            method.name
        }
    }
}

/// Whether a parameter is the explicit receiver of a Python method.
fn is_receiver(krate: &Crate, param: &smelt_hir::Param) -> bool {
    matches!(symbol_name(krate, param.name), "self" | "cls" | "this")
}

/// The parameters a caller passes, with whether each may be left out: those
/// past `required_params` have a default.
fn caller_params<'function>(
    krate: &Crate,
    function: &'function Function,
) -> Vec<(&'function smelt_hir::Param, bool)> {
    let params = function
        .params
        .iter()
        .filter(|param| !is_receiver(krate, param))
        .collect::<Vec<_>>();
    let required = function.required_params.unwrap_or(params.len());
    params
        .into_iter()
        .enumerate()
        .map(|(index, param)| (param, index >= required && function.rest != Some(index)))
        .collect()
}

/// TypeScript `<T, U>` for `params`, or nothing.
fn ts_type_params(krate: &Crate, params: &[smelt_hir::TypeParamDef]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let known = |word: &str, ty: Option<smelt_hir::TypeId>| {
        ty.map(|bound| ts_type(krate, bound))
            .filter(|text| text != "unknown")
            .map_or_else(String::new, |text| format!(" {word} {text}"))
    };
    let declared = params
        .iter()
        .map(|param| {
            let bound = known("extends", param.constraint);
            let default = known("=", param.default);
            format!("{}{bound}{default}", symbol_name(krate, param.name))
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("<{declared}>")
}

/// Whether `class` is made for a Python `TypedDict`, which is its keys: every other
/// member of it is Smelt's.
fn is_typed_dict(class: &smelt_hir::Class) -> bool {
    class
        .protocols
        .iter()
        .any(|protocol| matches!(protocol, smelt_hir::ClassProtocol::PyTypedDict { .. }))
}

/// TypeScript `(a: number, b?: string): R` of a function.
fn ts_signature(krate: &Crate, function: &Function) -> String {
    ts_signature_of(krate, function, |_| true)
}

/// [`ts_signature`] of a function up to the first parameter that is not `declared`:
/// arguments are given by position, so one after it would land in its place.
fn ts_signature_of(krate: &Crate, function: &Function, declared: impl Fn(&str) -> bool) -> String {
    let params = caller_params(krate, function)
        .into_iter()
        .take_while(|(param, _)| declared(symbol_name(krate, param.name)))
        .map(|(param, optional)| {
            let rest = function
                .params
                .iter()
                .position(|candidate| std::ptr::eq(candidate, param))
                == function.rest;
            format!(
                "{}{}{}: {}",
                if rest { "..." } else { "" },
                symbol_name(krate, param.name),
                if optional { "?" } else { "" },
                ts_type(krate, param.ty)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("({params}): {}", ts_return_type(krate, function.return_ty))
}

/// TypeScript `get size(): number;` and `set size(value: number);` of each
/// property of `class`.
fn ts_properties(krate: &Crate, class: &smelt_hir::Class) -> String {
    let is_field = |name| class.fields.iter().any(|field| field.name == name);
    let mut out = String::new();
    for property in &class.descriptors {
        if is_field(property.name) {
            continue;
        }
        let prefix = if property.is_static { "static " } else { "" };
        let name = ts_property_name(symbol_name(krate, property.name));
        let read = ts_type(krate, property.read_ty);
        push_fmt(&mut out, format_args!("  {prefix}get {name}(): {read};\n"));
        if let Some(written) = property.write_ty {
            let ty = ts_type(krate, written);
            push_fmt(
                &mut out,
                format_args!("  {prefix}set {name}(value: {ty});\n"),
            );
        }
    }
    out
}

/// Whether `item` is what a property of `class` runs when it is read or written.
fn is_property_function(class: &smelt_hir::Class, item: smelt_hir::ItemId) -> bool {
    class
        .descriptors
        .iter()
        .any(|property| [property.getter, property.setter].contains(&Some(item)))
}

/// TypeScript ` extends Base<number>` of `class`, when `surface` declares its
/// base.
fn ts_base(
    krate: &Crate,
    class: &smelt_hir::Class,
    surface: &[(smelt_hir::Symbol, smelt_hir::ItemId)],
) -> String {
    let declared = class.base.filter(|base| {
        surface.iter().any(|(name, item)| {
            name == base && matches!(item_of(krate, *item), Some(Item::Class(_)))
        })
    });
    let args = class
        .base_args
        .iter()
        .map(|arg| ts_type(krate, *arg))
        .collect::<Vec<_>>();
    declared.map_or_else(String::new, |base| {
        let given = if args.is_empty() {
            String::new()
        } else {
            format!("<{}>", args.join(", "))
        };
        format!(" extends {}{given}", symbol_name(krate, base))
    })
}

/// Format a TypeScript declaration file for one HIR module: every function,
/// class (fields, constructor, methods, static methods), interface, type
/// alias and constant of its surface, own or re-exported.
#[must_use]
fn typescript_declaration(krate: &Crate, module_id: ModuleId) -> String {
    let Some(module) = module_of(krate, module_id) else {
        return String::new();
    };
    let mut out = String::new();
    out.push_str(smelt_hir::TS_STUB_HEADER);
    out.push_str("\n\n");
    let surface = module_surface(krate, module);
    for (exported, item_id) in surface.iter().copied() {
        let name = symbol_name(krate, exported);
        let Some(item) = item_of(krate, item_id) else {
            continue;
        };
        match item {
            Item::Function(function) => push_fmt(
                &mut out,
                format_args!(
                    "export declare function {name}{}{};\n",
                    ts_type_params(krate, &function.type_params),
                    ts_signature(krate, function)
                ),
            ),
            Item::Class(class) => {
                push_fmt(
                    &mut out,
                    format_args!(
                        "export declare class {name}{}{} {{\n",
                        ts_type_params(krate, &class.type_params),
                        ts_base(krate, class, &surface)
                    ),
                );
                let is_row = is_typed_dict(class);
                let is_declared =
                    |member: &str| !(is_row && smelt_hir::is_typed_dict_member(member));
                let fields = class.fields.iter();
                for field in fields.filter(|field| is_declared(symbol_name(krate, field.name))) {
                    push_fmt(
                        &mut out,
                        format_args!(
                            "  {}: {};\n",
                            ts_property_name(symbol_name(krate, field.name)),
                            ts_type(krate, field.ty)
                        ),
                    );
                }
                if let Some(constructor) = class.constructor.and_then(|id| function_of(krate, id)) {
                    let signature = ts_signature_of(krate, constructor, is_declared);
                    let params = signature
                        .rsplit_once("): ")
                        .map_or(signature.as_str(), |(head, _)| head);
                    push_fmt(&mut out, format_args!("  constructor{params});\n"));
                }
                out.push_str(&ts_properties(krate, class));
                for (methods, prefix) in [(&class.methods, ""), (&class.static_methods, "static ")]
                {
                    let called = methods
                        .iter()
                        .filter(|id| !is_row && !is_property_function(class, **id));
                    for method in called.filter_map(|id| function_of(krate, *id)) {
                        let method_name = method_source_name(method);
                        if is_synthesized(krate, method_name) {
                            continue;
                        }
                        push_fmt(
                            &mut out,
                            format_args!(
                                "  {prefix}{}{}{};\n",
                                ts_property_name(symbol_name(krate, method_name)),
                                ts_type_params(krate, &method.type_params),
                                ts_signature(krate, method)
                            ),
                        );
                    }
                }
                out.push_str("}\n");
            }
            Item::Interface(interface) => {
                push_fmt(
                    &mut out,
                    format_args!(
                        "export interface {name}{} {{\n",
                        ts_type_params(krate, &interface.type_params)
                    ),
                );
                // A method may have a field for its slot.
                let is_method = |field| interface.methods.iter().any(|method| method.name == field);
                for field in interface
                    .fields
                    .iter()
                    .filter(|field| !is_method(field.name))
                {
                    push_fmt(
                        &mut out,
                        format_args!(
                            "  {}: {};\n",
                            ts_property_name(symbol_name(krate, field.name)),
                            ts_type(krate, field.ty)
                        ),
                    );
                }
                for method in &interface.methods {
                    let params = method
                        .params
                        .iter()
                        .map(|param| {
                            format!(
                                "{}: {}",
                                symbol_name(krate, param.name),
                                ts_type(krate, param.ty)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    push_fmt(
                        &mut out,
                        format_args!(
                            "  {}({params}): {};\n",
                            ts_property_name(symbol_name(krate, method.name)),
                            ts_type(krate, method.return_ty)
                        ),
                    );
                }
                out.push_str("}\n");
            }
            Item::TypeAlias(alias) => push_fmt(
                &mut out,
                format_args!(
                    "export type {name}{} = {};\n",
                    ts_type_params(krate, &alias.type_params),
                    ts_type_body(krate, alias.ty)
                ),
            ),
            Item::Const(constant) => {
                push_fmt(
                    &mut out,
                    format_args!(
                        "export declare const {name}: {};\n",
                        ts_type(krate, constant.ty)
                    ),
                );
            }
            Item::MutableGlobal(global) => {
                push_fmt(
                    &mut out,
                    format_args!(
                        "export declare let {name}: {};\n",
                        ts_type(krate, global.ty)
                    ),
                );
            }
        }
    }
    // A stub is a module even when the module exports nothing.
    out.push_str("export {};\n");
    out
}

/// Python `[T, U]`-free generics: the `TypeVar`s `params` need, declared once
/// per stub in `declared`.
fn py_type_vars(
    krate: &Crate,
    params: &[smelt_hir::TypeParamDef],
    declared: &mut Vec<String>,
    out: &mut String,
) {
    for param in params {
        let name = symbol_name(krate, param.name).to_owned();
        if !declared.contains(&name) {
            push_fmt(out, format_args!("{name} = typing.TypeVar({name:?})\n"));
            declared.push(name);
        }
    }
}

/// Python `(self, a: float, b: str = ...) -> R` of a function; `receiver`
/// prefixes `self`. An async function's `Awaitable[T]` result is its `T`.
fn py_signature(krate: &Crate, function: &Function, receiver: Option<&str>) -> String {
    let params = receiver
        .map(str::to_owned)
        .into_iter()
        .chain(
            caller_params(krate, function)
                .into_iter()
                .map(|(param, optional)| {
                    format!(
                        "{}: {}{}",
                        symbol_name(krate, param.name),
                        py_type(krate, param.ty),
                        if optional { " = ..." } else { "" }
                    )
                }),
        )
        .collect::<Vec<_>>()
        .join(", ");
    let returned = match krate.types.get(function.return_ty) {
        Some(Type::Future(inner)) if function.is_async => *inner,
        _ => function.return_ty,
    };
    format!("({params}) -> {}", py_type(krate, returned))
}

/// `def` or `async def`.
const fn py_def(function: &Function) -> &'static str {
    if function.is_async {
        "async def"
    } else {
        "def"
    }
}

/// Format a Python stub file for one HIR module: every function, class
/// (fields, constructor, methods, static methods) and constant of its
/// surface, own or re-exported, with the `TypeVar`s its generics need.
#[must_use]
fn python_declaration(krate: &Crate, module_id: ModuleId) -> String {
    let Some(module) = module_of(krate, module_id) else {
        return String::new();
    };
    let mut out = String::new();
    out.push_str(smelt_hir::PY_STUB_HEADER);
    out.push_str("\n\nimport typing\n\n");
    let mut type_vars = Vec::new();
    for (exported, item_id) in module_surface(krate, module) {
        let name = symbol_name(krate, exported);
        let Some(item) = item_of(krate, item_id) else {
            continue;
        };
        match item {
            Item::Function(function) => {
                py_type_vars(krate, &function.type_params, &mut type_vars, &mut out);
                push_fmt(
                    &mut out,
                    format_args!(
                        "{} {name}{}: ...\n",
                        py_def(function),
                        py_signature(krate, function, None)
                    ),
                );
            }
            Item::Class(class) => {
                py_type_vars(krate, &class.type_params, &mut type_vars, &mut out);
                let generic = if class.type_params.is_empty() {
                    String::new()
                } else {
                    let names = class
                        .type_params
                        .iter()
                        .map(|param| symbol_name(krate, param.name))
                        .collect::<Vec<_>>();
                    format!("(typing.Generic[{}])", names.join(", "))
                };
                push_fmt(&mut out, format_args!("class {name}{generic}:\n"));
                let mut body = String::new();
                for field in &class.fields {
                    push_fmt(
                        &mut body,
                        format_args!(
                            "    {}: {}\n",
                            symbol_name(krate, field.name),
                            py_type(krate, field.ty)
                        ),
                    );
                }
                if let Some(constructor) = class.constructor.and_then(|id| function_of(krate, id)) {
                    let signature = py_signature(krate, constructor, Some("self"));
                    let params = signature
                        .rsplit_once(") -> ")
                        .map_or(signature.as_str(), |(params, _)| params);
                    push_fmt(
                        &mut body,
                        format_args!("    def __init__{params}) -> None: ...\n"),
                    );
                }
                for (methods, decorator) in [
                    (&class.methods, ""),
                    (&class.static_methods, "    @staticmethod\n"),
                ] {
                    for method in methods.iter().filter_map(|id| function_of(krate, *id)) {
                        let method_name = method_source_name(method);
                        if is_synthesized(krate, method_name) {
                            continue;
                        }
                        let receiver = decorator.is_empty().then_some("self");
                        push_fmt(
                            &mut body,
                            format_args!(
                                "{decorator}    {} {}{}: ...\n",
                                py_def(method),
                                symbol_name(krate, method_name),
                                py_signature(krate, method, receiver)
                            ),
                        );
                    }
                }
                if body.is_empty() {
                    body.push_str("    ...\n");
                }
                out.push_str(&body);
            }
            Item::Const(constant) => {
                push_fmt(
                    &mut out,
                    format_args!("{name}: {}\n", py_type(krate, constant.ty)),
                );
            }
            Item::MutableGlobal(global) => {
                push_fmt(
                    &mut out,
                    format_args!("{name}: {}\n", py_type(krate, global.ty)),
                );
            }
            Item::TypeAlias(alias) => {
                push_fmt(
                    &mut out,
                    format_args!(
                        "{name}: typing.TypeAlias = {}\n",
                        py_type_body(krate, alias.ty, PyDetail::Loose)
                    ),
                );
            }
            Item::Interface(_) => {}
        }
    }
    out
}

/// Resolve a symbol to display text.
fn symbol_name(krate: &Crate, symbol: smelt_hir::Symbol) -> &str {
    krate
        .names
        .get(symbol)
        .or_else(|| krate.symbols.get(symbol))
        .unwrap_or("_")
}

/// Render a TypeScript class/interface member name safely.
fn ts_property_name(name: &str) -> String {
    if is_ts_identifier_name(name) && !is_ts_reserved_property_name(name) {
        return name.to_owned();
    }
    format!("{name:?}")
}

/// Return whether text can be emitted as a bare TypeScript identifier.
fn is_ts_identifier_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first == '_' || first == '$' || first.is_ascii_alphabetic())
        && chars.all(|ch| ch == '_' || ch == '$' || ch.is_ascii_alphanumeric())
}

/// Return whether a property should be quoted in declaration output.
fn is_ts_reserved_property_name(name: &str) -> bool {
    matches!(
        name,
        "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "export"
            | "extends"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "import"
            | "in"
            | "instanceof"
            | "new"
            | "return"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
    )
}

/// Render a function's return type as TypeScript: a function that answers
/// `undefined` is declared `void`, as its source spelled it.
fn ts_return_type(krate: &Crate, ty: smelt_hir::TypeId) -> String {
    match krate.types.get(ty) {
        Some(Type::None(smelt_hir::Absence::Undefined)) => "void".to_owned(),
        _ => ts_type(krate, ty),
    }
}

/// The item type of a Python tuple of any length (`tuple[T, ...]`).
fn any_length_tuple_item(
    krate: &Crate,
    name: smelt_hir::Symbol,
    args: &[smelt_hir::TypeId],
) -> Option<smelt_hir::TypeId> {
    args.first()
        .copied()
        .filter(|_| symbol_name(krate, name) == smelt_stdlib::PY_TUPLE_CLASS_NAME)
}

/// The item type of a Python `frozenset`.
fn frozen_set_item(
    krate: &Crate,
    name: smelt_hir::Symbol,
    args: &[smelt_hir::TypeId],
) -> Option<smelt_hir::TypeId> {
    if symbol_name(krate, name) != smelt_stdlib::PY_FROZEN_SET_CLASS_NAME {
        return None;
    }
    match krate.types.get(*args.first()?) {
        Some(&Type::Set(item)) => Some(item),
        _ => None,
    }
}

/// Render a HIR type as TypeScript.
fn ts_type(krate: &Crate, ty: smelt_hir::TypeId) -> String {
    match recursion(krate, ty) {
        Some(Recursion::Named(name)) => name.to_owned(),
        Some(Recursion::Unnamed) => "unknown".to_owned(),
        None => ts_type_body(krate, ty),
    }
}

/// A type that no text without a name can write out.
enum Recursion<'krate> {
    /// The declaration of this name, which mentions itself.
    Named(&'krate str),
    /// A union that mentions itself and not the declaration it is in: the one in
    /// `type A = (number | A)[] | string`.
    Unnamed,
}

/// How the type `ty` mentions itself, if it does.
fn recursion(krate: &Crate, ty: smelt_hir::TypeId) -> Option<Recursion<'_>> {
    let types = &krate.types;
    if let Some(name) = types.recursive_alias(ty) {
        return Some(Recursion::Named(symbol_name(krate, name)));
    }
    let holds_itself = |part: &smelt_hir::TypeId| {
        types.search(*part, |found, _| {
            if types.recursive_alias(found).is_some() {
                Step::Past
            } else {
                Step::found_or_into(found == ty)
            }
        })
    };
    let is_unnamed = types.is_part_of_itself(ty)
        && matches!(types.get(ty), Some(Type::Union(arms)) if arms.iter().any(holds_itself));
    is_unnamed.then_some(Recursion::Unnamed)
}

/// [`ts_type`] as the declaration of a name says it.
fn ts_type_body(krate: &Crate, ty: smelt_hir::TypeId) -> String {
    match krate.types.get(ty) {
        // A mapped type is stored as its base, which is what a stub declares.
        Some(Type::Mapped(base)) => ts_type(krate, *base),
        Some(Type::Bool) => "boolean".to_owned(),
        Some(Type::Int | Type::PyInt | Type::FixedInt(_) | Type::Float) => "number".to_owned(),
        Some(Type::BigInt) => "bigint".to_owned(),
        Some(Type::String | Type::Variants(_) | Type::PyStr) => "string".to_owned(),
        Some(Type::Symbol) => "symbol".to_owned(),
        Some(Type::PropKey) => "string | symbol".to_owned(),
        Some(Type::Unknown | Type::PyValue | Type::IndexedAccess { .. }) | None => {
            "unknown".to_owned()
        }
        Some(Type::Never) => "never".to_owned(),
        Some(Type::Class { name, args })
            if let Some(item) = any_length_tuple_item(krate, *name, args) =>
        {
            format!("ReadonlyArray<{}>", ts_type(krate, item))
        }
        Some(Type::Class { name, args })
            if let Some(item) = frozen_set_item(krate, *name, args) =>
        {
            format!("ReadonlySet<{}>", ts_type(krate, item))
        }
        Some(Type::Class { name, args }) if !args.is_empty() => {
            let listed = args
                .iter()
                .map(|arg| ts_type(krate, *arg))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{}<{listed}>", symbol_name(krate, *name))
        }
        Some(Type::TypeParam { name } | Type::Class { name, .. }) => {
            symbol_name(krate, *name).to_owned()
        }
        Some(Type::None(absence)) => absence.js_text().to_owned(),
        Some(Type::Set(item)) => format!("Set<{}>", ts_type(krate, *item)),
        Some(Type::List(item)) => {
            format!("Array<{}>", ts_type(krate, *item))
        }
        Some(Type::Dict(key, value)) => {
            format!(
                "Record<{}, {}>",
                ts_type(krate, *key),
                ts_type(krate, *value)
            )
        }
        Some(Type::JsMap(key, value)) => {
            format!("Map<{}, {}>", ts_type(krate, *key), ts_type(krate, *value))
        }
        Some(Type::Tuple(items)) => {
            let tuple_items = items
                .iter()
                .map(|item| ts_type(krate, *item))
                .collect::<Vec<_>>()
                .join(", ");
            format!("[{tuple_items}]")
        }
        Some(Type::Optional(item, absence)) => {
            format!(
                "{} | {}",
                ts_union_member_type(krate, *item),
                absence.js_text()
            )
        }
        Some(Type::Union(items)) => items
            .iter()
            .map(|item| ts_union_member_type(krate, *item))
            .collect::<Vec<_>>()
            .join(" | "),
        Some(Type::Function(function)) => {
            let required = function.required_params.unwrap_or(function.params.len());
            let params = function
                .params
                .iter()
                .enumerate()
                .map(|(index, param)| {
                    let (dots, optional) = match function.rest {
                        Some(rest) if rest == index => ("...", ""),
                        _ if index >= required => ("", "?"),
                        _ => ("", ""),
                    };
                    format!("{dots}arg{index}{optional}: {}", ts_type(krate, *param))
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "({params}) => {}",
                ts_return_type(krate, function.return_ty)
            )
        }
        Some(Type::Future(item)) => format!("Promise<{}>", ts_type(krate, *item)),
        Some(Type::Generator {
            is_async,
            yield_ty,
            return_ty,
            next_ty,
        }) => format!(
            "{}Generator<{}, {}, {}>",
            if *is_async { "Async" } else { "" },
            ts_type(krate, *yield_ty),
            ts_type(krate, *return_ty),
            ts_type(krate, *next_ty)
        ),
        Some(Type::GeneratorResult {
            yield_ty,
            return_ty,
        }) => format!(
            "IteratorResult<{}, {}>",
            ts_type(krate, *yield_ty),
            ts_type(krate, *return_ty)
        ),
    }
}

/// Render a TypeScript type in a union member position.
fn ts_union_member_type(krate: &Crate, ty: smelt_hir::TypeId) -> String {
    match krate.types.get(ty) {
        Some(Type::Function(_)) => format!("({})", ts_type(krate, ty)),
        _ => ts_type(krate, ty),
    }
}

/// Render a HIR type as Python.
fn py_type(krate: &Crate, ty: smelt_hir::TypeId) -> String {
    py_type_as(krate, ty, PyDetail::Loose)
}

/// How much of a type its Python spelling says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PyDetail {
    /// A class without its arguments and a function as `Callable`: what a stub
    /// of a TypeScript module tells Python, whose callers may pass a callback
    /// that takes less, or an instance of a class at a narrower argument.
    Loose,
    /// Everything, or `Any` where the program's type isn't the source's.
    Exact,
}

/// [`py_type`] with the detail `detail`.
fn py_type_as(krate: &Crate, ty: smelt_hir::TypeId, detail: PyDetail) -> String {
    match recursion(krate, ty) {
        Some(Recursion::Unnamed) => "typing.Any".to_owned(),
        // The name is not declared yet where its own declaration mentions it.
        Some(Recursion::Named(name)) => format!("{name:?}"),
        None => py_type_body(krate, ty, detail),
    }
}

/// [`py_type_as`] as the declaration of a name says it.
fn py_type_body(krate: &Crate, ty: smelt_hir::TypeId, detail: PyDetail) -> String {
    let listed = |types: &[smelt_hir::TypeId]| {
        types
            .iter()
            .map(|item| py_type_as(krate, *item, detail))
            .collect::<Vec<_>>()
            .join(", ")
    };
    match krate.types.get(ty) {
        // A mapped type is stored as its base, which is what a stub declares.
        Some(Type::Mapped(base)) => py_type_as(krate, *base, detail),
        Some(Type::Bool) => "bool".to_owned(),
        // Python's `int` is already arbitrary-precision.
        Some(Type::Int | Type::PyInt | Type::FixedInt(_) | Type::BigInt) => "int".to_owned(),
        Some(Type::Float) => "float".to_owned(),
        Some(Type::String | Type::Variants(_) | Type::PyStr) => "str".to_owned(),
        // Python has no symbols; an opaque value is the closest stub.
        Some(Type::Symbol | Type::PropKey) => "object".to_owned(),
        Some(Type::Unknown | Type::PyValue | Type::IndexedAccess { .. }) | None => {
            "typing.Any".to_owned()
        }
        Some(Type::Never) => "typing.NoReturn".to_owned(),
        Some(Type::Class { name, args })
            if let Some(item) = any_length_tuple_item(krate, *name, args) =>
        {
            format!("tuple[{}, ...]", py_type(krate, item))
        }
        Some(Type::Class { name, args })
            if let Some(item) = frozen_set_item(krate, *name, args) =>
        {
            format!("frozenset[{}]", py_type(krate, item))
        }
        // The items of a `TypeVarTuple` and the parameters of a `ParamSpec` are
        // one tuple here, and not in the source.
        Some(Type::Class { args, .. })
            if detail == PyDetail::Exact
                && args
                    .iter()
                    .any(|arg| matches!(krate.types.get(*arg), Some(Type::Tuple(_)))) =>
        {
            "typing.Any".to_owned()
        }
        Some(Type::Class { name, args }) if detail == PyDetail::Exact && !args.is_empty() => {
            format!("{}[{}]", symbol_name(krate, *name), listed(args))
        }
        Some(Type::TypeParam { name } | Type::Class { name, .. }) => {
            symbol_name(krate, *name).to_owned()
        }
        Some(Type::None(_)) => "None".to_owned(),
        Some(Type::List(item)) => format!("list[{}]", py_type_as(krate, *item, detail)),
        Some(Type::Set(item)) => format!("set[{}]", py_type_as(krate, *item, detail)),
        Some(Type::Dict(key, value) | Type::JsMap(key, value)) => {
            format!(
                "dict[{}, {}]",
                py_type_as(krate, *key, detail),
                py_type_as(krate, *value, detail)
            )
        }
        Some(Type::Tuple(items)) => {
            format!("tuple[{}]", listed(items))
        }
        Some(Type::Optional(item, _)) => format!("{} | None", py_type_as(krate, *item, detail)),
        Some(Type::Union(items)) => items
            .iter()
            .map(|item| py_type_as(krate, *item, detail))
            .collect::<Vec<_>>()
            .join(" | "),
        Some(Type::Function(function)) if detail == PyDetail::Exact => {
            let takes = if function.rest.is_some() || function.required_params.is_some() {
                "...".to_owned()
            } else {
                format!("[{}]", listed(&function.params))
            };
            let answers = py_type_as(krate, function.return_ty, detail);
            format!("typing.Callable[{takes}, {answers}]")
        }
        Some(Type::Function(_)) => "typing.Callable".to_owned(),
        Some(Type::Future(item)) => {
            format!("typing.Awaitable[{}]", py_type_as(krate, *item, detail))
        }
        Some(Type::Generator {
            is_async,
            yield_ty,
            return_ty,
            next_ty,
        }) => format!(
            "typing.{}Generator[{}, {}, {}]",
            if *is_async { "Async" } else { "" },
            py_type_as(krate, *yield_ty, detail),
            py_type_as(krate, *next_ty, detail),
            py_type_as(krate, *return_ty, detail)
        ),
        Some(Type::GeneratorResult {
            yield_ty,
            return_ty,
        }) => format!(
            "typing.Union[{}, {}]",
            py_type_as(krate, *yield_ty, detail),
            py_type_as(krate, *return_ty, detail)
        ),
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails fast on fixture setup")]
mod tests {
    //! Stub ownership, collisions and write-only-when-changed.

    use super::*;

    /// A crate with one empty module lowered from `path`.
    fn one_module(path: &str) -> (Crate, Vec<(String, ModuleId)>) {
        let mut krate = Crate::new();
        let module = krate.push_module(smelt_hir::Module::new(
            "main",
            smelt_hir::SourceFile {
                path: path.to_owned(),
                language: smelt_hir::Language::TypeScript,
                file: smelt_hir::FileId(0),
            },
        ));
        (krate, vec![(path.to_owned(), module)])
    }

    /// A hand-written stub beside a source is never overwritten; a missing one
    /// is written with Smelt's header.
    #[test]
    fn a_hand_written_stub_is_left_alone() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let source = dir.path().join("lib.ts");
        fs::write(dir.path().join("lib.pyi"), "def mine() -> int: ...\n").expect("write fixture");
        let (krate, modules) = one_module(&source.display().to_string());
        emit_type_declarations(&krate, &modules).expect("emit");
        assert_eq!(
            fs::read_to_string(dir.path().join("lib.pyi")).expect("read"),
            "def mine() -> int: ...\n",
            "a hand-written .pyi must survive"
        );
        let declaration = fs::read_to_string(dir.path().join("lib.d.ts")).expect("read");
        assert!(
            declaration.starts_with(smelt_hir::TS_STUB_HEADER),
            "{declaration}"
        );
    }

    /// A stub whose bytes did not change keeps its mtime; a stale one of
    /// Smelt's is replaced.
    #[test]
    fn an_unchanged_stub_is_not_rewritten() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let source = dir.path().join("lib.ts");
        let (krate, modules) = one_module(&source.display().to_string());
        let stub = dir.path().join("lib.d.ts");
        fs::write(&stub, format!("{}\nstale\n", smelt_hir::TS_STUB_HEADER)).expect("write fixture");
        emit_type_declarations(&krate, &modules).expect("emit");
        let fresh = fs::read_to_string(&stub).expect("read");
        assert!(
            !fresh.contains("stale"),
            "Smelt's own stale stub is replaced: {fresh}"
        );
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        fs::File::options()
            .write(true)
            .open(&stub)
            .expect("open")
            .set_modified(old)
            .expect("set mtime");
        emit_type_declarations(&krate, &modules).expect("emit again");
        assert_eq!(
            fs::metadata(&stub)
                .expect("stat")
                .modified()
                .expect("mtime"),
            old
        );
    }

    /// Two sources whose stubs share a path are refused before anything is written.
    #[test]
    fn colliding_stems_are_refused() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let mut krate = Crate::new();
        let modules = ["a.ts", "a.mts"]
            .into_iter()
            .map(|name| {
                let path = dir.path().join(name).display().to_string();
                let module = krate.push_module(smelt_hir::Module::new(
                    "m",
                    smelt_hir::SourceFile {
                        path: path.clone(),
                        language: smelt_hir::Language::TypeScript,
                        file: smelt_hir::FileId(0),
                    },
                ));
                (path, module)
            })
            .collect::<Vec<_>>();
        let error = emit_type_declarations(&krate, &modules)
            .expect_err("a collision is refused")
            .to_string();
        assert!(error.contains("a.d.ts"), "{error}");
        assert!(!dir.path().join("a.d.ts").exists(), "nothing is written");
    }
}
