//! Program start-up: running the module bodies from `main`.
//!
//! A JavaScript or Python program evaluates its module graph once at start:
//! each module body runs exactly once, a module's imports before its own
//! body, the entries in the order the manifest lists them. The transpiler
//! numbers the modules that run so (`smelt_hir::Module::run_order`), and the
//! backend turns that order into calls:
//!
//! * One entry: its body is the crate's `main` (with the async runtime and the
//!   error return the body needs), and `main` first calls the bodies of the
//!   modules it reaches, in order (`FunctionEmitter`'s `main` emission).
//! * Several entries, or an entry not lowered as `main`: the crate's `main`
//!   calls every body in order (`CrateBuilder::emit_main_fallback`).
//!
//! A body that does nothing (a module of functions and types only) is neither
//! emitted nor called ([`is_left_out`]): nothing can observe that it ran. The
//! order of the others does not change.
//!
//! A module that code can ask for while the program runs
//! (`smelt_hir::Module::on_demand`) has a state of its own, `SMELT_MODULE_X`
//! (the runtime's `module_state.rs`), which says how far its evaluation is. Its
//! place in the order asks that state for the evaluation, as `import("./x")`
//! does, so it runs once ([`module_states`]). So has a module that awaits at top
//! level, and each that imports it: `main` waits for them before its own
//! statements. A crate whose `main` calls several entries has no event loop, so
//! such a module is a build error there, never a silently skipped body.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the crate root and the emitter"
)]

use crate::emitter::EmitContext;
use crate::error::EmitError;
use smelt_hir::FileId;
use smelt_mir::{FuncId, Mir, MirFunction};

/// One module body `main` runs at start.
#[derive(Debug, Clone)]
pub(crate) struct StartupBody {
    /// The body's function.
    pub(crate) function: FuncId,
    /// The Rust module the body is defined in, when not the crate root. The
    /// call names it (`__smelt_module_Setter::Setter()`): through the root's
    /// glob re-export, a body named like a root item (the tuple struct of a
    /// class `Setter`) would resolve to that item instead.
    pub(crate) module: Option<String>,
}

/// Whether the crate has no Rust function for `function`: it is the body of a
/// module whose evaluation does nothing. The entry module's body is the crate's
/// `main`, which a binary needs even when it is empty.
pub(crate) fn is_left_out(mir: &Mir, function: &MirFunction) -> bool {
    function.is_idle_module_body() && mir.symbols.get(function.name) != Some("main")
}

/// What runs when the program starts, and the modules with a state.
#[derive(Debug, Clone, Default)]
pub(crate) struct Startup {
    /// The bodies `main` runs, in order.
    bodies: Vec<StartupBody>,
    /// The modules code can ask for, in the order they are lowered.
    modules: Vec<ModuleState>,
}

/// A module whose evaluation has a state.
#[derive(Debug, Clone)]
struct ModuleState {
    /// The module.
    file: FileId,
    /// The name of its state.
    name: String,
    /// Its body, unless it does nothing.
    body: Option<StartupBody>,
    /// The modules it imports.
    imports: Vec<FileId>,
}

impl Startup {
    /// The state of the module whose body `function` is.
    fn state_of(&self, function: FuncId) -> Option<&ModuleState> {
        self.modules.iter().find(|module| {
            module
                .body
                .as_ref()
                .is_some_and(|body| body.function == function)
        })
    }

    /// The Rust path of the state of the module `file`.
    pub(crate) fn state(&self, file: FileId) -> Result<String, EmitError> {
        self.modules
            .iter()
            .find(|module| module.file == file)
            .map(ModuleState::path)
            .ok_or_else(|| EmitError::new("a module asked for while the program runs has no state"))
    }

    /// The Rust path of the state of the module whose body `function` is, if it
    /// has one.
    pub(crate) fn state_path_of(&self, function: FuncId) -> Option<String> {
        self.state_of(function).map(ModuleState::path)
    }
}

impl ModuleState {
    /// Its state's Rust path.
    fn path(&self) -> String {
        format!("crate::{}", self.name)
    }
}

