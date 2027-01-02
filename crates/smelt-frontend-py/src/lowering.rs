//! Python AST to smelt HIR lowering.
#![allow(
    clippy::redundant_pub_crate,
    reason = "the crate root constructs the lowering builder"
)]

mod stdlib;
mod stdlib_dispatch;

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use indexmap::IndexMap;

use ruff_python_ast::{
    BoolOp, CmpOp, ElifElseClause, ExceptHandler, Expr, ModModule, Number, Operator,
    Pattern as RuffPattern, PatternMatchAs, Singleton, Stmt, StmtAnnAssign, StmtAssert, StmtAssign,
    StmtAugAssign, StmtClassDef, StmtFor, StmtFunctionDef, StmtIf, StmtImport, StmtImportFrom,
    StmtMatch, StmtTry, StmtWith, UnaryOp as RuffUnaryOp,
};
use ruff_text_size::{Ranged, TextRange, TextSize};
use smelt_hir::instances::{
    Definition, Given, GivenParameter, InstanceId, InstanceKey, Outcome, ParameterKind, Unresolved,
};
use smelt_hir::literal_texts::{LiteralTexts, TextUnion};
use smelt_hir::{
    AsyncOp, BinOp, Body, CaptureMode, Class, ClassKind, ClassProtocol, ClosureCapture, ConstItem,
    DictProjectionOp, Expr as HirExpr, ExprKind, Field, FileId, Function, FunctionOwner,
    FunctionType, Import, Item, ItemId, Language, ListCallbackOp, Literal, LocalDecl, MatchArm,
    MethodSig, Module, ModuleId, NumericExtremaOp, NumericPredicateOp, NumericRoundOp,
    NumericUnaryFuncOp, Param, ParamSig, Pattern as HirPattern, PrimitiveCastOp, PropertyLookup,
    PyInstanceTarget, PyNumericOp, PythonDivisionOp, SetProjectionOp, SourceFile, Span, Step,
    Stmt as HirStmt, StringAffixOp, StringCaseOp, StringPredicateOp, StringReplaceOp,
    StringSearchOp, StringTrimSide, Symbol, Type, TypeId, TypeParamDef, TypedDictMethods, UnaryOp,
    Visibility,
};
use smelt_runtime::python_pattern::PatternGroups;
use smelt_stdlib::RuleId;

use crate::helpers::{
    collect_bitor_parts, decorator_frozen_kwarg, decorator_simple_name, dotted_name,
    expr_kind_name, expr_simple_name, expr_type_name, is_stub_body, range_to_span, stmt_kind_name,
    two_type_args,
};
use crate::name_resolution::{EvalScope, ModuleBindings, StdlibMatch, StdlibName};
use crate::{HirCtx, SmeltError, test_support};

/// Option-owned specialization data for one source module.
#[derive(Debug, Clone)]
pub(crate) struct SpecializationData {
    /// Materialized module definitions.
    module: smelt_specialize::ModuleRecord,
    /// Shared reference-preserving value graph.
    values: Vec<smelt_specialize::GraphValue>,
    /// Opaque behavior that requires explicit adapters.
    required_adapters: Vec<smelt_specialize::AdapterRequirement>,
    /// Output captured while this module was imported at definition time, in
    /// write order (see [`OutputReplay`]).
    outputs: Vec<OutputReplay>,
}

/// One write captured during definition-time execution, placed in the module.
#[derive(Debug, Clone)]
pub(crate) struct OutputReplay {
    /// Whether the text went to standard error.
    stderr: bool,
    /// The captured text.
    text: String,
    /// Byte offset, in this module's source, of the line of the top-level
    /// statement that wrote it; `None` when the write is not attributed to one
    /// (an older guest, or a write outside any top-level statement), which
    /// replays at the start of the module body.
    offset: Option<u32>,
}

/// A module-level type alias and the parameters it is generic over.
#[derive(Debug, Clone)]
pub(crate) struct TypeAliasDef {
    /// The aliased type, its parameters written as [`Type::TypeParam`].
    ty: TypeId,
    /// The type parameters the alias abstracts over, in the order a
    /// subscripted use (`Result[int, str]`) supplies them: as declared
    /// (PEP 695), else by first appearance.
    params: Vec<Symbol>,
    /// The unions of string literals it states.
    texts: LiteralTexts,
}

impl TypeAliasDef {
    /// A name for `ty`, which has no parameters.
    fn of(ty: TypeId) -> Self {
        Self {
            ty,
            params: Vec::new(),
            texts: LiteralTexts::default(),
        }
    }
}

/// What the builder knows about a module's source before lowering it.
pub(crate) struct ModuleAnalysis {
    /// `ty`-resolved types (empty unless the `ty` feature is on).
    pub(crate) resolved_types: crate::ty_resolve::ResolvedTypes,
    /// Module-scope and class-body bindings (see [`ModuleBindings`]).
    pub(crate) bindings: ModuleBindings,
}

impl ModuleAnalysis {
    /// Analyse `module`, whose `ty` resolution is `resolved_types`.
    pub(crate) fn new(
        resolved_types: crate::ty_resolve::ResolvedTypes,
        module: &ModModule,
    ) -> Self {
        Self {
            resolved_types,
            bindings: ModuleBindings::collect(&module.body),
        }
    }
}

