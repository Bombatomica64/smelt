//! Which reads of a module binding Smelt can prove find it assigned.
//!
//! A top-level `var` is `undefined` from the start of the module's evaluation
//! until something writes it, and a top-level `let x: T;` without an
//! initializer is `undefined` from its declaration until something writes it.
//! TypeScript types a read of either as `T` all the same. Where such a read
//! goes to a slot whose type has no `undefined` (a parameter, a return value,
//! an assignment), Rust has no value to stand for `undefined`, so Smelt
//! compiles the read only when it can prove the binding is assigned whenever
//! the read runs, and refuses the program otherwise (`SmeltError::absent_read`,
//! `docs/null-and-undefined.md`).
//!
//! # Soundness requirement
//!
//! A program that compiles has no read of such a binding that finds
//! `undefined` at a slot without `undefined`. Completeness is best effort.
//!
//! # The proofs
//!
//! This module walks the program in evaluation order (each entry and test
//! file is a run; module bodies in the order Node evaluates them), tracking the set of
//! candidate bindings that are assigned on every path to the point reached
//! (TypeScript's definite assignment). Every name is resolved to its binding
//! through the module's scopes, never by spelling. A read is proven when every
//! visit of it finds its binding in that set.
//!
//! 1. **Definite assignment at top level.** An assignment of any form
//!    (`=`, `??=`, `||=`, compound, `++`/`--`, a destructuring target) or the
//!    declaration's initializer assigns after it; both arms of an `if`/`else`,
//!    `try` and every `catch` (or a `finally`), and every arm of a `switch`
//!    with a `default` assign when each does, and so does a loop body the
//!    loop surely runs once (`for … of` a non-empty array literal, a `for`
//!    whose first test holds, `while (true)`, `do … while`), with no
//!    `continue` or label in it: its first iteration, on every way it ends.
//!    Any other loop body may run zero times and assigns nothing, nor does
//!    the right side of `&&`/`||`/`??`.
//! 2. **Initializer functions.** A direct call (`init()`) of a top-level
//!    function declaration, or of the arrow or function expression a `const`
//!    holds (no generator), in this module or through an import, is followed
//!    into its body, with the arguments that are literals known as constants
//!    (for a parameter the callee never writes): what the body assigns on
//!    every path that returns counts after the call. Direct calls inside are
//!    followed the same way. An `async` callee returns at its first `await`,
//!    and a throw in it rejects the promise instead of reaching the caller:
//!    awaited (`await init()`, `await Promise.all([a(), b()])`), what its
//!    whole body assigns counts; not awaited, only the literal assignments
//!    that lead its body, to a `var` or to a `let` whose declaration has run
//!    (anything else could throw first).
//! 3. **Inside the reading function.** The same flow runs in the body:
//!    an assignment earlier in the body, and a guard that excludes `undefined`
//!    (`if (x === undefined) { x = v; }`, `x ??= v`, `if (x !== undefined)`,
//!    a truthiness test, an early `return`/`throw` on the `undefined` arm)
//!    prove the reads they dominate. A test of a parameter that the call
//!    passes as a literal takes only the arm the literal selects.
//! 4. **When a function can run.** A function, arrow, method or class used as
//!    a value (stored, passed, returned, registered, created inline) runs only
//!    when code calls it. Followed code calls it only by a followed direct
//!    call (2); any other code may call every function used as a value so far,
//!    so each is walked with the set at every point where such code runs
//!    (`fire`): a call that is not followed, an `await`, a read of a global, a
//!    member write, a destructuring, and every construct `scan` walks (member
//!    reads, operators, `new`, …), until nothing new is handed out there. The
//!    set only grows later, so the first such point is the one that counts.
//!    Storing runs nothing: an assignment to a name, an array or object
//!    literal, and a storing method of a module collection only read through
//!    (`Collection`), assuming the built-in methods are not replaced. Inside a
//!    construct `scan` walks or a loop body, where a later run can reach code
//!    before the point the walk is at, a function is walked where it is used.
//! 5. **Functions the program does not call.** An exported function runs
//!    where the program calls or names it (2 and 4). One an entry exports can
//!    also be called from outside the program once every module has run, and
//!    one nothing calls or names runs, if ever, then too: both are walked with
//!    the set at the end of the run.
//!
//! 6. **Modules evaluated on demand.** `import("./m")` evaluates `m` and what
//!    it imports some time after the expression runs, and an
//!    `import m = require("./m")` after code that runs evaluates them there.
//!    The set only grows, so each of their bodies is walked with the set at
//!    that expression and what the bodies before it assign. A module that asks
//!    for `m`, directly or through others, may still be running then: what its
//!    body assigns is not counted. What evaluating `m` assigns whatever ran
//!    before is assigned after an `await import("./m")`, and wherever code reads
//!    through the namespace the promise gives, since it gives it once `m` is
//!    evaluated. The second holds only when nothing imports the namespace
//!    itself: such an import has it at once.
//!
//! What is not modeled is treated conservatively: a construct this module does
//! not follow is walked for its reads and the functions it names, but credits
//! no assignment, so a read can only lose its proof, never gain one.

use std::collections::{BTreeSet, HashMap, HashSet};

use oxc::ast::ast::{
    ArrayExpression, ArrowFunctionBody, ArrowFunctionExpression, AssignmentExpression,
    AssignmentOperator, AssignmentTarget, BinaryExpression, BinaryOperator, BindingPattern,
    CallExpression, Class, ClassElement, Declaration, Expression, ForStatementInit,
    ForStatementLeft, FormalParameters, Function, FunctionBody, IdentifierReference,
    ImportExpression, LogicalOperator, ObjectPropertyKind, Program, PropertyKey, PropertyKind,
    SimpleAssignmentTarget, Statement, StaticMemberExpression, StringLiteral, UnaryOperator,
    VariableDeclarationKind,
};
use oxc::ast_visit::{Visit, walk};
use oxc::semantic::{AstNodes, Scoping, SemanticBuilder, SymbolId};
use oxc::span::GetSpan;
use oxc::syntax::scope::ScopeFlags;
use smelt_ts_model::AskedBy;

use crate::ModuleGraph;
use crate::context::ModuleKey;
use crate::module_graph::ExportTarget;

/// Where the code being walked runs from, which is why a read in it that finds
/// its binding unassigned is not proven (the refusal's message).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Unproven {
    /// The read can run from a top-level statement of a module (directly or
    /// through direct calls) that starts at this byte offset, on a path that
    /// has not assigned the binding.
    Statement {
        /// The module whose body the statement is in.
        module: usize,
        /// Where the statement starts.
        at: u32,
    },
    /// The read is in a function used as a value (stored, passed,
    /// registered), which code the walk does not follow may call from the
    /// statement of a module body at this byte offset, before the binding is
    /// assigned on every path.
    Named {
        /// The function's name.
        function: String,
        /// The module whose statement may call it.
        module: usize,
        /// Where that statement starts.
        at: u32,
    },
    /// The read is in a function an entry exports, which code outside the
    /// program can call once every module has run, and the binding is not
    /// assigned on every path by then.
    Exported {
        /// The function's name.
        function: String,
    },
    /// The read is in a function nothing in the program calls or names, walked
    /// as run once every module has run.
    Uncalled {
        /// The function's name.
        function: String,
    },
}

/// The refusal's explanation of a read the walk never reached.
const UNREACHED: &str = "Smelt cannot tell when it runs";

/// The outcome of the analysis for one module.
#[derive(Debug, Clone, Default)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the context holds each module's proofs; `pub` here would be an unreachable_pub"
)]
pub(crate) struct AssignmentProofs {
    /// Each read of a candidate binding that some path reaches unassigned, by
    /// where it starts, with the first reason found.
    unproven: HashMap<u32, String>,
    /// Every read of a candidate binding the walk reached.
    reached: HashSet<u32>,
    /// Where each read stands (start, end) whose context JavaScript defines on
    /// `undefined` the same way whatever the binding's type, and where Smelt's
    /// lowering of an absent value matches Node: the operand of `typeof`, `!`
    /// or an equality, a template literal's value, the argument of `String(…)`
    /// or `console.*(…)`, a condition, and the left side of `??` and `||`. An
    /// unproven read there is not refused.
    pub(in crate::lowering) defined_on_undefined: HashSet<(u32, u32)>,
    /// Where each reference stands that only writes its binding (the target
    /// of a plain `=`, a declared name): lowered like a read, but not one.
    pub(in crate::lowering) only_written: HashSet<u32>,
}

impl AssignmentProofs {
    /// Whether the read starting at `start` is proven to find its binding
    /// assigned whenever it runs, and why not. A read the walk did not reach
    /// is not proven: what is proven is decided, never defaulted.
    pub(in crate::lowering) fn proof(&self, start: u32) -> Result<(), &str> {
        match self.unproven.get(&start) {
            Some(reason) => Err(reason),
            None if self.reached.contains(&start) => Ok(()),
            None => Err(UNREACHED),
        }
    }
}

/// A module of the program the walk follows.
pub(super) struct ProgramModule<'a> {
    /// Its key in the module graph.
    pub(super) key: ModuleKey,
    /// Its path, as refusals name it.
    pub(super) path: String,
    /// Its source text, for the lines refusals name.
    pub(super) source: &'a str,
    /// Its parsed source.
    pub(super) program: &'a Program<'a>,
}

/// One way the program runs: evaluating the modules `roots`, which evaluates
/// `order` (a module's imports first, each module once).
pub(super) struct ProgramRun {
    /// The modules the run starts from: an entry, or a test file.
    pub(super) roots: Vec<ModuleKey>,
    /// The modules in the order their bodies run.
    pub(super) order: Vec<ModuleKey>,
}

/// A module code asks for while the program runs (proof 6).
pub(super) struct LoadedModule {
    /// The modules evaluating it evaluates, in order, its own last.
    pub(super) order: Vec<ModuleKey>,
    /// The modules that may not have finished when it is evaluated.
    pub(super) running: Vec<ModuleKey>,
    /// Whether evaluating it can run one that asks for it.
    pub(super) cyclic: bool,
}

/// Analyze the program `modules` over each of its `runs`, linked by `graph`:
/// the proofs of each module. A read is proven when every run that reaches it
/// finds it assigned (see the module docs).
pub(super) fn program_proofs(
    graph: &ModuleGraph,
    modules: &[ProgramModule<'_>],
    runs: &[ProgramRun],
    loaded: &[LoadedModule],
) -> HashMap<ModuleKey, AssignmentProofs> {
    let (scopings, nodes): (Vec<Scoping>, Vec<AstNodes<'_>>) = modules
        .iter()
        .map(|module| {
            SemanticBuilder::new()
                .with_build_nodes(true)
                .build(module.program)
                .semantic
                .into_scoping_and_nodes()
        })
        .unzip();
    // The contexts are marked in every module: a module with no slot of its
    // own still reads those of the modules it imports.
    let mut proofs: Vec<AssignmentProofs> = modules
        .iter()
        .zip(&scopings)
        .map(|(module, scoping)| {
            let mut uses = DefinedOnUndefined {
                scoping,
                reads: HashSet::new(),
                only_written: HashSet::new(),
            };
            uses.visit_program(module.program);
            AssignmentProofs {
                defined_on_undefined: uses.reads,
                only_written: uses.only_written,
                ..AssignmentProofs::default()
            }
        })
        .collect();
    if let Some(mut walker) = Walker::new(graph, modules, &scopings, &nodes)
        && !walker.candidates.is_empty()
    {
        walker.record_loaded(loaded);
        for run in runs {
            let order: Vec<usize> = run
                .order
                .iter()
                .filter_map(|key| walker.keys.get(key).copied())
                .collect();
            let roots: Vec<usize> = run
                .roots
                .iter()
                .filter_map(|key| walker.keys.get(key).copied())
                .collect();
            let (unproven, reached) = walker.run(&order, &roots);
            let mut reached: Vec<_> = reached.into_iter().collect();
            reached.sort_unstable();
            for (module, start) in reached {
                if let Some(proofs) = proofs.get_mut(module) {
                    proofs.reached.insert(start);
                }
            }
            let mut unproven: Vec<_> = unproven.into_iter().collect();
            unproven.sort_by_key(|(read, _)| *read);
            for ((module, start), reason) in unproven {
                let mut text = explain(modules, module, &reason);
                if runs.len() > 1
                    && let Some(root) = roots.first().and_then(|root| modules.get(*root))
                {
                    text = format!("when the program runs from `{}`, {text}", root.path);
                }
                if let Some(proofs) = proofs.get_mut(module) {
                    proofs.unproven.entry(start).or_insert(text);
                }
            }
        }
    }
    modules
        .iter()
        .map(|module| module.key.clone())
        .zip(proofs)
        .collect()
}

/// Analyze `program` alone, as a program of one module: its imports name
/// nothing the walk follows.
pub(in crate::lowering) fn module_proofs(program: &Program<'_>, source: &str) -> AssignmentProofs {
    let key = ModuleKey::of_path("<module>");
    let modules = [ProgramModule {
        key: key.clone(),
        path: String::new(),
        source,
        program,
    }];
    let run = ProgramRun {
        roots: vec![key.clone()],
        order: vec![key.clone()],
    };
    program_proofs(&ModuleGraph::default(), &modules, &[run], &[])
        .remove(&key)
        .unwrap_or_default()
}

/// The refusal's explanation of `reason`, for a read in the module `reader`.
fn explain(modules: &[ProgramModule<'_>], reader: usize, reason: &Unproven) -> String {
    let place = |module: usize, at: u32| {
        let Some(declaring) = modules.get(module) else {
            return String::new();
        };
        let before = declaring
            .source
            .get(..usize::try_from(at).unwrap_or(usize::MAX))
            .unwrap_or_default();
        let line = before.matches('\n').count() + 1;
        if module == reader {
            format!("line {line}")
        } else {
            format!("line {line} of `{}`", declaring.path)
        }
    };
    match reason {
        Unproven::Statement { module, at } => format!(
            "the statement at {} runs it on a path that has not assigned it yet",
            place(*module, *at)
        ),
        Unproven::Named {
            function,
            module,
            at,
        } => format!(
            "`{function}` is used as a value, so code Smelt does not follow can call it from {} \
             on, and the binding is not assigned on every path to there",
            place(*module, *at)
        ),
        Unproven::Exported { function } => format!(
            "`{function}` is exported, so code outside the program can call it once every \
             module has run, and the binding is not assigned on every path by then"
        ),
        Unproven::Uncalled { function } => format!(
            "nothing in the program calls `{function}`, so it is taken as called once every \
             module has run, and the binding is not assigned on every path by then"
        ),
    }
}

/// A binding: the module that declares it, and its symbol there.
type Binding = (usize, SymbolId);

/// The candidate bindings assigned on every path to a point.
type Assigned = BTreeSet<Binding>;

/// What a name or a namespace member stands for.
#[derive(Debug, Clone, Copy)]
enum Target {
    /// A binding.
    Binding(Binding),
    /// A module's namespace object.
    Namespace(usize),
}

/// A literal a parameter is known to hold in a followed direct call.
#[derive(Debug, Clone, PartialEq)]
enum Constant {
    /// `true` or `false`.
    Bool(bool),
    /// A number literal.
    Number(f64),
    /// A string literal.
    String(String),
    /// `null`.
    Null,
    /// `undefined`, or an argument left out.
    Undefined,
}

impl Constant {
    /// JavaScript's `ToBoolean`.
    fn truthy(&self) -> bool {
        match self {
            Self::Bool(value) => *value,
            Self::Number(value) => *value != 0.0 && !value.is_nan(),
            Self::String(value) => !value.is_empty(),
            Self::Null | Self::Undefined => false,
        }
    }
}

/// How a statement completes.
#[derive(Debug, Clone, Default)]
struct Flow {
    /// The set after it when it completes normally; `None` when it never does.
    normal: Option<Assigned>,
    /// The set at every `return` in it (their intersection); `None` if none.
    returns: Option<Assigned>,
    /// The set at every unlabeled `break` in it that leaves a `switch`.
    breaks: Option<Assigned>,
}

impl Flow {
    /// A statement that completes normally with `assigned`.
    fn normal(assigned: Assigned) -> Self {
        Self {
            normal: Some(assigned),
            ..Self::default()
        }
    }
}

/// The intersection of two optional sets, where `None` is "no path".
fn meet(left: Option<Assigned>, right: Option<Assigned>) -> Option<Assigned> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.intersection(&right).copied().collect()),
        (one, None) | (None, one) => one,
    }
}