/// What runs at start (see the module docs). `module_of` names the Rust module a
/// body is emitted into.
pub(crate) fn startup_functions(
    krate: &smelt_hir::Crate,
    mir: &Mir,
    module_of: impl Fn(smelt_hir::BodyId) -> Option<String>,
) -> Startup {
    let started = |body: smelt_hir::BodyId| {
        mir.functions
            .iter()
            .find(|function| {
                !function.is_test
                    && !is_left_out(mir, function)
                    && matches!(function.origin, smelt_mir::HirOrigin::Body(owner) if owner == body)
            })
            .map(|function| StartupBody {
                function: function.id,
                module: module_of(body),
            })
    };
    let mut ordered = krate
        .modules
        .iter()
        .filter_map(|module| Some((module.run_order?, module.body?)))
        .collect::<Vec<_>>();
    ordered.sort_by_key(|(order, _)| *order);
    let mut modules: Vec<ModuleState> = Vec::new();
    for module in &krate.modules {
        let Some(imports) = &module.on_demand else {
            continue;
        };
        let stem: String = module
            .name
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() {
                    ch.to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect();
        let taken = |name: &str| modules.iter().any(|other| other.name == name);
        let mut name = format!("SMELT_MODULE_{stem}");
        if taken(&name) {
            name = format!("{name}_{}", module.source.file.0);
        }
        modules.push(ModuleState {
            file: module.source.file,
            name,
            body: module.body.and_then(started),
            imports: imports.clone(),
        });
    }
    Startup {
        bodies: ordered
            .into_iter()
            .filter_map(|(_, body)| started(body))
            .collect(),
        modules,
    }
}

/// The states of the modules code can ask for, as items of the crate root.
pub(crate) fn module_states(mir: &Mir, context: &EmitContext) -> Result<String, EmitError> {
    let startup = context.startup();
    if startup.modules.is_empty() {
        return Ok(String::new());
    }
    let mut out = String::from("\nthread_local! {\n");
    for module in &startup.modules {
        let imports = module
            .imports
            .iter()
            .filter_map(|file| startup.modules.iter().find(|other| other.file == *file))
            .map(|import| format!("&{}", import.name))
            .collect::<Vec<_>>()
            .join(", ");
        let body = match &module.body {
            Some(body) => evaluation(mir, context, body)?,
            None => "SmeltModuleBody::Run(|| Ok(()))".to_owned(),
        };
        out.push_str(&format!(
            "    static {}: SmeltModule = SmeltModule::new(&[{imports}], {body});\n",
            module.name
        ));
    }
    out.push_str("}\n");
    Ok(out)
}

/// What evaluating the module of `body` runs, as a `SmeltModuleBody`.
fn evaluation(mir: &Mir, context: &EmitContext, body: &StartupBody) -> Result<String, EmitError> {
    let function = function_of(mir, body)?;
    let path = startup_path(context, function, body)?;
    let is_main = mir.symbols.get(function.name) == Some("main");
    let name = if !is_main {
        path
    } else if crate::test_plan::plan_runs_body(mir, function) {
        crate::test_plan::ENTRY_BODY_NAME.to_owned()
    } else {
        // `main` runs its own statements ([`entry_waits`]).
        return Ok("SmeltModuleBody::Run(|| Ok(()))".to_owned());
    };
    Ok(if function.is_async {
        format!("SmeltModuleBody::Wait(|| Box::pin({name}()))")
    } else if function.can_throw {
        format!("SmeltModuleBody::Run({name})")
    } else {
        format!("SmeltModuleBody::Run(|| {{ {name}(); Ok(()) }})")
    })
}

/// The function of `body`.
fn function_of<'mir>(mir: &'mir Mir, body: &StartupBody) -> Result<&'mir MirFunction, EmitError> {
    mir.functions
        .iter()
        .find(|function| function.id == body.function)
        .ok_or_else(|| EmitError::new("a module body has no function"))
}

/// The path that names `function`, the function of `body`, from the crate root.
fn startup_path(
    context: &EmitContext,
    function: &MirFunction,
    body: &StartupBody,
) -> Result<String, EmitError> {
    let bare = startup_function_name(context, function)?;
    Ok(match &body.module {
        Some(module) => format!("{module}::{bare}"),
        None => bare,
    })
}

/// The first statement of a `main` without an event loop: when it returns, a
/// failed `process.stdout.write` stops the program as in Node. Empty in a
/// program that has none.
pub(crate) fn output_check(context: &EmitContext) -> &'static str {
    if context
        .demand()
        .has(crate::runtime_demand::Need::OutputErrors)
    {
        "let _output_check = SmeltOutputCheck;\n"
    } else {
        ""
    }
}

/// The first statement of a `main` that runs Python's `print`: from here on
/// printed text may wait, until [`print_end`] or an error writes it.
pub(crate) fn print_scope(context: &EmitContext) -> &'static str {
    if prints(context) {
        "let _print_scope = SmeltPrintScope::start();\n"
    } else {
        ""
    }
}

/// The last statement of such a `main` before it returns with no error.
pub(crate) fn print_end(context: &EmitContext) -> &'static str {
    if prints(context) {
        "smelt_end_print();\n"
    } else {
        ""
    }
}

/// The opening of `main`, which can end with an error when `throws`. Python's
/// `SystemExit` says which status the program ends with, so where the program
/// names it `main` answers that status.
pub(crate) fn main_opening(context: &EmitContext, visibility: &str, throws: bool) -> String {
    let answer = if throws {
        format!(" -> Result<(), {}>", crate::thrown::ERROR_BOX)
    } else {
        String::new()
    };
    if !ends_with_status(context) {
        return format!("{visibility}fn main(){answer} {{\n");
    }
    let program = if throws {
        "smelt_main"
    } else {
        "|| { smelt_main(); Ok(()) }"
    };
    format!(
        "{visibility}fn main() -> ::std::process::ExitCode {{\nsmelt_py_exit({program})\n}}\n\nfn smelt_main(){answer} {{\n"
    )
}