/// Stateful Python-module lowering context.
pub(crate) struct ModuleBuilder<'ctx> {
    /// Source file ID for spans created while lowering.
    file_id: FileId,
    /// The text that was parsed, when it is not the source
    /// (`distinct_classes.rs`).
    changed_text: Option<crate::distinct_classes::ModuleText>,
    /// The dataclass whose `__repr__` is being written: a field that holds the
    /// class itself has that text.
    repr_being_written: Option<Symbol>,
    /// Source path used for module metadata and diagnostics.
    path: String,
    /// Whether this module is the program entry (`__name__ == "__main__"`).
    is_entry: bool,
    /// The docstring of this module (`__doc__`).
    module_doc: Option<String>,
    /// The name of the record of the module's command line options, if it has one.
    options_record: Option<String>,
    /// Shared HIR context being populated.
    ctx: &'ctx mut HirCtx,
    /// State owned by the function body being lowered; swapped wholesale by
    /// [`Self::with_fn_scope`].
    scope: FnScope,
    /// Module-level items (functions / classes) for call resolution.
    items: HashMap<String, ItemId>,
    /// Names exported by the module currently being lowered.
    exports: HashMap<String, ItemId>,
    /// The type parameters of the function whose signature and body are being
    /// lowered (its PEP 695 `[T]`, and the module `TypeVar`s its annotations
    /// name): inside it, such a name is a [`Type::TypeParam`].
    function_type_params: ScopedParams,
    /// The bounds of the type parameters in scope, by name
    /// (`lowering/type_param_bounds.rs`).
    param_bounds: ParamBounds,
    /// Top-level bindings lowered as module globals, by name; see
    /// `lowering/module_variables.rs`.
    module_variables: HashMap<String, ModuleVariable>,
    /// Items synthesized while lowering the module body (global
    /// initializers), added to the module when it is done.
    pending_module_items: Vec<ItemId>,
    /// The module-level functions, by name (`lowering/call_instances.rs`).
    generic_functions: HashMap<String, std::rc::Rc<StmtFunctionDef>>,
    /// What the module's decorators may name (`lowering/program_decorators.rs`).
    decorators: ModuleDecorators,
    /// The place of the module whose names are in use among the program's.
    module_slot: usize,
    /// The `@overload` signatures of each function and method, by the name a
    /// copy of it is made under (`lowering/overloads.rs`).
    overloads: HashMap<String, Vec<StmtFunctionDef>>,
    /// Where the module asks whether an answer is `NotImplemented`, or gives one on
    /// (`lowering/declined_operators.rs`).
    reads_declined: Vec<TextRange>,
    /// The call being lowered as one of a function without its overloads.
    undescribed_call: Option<TextRange>,
    /// How a function of each protocol that describes one is called, by name
    /// (`lowering/callable_protocols.rs`).
    callable_protocols: HashMap<String, LocalCallback>,
    /// The protocol and class types being asked whether the second conforms to the
    /// first (`structurally_conforms`).
    conforming: Vec<(TypeId, TypeId)>,
    /// The module-level classes, by name (`lowering/method_instances.rs`).
    module_classes: HashMap<String, std::rc::Rc<StmtClassDef>>,
    /// The classes generic over a `ParamSpec`, with its name
    /// (`lowering/param_spec_classes.rs`).
    spec_classes: std::collections::BTreeMap<String, String>,
    /// The names declared `P = ParamSpec("P")`.
    param_specs: std::collections::BTreeSet<String>,
    /// The `TypeVarTuple`s of the module (`lowering/tuple_parameters.rs`).
    tuple_params: std::collections::BTreeSet<String>,
    /// The classes generic over a `TypeVarTuple`.
    tuple_classes: std::collections::BTreeMap<String, TupleClass>,
    /// The forms of functions generic over one that need the types of the
    /// items.
    concrete_forms: HashSet<String>,
    /// The type aliases generic over one.
    tuple_aliases: std::collections::BTreeMap<String, TupleAlias>,
    /// The functions that lower only as a copy for a call, with why
    /// (`lowering/argument_instances.rs`).
    lowered_per_call: std::collections::BTreeMap<String, SmeltError>,
    /// The body of each function and method the module defines, by the name a
    /// copy of it is made under (`lowering/method_instances.rs`).
    own_bodies: std::collections::BTreeMap<String, smelt_hir::BodyId>,
    /// The definition whose body is being lowered, by the same name.
    lowering_body: Option<String>,
    /// Which definition calls which without asking for a copy.
    uncopied_calls: std::collections::BTreeSet<(String, String)>,
    /// The types of the arguments inside the one being typed, by where they are
    /// written and the types of the locals they name.
    argument_types: HashMap<(TextRange, Vec<TypeId>), TypeId>,
    /// The containers that abstract collection annotations stand for.
    abstract_containers: HashSet<TypeId>,
    /// Who wrote the annotation being lowered.
    annotation_writer: AnnotationWriter,
    /// The type of the last value refused in the place of one.
    refused_container: Option<TypeId>,
    /// What expressions are being lowered for.
    purpose: LoweringPurpose,
    /// The global of each shared default value, with where the default is
    /// written ([`Self::default_touches`]).
    shared_defaults: Vec<(TextRange, ItemId)>,
    /// Instance-method items keyed by class name, then method name.
    ///
    /// Populated by a per-class pre-pass ([`Self::reserve_class_method_slots`])
    /// *before* any method body is lowered, so a method that calls an instance
    /// sibling declared later (`self.helper()`) can still resolve it.
    class_methods: HashMap<String, HashMap<String, ItemId>>,
    /// Class `@staticmethod` and `@classmethod` items keyed by class name, then
    /// method name.
    ///
    /// Both dispatch receiver-free (`Class::method(args)`), so they are kept
    /// separate from the instance-method [`Self::class_methods`] registry. This
    /// also lets a forward `cls.helper()` / `Class.helper()` call resolve the
    /// method before the class item's `static_methods` field is finalized.
    class_static_methods: HashMap<String, HashMap<String, ItemId>>,
    /// Class fields keyed by class name while a class body is being lowered.
    class_fields: HashMap<String, Vec<Field>>,
    /// The program's classes and the stores to their attributes; see
    /// `lowering/class_variables.rs`.
    program_classes: std::rc::Rc<ProgramClasses>,
    /// For each class of this module (by qualified name), the methods its own
    /// bodies call through `super()`, each of which every class inheriting
    /// those bodies needs a definer alias for (`reserve_super_call_aliases`).
    super_called_methods: HashMap<String, HashSet<String>>,
    /// Each class of this module with the names of its bases, in source order.
    module_class_bases: Vec<(String, Vec<String>)>,
    /// The attribute names a class's `__match_args__` lists (class patterns'
    /// positional sub-patterns, `lowering/match.rs`).
    class_match_args: HashMap<Symbol, Vec<String>>,
    /// The names the module body binds exactly once (`single_binding_names`).
    module_single_binding: HashSet<String>,
    /// The values the module body gives to its names: a pattern of `re` is
    /// known by them (`lowering/library_patterns.rs`).
    module_named_values: NamedValues,
    /// The names the module body, or a function by `global`, binds again
    /// (`rebound_names`).
    module_rebound: HashSet<String>,
    /// The base of each class of this module an `isinstance` compared before
    /// the class was lowered (`record_unlowered_ancestry`).
    unlowered_class_bases: HashMap<Symbol, Vec<Symbol>>,
    /// The type parameters of each generic class of this module
    /// (`lowering/class_type_params.rs`).
    class_type_params: HashMap<Symbol, Vec<Symbol>>,
    /// The classes and protocols among the items, by name (`declared_types.rs`).
    declared_types: std::cell::RefCell<DeclaredTypes>,
    /// What the declaration of each type parameter of a class of this module
    /// says of it, in the same order.
    class_param_facts: HashMap<Symbol, Vec<TypeParamFacts>>,
    /// What each module-level `TypeVar(..)` says of its parameter.
    type_var_facts: HashMap<String, TypeParamFacts>,
    /// Module-level type aliases (`Result: TypeAlias = Ok | Err`) by source name.
    type_aliases: HashMap<String, TypeAliasDef>,
    /// The names some function of this module declares `global` or `nonlocal`:
    /// calling it may bind them again.
    names_bound_from_inside: HashSet<String>,
    /// Names declared by `TypeVar`/`ParamSpec`/`TypeVarTuple`, in source order.
    type_param_names: Vec<String>,
    /// Imported module/package namespaces available by local module name.
    module_namespaces: HashMap<String, HashMap<String, ItemId>>,
    /// What each imported local name is bound to, as a fully qualified name.
    import_aliases: HashMap<String, String>,
    /// The names lowered so far where the type a test proved is needed: the
    /// operand of an operator, a receiver, the argument of a builtin that
    /// reads one type (see [`NarrowKey::Tested`]).
    operand_names: HashSet<TextRange>,
    /// How each value read is used, by the place it is written at
    /// (`lowering/narrowing.rs`, `present_read`).
    none_uses: HashMap<Span, NoneUse>,
    /// The uses that take a value of a wider type than a test found
    /// (`lowering/place_uses.rs`).
    place_uses: HashMap<Span, PlaceUse>,
    /// Module-level definitions (functions, classes) whose lowering failed.
    /// Their diagnostic is already reported; a later statement that fails
    /// only because it uses one is a cascade, not a second problem.
    failed_definitions: HashSet<String>,
    /// The enclosing loops, innermost last.
    enclosing_loops: Vec<EnclosingLoop>,
    /// Pytest fixture functions available to tests in this module.
    pytest_fixtures: IndexMap<String, PytestFixture>,
    /// Whether this module should use pytest-specific test discovery rules.
    pytest_mode: bool,
    /// Materialized final bindings for this source module.
    specialization: Option<SpecializationData>,
    /// `ty`-resolved types for this module (empty unless the `ty` feature is on).
    resolved_types: crate::ty_resolve::ResolvedTypes,
    /// Module-scope and class-body bindings, used to resolve what a
    /// decorator, base class or metaclass expression denotes.
    bindings: ModuleBindings,
    /// User exception classes of this module, each with its chain: its own
    /// name, then each base up to `BaseException`.
    exception_classes: HashMap<String, Vec<String>>,
    /// The `TypedDict`s of the program.
    typed_dicts: std::rc::Rc<TypedDicts>,
    /// The `typing.NamedTuple` classes of this module, each with its field
    /// names in declaration order (see `lowering/named_tuple.rs`).
    named_tuple_fields: HashMap<String, Vec<String>>,
    /// How each user exception class is constructed: whether it keeps its
    /// constructor's positional arguments as `args` and whether it has an
    /// `__init__` of its own or a program base's
    /// (`docs/design/python-exceptions.md` §3).
    exception_constructors: HashMap<String, ExceptionConstructor>,
    /// The synthesized `args` getter of each exception root (a user exception
    /// class whose base is a builtin exception class), by the root's name.
    exception_args_getters: HashMap<String, ItemId>,
    /// The getter of what holds the `__context__` of each exception root, in a
    /// program that names one.
    exception_context_getters: HashMap<String, ItemId>,
    /// The caught-exception local of each enclosing `except` clause, innermost
    /// last, which a bare `raise` re-raises.
    handled_exceptions: Vec<smelt_hir::LocalId>,
    /// Whether the module body awaits (`asyncio.run`), which makes it async.
    module_awaits: bool,
    /// Whether a function or method declared now has its body queued in
    /// [`Self::deferred_bodies`] instead of lowered at once: set while pass 1
    /// declares the module's top-level functions and classes
    /// (`lowering/deferred_bodies.rs`).
    defer_bodies: BodyLowering,
    /// Declared functions and methods whose statements lower once every
    /// module-level declaration exists, in declaration order.
    deferred_bodies: Vec<DeferredBody>,
    /// The errors of the bodies lowered so far.
    body_errors: Vec<SmeltError>,
    /// What is found while every error of a failed body is looked for
    /// (`lowering/every_error.rs`).
    diagnosis: Option<BodyDiagnosis>,
    /// The store of each `@lru_cache` / `@cache` function of this module, by
    /// the hidden name its wrapper's template passes to the `PyMemo*`
    /// operations (`lowering/functools.rs`).
    memo_stores: HashMap<String, MemoStore>,
}