/// A body a top-level name stands for, walked when the name is named.
#[derive(Clone, Copy)]
enum Unit<'a> {
    /// A function declaration or expression.
    Function(&'a Function<'a>),
    /// An arrow function.
    Arrow(&'a ArrowFunctionExpression<'a>),
    /// The members of a class that run when it is used, not when it is declared.
    ClassInstance(&'a Class<'a>),
}

/// A function a direct call is followed into: a top-level function
/// declaration, or the arrow or function expression a `const` holds, which
/// nothing can reassign.
#[derive(Clone, Copy)]
enum Callee<'a> {
    /// A function declaration or expression.
    Function(&'a Function<'a>),
    /// An arrow function.
    Arrow(&'a ArrowFunctionExpression<'a>),
}

impl<'a> Callee<'a> {
    /// Its parameters.
    fn params(self) -> &'a FormalParameters<'a> {
        match self {
            Self::Function(function) => &function.params,
            Self::Arrow(arrow) => &arrow.params,
        }
    }

    /// Whether it is `async`: a call runs its body only up to the first
    /// `await` before returning.
    fn is_async(self) -> bool {
        match self {
            Self::Function(function) => function.r#async,
            Self::Arrow(arrow) => arrow.r#async,
        }
    }
}

/// How a followed call's result is used.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Awaited {
    /// The caller goes on once the call returns.
    No,
    /// The caller goes on once the promise the call returns settles
    /// (`await f()`): an `async` callee's whole body has run.
    Yes,
}

/// What a followed call leaves assigned.
struct FollowedCall {
    /// Once its body has run to the end (for an `async` callee, once its
    /// promise is fulfilled).
    completed: Assigned,
    /// Once the call has returned (for an `async` callee, at its first
    /// `await`).
    started: Assigned,
}

/// A function used as a value, which runs from the next point where code the
/// walk does not follow runs (proof 4).
#[derive(Clone)]
enum Pending<'a> {
    /// The bodies a top-level name stands for.
    Binding {
        /// The name's binding.
        binding: Binding,
        /// The name, as refusals give it.
        name: String,
    },
    /// A function or arrow created where it is not bound to a top-level name.
    Inline {
        /// The module it is written in.
        module: usize,
        /// Its body.
        unit: Unit<'a>,
        /// Where it starts.
        start: u32,
    },
}

/// A built-in collection a module `const` holds, whose storing method runs no
/// code of the program: what it is handed is kept, not called.
#[derive(Clone, Copy)]
enum Collection {
    /// An array literal: `push` and `unshift` store.
    Array,
    /// `new Map()`: `set` stores.
    Map,
    /// `new Set()`: `add` stores.
    Set,
}

impl Collection {
    /// Whether `method` only stores its arguments.
    fn stores(self, method: &str) -> bool {
        match self {
            Self::Array => matches!(method, "push" | "unshift"),
            Self::Map => method == "set",
            Self::Set => method == "add",
        }
    }
}

/// How deep followed direct calls nest before a call is only named.
const CALL_DEPTH: usize = 24;

/// The state of the walk over the program.
struct Walker<'a, 's> {
    /// How the modules link.
    graph: &'s ModuleGraph,
    /// Each module's key, by position.
    module_keys: Vec<ModuleKey>,
    /// Each module's position, by key.
    keys: HashMap<ModuleKey, usize>,
    /// Each module's parsed source, by position.
    programs: Vec<&'a Program<'a>>,
    /// Each module's scopes, by position.
    scopings: &'s [Scoping],
    /// Each module's syntax nodes, by position: what a reference stands in,
    /// and the function a created one is.
    nodes: &'s [AstNodes<'a>],
    /// The module whose code is being walked.
    current: usize,
    /// Its scopes, which resolve each name to its binding.
    scoping: &'s Scoping,
    /// The candidate bindings, with their names.
    candidates: HashMap<Binding, String>,
    /// The bodies each top-level name stands for.
    units: HashMap<Binding, (String, Vec<Unit<'a>>)>,
    /// The top-level function declarations a direct call is followed into.
    callees: HashMap<Binding, Callee<'a>>,
    /// The module `const`s that hold a built-in collection only ever read
    /// through: storing into one runs no code (proof 4).
    collections: HashMap<Binding, Collection>,
    /// The module `const`s that hold a number literal.
    numbers: HashMap<Binding, f64>,
    /// Each module's exported top-level names that stand for bodies.
    exported: HashMap<usize, Vec<(SymbolId, String)>>,
    /// What each import binding names.
    imports: HashMap<Binding, Target>,
    /// The smallest set each name was walked with when named, in this run.
    escaped: HashMap<Binding, Vec<Assigned>>,
    /// The same for each function created inline, by module and start.
    escaped_inline: HashMap<(usize, u32), Vec<Assigned>>,
    /// The functions used as values so far in this run, walked at every point
    /// where code the walk does not follow runs (proof 4).
    pending: Vec<Pending<'a>>,
    /// How deep the walk is in code where a function used as a value is
    /// walked where it is used: a construct `scan` walks, or a loop body (a
    /// later iteration can call it before the point where it is used).
    immediate: usize,
    /// The module `let`s whose declaration has run, in this run: writing one
    /// before that throws.
    declared: HashSet<Binding>,
    /// The callees followed in this run.
    followed: HashSet<Binding>,
    /// The parameters of the followed calls being walked, with their values.
    constants: Vec<HashMap<SymbolId, Constant>>,
    /// The direct callees being followed, innermost last.
    calling: Vec<Binding>,
    /// Where the code being walked runs from.
    context: Unproven,
    /// The reads found unproven so far in this run, by module and start.
    unproven: HashMap<(usize, u32), Unproven>,
    /// The reads reached so far in this run, by module and start.
    reached: HashSet<(usize, u32)>,
    /// The modules code asks for, by position (proof 6).
    loaded: HashMap<usize, Loaded>,
    /// The sets each was evaluated with, in this run.
    loaded_with: HashMap<usize, Vec<Assigned>>,
}

/// What evaluating a module code asks for does (proof 6).
#[derive(Clone, Default)]
struct Loaded {
    /// The modules it evaluates, in order, and whether what each assigns
    /// counts: not of one that may not have finished.
    order: Vec<(usize, bool)>,
    /// Whether it may be running already where code asks for it.
    cyclic: bool,
    /// What evaluating it assigns, whatever ran before.
    assigns: Assigned,
    /// Whether code can have its namespace only from the promise.
    promised: bool,
}

impl<'a, 's> Walker<'a, 's> {
    /// Collect the candidates, the bodies top-level names stand for, the
    /// callees a direct call is followed into, the exports and the imports of
    /// every module.
    fn new(
        graph: &'s ModuleGraph,
        modules: &[ProgramModule<'a>],
        scopings: &'s [Scoping],
        nodes: &'s [AstNodes<'a>],
    ) -> Option<Self> {
        let scoping = scopings.first()?;
        let mut walker = Self {
            graph,
            module_keys: modules.iter().map(|module| module.key.clone()).collect(),
            keys: modules
                .iter()
                .enumerate()
                .map(|(position, module)| (module.key.clone(), position))
                .collect(),
            programs: modules.iter().map(|module| module.program).collect(),
            scopings,
            nodes,
            current: 0,
            scoping,
            candidates: HashMap::new(),
            units: HashMap::new(),
            callees: HashMap::new(),
            collections: HashMap::new(),
            numbers: HashMap::new(),
            exported: HashMap::new(),
            imports: HashMap::new(),
            escaped: HashMap::new(),
            escaped_inline: HashMap::new(),
            pending: Vec::new(),
            immediate: 0,
            declared: HashSet::new(),
            followed: HashSet::new(),
            constants: Vec::new(),
            calling: Vec::new(),
            context: Unproven::Statement { module: 0, at: 0 },
            unproven: HashMap::new(),
            reached: HashSet::new(),
            loaded: HashMap::new(),
            loaded_with: HashMap::new(),
        };
        for (position, module) in modules.iter().enumerate() {
            walker.in_module(position, |walker| walker.declare_module(module.program));
        }
        for (position, key) in walker.module_keys.clone().iter().enumerate() {
            let Some(importer) = scopings.get(position) else {
                continue;
            };
            for (local, target) in graph.value_imports(key) {
                if let Some(symbol) = importer.get_root_binding(local.as_str().into())
                    && let Some(target) = walker.resolve(target)
                {
                    walker.imports.insert((position, symbol), target);
                }
            }
        }
        Some(walker)
    }

    /// Collect the top-level declarations of the current module, `program`.
    fn declare_module(&mut self, program: &'a Program<'a>) {
        let module = self.current;
        let mut exported_names = HashSet::new();
        for statement in &program.body {
            let (declaration, exported) = match statement {
                Statement::ExportDeclaration(export) => (Some(&export.declaration), true),
                Statement::ExportNamedDeclaration(export) => {
                    for specifier in &export.specifiers {
                        exported_names.insert(specifier.local.name().to_string());
                    }
                    (None, false)
                }
                Statement::ExportDefaultDeclaration(export) => {
                    use oxc::ast::ast::ExportDefaultDeclarationKind as Kind;
                    match &export.declaration {
                        Kind::FunctionDeclaration(function) => {
                            self.declare_function(function, true);
                        }
                        Kind::ClassDeclaration(class) => self.declare_class(class, true),
                        Kind::Identifier(name) => {
                            exported_names.insert(name.name.to_string());
                        }
                        _ => {}
                    }
                    (None, false)
                }
                other => (other.as_declaration(), false),
            };
            match declaration {
                Some(Declaration::VariableDeclaration(variable)) if !variable.declare => {
                    for declarator in &variable.declarations {
                        let candidate = variable.kind == VariableDeclarationKind::Var
                            || (variable.kind == VariableDeclarationKind::Let
                                && declarator.init.is_none());
                        for binding in declarator.id.get_binding_identifiers() {
                            let Some(symbol) = binding.symbol_id.get() else {
                                continue;
                            };
                            if candidate {
                                self.candidates
                                    .insert((module, symbol), binding.name.to_string());
                            }
                            if exported {
                                self.exported
                                    .entry(module)
                                    .or_default()
                                    .push((symbol, binding.name.to_string()));
                            }
                        }
                        if let (BindingPattern::BindingIdentifier(binding), Some(init)) =
                            (&declarator.id, &declarator.init)
                            && let Some(symbol) = binding.symbol_id.get()
                        {
                            let units = bound_units(init);
                            if !units.is_empty() {
                                self.units
                                    .insert((module, symbol), (binding.name.to_string(), units));
                            }
                            // A `const` cannot be reassigned: a call of it always
                            // calls this function (proof 2).
                            if variable.kind == VariableDeclarationKind::Const {
                                let callee = match init.without_parentheses() {
                                    Expression::ArrowFunctionExpression(arrow) => {
                                        Some(Callee::Arrow(arrow))
                                    }
                                    Expression::FunctionExpression(function)
                                        if !function.generator =>
                                    {
                                        Some(Callee::Function(function))
                                    }
                                    _ => None,
                                };
                                if let Some(callee) = callee {
                                    self.callees.insert((module, symbol), callee);
                                }
                                if let Some(value) = number(init) {
                                    self.numbers.insert((module, symbol), value);
                                }
                                if !exported
                                    && let Some(collection) = self.collection(init)
                                    && self.only_read_through(symbol)
                                {
                                    self.collections.insert((module, symbol), collection);
                                }
                            }
                        }
                    }
                }
                Some(Declaration::FunctionDeclaration(function)) => {
                    self.declare_function(function, exported);
                }
                Some(Declaration::ClassDeclaration(class)) => {
                    self.declare_class(class, exported);
                }
                _ => {}
            }
        }
        // A `var` at any block depth of the module body (`if (c) { var y = 1 }`,
        // `for (var i = 0; …)`) declares the same module binding a top-level
        // `var` does: JavaScript hoists it to the module, and the semantic
        // scoping binds it in the root scope. It is `undefined` until written
        // wherever it is spelled, so it is a candidate too.
        let root = self.scoping.root_scope_id();
        for symbol in self.scoping.iter_bindings_in(root) {
            let flags = self.scoping.symbol_flags(symbol);
            if flags.is_function_scoped_declaration() && !flags.is_ambient() {
                self.candidates
                    .entry((module, symbol))
                    .or_insert_with(|| self.scoping.symbol_name(symbol).to_owned());
            }
        }
        // A collection another module can reach may be changed there.
        let scoping = self.scoping;
        self.collections.retain(|(owner, symbol), _| {
            *owner != module || !exported_names.contains(scoping.symbol_name(*symbol))
        });
        let named: Vec<(SymbolId, String)> = self
            .units
            .iter()
            .filter(|((owner, _), (name, _))| *owner == module && exported_names.contains(name))
            .map(|((_, symbol), (name, _))| (*symbol, name.clone()))
            .collect();
        let exported = self.exported.entry(module).or_default();
        exported.extend(named);
        exported.sort_by_key(|(symbol, _)| *symbol);
        exported.dedup();
    }