/// Whether the program can say the status it ends with (`SystemExit`).
fn ends_with_status(context: &EmitContext) -> bool {
    context.demand().has(crate::runtime_demand::Need::PyExit)
}

/// What comes before a write to standard error in such a program, so that both
/// streams keep the program's order.
pub(crate) fn print_flush(context: &EmitContext) -> &'static str {
    if prints(context) {
        "smelt_flush_print(); "
    } else {
        ""
    }
}

/// Whether the program has a Python `print`.
fn prints(context: &EmitContext) -> bool {
    context.demand().has(crate::runtime_demand::Need::PyPrint)
}

/// The statements calling the start-up bodies of `context` other than
/// `skip`, for a caller that returns `Result` when `caller_throws`. `skip` is
/// the entry's body, whose own statements follow them in `main`.
///
/// A throwing body propagates with `?` from a throwing caller; from one that
/// cannot return an error it reports the uncaught exception and exits with
/// status 1, as an uncaught exception ends a Node process.
pub(crate) fn startup_calls(
    mir: &Mir,
    context: &EmitContext,
    skip: Option<&MirFunction>,
    caller_throws: bool,
) -> Result<String, EmitError> {
    let startup = context.startup();
    let awaits = skip.is_some_and(|entry| entry.is_async);
    let ended = |evaluation: String| {
        if caller_throws {
            format!("{evaluation}?;\n")
        } else {
            let report = if ends_with_status(context) {
                "::std::process::exit(smelt_py_exit_status(&*smelt_error).into());"
            } else {
                "eprintln!(\"Uncaught {smelt_error}\"); ::std::process::exit(1);"
            };
            format!(
                "if let Err(smelt_error) = {evaluation} {{ {}{report} }}\n",
                print_flush(context)
            )
        }
    };
    let entry = skip.and_then(|entry| startup.state_path_of(entry.id));
    let mut out = String::new();
    if let Some(state) = &entry {
        out.push_str(&format!(
            "SmeltModule::set(&{state}, SmeltModuleState::Running);\n"
        ));
    }
    let mut waited = Vec::new();
    for body in &startup.bodies {
        if skip.is_some_and(|function| function.id == body.function) {
            continue;
        }
        let function = function_of(mir, body)?;
        let name = startup_path(context, function, body)?;
        if let Some(state) = startup.state_path_of(function.id) {
            if awaits {
                waited.push(state.clone());
            }
            out.push_str(&ended(format!("SmeltModule::evaluate(&{state})")));
        } else if function.is_async {
            return Err(EmitError::new(format!(
                "module `{name}` awaits at top level, and the program runs several entries: \
                 Smelt runs top-level await only in a program with a single entry"
            )));
        } else if function.can_throw {
            out.push_str(&ended(format!("{name}()")));
        } else {
            out.push_str(&format!("{name}();\n"));
        }
    }
    for state in waited.iter().filter(|state| waits(mir, startup, state)) {
        out.push_str(&ended(format!("SmeltModule::settle(&{state}).await")));
    }
    if let Some(state) = entry.filter(|_| awaits) {
        out.push_str(&format!("SmeltModule::wait_for_entry(&{state});\n"));
    }
    Ok(out)
}

/// Whether evaluating the module whose state is at the path `state` awaits.
pub(crate) fn waits(mir: &Mir, startup: &Startup, state: &str) -> bool {
    startup
        .modules
        .iter()
        .any(|module| module.path() == state && suspends(mir, startup, module, &mut Vec::new()))
}

/// Whether evaluating `module` awaits: its body does, or that of a module it
/// imports.
fn suspends(mir: &Mir, startup: &Startup, module: &ModuleState, seen: &mut Vec<FileId>) -> bool {
    if seen.contains(&module.file) {
        return false;
    }
    seen.push(module.file);
    module
        .body
        .as_ref()
        .and_then(|body| function_of(mir, body).ok())
        .is_some_and(|function| function.is_async)
        || module.imports.iter().any(|file| {
            startup
                .modules
                .iter()
                .find(|other| other.file == *file)
                .is_some_and(|import| suspends(mir, startup, import, seen))
        })
}

/// Whether any start-up body other than `skip` can throw.
pub(crate) fn startup_throws(mir: &Mir, context: &EmitContext, skip: Option<FuncId>) -> bool {
    context.startup().bodies.iter().any(|body| {
        Some(body.function) != skip
            && (context.startup().state_of(body.function).is_some()
                || mir
                    .functions
                    .iter()
                    .any(|function| function.id == body.function && function.can_throw))
    })
}

/// The planned Rust name of a start-up body.
fn startup_function_name(
    context: &EmitContext,
    function: &MirFunction,
) -> Result<String, EmitError> {
    context
        .names()
        .function(function.id)
        .map(|name| name.as_str().to_owned())
        .ok_or_else(|| EmitError::new("module body has no planned Rust name"))
}