/// What kind of body the lowering cursor is in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum FnKind {
    /// Module top level (and class bodies): no enclosing function.
    #[default]
    Module,
    /// A `def` body.
    Sync,
    /// An `async def` body: the only place `await` is legal.
    Async,
}

impl FnKind {
    /// The kind of a `def` (`is_async == false`) or `async def` body.
    const fn of(is_async: bool) -> Self {
        if is_async { Self::Async } else { Self::Sync }
    }
}

/// Lowering state that belongs to ONE function body.
///
/// Every function, method and synthesized constructor is lowered inside
/// [`ModuleBuilder::with_fn_scope`], which installs a fresh `FnScope` and puts
/// the enclosing one back on every exit, error included. Before, each site
/// saved and restored the fields by hand and an early `?` (a failed parameter
/// annotation, a rejected statement) skipped the restore: the failed
/// function's locals and async-ness leaked into every item and module
/// statement lowered after it -- a module-level `print(x)` after
/// `def f(x: int, y: <bad>)` resolved `x` to the dead function's local and
/// panicked indexing the module body.
#[derive(Debug, Clone, Default)]
struct FnScope {
    /// In-scope locals by source name.
    locals: HashMap<String, smelt_hir::LocalId>,
    /// Those of them that a `:=` gave a value.
    named: HashMap<String, smelt_hir::LocalId>,
    /// The kind of body being lowered.
    kind: FnKind,
    /// Call-packing metadata of callable locals, by name.
    local_callbacks: HashMap<String, LocalCallback>,
    /// The function each name bound once to one stands for, by that name
    /// (`g = add`).
    aliases: HashMap<String, String>,
    /// The default of each parameter of a nested function, by the function's
    /// name: a literal, or the name of the local that holds its value.
    default_sources: HashMap<String, Vec<Option<Expr>>>,
    /// The locals that will hold the defaults of a nested function that an
    /// earlier one calls, by its name, until its `def` is reached.
    forward_defaults: HashMap<String, Vec<Option<smelt_hir::LocalId>>>,
    /// Module variables this function declared `global`: its writes of them
    /// store the module globals.
    globals: HashSet<String>,
    /// The names this function binds exactly once, which an `isinstance`
    /// narrowing may name (see `lowering/narrowing.rs`).
    single_binding: HashSet<String>,
    /// The values this function gives to its names.
    named_values: NamedValues,
    /// The names only this function's own statements store to: a test of one
    /// holds until the next store to it.
    own_names: HashSet<String>,
    /// What its statements put in each container.
    puts: Puts,
    /// Where the loop names are written that keep their value when the loop has no item.
    kept_loop_names: HashSet<TextSize>,
    /// The values that statements of the module itself, in no block, give a name: one of
    /// a type that the name's variable does not hold makes another variable.
    straight_stores: HashSet<TextRange>,
    /// The facts that held at the end of the block lowered last, for the
    /// statements after an `if` to join (`ModuleBuilder::join_branches`).
    block_end: Facts,
    /// The narrowed type of each local (or field of a local) an enclosing
    /// `isinstance` or `is None` test proved.
    narrowed: Facts,
    /// How many calls that may run the program's own code were lowered here.
    program_calls: usize,
    /// The generator function being lowered, if it is one
    /// (`lowering/generators.rs`).
    generator: Option<GeneratorScope>,
    /// What a `return` of this function or method is expected to be, as an
    /// annotated assignment's value is of its annotation.
    returned: Option<TypeId>,
    /// Unannotated lambdas bound to a name of this scope, lowered at each
    /// call (`lowering/closure.rs`, `lambda_template_call`).
    lambda_templates: HashMap<String, LambdaTemplate>,
    /// Whether this is the module body's scope.
    is_module: bool,
    /// `name = functools.partial(...)` bindings of this scope, by name
    /// (`lowering/functools.rs`).
    partials: HashMap<String, PartialBinding>,
    /// The `__qualname__` of the function being lowered; none for the module
    /// body.
    qualname: Option<String>,
    /// The block that checks the arguments of the call being lowered, when it
    /// passes none that the block could come with.
    check_before_call: Option<smelt_hir::BlockId>,
    /// The calls whose arguments are let go (`lowering/let_go.rs`).
    letting_go: LettingGo,
}