    /// The built-in collection `init` creates: an array literal, or a
    /// `new Map(…)` or `new Set(…)` of the global constructors.
    fn collection(&self, init: &Expression<'_>) -> Option<Collection> {
        match init.without_parentheses() {
            Expression::ArrayExpression(_) => Some(Collection::Array),
            Expression::NewExpression(new) => match new.callee.without_parentheses() {
                Expression::Identifier(callee) if self.is_global(callee, "Map") => {
                    Some(Collection::Map)
                }
                Expression::Identifier(callee) if self.is_global(callee, "Set") => {
                    Some(Collection::Set)
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether every reference to the current module's `symbol` only reads
    /// through it: `x.m(…)`, `x.length`, `x[i]` where the member is read, not
    /// written or deleted and not itself an object (`x.push.call`), or
    /// `for (… of x)`. Nothing can then give the collection a method of its
    /// own, and its built-in storing method runs no code.
    fn only_read_through(&self, symbol: SymbolId) -> bool {
        let Some(nodes) = self.nodes.get(self.current) else {
            return false;
        };
        self.scoping
            .get_resolved_references(symbol)
            .all(|reference| {
                let node = reference.node_id();
                let oxc::ast::AstKind::IdentifierReference(name) = nodes.kind(node) else {
                    return false;
                };
                let member = match nodes.parent_kind(node) {
                    oxc::ast::AstKind::ForOfStatement(statement) => {
                        return statement.right.span() == name.span;
                    }
                    oxc::ast::AstKind::StaticMemberExpression(member)
                        if member.object.span() == name.span =>
                    {
                        member.span
                    }
                    oxc::ast::AstKind::ComputedMemberExpression(member)
                        if member.object.span() == name.span =>
                    {
                        member.span
                    }
                    _ => return false,
                };
                is_read_position(nodes.parent_kind(nodes.parent_id(node)), member)
            })
    }

    /// Register a top-level function declaration as a unit and a callee.
    fn declare_function(&mut self, function: &'a Function<'a>, exported: bool) {
        let Some(id) = &function.id else { return };
        let Some(symbol) = id.symbol_id.get() else {
            return;
        };
        let binding = (self.current, symbol);
        self.units.insert(
            binding,
            (id.name.to_string(), vec![Unit::Function(function)]),
        );
        if !function.generator {
            self.callees.insert(binding, Callee::Function(function));
        }
        if exported {
            self.exported
                .entry(self.current)
                .or_default()
                .push((symbol, id.name.to_string()));
        }
    }

    /// Register a top-level class declaration's instance members as a unit.
    fn declare_class(&mut self, class: &'a Class<'a>, exported: bool) {
        let Some(id) = &class.id else { return };
        let Some(symbol) = id.symbol_id.get() else {
            return;
        };
        self.units.insert(
            (self.current, symbol),
            (id.name.to_string(), vec![Unit::ClassInstance(class)]),
        );
        if exported {
            self.exported
                .entry(self.current)
                .or_default()
                .push((symbol, id.name.to_string()));
        }
    }

    /// Walk with `module` as the current module.
    fn in_module<R>(&mut self, module: usize, walk: impl FnOnce(&mut Self) -> R) -> R {
        let Some(scoping) = self.scopings.get(module) else {
            return walk(self);
        };
        let outer = (self.current, self.scoping);
        self.current = module;
        self.scoping = scoping;
        let result = walk(self);
        (self.current, self.scoping) = outer;
        result
    }

    /// What a graph target is in the program, when the walk has its module.
    fn resolve(&self, target: ExportTarget) -> Option<Target> {
        match target {
            ExportTarget::Binding(declared) => {
                let module = *self.keys.get(&declared.module)?;
                let symbol = self
                    .scopings
                    .get(module)?
                    .get_root_binding(declared.name.as_str().into())?;
                Some(Target::Binding((module, symbol)))
            }
            ExportTarget::Namespace(key) => Some(Target::Namespace(*self.keys.get(&key)?)),
        }
    }

    /// Run the program over the modules `order`, from `roots`: the reads it
    /// leaves unproven and those it reaches.
    fn run(
        &mut self,
        order: &[usize],
        roots: &[usize],
    ) -> (HashMap<(usize, u32), Unproven>, HashSet<(usize, u32)>) {
        self.start_run();
        let mut assigned = Assigned::new();
        for &module in order {
            match self.evaluate(module, assigned.clone()) {
                Ok(after) => assigned = after,
                Err(before) => {
                    assigned = before;
                    break;
                }
            }
        }
        // Once every module has run, whatever is still to run can (proof 4).
        self.fire(&assigned);
        // What an entry exports, code outside the program can call once every
        // module has run (proof 5).
        let mut exported = Vec::new();
        for &root in roots {
            for (symbol, name) in self.exported.get(&root).into_iter().flatten() {
                exported.push(((root, *symbol), name.clone()));
            }
            let Some(key) = self.module_keys.get(root) else {
                continue;
            };
            for (name, target) in self.graph.namespace_exports(key) {
                if let Some(Target::Binding(binding)) = self.resolve(target)
                    && self.units.contains_key(&binding)
                {
                    exported.push((binding, name));
                }
            }
        }
        exported.sort();
        exported.dedup();
        for (binding, function) in exported {
            self.context = Unproven::Exported { function };
            self.escape(binding, &assigned);
            self.fire(&assigned);
        }
        // A body nothing in the program reached runs, if ever, once every
        // module has run.
        let mut in_run: HashSet<usize> = order.iter().copied().collect();
        let mut asked_for: Vec<usize> = self.loaded_with.keys().copied().collect();
        asked_for.sort_unstable();
        for root in asked_for {
            if let Some(loaded) = self.loaded.get(&root) {
                in_run.extend(loaded.order.iter().map(|(asked, _)| *asked));
                assigned.extend(&loaded.assigns);
            }
        }
        let mut uncalled: Vec<(Binding, String)> = self
            .units
            .iter()
            .filter(|(binding, _)| {
                in_run.contains(&binding.0)
                    && !self.escaped.contains_key(*binding)
                    && !self.followed.contains(*binding)
            })
            .map(|(binding, (name, _))| (*binding, name.clone()))
            .collect();
        uncalled.sort();
        for (binding, function) in uncalled {
            self.context = Unproven::Uncalled { function };
            self.escape(binding, &assigned);
            self.fire(&assigned);
        }
        (
            std::mem::take(&mut self.unproven),
            std::mem::take(&mut self.reached),
        )
    }

    /// Forget what the last run found.
    fn start_run(&mut self) {
        self.escaped.clear();
        self.escaped_inline.clear();
        self.pending.clear();
        self.followed.clear();
        self.declared.clear();
        self.unproven.clear();
        self.reached.clear();
        self.loaded_with.clear();
    }

    /// Walk the body of `module` as run with `assigned`: the set after it, or,
    /// when a statement never completes, the set before that one.
    fn evaluate(&mut self, module: usize, mut assigned: Assigned) -> Result<Assigned, Assigned> {
        let Some(program) = self.programs.get(module).copied() else {
            return Ok(assigned);
        };
        self.in_module(module, |walker| {
            for statement in &program.body {
                walker.context = Unproven::Statement {
                    module,
                    at: statement.span().start,
                };
                match walker.statement(statement, assigned.clone()).normal {
                    Some(after) => assigned = after,
                    None => return Err(assigned),
                }
                walker.declare_lets(statement);
            }
            Ok(assigned)
        })
    }

    /// Record the modules code asks for, and what evaluating each assigns when
    /// nothing is assigned before (proof 6).
    fn record_loaded(&mut self, loaded: &[LoadedModule]) {
        let position = |walker: &Self, key: &ModuleKey| walker.keys.get(key).copied();
        for module in loaded {
            let Some(root) = module.order.last().and_then(|key| position(self, key)) else {
                continue;
            };
            let order = module
                .order
                .iter()
                .filter_map(|key| Some((position(self, key)?, !module.running.contains(key))))
                .collect();
            let record = Loaded {
                order,
                cyclic: module.cyclic,
                assigns: Assigned::new(),
                promised: module
                    .order
                    .last()
                    .is_some_and(|key| !self.graph.takes_namespace(key)),
            };
            self.loaded.insert(root, record);
        }
        let mut roots: Vec<usize> = self.loaded.keys().copied().collect();
        roots.sort_unstable();
        for root in roots {
            self.start_run();
            let assigns = self.load(root, &Assigned::new());
            if let Some(record) = self.loaded.get_mut(&root) {
                record.assigns = assigns;
            }
        }
    }

    /// Walk what evaluating `module` on demand runs, with `assigned` (proof 6):
    /// the set after it.
    fn load(&mut self, module: usize, assigned: &Assigned) -> Assigned {
        let mut set = assigned.clone();
        let seen = self.loaded_with.entry(module).or_default();
        if seen.iter().any(|earlier| earlier.is_subset(assigned)) {
            return set;
        }
        seen.push(assigned.clone());
        let order = self.loaded.get(&module).cloned().unwrap_or_default().order;
        let context = self.context.clone();
        // The body reads no parameter of a call being followed.
        let constants = std::mem::take(&mut self.constants);
        for (evaluated, counts) in order {
            let after = self.evaluate(evaluated, set.clone());
            match after {
                Ok(after) if counts => set = after,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        self.constants = constants;
        self.context = context;
        set
    }

    /// Walk the module `import` asks for as evaluated with `assigned`.
    fn load_import(&mut self, import: &ImportExpression<'a>, assigned: &Assigned) -> Option<usize> {
        match &import.source {
            Expression::StringLiteral(source) => {
                let by = crate::loaded_modules::asked_by(import);
                self.load_specifier(source, by, assigned)
            }
            _ => None,
        }
    }

    /// Walk the module the current one names by `specifier` as evaluated with
    /// `assigned`: that module, if code asks for it.
    fn load_specifier(
        &mut self,
        specifier: &StringLiteral<'_>,
        by: AskedBy,
        assigned: &Assigned,
    ) -> Option<usize> {
        self.fire(assigned);
        let importer = self.module_keys.get(self.current)?;
        let text = super::js_str_text(specifier.value);
        let key = self.graph.resolve_specifier(importer, &text, by)?;
        let module = *self.keys.get(&key)?;
        if !self.loaded.contains_key(&module) {
            return None;
        }
        self.load(module, assigned);
        Some(module)
    }

    /// What a read through `member` finds assigned besides `assigned`: the
    /// promised namespace of a module is there once the module is evaluated.
    fn with_loaded(&self, member: &StaticMemberExpression<'_>, assigned: &Assigned) -> Assigned {
        let mut set = assigned.clone();
        if let Expression::Identifier(object) = member.object.without_parentheses()
            && crate::loaded_modules::is_loaded_namespace(&object.name)
            && let Some(Target::Namespace(module)) = self.target(object)
            && let Some(loaded) = self.loaded.get(&module)
            && loaded.promised
        {
            set.extend(&loaded.assigns);
        }
        set
    }

    /// Whether `reference` names the global `name`: it is spelled so and no
    /// binding of the module's scopes declares it.
    fn is_global(&self, reference: &IdentifierReference<'_>, name: &str) -> bool {
        reference.name == name && self.symbol(reference).is_none()
    }

    /// Record the module `let`s `statement` declares as declared.
    fn declare_lets(&mut self, statement: &Statement<'a>) {
        let variable = match statement {
            Statement::VariableDeclaration(variable) => variable,
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::VariableDeclaration(variable) => variable,
                _ => return,
            },
            _ => return,
        };
        if variable.kind != VariableDeclarationKind::Let {
            return;
        }
        for declarator in &variable.declarations {
            for binding in declarator.id.get_binding_identifiers() {
                if let Some(symbol) = binding.symbol_id.get() {
                    self.declared.insert((self.current, symbol));
                }
            }
        }
    }

    /// The symbol `reference` resolves to in the current module.
    fn symbol(&self, reference: &IdentifierReference<'_>) -> Option<SymbolId> {
        let id = reference.reference_id.get()?;
        self.scoping.get_reference(id).symbol_id()
    }

    /// What `reference` names: a binding of the current module, or what the
    /// import it names stands for.
    fn target(&self, reference: &IdentifierReference<'_>) -> Option<Target> {
        let binding = (self.current, self.symbol(reference)?);
        Some(
            self.imports
                .get(&binding)
                .copied()
                .unwrap_or(Target::Binding(binding)),
        )
    }

    /// The binding `reference` names, if it names one.
    fn binding(&self, reference: &IdentifierReference<'_>) -> Option<Binding> {
        match self.target(reference)? {
            Target::Binding(binding) => Some(binding),
            Target::Namespace(_) => None,
        }
    }

    /// What a member of a namespace import names (`ns.level`, `ns.inner.f`).
    fn member_target(&self, member: &StaticMemberExpression<'_>) -> Option<Target> {
        let object = match member.object.without_parentheses() {
            Expression::Identifier(reference) => self.target(reference)?,
            Expression::StaticMemberExpression(inner) => self.member_target(inner)?,
            _ => return None,
        };
        let Target::Namespace(module) = object else {
            return None;
        };
        let key = self.module_keys.get(module)?;
        self.resolve(
            self.graph
                .exported_binding(key, member.property.name.as_str())?,
        )
    }

    /// Record a read of `reference` with `assigned`, and walk what it names.
    fn read(&mut self, reference: &IdentifierReference<'_>, assigned: &Assigned) {
        let Some(binding) = self.binding(reference) else {
            return;
        };
        // The target of a plain `=` only writes the binding.
        let only_written = reference
            .reference_id
            .get()
            .is_some_and(|id| !self.scoping.get_reference(id).is_read());
        if !only_written {
            self.read_binding(binding, reference.span.start, assigned);
        }
        self.name(binding, &reference.name, reference.span.start, assigned);
    }

    /// Record a read of `binding` starting at `start` in the current module.
    fn read_binding(&mut self, binding: Binding, start: u32, assigned: &Assigned) {
        if !self.candidates.contains_key(&binding) {
            return;
        }
        let read = (self.current, start);
        self.reached.insert(read);
        if !assigned.contains(&binding) && !self.unproven.contains_key(&read) {
            self.unproven.insert(read, self.context.clone());
        }
    }

    /// What `binding`, named `name` at `at`, stands for may run from here on
    /// (proof 4): walk it at the next point where code the walk does not
    /// follow runs, or here in code where it is walked where it is used.
    fn name(&mut self, binding: Binding, name: &str, at: u32, assigned: &Assigned) {
        if !self.units.contains_key(&binding) {
            return;
        }
        if self.immediate == 0 {
            let known = self.pending.iter().any(|pending| {
                matches!(pending, Pending::Binding { binding: earlier, .. } if *earlier == binding)
            });
            if !known {
                self.pending.push(Pending::Binding {
                    binding,
                    name: name.to_owned(),
                });
            }
            return;
        }
        let context = match &self.context {
            Unproven::Statement { .. } => Some(Unproven::Named {
                function: name.to_owned(),
                module: self.current,
                at,
            }),
            _ => None,
        };
        let outer = context.map(|context| std::mem::replace(&mut self.context, context));
        self.escape(binding, assigned);
        if let Some(outer) = outer {
            self.context = outer;
        }
    }

    /// Walk the bodies `binding` stands for, which may run any time once the
    /// set is `assigned` (proof 4).
    fn escape(&mut self, binding: Binding, assigned: &Assigned) {
        let seen = self.escaped.entry(binding).or_default();
        if seen.iter().any(|earlier| earlier.is_subset(assigned)) {
            return;
        }
        seen.push(assigned.clone());
        let Some((_, units)) = self.units.get(&binding).cloned() else {
            return;
        };
        self.in_module(binding.0, |walker| {
            for unit in units {
                match unit {
                    Unit::Function(function) => walker.function_body(function, assigned),
                    Unit::Arrow(arrow) => walker.arrow_body(arrow, assigned),
                    Unit::ClassInstance(class) => walker.class_members(class, assigned, false),
                }
            }
        });
    }
    /// A function or arrow created here, not bound to a top-level name, may
    /// run from here on (proof 4): walked like a named one.
    fn created(&mut self, unit: Unit<'a>, start: u32, assigned: &Assigned) {
        let pending = Pending::Inline {
            module: self.current,
            unit,
            start,
        };
        if self.immediate == 0 {
            self.pending.push(pending);
        } else {
            self.run_pending(pending, assigned);
        }
    }

    /// Code the walk does not follow runs here, with `assigned`: it can call
    /// every function used as a value so far, and those it is handed here
    /// (proof 4). Each is walked as running here, and so is each function
    /// that walk uses as a value: the code can call those before it returns.
    fn fire(&mut self, assigned: &Assigned) {
        let mut next = 0;
        while let Some(pending) = self.pending.get(next).cloned() {
            next += 1;
            self.run_pending(pending, assigned);
        }
    }

    /// Walk `pending` as running with `assigned`.
    fn run_pending(&mut self, pending: Pending<'a>, assigned: &Assigned) {
        match pending {
            Pending::Binding { binding, name } => {
                let context = match &self.context {
                    Unproven::Statement { module, at } => Some(Unproven::Named {
                        function: name,
                        module: *module,
                        at: *at,
                    }),
                    _ => None,
                };
                let outer = context.map(|context| std::mem::replace(&mut self.context, context));
                self.escape(binding, assigned);
                if let Some(outer) = outer {
                    self.context = outer;
                }
            }
            Pending::Inline {
                module,
                unit,
                start,
            } => {
                let seen = self.escaped_inline.entry((module, start)).or_default();
                if seen.iter().any(|earlier| earlier.is_subset(assigned)) {
                    return;
                }
                seen.push(assigned.clone());
                self.in_module(module, |walker| match unit {
                    Unit::Function(function) => walker.function_body(function, assigned),
                    Unit::Arrow(arrow) => walker.arrow_body(arrow, assigned),
                    Unit::ClassInstance(class) => walker.class_members(class, assigned, false),
                });
            }
        }
    }

    /// The function or arrow the current module's `node` is, borrowed for
    /// as long as the program.
    fn unit_at(&self, node: oxc::semantic::NodeId) -> Option<Unit<'a>> {
        match self.nodes.get(self.current)?.kind(node) {
            oxc::ast::AstKind::Function(function) => Some(Unit::Function(function)),
            oxc::ast::AstKind::ArrowFunctionExpression(arrow) => Some(Unit::Arrow(arrow)),
            _ => None,
        }
    }

    /// Walk a parameter list's defaults and patterns, which run code; a plain
    /// parameter only binds its argument.
    fn parameters(&mut self, parameters: &FormalParameters<'a>, assigned: &Assigned) {
        for parameter in &parameters.items {
            if parameter.initializer.is_some()
                || !matches!(parameter.pattern, BindingPattern::BindingIdentifier(_))
            {
                self.scan(
                    |visitor| visitor.visit_formal_parameter(parameter),
                    assigned,
                );
            }
        }
    }

    /// Walk a function that may run any time from now on.
    fn function_body(&mut self, function: &Function<'a>, assigned: &Assigned) {
        self.constants.push(HashMap::new());
        let assigned = assigned.clone();
        self.parameters(&function.params, &assigned);
        if let Some(body) = &function.body {
            self.body(body, assigned);
        }
        self.constants.pop();
    }

    /// Walk an arrow's body as run with `assigned`.
    fn arrow_body(&mut self, arrow: &ArrowFunctionExpression<'a>, assigned: &Assigned) {
        self.constants.push(HashMap::new());
        let assigned = assigned.clone();
        self.parameters(&arrow.params, &assigned);
        self.arrow_flow(arrow, assigned);
        self.constants.pop();
    }

    /// Walk an arrow's body (not its parameters) from `assigned`.
    fn arrow_flow(&mut self, arrow: &ArrowFunctionExpression<'a>, assigned: Assigned) -> Flow {
        match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => self.body(body, assigned),
            concise => match concise.as_expression() {
                Some(expression) => Flow::normal(self.expression(expression, assigned)),
                None => Flow::normal(assigned),
            },
        }
    }

    /// Walk the members of `class`: the static ones (`statics`), which run
    /// where the class is declared, or the others, which run once it is used.
    fn class_members(&mut self, class: &Class<'a>, assigned: &Assigned, statics: bool) {
        for element in &class.body.body {
            let is_static = match element {
                ClassElement::StaticBlock(_) => true,
                ClassElement::MethodDefinition(method) => method.r#static,
                ClassElement::PropertyDefinition(property) => property.r#static,
                ClassElement::AccessorProperty(property) => property.r#static,
                ClassElement::TSIndexSignature(_) => continue,
            };
            // Methods run when called, whatever their staticness: once the
            // class is used.
            let runs_at_declaration =
                is_static && !matches!(element, ClassElement::MethodDefinition(_));
            if runs_at_declaration != statics {
                continue;
            }
            let set = assigned.clone();
            self.scan(|visitor| visitor.visit_class_element(element), &set);
        }
    }

    /// Walk a function body; the set at its normal end and its returns.
    fn body(&mut self, body: &FunctionBody<'a>, assigned: Assigned) -> Flow {
        // Nested function declarations are hoisted: they can run from the
        // start of the body.
        for statement in &body.statements {
            if let Statement::FunctionDeclaration(function) = statement {
                self.function_body(function, &assigned);
            }
        }
        self.statements(&body.statements, assigned)
    }

    /// Walk `statements` in order from `assigned`.
    fn statements(&mut self, statements: &[Statement<'a>], assigned: Assigned) -> Flow {
        let mut flow = Flow::normal(assigned);
        for statement in statements {
            let Some(current) = flow.normal.take() else {
                break;
            };
            let next = self.statement(statement, current);
            flow.normal = next.normal;
            flow.returns = meet(flow.returns, next.returns);
            flow.breaks = meet(flow.breaks, next.breaks);
        }
        flow
    }

    /// Walk one statement from `assigned`.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per statement kind the flow models"
    )]
    fn statement(&mut self, statement: &Statement<'a>, assigned: Assigned) -> Flow {
        match statement {
            Statement::ExpressionStatement(expression) => {
                Flow::normal(self.expression(&expression.expression, assigned))
            }
            Statement::VariableDeclaration(variable) => {
                Flow::normal(self.declaration(variable, assigned))
            }
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::VariableDeclaration(variable) => {
                    Flow::normal(self.declaration(variable, assigned))
                }
                Declaration::ClassDeclaration(class) => Flow::normal(self.class(class, assigned)),
                Declaration::FunctionDeclaration(_)
                | Declaration::TSTypeAliasDeclaration(_)
                | Declaration::TSInterfaceDeclaration(_) => Flow::normal(assigned),
                _ => {
                    self.scan(|visitor| visitor.visit_statement(statement), &assigned);
                    Flow::normal(assigned)
                }
            },
            Statement::FunctionDeclaration(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_)
            | Statement::EmptyStatement(_)
            | Statement::ImportDeclaration(_)
            | Statement::ExportNamedDeclaration(_) => Flow::normal(assigned),
            Statement::ClassDeclaration(class) => Flow::normal(self.class(class, assigned)),
            Statement::BlockStatement(block) => self.statements(&block.body, assigned),
            Statement::ReturnStatement(statement) => {
                let assigned = match &statement.argument {
                    Some(argument) => self.expression(argument, assigned),
                    None => assigned,
                };
                Flow {
                    returns: Some(assigned),
                    ..Flow::default()
                }
            }
            Statement::ThrowStatement(statement) => {
                self.expression(&statement.argument, assigned);
                Flow::default()
            }
            Statement::BreakStatement(statement) if statement.label.is_none() => Flow {
                breaks: Some(assigned),
                ..Flow::default()
            },
            Statement::IfStatement(statement) => {
                let (_, when_true, when_false, decided) = self.condition(&statement.test, assigned);
                let consequent = if decided == Some(false) {
                    Flow::default()
                } else {
                    self.statement(&statement.consequent, when_true)
                };
                let alternate = if decided == Some(true) {
                    Flow::default()
                } else {
                    match &statement.alternate {
                        Some(alternate) => self.statement(alternate, when_false),
                        None => Flow::normal(when_false),
                    }
                };
                Flow {
                    normal: meet(consequent.normal, alternate.normal),
                    returns: meet(consequent.returns, alternate.returns),
                    breaks: meet(consequent.breaks, alternate.breaks),
                }
            }
            Statement::TryStatement(statement) => {
                let block = self.statements(&statement.block.body, assigned.clone());
                // A handler can start anywhere in the block: from the set
                // before it.
                let handler = statement.handler.as_ref().map(|handler| {
                    let entry = assigned.clone();
                    if let Some(parameter) = &handler.param {
                        self.scan(|visitor| visitor.visit_catch_parameter(parameter), &entry);
                    }
                    self.statements(&handler.body.body, entry)
                });
                let mut flow = match handler {
                    Some(handler) => Flow {
                        normal: meet(block.normal, handler.normal),
                        returns: meet(block.returns, handler.returns),
                        breaks: meet(block.breaks, handler.breaks),
                    },
                    None => block,
                };
                if let Some(finalizer) = &statement.finalizer {
                    let finally = self.statements(&finalizer.body, assigned);
                    // What the finalizer assigns holds on every way out of it.
                    let completes = finally.normal.is_some();
                    let added = finally.normal.unwrap_or_default();
                    let add = |set: Option<Assigned>| {
                        set.map(|set| set.union(&added).copied().collect::<Assigned>())
                    };
                    if completes {
                        flow = Flow {
                            normal: add(flow.normal),
                            returns: add(flow.returns),
                            breaks: add(flow.breaks),
                        };
                    } else {
                        flow = Flow {
                            returns: meet(finally.returns, None),
                            ..Flow::default()
                        };
                    }
                }
                flow
            }
            Statement::SwitchStatement(statement) => {
                let assigned = self.expression(&statement.discriminant, assigned);
                let mut exits: Option<Assigned> = None;
                let mut returns = None;
                let mut last_normal = Some(assigned.clone());
                let mut has_default = false;
                for case in &statement.cases {
                    has_default |= case.test.is_none();
                    let mut entry = assigned.clone();
                    if let Some(test) = &case.test {
                        entry = self.expression(test, entry);
                    }
                    // Fallthrough enters with at least the set before the
                    // switch, so every clause starts from that.
                    let flow = self.statements(&case.consequent, entry);
                    exits = meet(exits, flow.breaks);
                    returns = meet(returns, flow.returns);
                    last_normal = flow.normal;
                }
                let mut normal = meet(exits, last_normal);
                if !has_default {
                    normal = meet(normal, Some(assigned));
                }
                Flow {
                    normal,
                    returns,
                    breaks: None,
                }
            }
            // A `for` head's initializer runs exactly once, before the first
            // test, so what it assigns holds after the loop and inside it; the
            // rest of the loop credits nothing, as below.
            Statement::ForStatement(for_statement) => {
                let entry = match &for_statement.init {
                    Some(ForStatementInit::VariableDeclaration(variable)) => {
                        self.declaration(variable, assigned)
                    }
                    Some(init) => match init.as_expression() {
                        Some(expression) => self.expression(expression, assigned),
                        None => assigned,
                    },
                    None => assigned,
                };
                let set = entry.clone();
                if self.first_test_holds(for_statement) && plain_exits(&for_statement.body) {
                    if let Some(test) = &for_statement.test {
                        self.scan(|visitor| visitor.visit_expression(test), &set);
                    }
                    let flow = self.first_iteration(&for_statement.body, entry);
                    if let Some(update) = &for_statement.update {
                        self.scan(|visitor| visitor.visit_expression(update), &set);
                    }
                    return flow;
                }
                let returns = self.scan(
                    |visitor| {
                        if let Some(test) = &for_statement.test {
                            visitor.visit_expression(test);
                        }
                        if let Some(update) = &for_statement.update {
                            visitor.visit_expression(update);
                        }
                        visitor.visit_statement(&for_statement.body);
                    },
                    &set,
                );
                Flow {
                    normal: Some(entry.clone()),
                    returns: returns.then_some(entry),
                    breaks: None,
                }
            }
            // `for (const x of [a, …])` over a literal with an element runs
            // its body at least once.
            Statement::ForOfStatement(for_of)
                if !for_of.r#await
                    && is_nonempty_array(&for_of.right)
                    && plain_exits(&for_of.body) =>
            {
                let mut entry = self.expression(&for_of.right, assigned);
                match &for_of.left {
                    ForStatementLeft::VariableDeclaration(head)
                        if head.declarations.iter().all(|declarator| {
                            matches!(declarator.id, BindingPattern::BindingIdentifier(_))
                        }) =>
                    {
                        // Each iteration assigns the element to the head.
                        for binding in head
                            .declarations
                            .iter()
                            .flat_map(|declarator| declarator.id.get_binding_identifiers())
                        {
                            if let Some(symbol) = binding.symbol_id.get()
                                && self.candidates.contains_key(&(self.current, symbol))
                            {
                                entry.insert((self.current, symbol));
                            }
                        }
                    }
                    left => {
                        self.scan(|visitor| visitor.visit_for_statement_left(left), &entry);
                    }
                }
                self.first_iteration(&for_of.body, entry)
            }
            // `while (true)` runs its body at least once.
            Statement::WhileStatement(statement)
                if self
                    .constant(&statement.test)
                    .is_some_and(|test| test.truthy())
                    && plain_exits(&statement.body) =>
            {
                self.first_iteration(&statement.body, assigned)
            }
            // A `do … while` runs its body before the first test.
            Statement::DoWhileStatement(statement) if plain_exits(&statement.body) => {
                let set = assigned.clone();
                let flow = self.first_iteration(&statement.body, assigned);
                self.scan(|visitor| visitor.visit_expression(&statement.test), &set);
                flow
            }
            // A `require` evaluates its module where it stands, unless that is
            // running already (proof 6).
            Statement::TSImportEqualsDeclaration(_) => {
                let mut after = assigned;
                let required = crate::commonjs_modules::required(statement);
                if let Some((_, specifier)) = required
                    && let Some(module) = self.load_specifier(specifier, AskedBy::Require, &after)
                    && let Some(loaded) = self.loaded.get(&module)
                    && !loaded.cyclic
                {
                    after.extend(&loaded.assigns);
                }
                Flow::normal(after)
            }
            // Other loops, labels and anything else: walked for reads, credit
            // nothing (a loop body may run zero times). A `return` inside returns with
            // at least the set before it.
            _ => {
                let set = assigned.clone();
                let returns = self.scan(|visitor| visitor.visit_statement(statement), &set);
                Flow {
                    normal: Some(assigned.clone()),
                    returns: returns.then_some(assigned),
                    breaks: None,
                }
            }
        }
    }

    /// A loop known to run its body at least once, from `entry` (proof 1):
    /// the first iteration is walked, and what it assigns on every way it
    /// ends without leaving the loop otherwise holds after the loop. A later
    /// iteration starts with at least `entry`'s set, so the first one's sets
    /// are the smallest. A function used as a value in the body is walked
    /// where it is used: a later iteration can run code that calls it before
    /// the walk reaches that point.
    fn first_iteration(&mut self, body: &Statement<'a>, entry: Assigned) -> Flow {
        self.immediate += 1;
        let flow = self.statement(body, entry);
        self.immediate -= 1;
        Flow {
            normal: meet(flow.normal, flow.breaks),
            returns: flow.returns,
            breaks: None,
        }
    }

    /// Whether a `for` loop's first test is true: there is none, it is a
    /// truthy literal, or it compares numbers its head declares or module
    /// `const`s hold, with nothing that runs code in the head before it.
    fn first_test_holds(&self, for_statement: &oxc::ast::ast::ForStatement<'_>) -> bool {
        let Some(test) = &for_statement.test else {
            return true;
        };
        if let Some(value) = self.constant(test) {
            return value.truthy();
        }
        let head: &[oxc::ast::ast::VariableDeclarator<'_>] = match &for_statement.init {
            Some(ForStatementInit::VariableDeclaration(head)) => &head.declarations,
            None => &[],
            Some(_) => return false,
        };
        if !head
            .iter()
            .all(|declarator| declarator.init.as_ref().is_some_and(is_inert))
        {
            return false;
        }
        let value = |operand: &Expression<'_>| -> Option<f64> {
            if let Some(value) = number(operand) {
                return Some(value);
            }
            let Expression::Identifier(reference) = operand.without_parentheses() else {
                return None;
            };
            let symbol = self.symbol(reference)?;
            head.iter()
                .find_map(|declarator| match (&declarator.id, &declarator.init) {
                    (BindingPattern::BindingIdentifier(binding), Some(init))
                        if binding.symbol_id.get() == Some(symbol) =>
                    {
                        Some(number(init))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| {
                    self.binding(reference)
                        .and_then(|binding| self.numbers.get(&binding).copied())
                })
        };
        let Expression::BinaryExpression(binary) = test.without_parentheses() else {
            return false;
        };
        let (Some(left), Some(right)) = (value(&binary.left), value(&binary.right)) else {
            return false;
        };
        // `None` for NaN, which no comparison but `!=` holds for.
        let order = left.partial_cmp(&right);
        let equal = order == Some(std::cmp::Ordering::Equal);
        match binary.operator {
            BinaryOperator::LessThan => left < right,
            BinaryOperator::LessEqualThan => left <= right,
            BinaryOperator::GreaterThan => left > right,
            BinaryOperator::GreaterEqualThan => left >= right,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality => !equal,
            BinaryOperator::StrictEquality | BinaryOperator::Equality => equal,
            _ => false,
        }
    }

    /// Walk a variable declaration: register lazily bound units, and credit
    /// candidates declared with an initializer.
    fn declaration(
        &mut self,
        variable: &oxc::ast::ast::VariableDeclaration<'a>,
        mut assigned: Assigned,
    ) -> Assigned {
        for declarator in &variable.declarations {
            if let Some(init) = &declarator.init {
                let bound = match &declarator.id {
                    BindingPattern::BindingIdentifier(binding) => binding
                        .symbol_id
                        .get()
                        .filter(|symbol| self.units.contains_key(&(self.current, *symbol))),
                    _ => None,
                };
                // A function, class or object of functions bound to a top-level
                // name runs when that name is named (proof 4); the rest of an
                // object literal is evaluated here.
                assigned = match (bound, init.without_parentheses()) {
                    (Some(_), Expression::ObjectExpression(object)) => {
                        let set = assigned;
                        for property in &object.properties {
                            match property {
                                ObjectPropertyKind::ObjectProperty(property)
                                    if is_function_like(&property.value) =>
                                {
                                    if let PropertyKey::StaticIdentifier(_) = &property.key {
                                    } else {
                                        self.scan(
                                            |visitor| visitor.visit_property_key(&property.key),
                                            &set,
                                        );
                                    }
                                }
                                _ => {
                                    self.scan(
                                        |visitor| visitor.visit_object_property_kind(property),
                                        &set,
                                    );
                                }
                            }
                        }
                        set
                    }
                    (Some(_), _) if is_function_like(init) => {
                        if let Expression::ClassExpression(class) = init.without_parentheses() {
                            self.class_members(class, &assigned, true);
                        }
                        assigned
                    }
                    _ => self.expression(init, assigned),
                };
                // Destructuring reads properties, which can run code.
                if !matches!(declarator.id, BindingPattern::BindingIdentifier(_)) {
                    self.fire(&assigned);
                }
            }
            if declarator.init.is_some() {
                for binding in declarator.id.get_binding_identifiers() {
                    if let Some(symbol) = binding.symbol_id.get()
                        && self.candidates.contains_key(&(self.current, symbol))
                    {
                        assigned.insert((self.current, symbol));
                    }
                }
            }
        }
        assigned
    }

    /// A class declaration: its static members run here, its others once the
    /// class is used.
    fn class(&mut self, class: &Class<'a>, assigned: Assigned) -> Assigned {
        // Computed keys and decorators run where the class is declared.
        self.fire(&assigned);
        let set = assigned.clone();
        if let Some(heritage) = &class.heritage {
            self.scan(
                |visitor| visitor.visit_expression(&heritage.expression),
                &set,
            );
        }
        self.class_members(class, &assigned, true);
        assigned
    }

    /// Evaluate `expression` from `assigned`: the set after it.
    fn expression(&mut self, expression: &Expression<'a>, assigned: Assigned) -> Assigned {
        match expression {
            Expression::ParenthesizedExpression(inner) => {
                self.expression(&inner.expression, assigned)
            }
            Expression::TSAsExpression(inner) => self.expression(&inner.expression, assigned),
            Expression::TSSatisfiesExpression(inner) => {
                self.expression(&inner.expression, assigned)
            }
            Expression::TSNonNullExpression(inner) => self.expression(&inner.expression, assigned),
            Expression::TSTypeAssertion(inner) => self.expression(&inner.expression, assigned),
            Expression::Identifier(reference) => {
                // A global can be an accessor of the global object.
                if self.symbol(reference).is_none() && reference.name != "undefined" {
                    self.fire(&assigned);
                }
                self.read(reference, &assigned);
                assigned
            }
            Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_) => assigned,
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => assigned,
            // Creating a function runs none of it (proof 4).
            Expression::ArrowFunctionExpression(arrow) => {
                if let Some(unit) = self.unit_at(arrow.node_id()) {
                    self.created(unit, arrow.span.start, &assigned);
                }
                assigned
            }
            Expression::FunctionExpression(function) => {
                if let Some(unit) = self.unit_at(function.node_id()) {
                    self.created(unit, function.span.start, &assigned);
                }
                assigned
            }
            // An array literal, or an object literal of plain properties,
            // evaluates its values in order and runs no other code.
            Expression::ArrayExpression(array) => {
                let mut set = assigned;
                for element in &array.elements {
                    match element.as_expression() {
                        Some(element) => set = self.expression(element, set),
                        None => {
                            self.scan(
                                |visitor| visitor.visit_array_expression_element(element),
                                &set,
                            );
                        }
                    }
                }
                set
            }
            Expression::ObjectExpression(object) => {
                let mut set = assigned;
                for property in &object.properties {
                    match property {
                        ObjectPropertyKind::ObjectProperty(property)
                            if !property.computed && property.kind == PropertyKind::Init =>
                        {
                            set = self.expression(&property.value, set);
                        }
                        _ => {
                            self.scan(|visitor| visitor.visit_object_property_kind(property), &set);
                        }
                    }
                }
                set
            }
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .iter()
                .fold(assigned, |set, item| self.expression(item, set)),
            Expression::AssignmentExpression(assignment) => self.assignment(assignment, assigned),
            Expression::UpdateExpression(update) => {
                let mut set = assigned;
                self.scan(
                    |visitor| visitor.visit_simple_assignment_target(&update.argument),
                    &set,
                );
                if let SimpleAssignmentTarget::AssignmentTargetIdentifier(target) = &update.argument
                {
                    self.credit(target, &mut set);
                }
                set
            }
            Expression::CallExpression(call) => self.call(call, assigned, Awaited::No),
            Expression::ConditionalExpression(conditional) => {
                let (_, when_true, when_false, decided) =
                    self.condition(&conditional.test, assigned);
                let consequent = (decided != Some(false))
                    .then(|| self.expression(&conditional.consequent, when_true));
                let alternate = (decided != Some(true))
                    .then(|| self.expression(&conditional.alternate, when_false));
                meet(consequent, alternate).unwrap_or_default()
            }
            Expression::LogicalExpression(logical) => {
                let (after, when_true, when_false, _) = self.condition(&logical.left, assigned);
                let right_entry = match logical.operator {
                    LogicalOperator::And => when_true,
                    LogicalOperator::Or => when_false,
                    LogicalOperator::Coalesce => after.clone(),
                };
                self.expression(&logical.right, right_entry);
                after
            }
            Expression::AwaitExpression(inner) => {
                let entry = assigned.clone();
                let after = match inner.argument.without_parentheses() {
                    Expression::CallExpression(call) => match self.promise_all(call) {
                        Some(elements) => self.all_settled(call, elements, assigned),
                        None => self.call(call, assigned, Awaited::Yes),
                    },
                    // The module is evaluated once the `await` completes.
                    Expression::ImportExpression(import) => {
                        let module = self.load_import(import, &assigned);
                        let loaded = module.and_then(|module| self.loaded.get(&module));
                        let mut after = assigned;
                        after.extend(loaded.into_iter().flat_map(|loaded| &loaded.assigns));
                        after
                    }
                    _ => self.expression(&inner.argument, assigned),
                };
                // Other code runs while the caller waits (proof 4).
                self.fire(&entry);
                after
            }
            Expression::ImportExpression(import) => {
                self.load_import(import, &assigned);
                assigned
            }
            Expression::StaticMemberExpression(member) => {
                let set = self.with_loaded(member, &assigned);
                self.scan(|visitor| visitor.visit_expression(expression), &set);
                set
            }
            _ => {
                let set = assigned;
                self.scan(|visitor| visitor.visit_expression(expression), &set);
                set
            }
        }
    }

    /// Walk an assignment, crediting what it writes on every path.
    fn assignment(
        &mut self,
        assignment: &AssignmentExpression<'a>,
        assigned: Assigned,
    ) -> Assigned {
        let mut set = assigned;
        let target = &assignment.left;
        match assignment.operator {
            AssignmentOperator::Assign => {
                // The target's own sub-expressions (`o[k] = v`) are evaluated
                // before the value; its names are written, not read.
                self.target_parts(target, &set);
                set = self.expression(&assignment.right, set);
                self.credit_target(target, &mut set);
            }
            AssignmentOperator::LogicalAnd => {
                // `x &&= v` leaves a falsy `x`, `undefined` included, as it is.
                self.scan(|visitor| visitor.visit_assignment_target(target), &set);
                set = self.expression(&assignment.right, set);
            }
            AssignmentOperator::LogicalNullish | AssignmentOperator::LogicalOr => {
                // `x ??= v`, `x ||= v`: `x` is read, then held a value or now
                // holds `v`.
                self.scan(|visitor| visitor.visit_assignment_target(target), &set);
                set = self.expression(&assignment.right, set);
                self.credit_target(target, &mut set);
            }
            _ => {
                self.scan(|visitor| visitor.visit_assignment_target(target), &set);
                set = self.expression(&assignment.right, set);
                // The operator converts its operands, which can run code.
                self.fire(&set);
                self.credit_target(target, &mut set);
            }
        }
        // Writing a member or destructuring runs setters and getters, which
        // can call what the value hands them (proof 4).
        if !matches!(target, AssignmentTarget::AssignmentTargetIdentifier(_)) {
            self.fire(&set);
        }
        set
    }

    /// Walk the parts of an assignment target that are evaluated, not written.
    fn target_parts(&mut self, target: &AssignmentTarget<'a>, set: &Assigned) {
        if matches!(target, AssignmentTarget::AssignmentTargetIdentifier(_)) {
            return;
        }
        self.scan(|visitor| visitor.visit_assignment_target(target), set);
    }

    /// Add every candidate `target` writes to `set`.
    fn credit_target(&self, target: &AssignmentTarget<'_>, set: &mut Assigned) {
        let mut targets = TargetNames::default();
        targets.visit_assignment_target(target);
        for reference in targets.names {
            if let Some(symbol) =
                reference.and_then(|id| self.scoping.get_reference(id).symbol_id())
                && self.candidates.contains_key(&(self.current, symbol))
            {
                set.insert((self.current, symbol));
            }
        }
    }

    /// Add `target` to `set` when it is a candidate.
    fn credit(&self, target: &IdentifierReference<'_>, set: &mut Assigned) {
        if let Some(binding) = self.binding(target)
            && self.candidates.contains_key(&binding)
        {
            set.insert(binding);
        }
    }

    /// A call: a direct call of a function declaration or a `const` function
    /// is followed into its body (proof 2); any other callee is evaluated as a
    /// value. `awaited` says whether the caller waits for the promise an
    /// `async` callee returns.
    fn call(
        &mut self,
        call: &CallExpression<'a>,
        assigned: Assigned,
        awaited: Awaited,
    ) -> Assigned {
        match self.follow(call, assigned) {
            Ok(followed) if awaited == Awaited::Yes => followed.completed,
            Ok(followed) => followed.started,
            Err(set) => self.unfollowed_call(call, set),
        }
    }

    /// A call whose callee is not followed: the callee and the arguments are
    /// evaluated as values, the call runs code the walk does not follow (but
    /// for a store into a collection, proof 4), and credits nothing.
    fn unfollowed_call(&mut self, call: &CallExpression<'a>, assigned: Assigned) -> Assigned {
        let store = self.store(call);
        let mut set = match store {
            Some(collection) => {
                self.read(collection, &assigned);
                assigned
            }
            None => self.expression(&call.callee, assigned),
        };
        for argument in &call.arguments {
            match argument.as_expression() {
                Some(argument) => set = self.expression(argument, set),
                None => {
                    self.scan(|visitor| visitor.visit_argument(argument), &set);
                }
            }
        }
        if store.is_none() {
            self.fire(&set);
        }
        set
    }

    /// The collection `call` stores its arguments into, when it calls a
    /// storing method of one (`handlers.push(f)`) without spreading them.
    fn store<'c>(&self, call: &'c CallExpression<'a>) -> Option<&'c IdentifierReference<'a>> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return None;
        };
        let Expression::Identifier(collection) = &member.object else {
            return None;
        };
        let stores = self
            .binding(collection)
            .and_then(|binding| self.collections.get(&binding))
            .is_some_and(|kind| kind.stores(member.property.name.as_str()));
        let spread = call
            .arguments
            .iter()
            .any(|argument| argument.as_expression().is_none());
        (stores && !spread).then_some(collection)
    }

    /// `Promise.all([…])` of the global `Promise`: the elements it waits for.
    fn promise_all<'e>(&self, call: &'e CallExpression<'a>) -> Option<&'e ArrayExpression<'a>> {
        let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
            return None;
        };
        let Expression::Identifier(object) = member.object.without_parentheses() else {
            return None;
        };
        if call.optional
            || member.optional
            || !self.is_global(object, "Promise")
            || member.property.name != "all"
            || call.arguments.len() != 1
        {
            return None;
        }
        match call
            .arguments
            .first()?
            .as_expression()?
            .without_parentheses()
        {
            Expression::ArrayExpression(elements) => Some(elements),
            _ => None,
        }
    }

    /// `await Promise.all([f(), g()])`: the calls start in order, and the
    /// caller goes on only once every promise is fulfilled, so every followed
    /// call's whole body has run (a rejection throws at the `await`).
    fn all_settled(
        &mut self,
        call: &CallExpression<'a>,
        elements: &ArrayExpression<'a>,
        assigned: Assigned,
    ) -> Assigned {
        let mut started = self.expression(&call.callee, assigned);
        let mut completed = Vec::new();
        for element in &elements.elements {
            match element.as_expression().map(Expression::without_parentheses) {
                Some(Expression::CallExpression(inner)) => match self.follow(inner, started) {
                    Ok(followed) => {
                        started = followed.started;
                        completed.push(followed.completed);
                    }
                    Err(set) => started = self.unfollowed_call(inner, set),
                },
                Some(other) => started = self.expression(other, started),
                None => {
                    self.scan(
                        |visitor| visitor.visit_array_expression_element(element),
                        &started,
                    );
                }
            }
        }
        completed
            .into_iter()
            .fold(started, |set, done| set.union(&done).copied().collect())
    }

    /// Follow a direct call into its callee (proof 2), or give `assigned`
    /// back when the callee is not followed.
    fn follow(
        &mut self,
        call: &CallExpression<'a>,
        assigned: Assigned,
    ) -> Result<FollowedCall, Assigned> {
        // A direct call of a function declaration, of this module or, through
        // an import or a namespace import, of another (proof 2).
        let target = match call.callee.without_parentheses() {
            _ if call.optional => None,
            Expression::Identifier(reference) => self.target(reference),
            Expression::StaticMemberExpression(member) => self.member_target(member),
            _ => None,
        };
        let callee = match target {
            Some(Target::Binding(binding)) => {
                self.callees.get(&binding).map(|callee| (binding, *callee))
            }
            _ => None,
        };
        let Some((followed, callee)) = callee.filter(|(binding, _)| {
            !self.calling.contains(binding) && self.calling.len() < CALL_DEPTH
        }) else {
            return Err(assigned);
        };
        let mut set = match call.callee.without_parentheses() {
            Expression::StaticMemberExpression(member) => self.with_loaded(member, &assigned),
            _ => assigned,
        };
        let mut constants = HashMap::new();
        let mut spread = false;
        for argument in &call.arguments {
            if let Some(argument) = argument.as_expression() {
                set = self.expression(argument, set);
            } else {
                spread = true;
                self.scan(|visitor| visitor.visit_argument(argument), &set);
            }
        }
        if !spread {
            for (index, parameter) in callee.params().items.iter().enumerate() {
                let BindingPattern::BindingIdentifier(binding) = &parameter.pattern else {
                    continue;
                };
                if parameter.initializer.is_some() {
                    continue;
                }
                let Some(parameter_symbol) = binding.symbol_id.get() else {
                    continue;
                };
                // The literal stands for the parameter only while nothing can
                // have written it: no write of any form anywhere in the callee,
                // nested closures included.
                if self.scopings.get(followed.0).is_none_or(|scoping| {
                    scoping
                        .get_resolved_references(parameter_symbol)
                        .any(oxc::semantic::Reference::is_write)
                }) {
                    continue;
                }
                let value =
                    call.arguments
                        .get(index)
                        .map_or(Some(Constant::Undefined), |argument| {
                            argument
                                .as_expression()
                                .and_then(|argument| self.constant(argument))
                        });
                if let Some(value) = value {
                    constants.insert(parameter_symbol, value);
                }
            }
        }
        self.followed.insert(followed);
        self.calling.push(followed);
        self.constants.push(constants);
        let entry = set.clone();
        let (flow, prefix) = self.in_module(followed.0, |walker| {
            walker.parameters(callee.params(), &entry);
            let flow = match callee {
                Callee::Function(function) => match &function.body {
                    Some(body) => walker.body(body, entry),
                    None => Flow::normal(entry),
                },
                Callee::Arrow(arrow) => walker.arrow_flow(arrow, entry),
            };
            let prefix = if callee.is_async() {
                walker.synchronous_prefix(callee)
            } else {
                Vec::new()
            };
            (flow, prefix)
        });
        self.constants.pop();
        self.calling.pop();
        // What the body assigns on every path that returns.
        let completed = meet(flow.normal, flow.returns).unwrap_or_else(|| set.clone());
        let started = if callee.is_async() {
            // An `async` body runs up to its first `await` before the call
            // returns, and a throw there rejects the promise instead of
            // reaching the caller: only what that start surely assigns holds.
            let mut started = set;
            started.extend(prefix);
            started
        } else {
            completed.clone()
        };
        Ok(FollowedCall { completed, started })
    }

    /// The candidates the leading statements of an `async` callee's body
    /// surely assign before anything can throw or wait: plain assignments of
    /// literals to a `var`, or to a `let` whose declaration has run (writing
    /// one before it throws), after parameters that cannot throw.
    fn synchronous_prefix(&self, callee: Callee<'a>) -> Vec<Binding> {
        // The parameters are bound first, and a throw there rejects the
        // promise before the body starts: only plain names, with no default
        // or a literal one, cannot throw.
        let parameters = callee.params();
        let plain = parameters.items.iter().all(|parameter| {
            matches!(parameter.pattern, BindingPattern::BindingIdentifier(_))
                && parameter
                    .initializer
                    .as_ref()
                    .is_none_or(|init| is_inert(init))
        }) && parameters
            .rest
            .as_ref()
            .is_none_or(|rest| matches!(rest.rest.argument, BindingPattern::BindingIdentifier(_)));
        if !plain {
            return Vec::new();
        }
        let statements: &[Statement<'a>] = match callee {
            Callee::Function(function) => match &function.body {
                Some(body) => &body.statements,
                None => return Vec::new(),
            },
            Callee::Arrow(arrow) => match &arrow.body {
                ArrowFunctionBody::FunctionBody(body) => &body.statements,
                concise => {
                    return concise.as_expression().map_or_else(Vec::new, |expression| {
                        self.surely_assigned(expression).into_iter().collect()
                    });
                }
            },
        };
        let mut assigned = Vec::new();
        for statement in statements {
            let Statement::ExpressionStatement(expression) = statement else {
                break;
            };
            let Some(binding) = self.surely_assigned(&expression.expression) else {
                break;
            };
            assigned.push(binding);
        }
        assigned
    }

    /// The candidate `expression` assigns without anything that can throw
    /// first: `x = <literal>`, where writing `x` cannot throw (a `var`, or a
    /// `let` whose declaration has run).
    fn surely_assigned(&self, expression: &Expression<'_>) -> Option<Binding> {
        {
            let Expression::AssignmentExpression(assignment) = expression.without_parentheses()
            else {
                return None;
            };
            let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
                return None;
            };
            if assignment.operator != AssignmentOperator::Assign || !is_inert(&assignment.right) {
                return None;
            }
            let binding = self.candidate(target)?;
            let is_var = self.scopings.get(binding.0).is_some_and(|scoping| {
                scoping
                    .symbol_flags(binding.1)
                    .is_function_scoped_declaration()
            });
            (is_var || self.declared.contains(&binding)).then_some(binding)
        }
    }

    /// The literal `expression` is, when it is one.
    fn constant(&self, expression: &Expression<'_>) -> Option<Constant> {
        match expression.without_parentheses() {
            Expression::BooleanLiteral(literal) => Some(Constant::Bool(literal.value)),
            Expression::NumericLiteral(literal) => Some(Constant::Number(literal.value)),
            Expression::StringLiteral(literal) => literal
                .value
                .as_str()
                .map(|value| Constant::String(value.to_owned())),
            Expression::NullLiteral(_) => Some(Constant::Null),
            Expression::Identifier(reference)
                if reference.name == "undefined" && self.symbol(reference).is_none() =>
            {
                Some(Constant::Undefined)
            }
            Expression::Identifier(reference) => {
                let symbol = self.symbol(reference)?;
                self.constants.last()?.get(&symbol).cloned()
            }
            _ => None,
        }
    }

    /// Evaluate a test: the set after it, the sets in its true and false
    /// branches (with what it proves about a candidate), and its value when a
    /// parameter constant decides it.
    fn condition(
        &mut self,
        test: &Expression<'a>,
        assigned: Assigned,
    ) -> (Assigned, Assigned, Assigned, Option<bool>) {
        let decided = self.decide(test);
        let after = self.expression(test, assigned);
        let (when_true, when_false) = self.narrowing(test);
        let with = |extra: Vec<Binding>| {
            let mut set = after.clone();
            set.extend(extra);
            set
        };
        (after.clone(), with(when_true), with(when_false), decided)
    }

    /// The value of `test` when the constants of the call being followed fix it.
    fn decide(&self, test: &Expression<'_>) -> Option<bool> {
        match test.without_parentheses() {
            Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::LogicalNot => {
                self.decide(&unary.argument).map(|value| !value)
            }
            Expression::BinaryExpression(binary) => {
                let left = self.constant(&binary.left)?;
                let right = self.constant(&binary.right)?;
                match binary.operator {
                    BinaryOperator::StrictEquality => Some(left == right),
                    BinaryOperator::StrictInequality => Some(left != right),
                    _ => None,
                }
            }
            Expression::Identifier(_) => self.constant(test).map(|value| value.truthy()),
            _ => None,
        }
    }

    /// The candidates a test proves assigned when it is true, and when false.
    fn narrowing(&self, test: &Expression<'_>) -> (Vec<Binding>, Vec<Binding>) {
        match test.without_parentheses() {
            Expression::Identifier(reference) => {
                (self.candidate(reference).into_iter().collect(), Vec::new())
            }
            Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::LogicalNot => {
                let (when_true, when_false) = self.narrowing(&unary.argument);
                (when_false, when_true)
            }
            Expression::LogicalExpression(logical) => {
                let (left_true, left_false) = self.narrowing(&logical.left);
                let (right_true, right_false) = self.narrowing(&logical.right);
                match logical.operator {
                    LogicalOperator::And => ([left_true, right_true].concat(), Vec::new()),
                    LogicalOperator::Or => (Vec::new(), [left_false, right_false].concat()),
                    LogicalOperator::Coalesce => (Vec::new(), Vec::new()),
                }
            }
            Expression::BinaryExpression(binary) => self.absence_test(binary),
            _ => (Vec::new(), Vec::new()),
        }
    }

    /// `x === undefined`, `x == null`, `typeof x === "undefined"` and their
    /// negations: the candidate proved assigned on the arm that excludes
    /// `undefined`.
    fn absence_test(&self, binary: &BinaryExpression<'_>) -> (Vec<Binding>, Vec<Binding>) {
        let none = (Vec::new(), Vec::new());
        let (equal, loose) = match binary.operator {
            BinaryOperator::StrictEquality => (true, false),
            BinaryOperator::StrictInequality => (false, false),
            BinaryOperator::Equality => (true, true),
            BinaryOperator::Inequality => (false, true),
            _ => return none,
        };
        let tested = |side: &Expression<'_>, other: &Expression<'_>| -> Option<Binding> {
            let absent = match other.without_parentheses() {
                Expression::Identifier(reference) => {
                    reference.name == "undefined" && self.symbol(reference).is_none()
                }
                Expression::NullLiteral(_) => loose,
                Expression::UnaryExpression(unary) => unary.operator == UnaryOperator::Void,
                Expression::StringLiteral(literal) => {
                    if literal.value.as_str() != Some("undefined") {
                        return None;
                    }
                    let Expression::UnaryExpression(typeof_) = side.without_parentheses() else {
                        return None;
                    };
                    if typeof_.operator != UnaryOperator::Typeof {
                        return None;
                    }
                    let Expression::Identifier(reference) = typeof_.argument.without_parentheses()
                    else {
                        return None;
                    };
                    return self.candidate(reference);
                }
                _ => false,
            };
            if !absent {
                return None;
            }
            match side.without_parentheses() {
                Expression::Identifier(reference) => self.candidate(reference),
                _ => None,
            }
        };
        let Some(binding) =
            tested(&binary.left, &binary.right).or_else(|| tested(&binary.right, &binary.left))
        else {
            return none;
        };
        if equal {
            (Vec::new(), vec![binding])
        } else {
            (vec![binding], Vec::new())
        }
    }

    /// The candidate `reference` resolves to, if it is one.
    fn candidate(&self, reference: &IdentifierReference<'_>) -> Option<Binding> {
        self.binding(reference)
            .filter(|binding| self.candidates.contains_key(binding))
    }

    /// Walk a construct this module does not follow: every read with `set`,
    /// every function-like created or named in it as escaping with `set`, no
    /// assignment credited. Whether it contains a `return`.
    fn scan(&mut self, visit: impl FnOnce(&mut Scan<'_, 'a, 's>), set: &Assigned) -> bool {
        // The construct may run code the walk does not follow (proof 4).
        self.fire(set);
        self.immediate += 1;
        let mut scan = Scan {
            walker: self,
            assigned: set.clone(),
            returns: false,
        };
        visit(&mut scan);
        let returns = scan.returns;
        self.immediate -= 1;
        returns
    }
}