/// What the `break`s of a loop being lowered tell the code after it.
#[derive(Debug, Default)]
struct EnclosingLoop {
    /// The flag they set when the loop has an `else` clause, which runs only
    /// when the loop was not left by a `break`.
    broke: Option<smelt_hir::LocalId>,
    /// What holds at every one of them; `None` before the first.
    facts: Option<Facts>,
}

/// An unannotated `name = lambda ...` whose parameter types only its calls
/// supply: each call lowers the lambda with its arguments' types.
#[derive(Debug, Clone)]
struct LambdaTemplate {
    /// The lambda expression.
    lambda: ruff_python_ast::ExprLambda,
    /// Each name the lambda body reads with the local it resolved to where
    /// the lambda was written: a call where any resolves differently (a
    /// comprehension variable shadowing it) would read another variable.
    free_names: Vec<(String, Option<smelt_hir::LocalId>)>,
}

/// The types of the generator function being lowered: what it yields, what
/// `send` passes back to a suspended `yield`, and what its `return` completes
/// with (`Generator[Y, S, R]`).
#[derive(Debug, Clone, Copy)]
struct GeneratorScope {
    /// `Y`: the type of each yielded value.
    yielded: TypeId,
    /// `S`: the type a `yield` expression evaluates to.
    sent: TypeId,
    /// `R`: the type of a `return value`, the `StopIteration.value`.
    returned: TypeId,
}

/// How a call site packs its arguments for a callable local: what a `Callable`
/// type alone cannot say about a lambda or nested `def` bound to that name.
#[derive(Debug, Clone)]
struct LocalCallback {
    /// The name of each parameter, for calls that pass it by keyword; empty
    /// where the source gives none.
    names: Vec<String>,
    /// Default argument expressions in source order, in the defining body.
    defaults: Vec<Option<smelt_hir::ExprId>>,
    /// Positional vararg metadata when the source closure uses `*args`.
    vararg: Option<VarArgParam>,
    /// Keyword vararg metadata when the source closure uses `**kwargs`.
    kwarg: Option<KwArgParam>,
    /// The parameter list as its source declares it, when known.
    shape: Option<smelt_hir::PyCallShape>,
}

/// What a Python arithmetic operator lowers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PythonArithmetic {
    /// An operator whose meaning a plain HIR binary op already has.
    Plain(BinOp),
    /// `/`, `//` or `%`, with Python's division rules.
    Division(PythonDivisionOp),
    /// `**`: an exact `int` for two `int`s whose exponent is not provably
    /// negative, a `float` otherwise.
    Power,
    /// `<<` or `>>` on two `int`s (the op is [`PyNumericOp::Shl`] or
    /// [`PyNumericOp::Shr`]).
    Shift(PyNumericOp),
    /// `&`, `|` or `^` on two `int`s: infinite two's-complement bitwise ops.
    Bitwise(BinOp),
    /// `@`, which only a class answers.
    MatMul,
}

impl PythonArithmetic {
    /// The operator as the methods of a class and a dynamic value answer it.
    const fn as_method(self) -> Option<smelt_hir::PyArithmeticOp> {
        use smelt_hir::PyArithmeticOp as Op;
        Some(match self {
            Self::Plain(BinOp::Add) => Op::Add,
            Self::Plain(BinOp::Sub) => Op::Sub,
            Self::Plain(BinOp::Mul) => Op::Mul,
            Self::Division(PythonDivisionOp::TrueDiv) => Op::Div,
            Self::Division(PythonDivisionOp::FloorDiv) => Op::FloorDiv,
            Self::Division(PythonDivisionOp::Mod) => Op::Mod,
            Self::Power => Op::Pow,
            Self::Shift(PyNumericOp::Shl) => Op::Shl,
            Self::Shift(PyNumericOp::Shr) => Op::Shr,
            Self::Bitwise(BinOp::BitAnd) => Op::And,
            Self::Bitwise(BinOp::BitOr) => Op::Or,
            Self::Bitwise(BinOp::BitXor) => Op::Xor,
            Self::MatMul => Op::MatMul,
            Self::Plain(_) | Self::Shift(_) | Self::Bitwise(_) => return None,
        })
    }
}

/// A Python `*args` parameter represented as one list argument.
#[derive(Debug, Clone, Copy)]
pub(crate) struct VarArgParam {
    /// Parameter index of the packed positional list in the lowered closure.
    index: usize,
    /// How many positional parameters stand before it. One after it is given
    /// by keyword only.
    after: usize,
    /// Element type accepted by each extra source-language positional argument.
    item_ty: TypeId,
}

/// A Python `**kwargs` parameter represented as one dictionary argument.
#[derive(Debug, Clone, Copy)]
pub(crate) struct KwArgParam {
    /// Parameter index of the packed keyword dictionary in the lowered closure.
    index: usize,
    /// Value type accepted by each source-language keyword argument.
    value_ty: TypeId,
    /// Whether `value_ty` is the type of the dictionary itself, a `TypedDict` that says the
    /// type of each keyword (`**kwargs: Unpack[Row]`).
    is_typed_dict: bool,
}

/// Python top-level function variadic parameters represented after lowering.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FunctionVariadics {
    /// Positional `*args` packing metadata.
    vararg: Option<VarArgParam>,
    /// Keyword `**kwargs` packing metadata.
    kwarg: Option<KwArgParam>,
}

/// Static Python callable signature used for call argument lowering.
struct CallableCallSignature<'a> {
    /// Parameter types in lowered call order.
    params: &'a [TypeId],
    /// Source parameter names when the callable declaration is available.
    param_names: Option<&'a [String]>,
    /// Positional vararg metadata when source `*args` are packed.
    vararg: Option<VarArgParam>,
    /// Keyword vararg metadata when source `**kwargs` are packed.
    kwarg: Option<KwArgParam>,
    /// Default argument expressions in lowered parameter order.
    defaults: &'a [Option<smelt_hir::ExprId>],
    /// The callee's parameter list as its source declares it, when known.
    shape: Option<&'a smelt_hir::PyCallShape>,
    /// Diagnostic label for this kind of callable.
    label: &'a str,
    /// The type parameters the callee declares, which each call solves from
    /// its arguments (`first([1])` binds `T` to `int`); empty when the callee
    /// is not generic.
    type_params: &'a [Symbol],
    /// The type the callee declares that it returns, and the slot the result
    /// goes in (`xs: list[float] = pair(1, 2.5)`).
    destination: Option<(TypeId, TypeId)>,
}

/// A closure expression prepared for a callback-consuming Python API.
#[derive(Debug, Clone, Copy)]
pub(super) struct ClosureCallback {
    /// HIR expression id of the closure value.
    pub(super) expr: smelt_hir::ExprId,
    /// Return type produced by the closure.
    pub(super) return_ty: TypeId,
}

/// A simple pytest parametrization table.
#[derive(Debug, Clone)]
struct PytestParametrize {
    /// Parameter names in order.
    names: Vec<String>,
    /// Literal rows in order.
    rows: Vec<Vec<PytestLiteral>>,
}

/// Lowered metadata for a pytest fixture function.
#[derive(Debug, Clone, Copy)]
struct PytestFixture {
    /// HIR item for the fixture function.
    item: ItemId,
    /// Return type produced by the fixture.
    ty: TypeId,
    /// Whether this fixture should be called for every pytest test in the module.
    autouse: bool,
}

/// Arguments needed to lower a statically-known protocol method call.
struct ProtocolMethodCall {
    /// Expression used as the method receiver.
    receiver: smelt_hir::ExprId,
    /// Python method name to call.
    method: String,
    /// Already-lowered call arguments.
    args: Vec<smelt_hir::ExprId>,
}

/// Literal values supported in first-pass pytest parametrization.
#[derive(Debug, Clone)]
enum PytestLiteral {
    /// Boolean literal.
    Bool(bool),
    /// Integer literal.
    Int(i64),
    /// Floating-point literal.
    Float(f64),
    /// String literal.
    String(String),
    /// `None`.
    None,
    /// Tuple literal.
    Tuple(Vec<Self>),
    /// List literal.
    List(Vec<Self>),
}

impl<'ctx> ModuleBuilder<'ctx> {
    /// Build a lowering context for one Python source module.
    ///
    /// Everything the builder reads about the module before lowering it -- the
    /// specialization data and the `analysis` of its source -- is an argument
    /// here, so no field is filled in after construction.
    pub(crate) fn new(
        file_id: FileId,
        path: String,
        ctx: &'ctx mut HirCtx,
        specialization: Option<SpecializationData>,
        analysis: ModuleAnalysis,
    ) -> Self {
        let items = visible_items(ctx);
        let class_methods = visible_class_methods(ctx);
        let class_static_methods = visible_class_static_methods(ctx);
        let module_namespaces = ctx.module_namespaces.clone();
        Self {
            file_id,
            pytest_mode: test_support::is_pytest_file(&path),
            changed_text: None,
            repr_being_written: None,
            path,
            is_entry: false,
            module_doc: None,
            options_record: None,
            ctx,
            scope: FnScope::default(),
            items,
            exports: HashMap::new(),
            module_variables: HashMap::new(),
            function_type_params: ScopedParams::default(),
            param_bounds: ParamBounds::new(),
            pending_module_items: Vec::new(),
            generic_functions: HashMap::new(),
            names_bound_from_inside: HashSet::new(),
            decorators: ModuleDecorators::default(),
            module_slot: 0,
            overloads: HashMap::new(),
            reads_declined: Vec::new(),
            undescribed_call: None,
            callable_protocols: HashMap::new(),
            conforming: Vec::new(),
            module_classes: HashMap::new(),
            spec_classes: std::collections::BTreeMap::new(),
            param_specs: std::collections::BTreeSet::new(),
            tuple_params: std::collections::BTreeSet::new(),
            tuple_classes: std::collections::BTreeMap::new(),
            tuple_aliases: std::collections::BTreeMap::new(),
            concrete_forms: HashSet::new(),
            lowered_per_call: std::collections::BTreeMap::new(),
            own_bodies: std::collections::BTreeMap::new(),
            lowering_body: None,
            uncopied_calls: std::collections::BTreeSet::new(),
            argument_types: HashMap::new(),
            abstract_containers: HashSet::new(),
            annotation_writer: AnnotationWriter::Program,
            refused_container: None,
            purpose: LoweringPurpose::Program,
            shared_defaults: Vec::new(),
            class_methods,
            class_static_methods,
            class_fields: HashMap::new(),
            program_classes: std::rc::Rc::default(),
            super_called_methods: HashMap::new(),
            module_class_bases: Vec::new(),
            class_match_args: HashMap::new(),
            module_single_binding: HashSet::new(),
            module_named_values: NamedValues::new(),
            module_rebound: HashSet::new(),
            unlowered_class_bases: HashMap::new(),
            class_type_params: HashMap::new(),
            declared_types: std::cell::RefCell::default(),
            class_param_facts: HashMap::new(),
            type_var_facts: HashMap::new(),
            type_aliases: HashMap::new(),
            type_param_names: Vec::new(),
            module_namespaces,
            import_aliases: HashMap::new(),
            operand_names: HashSet::new(),
            none_uses: HashMap::new(),
            place_uses: HashMap::new(),
            failed_definitions: HashSet::new(),
            enclosing_loops: Vec::new(),
            pytest_fixtures: IndexMap::new(),
            specialization,
            resolved_types: analysis.resolved_types,
            bindings: analysis.bindings,
            exception_classes: HashMap::new(),
            typed_dicts: std::rc::Rc::default(),
            named_tuple_fields: HashMap::new(),
            exception_constructors: HashMap::new(),
            exception_args_getters: HashMap::new(),
            exception_context_getters: HashMap::new(),
            handled_exceptions: Vec::new(),
            module_awaits: false,
            defer_bodies: BodyLowering::Eager,
            deferred_bodies: Vec::new(),
            body_errors: Vec::new(),
            diagnosis: None,
            memo_stores: HashMap::new(),
        }
    }