/// The bodies `init`, bound to a top-level name, stands for.
fn bound_units<'a>(init: &'a Expression<'a>) -> Vec<Unit<'a>> {
    match init.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) => vec![Unit::Arrow(arrow)],
        Expression::FunctionExpression(function) => vec![Unit::Function(function)],
        Expression::ClassExpression(class) => vec![Unit::ClassInstance(class)],
        Expression::ObjectExpression(object) => object
            .properties
            .iter()
            .filter_map(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    match property.value.without_parentheses() {
                        Expression::ArrowFunctionExpression(arrow) => Some(Unit::Arrow(arrow)),
                        Expression::FunctionExpression(function) => Some(Unit::Function(function)),
                        _ => None,
                    }
                }
                ObjectPropertyKind::SpreadProperty(_) => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether evaluating `expression` cannot throw and runs no code: a literal,
/// or an array or object literal of them.
fn is_inert(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::UnaryNegation
                && matches!(unary.argument, Expression::NumericLiteral(_))
        }
        Expression::ArrayExpression(array) => array
            .elements
            .iter()
            .all(|element| element.as_expression().is_some_and(is_inert)),
        Expression::ObjectExpression(object) => object.properties.iter().all(|property| {
            matches!(property, ObjectPropertyKind::ObjectProperty(property)
                if !property.computed && !property.method && property.kind == PropertyKind::Init
                    && is_inert(&property.value))
        }),
        _ => false,
    }
}