    /// Lower one function body in a fresh [`FnScope`] of `kind`.
    ///
    /// The enclosing scope is restored when `lower` returns, whatever it
    /// returns, so a failing body cannot leak its locals, its async-ness or its
    /// callbacks into what is lowered next.
    fn with_fn_scope<T>(&mut self, kind: FnKind, lower: impl FnOnce(&mut Self) -> T) -> T {
        let enclosing = std::mem::replace(
            &mut self.scope,
            FnScope {
                kind,
                ..FnScope::default()
            },
        );
        let result = lower(self);
        self.scope = enclosing;
        result
    }

    /// Lower a nested block whose bindings must not outlive it (an `except`
    /// handler, a comprehension): the visible locals are restored when `lower`
    /// returns, whatever it returns. A name that `:=` gives a value stays.
    fn with_block_scope<T>(&mut self, lower: impl FnOnce(&mut Self) -> T) -> T {
        let enclosing = self.scope.locals.clone();
        let result = lower(self);
        self.scope.locals = enclosing;
        self.scope.locals.extend(
            self.scope
                .named
                .iter()
                .map(|(name, local)| (name.clone(), *local)),
        );
        result
    }

    // -----------------------------------------------------------------------
    // Module — two-pass lowering
    // -----------------------------------------------------------------------

    /// Lower a parsed Python module into HIR, as the program entry when
    /// `as_entry` (its `__name__` then reads `"__main__"`).
    pub(crate) fn module(
        &mut self,
        parsed: &ModModule,
        as_entry: bool,
    ) -> Result<ModuleId, Vec<SmeltError>> {
        self.is_entry = as_entry;
        self.module_doc = crate::docstring::of(&parsed.body);
        self.options_record = crate::command_line::record_of(&parsed.body);
        self.enter_program(std::rc::Rc::clone(&self.ctx.program_classes));
        // `@lru_cache` / `@cache` functions are rewritten before anything is
        // declared (`lowering/functools.rs`).
        let running = without_checker_blocks(parsed);
        let run_by_python = running.as_ref().unwrap_or(parsed);
        let paired = with_paired_assignments_split(run_by_python);
        let imported = paired.as_ref().unwrap_or(run_by_python);
        let structured = self.with_typed_dicts_written(imported);
        let checked = structured.as_ref().unwrap_or(imported);
        let aliased = with_methods_written(checked, &self.ctx.program_classes.dataclass_fields);
        let methodical = aliased.as_ref().unwrap_or(checked);
        let declining = self.with_declining_methods(methodical);
        let run = declining.as_ref().unwrap_or(methodical);
        let described = self.without_overload_forms(run);
        let implemented = described.as_ref().unwrap_or(run);
        let memoized = self.memoized_module(implemented)?;
        let moved = with_nested_generics_moved(memoized.as_ref().unwrap_or(implemented));
        let named = moved.as_ref().or(memoized.as_ref()).unwrap_or(implemented);
        let protocols = self.with_polymorphic_protocols_written(named);
        let undecorated = protocols.as_ref().unwrap_or(named);
        self.collect_imported_definitions(parsed);
        let unpacked = self.with_tuple_classes_written(undecorated);
        let itemized = unpacked.as_ref().unwrap_or(undecorated);
        let packed = self.with_spec_classes_packed(itemized);
        let written = packed.as_ref().unwrap_or(itemized);
        self.collect_generic_functions(written);
        let decorated = self.decorated_module(written);
        let whole = decorated.as_ref().unwrap_or(written);
        let lowered_alone = self.without_item_methods(whole);
        let module = lowered_alone.as_ref().unwrap_or(whole);
        let source = SourceFile {
            path: self.path.clone(),
            language: Language::Python,
            file: self.file_id,
        };
        let mut hir_module = Module::new("main", source);
        let module_span = self.span(module.range);
        let mut body = Body::new(None, module_span);
        let mut errors: Vec<SmeltError> = Vec::new();

        if self.specialization.is_none()
            && let Some((span, name)) = self.required_specialization_definition(module)
        {
            return Err(vec![SmeltError::specialization_required(span, name)]);
        }
        self.replay_unattributed_output(&mut body);
        self.scope.is_module = true;
        self.module_single_binding = Self::single_binding_names(&[], &module.body);
        self.module_named_values = Self::named_values(&[], &module.body);
        self.scope
            .named_values
            .clone_from(&self.module_named_values);
        self.scope.own_names = Self::own_names(&[], &module.body);
        self.names_bound_from_inside = Self::name_stores(&module.body)
            .1
            .into_iter()
            .map(str::to_owned)
            .collect();
        self.collect_exception_classes(module);
        self.collect_named_tuple_classes(module);
        self.collect_class_attribute_stores(module);
        self.collect_class_type_params(module);
        self.collect_super_called_methods(&module.body, None);

        // Pass 1 — collect top-level function/class declarations so later
        // statements can reference them in calls. Each statement pass 1 takes
        // care of (successfully or not) is recorded, and pass 2 skips exactly
        // those: a second predicate re-deciding "was this declared?" against
        // the *final* item table could disagree with what pass 1 actually did.
        // Pass 0 — module variables, so functions lowered in pass 1 read and
        // write them as module globals.
        // The top-level imports bind their names before any global's type is
        // read from its annotation (`groups: collections.defaultdict[..]`):
        // pass 0 resolves annotations through the import aliases.
        for stmt in &module.body {
            match stmt {
                Stmt::Import(import) => self.record_import_aliases(import),
                Stmt::ImportFrom(import) => self.record_import_from_aliases(import),
                _ => {}
            }
        }
        self.alias_imported_classes(&import_statements(&parsed.body));
        // An annotation of a global may name an alias; pass 1 records each alias
        // again, where every class it names is known.
        for stmt in &module.body {
            self.register_type_alias_statement(stmt);
        }
        self.declare_module_variables(module, &mut hir_module);
        let mut declared = vec![false; module.body.len()];
        // Pass 1 declares signatures only: each top-level function's and
        // method's statements are queued and lowered below, once every
        // module-level class, function and signature exists, so a body may use
        // a definition written after it (`lowering/deferred_bodies.rs`).
        self.defer_bodies = BodyLowering::Deferred;
        for (slot, stmt) in declared.iter_mut().zip(&module.body) {
            *slot = self.declare_module_stmt(stmt, module, &mut hir_module, &mut errors);
        }
        self.defer_bodies = BodyLowering::Eager;
        self.note_literal_texts(module);
        self.register_module_namespace(&hir_module);
        self.queue_waiting_bodies(parsed);
        self.lower_deferred_bodies(&mut errors);

        // Pass 2 — lower the remaining module-level statements into the
        // module body.
        for (stmt, is_declared) in module.body.iter().zip(declared) {
            if is_declared {
                // A constructed binding Pass 1 lifted to a module global is
                // touched here, so its initializer runs in source order (and
                // prints its own output). Any other declared statement is
                // materialized, not run, so what it printed at definition time
                // is replayed in its place.
                let defaults = self.default_touches(stmt, module);
                if let Some(touch) = self.module_global_touch(stmt, &mut body) {
                    body.push_stmt(HirStmt::Expr(touch));
                } else if defaults.is_empty() {
                    self.replay_statement_output(stmt.range(), &mut body);
                }
                for item in defaults {
                    let touch = self.global_touch(item, &mut body);
                    body.push_stmt(HirStmt::Expr(touch));
                }
                continue;
            }
            if let Err(err) = self.statement(stmt, &mut body) {
                let cascade = self.uses_failed_definition(stmt);
                // A module variable whose initializer failed is a failed
                // definition too: its later uses cascade from this error.
                if let Stmt::Assign(StmtAssign { targets, .. }) = stmt {
                    for target in targets {
                        if let Expr::Name(name) = target {
                            self.failed_definitions.insert(name.id.as_str().to_owned());
                        }
                    }
                }
                if let Stmt::AnnAssign(StmtAnnAssign { target, .. }) = stmt
                    && let Expr::Name(name) = target.as_ref()
                {
                    self.failed_definitions.insert(name.id.as_str().to_owned());
                }
                if !cascade && !err.is_cascade() {
                    errors.push(err);
                }
            }
        }

        self.finish_per_call_functions(&mut hir_module, &mut errors);
        if !errors.is_empty() || !self.failed_definitions.is_empty() {
            return Err(errors);
        }
        self.lower_waiting_bodies();
        hir_module.items.append(&mut self.pending_module_items);

        if self.module_awaits {
            hir_module.is_async = true;
            // MIR requires an async body's await-point metadata.
            body.finish_async();
        }
        let body_id = self.ctx.krate.push_body(body);
        hir_module.body = Some(body_id);
        self.leave_names();
        Ok(self.ctx.krate.push_module(hir_module))
    }
}

impl ModuleBuilder<'_> {
    /// Whether `stmt` reads a module-level definition whose own lowering
    /// failed (see `failed_definitions`).
    fn uses_failed_definition(&self, stmt: &Stmt) -> bool {
        /// Collects the names a statement loads.
        struct Loads<'a>(Vec<&'a str>);
        impl<'a> ruff_python_ast::visitor::Visitor<'a> for Loads<'a> {
            fn visit_expr(&mut self, expr: &'a Expr) {
                if let Expr::Name(name) = expr {
                    self.0.push(name.id.as_str());
                }
                ruff_python_ast::visitor::walk_expr(self, expr);
            }
        }
        if self.failed_definitions.is_empty() {
            return false;
        }
        let mut loads = Loads(Vec::new());
        ruff_python_ast::visitor::Visitor::visit_stmt(&mut loads, stmt);
        loads
            .0
            .iter()
            .any(|name| self.failed_definitions.contains(*name))
    }

    /// Pass 1 of [`Self::module`] for one top-level statement: lower it if it
    /// is a declaration later statements may reference, recording a failure in
    /// `errors`.
    ///
    /// Returns whether the statement is fully handled by this pass (whether or
    /// not lowering it succeeded), i.e. whether pass 2 must skip it.
    fn declare_module_stmt(
        &mut self,
        stmt: &Stmt,
        module: &ModModule,
        hir_module: &mut Module,
        errors: &mut Vec<SmeltError>,
    ) -> bool {
        match stmt {
            // Lowered at each parameter list it is called with.
            Stmt::FunctionDef(func)
                if self.param_spec_of(func).is_some() || self.declare_tuple_function(func) =>
            {
                true
            }
            Stmt::FunctionDef(func) => {
                if !self.is_materialized_decorator_factory(func, module) {
                    match self.specialized_function_defs(func, module) {
                        Ok(item_ids) => hir_module.items.extend(item_ids),
                        Err(err) if self.lowers_per_call(func.name.as_str(), &err) => {}
                        Err(err) => {
                            self.failed_definitions
                                .insert(func.name.as_str().to_owned());
                            if !err.is_cascade() {
                                errors.push(err);
                            }
                        }
                    }
                }
                true
            }
            Stmt::ClassDef(class) => {
                if !self.is_materialized_metaclass_definition(class, module)
                    && let Err(err) = self.class_def(class, module, hir_module)
                {
                    self.failed_definitions
                        .insert(class.name.as_str().to_owned());
                    errors.push(err);
                }
                true
            }
            Stmt::Import(import) => {
                self.import_stmt(import, hir_module);
                true
            }
            Stmt::ImportFrom(import) => {
                self.import_from_stmt(import, hir_module);
                true
            }
            // `__all__` is export metadata; it lowers to nothing.
            _ if is_module_all_assignment(stmt) => true,
            _ if let Some(name) = type_param_declaration_name(stmt) => {
                // Recorded so a parameterised alias can order its parameters.
                if !self.type_param_names.iter().any(|known| known == name) {
                    self.type_param_names.push(name.to_owned());
                }
                true
            }
            // A type alias declares no runtime binding; see
            // `register_type_alias_statement`.
            _ if self.register_type_alias_statement(stmt) => true,
            Stmt::Assign(assign) => match self.constructed_constant_assign(assign, hir_module) {
                Ok(handled) => handled,
                Err(err) => {
                    errors.push(err);
                    true
                }
            },
            _ => false,
        }
    }
}