/// The number `expression` is when it is a number literal (`3`, `-1`).
fn number(expression: &Expression<'_>) -> Option<f64> {
    match expression.without_parentheses() {
        Expression::NumericLiteral(literal) => Some(literal.value),
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::UnaryNegation => {
            match &unary.argument {
                Expression::NumericLiteral(literal) => Some(-literal.value),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether the member expression at `member`, a child of `parent`, is only
/// read there: an operand, an argument or callee, a value stored or returned,
/// a test. Not a target of an assignment, an update or `delete`, nor the
/// object of another member.
fn is_read_position(parent: oxc::ast::AstKind<'_>, member: oxc::span::Span) -> bool {
    use oxc::ast::AstKind as Kind;
    match parent {
        Kind::CallExpression(_)
        | Kind::NewExpression(_)
        | Kind::BinaryExpression(_)
        | Kind::LogicalExpression(_)
        | Kind::ConditionalExpression(_)
        | Kind::ReturnStatement(_)
        | Kind::VariableDeclarator(_)
        | Kind::TemplateLiteral(_)
        | Kind::IfStatement(_)
        | Kind::WhileStatement(_)
        | Kind::DoWhileStatement(_)
        | Kind::ExpressionStatement(_)
        | Kind::ArrayExpression(_)
        | Kind::ObjectProperty(_)
        | Kind::SpreadElement(_)
        | Kind::AwaitExpression(_)
        | Kind::SequenceExpression(_)
        | Kind::SwitchStatement(_)
        | Kind::SwitchCase(_)
        | Kind::ChainExpression(_) => true,
        Kind::UnaryExpression(unary) => unary.operator != UnaryOperator::Delete,
        Kind::AssignmentExpression(assignment) => assignment.left.span() != member,
        _ => false,
    }
}

/// Whether `expression` is an array literal with an element and no spread:
/// iterating it yields at least once.
fn is_nonempty_array(expression: &Expression<'_>) -> bool {
    matches!(expression.without_parentheses(), Expression::ArrayExpression(array)
        if !array.elements.is_empty()
            && array
                .elements
                .iter()
                .all(|element| !matches!(element, oxc::ast::ast::ArrayExpressionElement::SpreadElement(_))))
}

/// Whether a loop body leaves an iteration only by completing it, an
/// unlabeled `break` of this loop, `return` or `throw`: no `continue` and no
/// label in it (outside nested functions), whose flow the walk does not model.
fn plain_exits(body: &Statement<'_>) -> bool {
    let mut exits = LoopExits { plain: true };
    exits.visit_statement(body);
    exits.plain
}

/// The visitor behind `plain_exits`.
struct LoopExits {
    /// Whether no `continue` or label was seen.
    plain: bool,
}

impl<'a> Visit<'a> for LoopExits {
    fn visit_continue_statement(&mut self, _: &oxc::ast::ast::ContinueStatement<'a>) {
        self.plain = false;
    }

    fn visit_break_statement(&mut self, statement: &oxc::ast::ast::BreakStatement<'a>) {
        self.plain &= statement.label.is_none();
    }

    fn visit_labeled_statement(&mut self, _: &oxc::ast::ast::LabeledStatement<'a>) {
        self.plain = false;
    }

    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}
}

/// Whether `expression` creates a function or a class.
fn is_function_like(expression: &Expression<'_>) -> bool {
    matches!(
        expression.without_parentheses(),
        Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ClassExpression(_)
    )
}

/// The names an assignment target writes.
#[derive(Default)]
struct TargetNames {
    /// The written references, in order.
    names: Vec<Option<oxc::semantic::ReferenceId>>,
}

impl<'a> Visit<'a> for TargetNames {
    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) = target {
            self.names.push(identifier.reference_id.get());
        }
        // A member target writes a property, not a name.
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &oxc::ast::ast::AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.names.push(property.binding.reference_id.get());
    }

    fn visit_expression(&mut self, _: &Expression<'a>) {}
}

/// The visitor behind `Walker::scan`.
struct Scan<'w, 'a, 's> {
    /// The walk this scan records into.
    walker: &'w mut Walker<'a, 's>,
    /// The set every read in the scanned construct is checked against.
    assigned: Assigned,
    /// Whether a `return` was seen.
    returns: bool,
}

impl<'a> Visit<'a> for Scan<'_, 'a, '_> {
    fn visit_identifier_reference(&mut self, reference: &IdentifierReference<'a>) {
        self.walker.read(reference, &self.assigned);
    }

    /// A member of a namespace import is a read of what it names.
    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        match self.walker.member_target(member) {
            Some(Target::Binding(binding)) => {
                let start = member.span.start;
                let assigned = self.walker.with_loaded(member, &self.assigned);
                self.walker.read_binding(binding, start, &assigned);
                self.walker
                    .name(binding, member.property.name.as_str(), start, &assigned);
            }
            Some(Target::Namespace(_)) => {}
            None => walk::walk_static_member_expression(self, member),
        }
    }

    fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
        let assigned = self.assigned.clone();
        self.walker.load_import(import, &assigned);
    }

    fn visit_return_statement(&mut self, statement: &oxc::ast::ast::ReturnStatement<'a>) {
        self.returns = true;
        walk::walk_return_statement(self, statement);
    }

    fn visit_function(&mut self, function: &Function<'a>, _: ScopeFlags) {
        self.walker.function_body(function, &self.assigned);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.walker.arrow_body(arrow, &self.assigned);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        let assigned = self.assigned.clone();
        self.walker.class_members(class, &assigned, true);
        self.walker.class_members(class, &assigned, false);
    }
}