include!("lowering/module_imports.rs");
// Top-level bindings as module globals.
include!("lowering/module_variables.rs");
include!("lowering/paired_assignments.rs");
// Default parameter values, applied by the callee.
include!("lowering/default_params.rs");
// Host-runtime specialization manifest consumption.
include!("lowering/specialization.rs");
// What names mean in the module that wrote a method.
include!("lowering/written_names.rs");
include!("lowering/imported_definitions.rs");
// Attributes a method stores: the fields a class has without declaring them.
include!("lowering/stored_attributes.rs");
include!("lowering/class.rs");
include!("lowering/class_comparison.rs");
// The methods that answer `==` for classes that write `__eq__`.
include!("lowering/equality_methods.rs");
// `==` of instances whose classes answer it with a method.
include!("lowering/method_comparison.rs");
// `d.keys()` and `d.items()` where Python uses them as sets.
include!("lowering/dict_views.rs");
// Which operand of `a < b` or `a != b` Python asks first.
include!("lowering/operand_order.rs");
// `a + b` and `a += b` where a class of the program answers them.
include!("lowering/operator_methods.rs");
// A method under a second name.
include!("lowering/method_aliases.rs");
// The orders of `@total_ordering`.
include!("lowering/total_ordering.rs");
// The methods that may answer `NotImplemented`.
include!("lowering/declined_operators.rs");
// `type(x) is type(y)` and `type(x) is C`.
include!("lowering/exact_class_tests.rs");
// The builtin `hash()`, and how an instance of a class hashes.
include!("lowering/hashing.rs");
include!("lowering/class_type_params.rs");
include!("lowering/declared_types.rs");
// What the declaration of a type parameter says of it.
include!("lowering/type_param_facts.rs");
// Class-body variables: constants and live class-level storage.
include!("lowering/class_variables.rs");
// The values a class body gives its instances.
include!("lowering/class_defaults.rs");
// What `@dataclass` generates: the constructor and `__repr__`.
include!("lowering/dataclasses.rs");
// What a constructor does with an attribute.
include!("lowering/construction_flow.rs");
// Attributes an instance may be left without.
include!("lowering/unset_attributes.rs");
// Class attributes the program stores: `Square.side = 8.0`.
include!("lowering/live_class_attributes.rs");
include!("lowering/class_call_dispatch.rs");
// Storing an attribute of a union: `v.limit = 1` with `v: C | D`.
include!("lowering/union_containers.rs");
include!("lowering/collection_operators.rs");
include!("lowering/union_stores.rs");
// `type(x).__name__`: the runtime class name.
include!("lowering/type_name.rs");
// Class initializer synthesis helpers.
include!("lowering/class_init.rs");
// Multiple inheritance: MRO lookups, `__init__` as a method.
include!("lowering/multiple_inheritance.rs");
// Properties that stand for an attribute of a class above
include!("lowering/property_overrides.rs");
// `enum.Enum` classes: singleton members, lookup, text.
include!("lowering/enums.rs");
// `IntEnum`: the members of an `Enum` that are also numbers.
include!("lowering/int_enums.rs");
// Function signature and pytest parametrization helpers.
include!("lowering/function.rs");
// Function and method bodies lowered after every module-level declaration.
include!("lowering/deferred_bodies.rs");
include!("lowering/every_error.rs");
include!("lowering/empty_containers.rs");
// The names of a module that it may read before it binds them.
include!("lowering/early_names.rs");
include!("lowering/kept_loop_names.rs");
// Pytest-specific lowering helpers.
include!("lowering/pytest.rs");
// Type annotation lowering helpers.
include!("lowering/types.rs");

include!("lowering/literal_texts.rs");
// Instantiating a generic declaration at one use of it.
include!("lowering/type_bindings.rs");
// What a value of a type parameter with a bound can do.
include!("lowering/type_param_bounds.rs");
include!("lowering/statement.rs");
// Starred assignment targets (`first, *rest = xs`).
include!("lowering/unpacking.rs");
include!("lowering/control_flow.rs");
include!("lowering/narrowing.rs");
include!("lowering/place_uses.rs");
include!("lowering/runtime_protocols.rs");
// Python truth tests (`if xs:`, `not s`, `bool(x)`).
include!("lowering/truthiness.rs");
// Exception classes, `raise` and `try`/`except`.
include!("lowering/exceptions.rs");
// A class of exceptions as a value, and `isinstance` of an exception.
include!("lowering/exception_values.rs");
// The `__context__` of an exception.
include!("lowering/exception_context.rs");
// `with` and `async with`.
include!("lowering/context_managers.rs");
// Match statement and block lowering helpers.
include!("lowering/match.rs");
// Generator functions: `yield` and the generator a call answers.
include!("lowering/generators.rs");
// `any`, `all`, `enumerate` and `zip` resuming a generator object lazily.
include!("lowering/lazy_iteration.rs");

include!("lowering/source_templates.rs");

include!("lowering/stdlib_itertools.rs");
// Literal and base expression lowering helpers.
include!("lowering/literals.rs");
// `{**a, "x": 1}` and `a | b` of dictionaries.
include!("lowering/dict_merge.rs");
include!("lowering/call.rs");
// Collection constructor and list/set/dict helpers.
include!("lowering/list.rs");
// Classes, builtins and methods named as callbacks.
include!("lowering/callable_references.rs");
// The functions of the module `operator`.
include!("lowering/operator_functions.rs");
// Tuples of any length (`*args`, `tuple[T, ...]`).
include!("lowering/any_length_tuples.rs");
// A `range` a program holds.
include!("lowering/range_objects.rs");
include!("lowering/frozen_sets.rs");
// `*xs` and `**d` at a call, and values only their slot types.
include!("lowering/packed_arguments.rs");
// Calls whose argument count only the run tells.
include!("lowering/run_time_calls.rs");
// Those of a function value.
include!("lowering/held_calls.rs");

// Python lambdas and nested `def`s as closures.
include!("lowering/call_instances.rs");
// Functions made concrete for the types of their arguments.
include!("lowering/abstract_slots.rs");
include!("lowering/attributes_by_name.rs");
include!("lowering/argument_instances.rs");
// The same for the methods of a class.
include!("lowering/method_instances.rs");
// Protocols that say how a function is called.
include!("lowering/callable_protocols.rs");
include!("lowering/polymorphic_protocols.rs");
// Functions and methods with `@overload` signatures.
include!("lowering/overloads.rs");
include!("lowering/decorated_functions.rs");
include!("lowering/program_decorators.rs");
include!("lowering/closure.rs");
include!("lowering/nested_functions.rs");
// Generic functions declared inside functions, moved to the module.
include!("lowering/nested_generics.rs");
// Classes generic over a `ParamSpec`.
include!("lowering/param_spec_classes.rs");
include!("lowering/tuple_parameters.rs");
// Numeric/math operation lowering helpers.
include!("lowering/math.rs");
// String formatting and manipulation lowering helpers.
include!("lowering/format.rs");
// `"...".format(...)` on a string literal.
include!("lowering/str_format.rs");
// Map/dict and module-call lowering helpers.
include!("lowering/map.rs");
// Python's `collections` containers (`deque`, `Counter`, `defaultdict`, `OrderedDict`).
include!("lowering/stdlib_py_collections.rs");
// The functions and classes of the library table (`pathlib`, `open`).
include!("lowering/library.rs");
// Values that act when the last name of them goes.
include!("lowering/let_go.rs");
include!("lowering/library_patterns.rs");
// `typing.NamedTuple` classes: tuple indexing, unpacking, `_replace`, `_asdict`.
include!("lowering/named_tuple.rs");
// `typing.TypedDict` classes, written as classes with a field per key.
include!("lowering/typed_dicts.rs");
include!("lowering/typed_dict_uses.rs");
// Member access and constant import lowering helpers.
include!("lowering/member.rs");

include!("lowering/item_methods.rs");
// What a program does with a value of no static type.
include!("lowering/any_operations.rs");
// What may be evaluated before what.
include!("lowering/evaluation_order.rs");
// Type inference, built-in item, and interning helpers.
include!("lowering/type_helpers.rs");
// Validation and module visibility helpers.
include!("lowering/validate.rs");
// `functools`: `reduce`, `partial`, `lru_cache` / `cache`.
include!("lowering/attribute_puts.rs");
include!("lowering/from_keys.rs");
include!("lowering/functools.rs");