/// The visitor behind `AssignmentProofs::defined_on_undefined`.
struct DefinedOnUndefined<'s> {
    /// The module's scopes, to tell the global `String` and `console` apart
    /// from a binding of the same name.
    scoping: &'s Scoping,
    /// The spans (start, end) of the reads found.
    reads: HashSet<(u32, u32)>,
    /// The starts of the references that only write.
    only_written: HashSet<u32>,
}

impl DefinedOnUndefined<'_> {
    /// Record `expression` when it is a plain read: of a name, or of a
    /// member (`ns.value`, a namespace import's binding).
    fn mark(&mut self, expression: &Expression<'_>) {
        match expression.without_parentheses() {
            Expression::Identifier(reference) => {
                self.reads
                    .insert((reference.span.start, reference.span.end));
            }
            Expression::StaticMemberExpression(member) => {
                self.reads.insert((member.span.start, member.span.end));
            }
            _ => {}
        }
    }

    /// Whether `reference` names a global of no binding in the module.
    fn is_global(&self, reference: &IdentifierReference<'_>, name: &str) -> bool {
        reference.name == name
            && reference
                .reference_id
                .get()
                .is_none_or(|id| self.scoping.get_reference(id).symbol_id().is_none())
    }
}

impl<'a> Visit<'a> for DefinedOnUndefined<'_> {
    /// A declaration writes its binding: the lowering may write a `var`'s
    /// initializer as an assignment to it (`separate_early_vars`).
    fn visit_binding_identifier(&mut self, binding: &oxc::ast::ast::BindingIdentifier<'a>) {
        self.only_written.insert(binding.span.start);
    }

    fn visit_identifier_reference(&mut self, reference: &IdentifierReference<'a>) {
        if reference
            .reference_id
            .get()
            .is_some_and(|id| !self.scoping.get_reference(id).is_read())
        {
            self.only_written.insert(reference.span.start);
        }
    }

    fn visit_unary_expression(&mut self, unary: &oxc::ast::ast::UnaryExpression<'a>) {
        if matches!(
            unary.operator,
            UnaryOperator::Typeof | UnaryOperator::LogicalNot
        ) {
            self.mark(&unary.argument);
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        if matches!(
            binary.operator,
            BinaryOperator::StrictEquality
                | BinaryOperator::StrictInequality
                | BinaryOperator::Equality
                | BinaryOperator::Inequality
        ) {
            self.mark(&binary.left);
            self.mark(&binary.right);
        }
        walk::walk_binary_expression(self, binary);
    }

    fn visit_logical_expression(&mut self, logical: &oxc::ast::ast::LogicalExpression<'a>) {
        if matches!(
            logical.operator,
            LogicalOperator::Coalesce | LogicalOperator::Or
        ) {
            self.mark(&logical.left);
        }
        walk::walk_logical_expression(self, logical);
    }

    fn visit_template_literal(&mut self, template: &oxc::ast::ast::TemplateLiteral<'a>) {
        for expression in &template.expressions {
            self.mark(expression);
        }
        walk::walk_template_literal(self, template);
    }

    /// A tagged template hands its values to the tag: not converted.
    fn visit_tagged_template_expression(
        &mut self,
        tagged: &oxc::ast::ast::TaggedTemplateExpression<'a>,
    ) {
        self.visit_expression(&tagged.tag);
        for expression in &tagged.quasi.expressions {
            self.visit_expression(expression);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let printed_or_converted = match call.callee.without_parentheses() {
            Expression::Identifier(callee) => self.is_global(callee, "String"),
            Expression::StaticMemberExpression(member) => matches!(
                &member.object,
                Expression::Identifier(object) if self.is_global(object, "console")
            ),
            _ => false,
        };
        if printed_or_converted && !call.optional {
            for argument in &call.arguments {
                if let Some(argument) = argument.as_expression() {
                    self.mark(argument);
                }
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_if_statement(&mut self, statement: &oxc::ast::ast::IfStatement<'a>) {
        self.mark(&statement.test);
        walk::walk_if_statement(self, statement);
    }

    fn visit_while_statement(&mut self, statement: &oxc::ast::ast::WhileStatement<'a>) {
        self.mark(&statement.test);
        walk::walk_while_statement(self, statement);
    }

    fn visit_do_while_statement(&mut self, statement: &oxc::ast::ast::DoWhileStatement<'a>) {
        self.mark(&statement.test);
        walk::walk_do_while_statement(self, statement);
    }

    fn visit_for_statement(&mut self, statement: &oxc::ast::ast::ForStatement<'a>) {
        if let Some(test) = &statement.test {
            self.mark(test);
        }
        walk::walk_for_statement(self, statement);
    }

    fn visit_conditional_expression(
        &mut self,
        conditional: &oxc::ast::ast::ConditionalExpression<'a>,
    ) {
        self.mark(&conditional.test);
        walk::walk_conditional_expression(self, conditional);
    }
}

#[cfg(test)]
mod tests {
    use oxc::allocator::Allocator;
    use oxc::parser::Parser;
    use oxc::span::SourceType;

    use super::module_proofs;

    /// The 1-based lines of the reads in `source`, a program of one module,
    /// that are not proven, sorted.
    fn unproven(source: &str) -> Vec<usize> {
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let proofs = module_proofs(&parsed.program, source);
        let mut lines: Vec<usize> = proofs
            .unproven
            .keys()
            .map(|&start| {
                let before = source.get(..start as usize).unwrap_or_default();
                before.matches('\n').count() + 1
            })
            .collect();
        lines.sort_unstable();
        lines
    }

    fn all_proven(source: &str) {
        assert_eq!(unproven(source), Vec::<usize>::new(), "{source}");
    }

    #[test]
    fn proof_1_definite_assignment_at_top_level() {
        // Both arms of an `if`/`else`, a `try` and its `catch`, a `finally`,
        // every arm of a `switch` with a `default`.
        assert_eq!(
            unproven(
                "let x: number;\nconst c = Date.now() > 0;\n\
                 if (c) { x = 1; } else { x = 2; }\nfunction f(): number {\nreturn x;\n}\nf();\n"
            ),
            Vec::<usize>::new()
        );
        all_proven(
            "let x: number;\ntry { x = 1; } catch { x = 2; }\nfunction f(): number { return x; }\nf();\n",
        );
        all_proven(
            "let x: number;\ntry { f0(); } finally { x = 1; }\nfunction f0(): void {}\n\
             function f(): number { return x; }\nf();\n",
        );
        all_proven(
            "let x: number;\nconst n = Date.now();\n\
             switch (n) { case 1: x = 1; break; default: x = 2; }\n\
             function f(): number { return x; }\nf();\n",
        );
        // One arm only, a `switch` without `default`, a loop body, `&&=` and
        // the right side of `&&` do not assign on every path.
        // One arm only, a `switch` without `default`, a loop body, `&&=` and
        // the right side of `&&` do not assign on every path: the read on the
        // line given is not proven (`x &&= 1` also reads `x` itself, line 2).
        let refused = [
            (
                "let x: number;\nconst c = Date.now() > 0;\nif (c) { x = 1; }\n\
                 function f(): number {\nreturn x;\n}\nf();\n",
                vec![5],
            ),
            (
                "let x: number;\nconst n = Date.now();\nswitch (n) { case 1: x = 1; break; }\n\
                 function f(): number {\nreturn x;\n}\nf();\n",
                vec![5],
            ),
            (
                "let x: number;\nfor (const s of []) { x = s; }\n\
                 function f(): number {\nreturn x;\n}\nf();\n",
                vec![4],
            ),
            (
                "let x: number;\nconst xs: number[] = [1];\nxs.length = 0;\nfor (const s of xs) { x = s; }\n\
                 function f(): number {\nreturn x;\n}\nf();\n",
                vec![6],
            ),
            (
                "let x: number;\nfor (let i = 0; i < 0; i++) { x = i; }\n\
                 function f(): number {\nreturn x;\n}\nf();\n",
                vec![4],
            ),
            (
                "let x: number;\nfor (let i = 0; i < Date.now(); i++) { x = i; }\n\
                 function f(): number {\nreturn x;\n}\nf();\n",
                vec![4],
            ),
            (
                "let x: number;\nwhile (Date.now() < 0) { x = 1; }\n\
                 function f(): number {\nreturn x;\n}\nf();\n",
                vec![4],
            ),
            (
                "let x: number;\nfor (const s of [1]) { if (s > 0) break; x = s; }\n\
                 function f(): number {\nreturn x;\n}\nf();\n",
                vec![4],
            ),
            (
                "let x: number;\nfor (const s of [1]) { if (s > 0) continue; x = s; }\n\
                 function f(): number {\nreturn x;\n}\nf();\n",
                vec![4],
            ),
            (
                "let x: number;\ntry { for (const s of [1]) { if (s > 0) throw new Error(); x = s; } } catch {}\n\
                 function f(): number {\nreturn x;\n}\nf();\n",
                vec![4],
            ),
            (
                "let x: number;\nx &&= 1;\nfunction f(): number {\nreturn x;\n}\nf();\n",
                vec![2, 4],
            ),
            (
                "let x: number;\nconst c = Date.now() > 0;\nc && (x = 1);\n\
                 function f(): number {\nreturn x;\n}\nf();\n",
                vec![5],
            ),
        ];
        for (source, lines) in refused {
            assert_eq!(unproven(source), lines, "{source}");
        }
    }

    #[test]
    fn proof_1_a_loop_known_to_run_assigns_on_its_first_iteration() {
        for head in [
            "for (const s of [1]) { x = s; }",
            "for (const s of [1, 2]) { x = s; if (s > 1) { break; } }",
            "for (let i = 0; i < 3; i++) { x = i; }",
            "const n = 4;\nfor (let i = 0; i < n; i++) { x = i; }",
            "for (let i = 3; i >= 0; i--) { x = i; }",
            "for (;;) { x = 1; break; }",
            "while (true) { x = 1; if (x > 0) break; }",
            "do { x = 1; } while (Date.now() < 0);",
        ] {
            all_proven(&format!(
                "let x: number;\n{head}\nfunction f(): number {{ return x; }}\nf();\n"
            ));
        }
    }

    #[test]
    fn proof_2_initializer_functions_are_followed() {
        all_proven(
            "let x: number;\nfunction init(): void { x = 5; }\n\
             function get(): number { return x; }\ninit();\nget();\n",
        );
        // Transitively, through a direct call inside the initializer.
        all_proven(
            "let x: number;\nfunction set(): void { x = 5; }\nfunction init(): void { set(); }\n\
             function get(): number { return x; }\ninit();\nget();\n",
        );
        // An initializer that assigns on one path only proves nothing, and
        // neither does what an async one assigns after an `await` while its
        // promise is not awaited; what it assigns before is assigned when the
        // call returns.
        assert_eq!(
            unproven(
                "let x: number;\nfunction init(c: boolean): void { if (c) { x = 5; } }\n\
                 function get(): number {\nreturn x;\n}\ninit(Date.now() > 0);\nget();\n"
            ),
            vec![4]
        );
        assert_eq!(
            unproven(
                "let x: number;\nasync function init(): Promise<void> { await 0; x = 5; }\n\
                 function get(): number {\nreturn x;\n}\ninit();\nget();\n"
            ),
            vec![4]
        );
        all_proven(
            "let x: number;\nasync function init(): Promise<void> { x = 5; await 0; }\n\
             function get(): number { return x; }\ninit();\nget();\n",
        );
        all_proven(
            "let x: number;\nasync function init(): Promise<void> { await 0; x = 5; }\n\
             function get(): number { return x; }\nawait init();\nget();\n",
        );
        // A `const` arrow is followed; a `let` one, which may be reassigned,
        // is not.
        all_proven(
            "let x: number;\nconst init = (): void => { x = 5; };\n\
             function get(): number { return x; }\ninit();\nget();\n",
        );
        assert_eq!(
            unproven(
                "let x: number;\nlet init = (): void => { x = 5; };\n\
                 function get(): number {\nreturn x;\n}\ninit();\nget();\n"
            ),
            vec![4]
        );
    }

    #[test]
    fn proof_3_flow_inside_the_reading_function() {
        // `x ??= 1` reads `x` unassigned (line 2), which `??=` handles as
        // JavaScript does; the read after it is proven.
        assert_eq!(
            unproven("let x: number;\nfunction get(): number {\nx ??= 1;\nreturn x;\n}\nget();\n"),
            vec![3]
        );
        // The guard's own test reads `x` before it is assigned (line 3), at
        // no slot without `undefined`; the read it guards (line 4) is proven.
        assert_eq!(
            unproven(
                "let x: number;\nfunction get(): number {\n\
                 if (x === undefined) { throw new Error(); }\nreturn x;\n}\nget();\n"
            ),
            vec![3]
        );
        assert_eq!(
            unproven(
                "let x: number;\nfunction get(): number {\n\
                 if (typeof x === \"undefined\") { return 0; }\nreturn x;\n}\nget();\n"
            ),
            vec![3]
        );
        // A literal argument selects the arm: `f(true)` leaves before the read.
        all_proven(
            "function f(early: boolean): number { if (early) { return 0; } return x; }\n\
             f(true);\nvar x = 5;\nf(false);\n",
        );
        assert_eq!(
            unproven(
                "function f(early: boolean): number { if (early) { return 0; }\nreturn x; }\n\
                 f(false);\nvar x = 5;\n"
            ),
            vec![2]
        );
    }

    #[test]
    fn a_parameter_the_callee_writes_is_not_a_constant() {
        // `setZ(true)` would take only the arm `true` selects, but `flag` is
        // rewritten first, so both arms are walked and `z` is not proven.
        assert_eq!(
            unproven(
                "let z: number;\n\
                 function setZ(flag: boolean): void { flag = !flag; if (flag) { z = 1; } }\n\
                 setZ(true);\nfunction getZ(): number {\nreturn z;\n}\ngetZ();\n"
            ),
            vec![5]
        );
        // Unwritten, the same literal decides the test.
        all_proven(
            "let z: number;\n\
             function setZ(flag: boolean): void { if (flag) { z = 1; } }\n\
             setZ(true);\nfunction getZ(): number {\nreturn z;\n}\ngetZ();\n",
        );
    }

    #[test]
    fn proof_4_a_function_used_as_a_value_runs_where_code_not_followed_runs() {
        // Stored before the assignment and called after it: storing runs
        // nothing, the call that may run it comes after the assignment.
        all_proven(
            "function onTick(): number {\nreturn w;\n}\n\
             const handlers: Array<() => number> = [onTick];\nvar w = 9;\nhandlers[0]!();\n",
        );
        // Handed to a setter, which runs once the value is evaluated.
        assert_eq!(
            unproven(
                "let y: number;\nfunction reader(): void {\nconsole.log(y);\n}\n\
                 const o = { set cb(f: () => void) { f(); } };\no.cb = reader;\ny = 3;\n"
            ),
            vec![3]
        );
        // Called before the assignment.
        assert_eq!(
            unproven(
                "function onTick(): number {\nreturn w;\n}\n\
                 const handlers: Array<() => number> = [onTick];\nhandlers[0]!();\nvar w = 9;\n"
            ),
            vec![2]
        );
        // Registered through a function that only stores it, in a collection
        // or a variable, and fired after the assignment.
        let registered = |register: &str, fire: &str| {
            format!(
                "let y: number;\nfunction reader(): void {{\nconsole.log(y);\n}}\n\
                 {register}\non(reader);\non(() => {{\nconsole.log(y);\n}});\n\
                 y = 3;\n{fire}\n"
            )
        };
        for (register, fire) in [
            (
                "const hs: Array<() => void> = [];\nfunction on(h: () => void): void { hs.push(h); }",
                "hs.forEach((h) => h());",
            ),
            (
                "const hs = new Set<() => void>();\nfunction on(h: () => void): void { hs.add(h); }",
                "for (const h of hs) h();",
            ),
            (
                "const hs = new Map<() => void, () => void>();\n\
                 function on(h: () => void): void { hs.set(h, h); }",
                "hs.forEach((h) => h());",
            ),
            (
                "let last: (() => void) | undefined;\nfunction on(h: () => void): void { last = h; }",
                "last?.();",
            ),
        ] {
            all_proven(&registered(register, fire));
        }
        // The callee calls it at once, or is not followed, or the collection
        // can be given a method of its own: it may run where it is registered.
        for register in [
            "function on(h: () => void): void { h(); }",
            "const on = (h: () => void): void => { setTimeout(h, 0); };",
            "const hs: Array<() => void> = [];\n\
             hs.push = (...items: Array<() => void>): number => { items[0]!(); return 0; };\n\
             function on(h: () => void): void { hs.push(h); }",
            "const hs = { push(h: () => void): void { h(); } };\n\
             function on(h: () => void): void { hs.push(h); }",
            "export const hs: Array<() => void> = [];\nfunction on(h: () => void): void { hs.push(h); }",
        ] {
            let source = registered(register, "");
            let offset = register.matches('\n').count();
            assert_eq!(unproven(&source), vec![3, 8 + offset], "{source}");
        }
        // Named only after the assignment.
        all_proven(
            "function onTick(): number { return w; }\nvar w = 9;\n\
             const handlers: Array<() => number> = [onTick];\n",
        );
        assert_eq!(
            unproven("function reader(): number {\nreturn x;\n}\n[1].map(reader);\nvar x = 5;\n"),
            vec![2]
        );
        // A call that may run (one arm of an `if`) counts as running.
        assert_eq!(
            unproven(
                "function f(): number {\nreturn x;\n}\nconst c = Date.now() > 0;\n\
                 if (c) console.log(f());\nvar x = 5;\n"
            ),
            vec![2]
        );
    }

    #[test]
    fn proof_4_code_that_runs_implicitly_or_again_can_call_what_was_stored() {
        let stored = |rest: &str| {
            format!(
                "let y: number;\nlet stored: (() => void) | undefined = undefined;\n\
                 function reader(): void {{\nconsole.log(y);\n}}\n{rest}\ny = 1;\n"
            )
        };
        for rest in [
            // A later iteration calls what an earlier one stored.
            "for (const k of [1, 2]) { stored?.(); stored = reader; }",
            // Code not followed calls what it is handed, which stores
            // another function it can call before returning.
            "[0].forEach(() => { stored = reader; });",
            // An arrow created in a loop body, called by a later iteration.
            "for (const k of [1, 2]) { stored?.(); stored = () => { reader(); }; }",
            // A getter runs on a member read, a destructuring, a global read.
            "const o = { get v(): number { stored?.(); return 1; } };\nstored = reader;\nconst v = o.v;",
            "const o = { get v(): number { stored?.(); return 1; } };\nstored = reader;\nconst { v } = o;",
            "Object.defineProperty(globalThis, \"g\", { get: () => { stored?.(); return 1; } });\n\
             stored = reader;\nconst v = g;",
        ] {
            let source = stored(rest);
            assert_eq!(unproven(&source), vec![4], "{source}");
        }
    }

    #[test]
    fn proof_5_exported_functions_run_after_every_module() {
        let source = "let level: number;\nexport function setLevel(n: number): void { level = n; }\n\
                      export function getLevel(): number {\nreturn level;\n}\n";
        assert_eq!(unproven(source), vec![4]);
        let assigned = "let level: number;\nexport function getLevel(): number { return level; }\n\
                        level = 3;\n";
        all_proven(assigned);
        // Across modules and import cycles: `import_binding_tests`.
    }

    #[test]
    fn callees_are_resolved_by_binding_not_by_spelling() {
        // `f()` inside `g` calls its parameter, not the module function `f`.
        all_proven(
            "let x: number;\nfunction f(): number { return x; }\n\
             function g(f: () => number): number { return f(); }\ng(() => 1);\nx = 5;\nf();\n",
        );
    }
}
