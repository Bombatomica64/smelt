//! TypeScript AST lowering into Smelt HIR.

mod absent_reads;
mod ambient_globals;
mod any_written_locals;
mod arguments_forwarding;
mod asserted_member_read;
mod assertion_views;
mod bigint;
mod body_arena;
mod checker_types;
mod claimed_results;
mod compound_operators;
mod conditional_base;
mod container_classes;
mod declared_arguments;
mod decorators;
mod early_reads;
mod erasure;
mod function_consts;
mod function_names;
mod function_statics;
mod global_destructuring;
mod hoisting;
mod int32;
mod js_text;
mod literal_record_uses;
mod literal_texts;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the crate's context holds it; `pub` here would be an unreachable_pub"
)]
pub(crate) use decls::types_iface::InterfaceAddition;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the crate's context holds it; `pub` here would be an unreachable_pub"
)]
pub(crate) use literal_record_uses::ExportedLiterals;
mod missing_reads;
mod module_vars;
mod namespace_value;
mod narrowing;
mod null_absent;
mod open_array_hint;
mod own_this;
mod param_prelude;
mod peel;
mod postfix_deferral;
mod presence_tested_locals;
mod private_in;
mod promise_resolution;
mod record_reads;
mod resolve;
mod scoped_references;
mod source_facts;
mod specialization;
mod speculation;
pub(in crate::lowering) mod spread_arguments;
mod state;
mod stdlib;
mod stdlib_dispatch;
mod super_method;
mod support;
mod symbol_consts;
mod this_types;
mod to_primitive;
mod tuple_rest;
mod ty;
mod type_args;
mod type_param_owners;
mod type_predicates;
mod typed_spread;
mod unchecked_params;
mod unchecked_returns;
mod union_flat;
mod union_member_read;
mod unset_fields;
use crate::context::AddInitializer;
use std::borrow::Cow;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use support::unknown_kind_from_typeof;

#[expect(
    clippy::redundant_pub_crate,
    reason = "the context holds each module's proofs; `pub` here would be an unreachable_pub"
)]
pub(crate) use self::absent_reads::AssignmentProofs;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module graph reads them; `pub` here would be an unreachable_pub"
)]
pub(crate) use self::{
    function_consts::function_of_const,
    js_text::{js_str_text, number_text, static_name_text},
    stdlib::present_callee::member_text,
    support::module_export_name,
};

use crate::context::{ModuleKey, Rewrites};
use crate::module_graph::{self, ModuleRecord};
use crate::module_references::ModuleReferences;
use crate::module_shapes::{self, ModuleShapes};
use crate::{HirCtx, SmeltError};
use indexmap::IndexMap;
use oxc::allocator::Allocator;
use oxc::ast::ast::{
    Argument, ArrayExpressionElement, AssignmentTarget, BindingPattern, ChainElement, Declaration,
    Expression, ForStatementInit, ForStatementLeft, MethodDefinitionKind, ModuleExportName,
    ObjectPropertyKind, Program, PropertyKey, PropertyKind, SimpleAssignmentTarget, Statement,
    TSAccessibility,
};
use oxc::parser::{ParseOptions, Parser};
use oxc::span::{GetSpan, SourceType};
use oxc::syntax::operator::{BinaryOperator, LogicalOperator, UnaryOperator};
use smelt_hir::{
    BinOp, Body, CaptureMode, Class, ClosureCapture, ConstItem, DictProjectionOp, Expr, ExprKind,
    Field, FileId, Function, FunctionOwner, FunctionType, Item, Language, ListCallbackOp,
    ListSearchOp, Literal, LocalDecl, MethodSig, Module, ModuleId, Param, ParamSig, Pattern,
    PrimitiveCastOp, SetProjectionOp, SourceFile, Span, Stmt, StringPadOp, Type, UnaryOp,
    UnknownKind, Visibility,
};

/// Vitest expectation matchers that can lower to direct HIR checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestMatcher {
    /// `expect(actual).toBe(expected)`.
    Be,
    /// `expect(actual).toEqual(expected)`.
    Equal,
    /// `expect(actual).toStrictEqual(expected)`.
    StrictEqual,
    /// `expect(actual).toContain(expected)`.
    Contain,
    /// `expect(actual).toHaveLength(expected)`.
    HaveLength,
    /// `expect(actual).toHaveProperty(key)`.
    HaveProperty,
    /// `expect(actual).toBeInstanceOf(Ctor)`.
    BeInstanceOf,
    /// `expect(actual).toMatch(string | RegExp)`.
    Match,
    /// `expect(actual).toBeTypeOf("string")`.
    BeTypeOf,
    /// `expect(actual).toBeLessThan(expected)`.
    BeLessThan,
    /// `expect(actual).toBeLessThanOrEqual(expected)`.
    BeLessThanOrEqual,
    /// `expect(actual).toBeGreaterThan(expected)`.
    BeGreaterThan,
    /// `expect(actual).toBeGreaterThanOrEqual(expected)`.
    BeGreaterThanOrEqual,
}

/// Constant expression exported from another TypeScript module.
///
/// Also the value of a const-folded `enum` member ([`EnumFacts`]).
#[derive(Debug, Clone)]
pub struct ConstLiteral {
    /// Literal expression to inline at import use sites.
    literal: Literal,
    /// HIR type of the literal.
    ty: smelt_hir::TypeId,
}

/// What a TypeScript `enum` declaration folds to (`decls/enums.rs`): everything
/// a read of the enum needs, in its own module and in one that imports it.
#[derive(Debug, Clone, Default)]
pub struct EnumFacts {
    /// Each folded member's value, by name.
    members: HashMap<String, ConstLiteral>,
    /// The `(value, member name)` of each numeric member in declaration order:
    /// the reverse mapping of the enum object (`Color[0] === "Red"`).
    reverse_names: Vec<(f64, String)>,
    /// The own properties of the object TypeScript emits for the enum, in
    /// JavaScript's own-key order (see [`ModuleBuilder::enum_object_entries`]);
    /// `None` when a member did not fold.
    object_entries: Option<Vec<(String, Literal)>>,
    /// The enum object's assignments in the order the emitted code runs them,
    /// from which [`Self::object_entries`] is computed: a later declaration of
    /// the same enum continues them.
    assignments: Vec<(String, Literal)>,
    /// Members whose initializer does not fold to a constant (TypeScript's
    /// computed members, `B = s.length`), so a read of one reports that cause
    /// instead of an unresolved name.
    unfolded: Vec<String>,
}

impl ConstLiteral {
    /// Return the JavaScript property-member name this constant would name when
    /// used as a computed key (`{ [K]: v }` / `class C { [K]: T }`).
    ///
    /// JavaScript coerces a computed key to a string member name, so string and
    /// numeric constants resolve to a stable static identifier here. A whole
    /// finite number is rendered without a fractional part (`0` -> "0") to match
    /// the numeric-literal key spelling.
    ///
    /// A `Symbol.for(<description>)` registry symbol also folds: registry symbols
    /// are globally interned by description, so every reference names the same
    /// member. It maps to the stable synthetic spelling shared with
    /// inline `[Symbol.for(...)]` keys via
    /// [`crate::lowering::ty::computed_key_symbols::registry_symbol_key`]. A
    /// *unique* `Symbol(...)` value has fresh identity each time and never folds.
    ///
    /// Boolean/null constants have no well-defined static member spelling for
    /// Smelt's named-field model and return `None`, leaving genuinely dynamic
    /// keys on the runtime-keyed path.
    fn computed_member_name(&self) -> Option<String> {
        match &self.literal {
            Literal::String(value) => Some(value.clone()),
            Literal::Int(value) => Some(value.to_string()),
            // `obj[10n]` reads the property `"10"`: a bigint key is its digits.
            Literal::BigInt(digits) => Some(digits.clone()),
            Literal::Float(value) => Some(number_text(*value)),
            Literal::Symbol(value) => Self::symbol_literal_member_name(value),
            // A key holding a lone surrogate has no Rust field spelling; it stays
            // on the runtime-keyed path.
            Literal::Bool(_)
            | Literal::Undefined
            | Literal::None
            | Literal::Declined
            | Literal::StringUnits(_) => None,
        }
    }

    /// Return the synthetic registry member key when this constant is a
    /// `Symbol.for(<description>)` registry symbol.
    ///
    /// Registry-backed keys are interned verbatim (they are synthetic member
    /// spellings, not source names), so computed-key resolution uses this to
    /// decide whether a folded const key is a symbol key. Returns `None` for
    /// every non-registry-symbol constant.
    fn symbol_registry_name(&self) -> Option<String> {
        match &self.literal {
            Literal::Symbol(value) => Self::symbol_literal_member_name(value),
            _ => None,
        }
    }

    /// Whether this constant is a unique `Symbol(d)`: its folded keys assume
    /// the declaration is evaluated once (see [`Self::unique_symbol_member_name`]).
    pub(in crate::lowering) fn is_unique_symbol(&self) -> bool {
        self.unique_symbol_member_name().is_some()
    }

    /// Return the member key a unique `Symbol(...)` bound to a const names.
    ///
    /// Separate from [`Self::symbol_literal_member_name`] because it is only
    /// sound where the binding is evaluated once; see
    /// `ty::computed_key_symbols::unique_symbol_key`. Only the two
    /// const-resolving computed-key arms consult it.
    fn unique_symbol_member_name(&self) -> Option<String> {
        match &self.literal {
            Literal::Symbol(value) => ty::computed_key_symbols::unique_symbol_key(value),
            _ => None,
        }
    }

    /// Return the synthetic member key a symbol *value* spelling indexes.
    ///
    /// Two spellings fold, for the same reason: they name a globally fixed
    /// symbol. A `Symbol.for(<description>)` registry symbol maps through
    /// `registry_symbol_key`, and a well-known `Symbol.<name>` value maps
    /// through the shared well-known table — so `const s = Symbol.iterator;
    /// ({ [s]: 1 })` declares the very member an inline `[Symbol.iterator]` key
    /// declares. A unique `Symbol('d')` carries a span-tagged spelling and has
    /// fresh identity per evaluation, so it never folds.
    fn symbol_literal_member_name(spelling: &str) -> Option<String> {
        if let Some(description) =
            ty::computed_key_symbols::registry_description_of_symbol_literal(spelling)
        {
            return Some(ty::computed_key_symbols::registry_symbol_key(description));
        }
        ty::computed_key_symbols::well_known_key_of_symbol_literal(spelling)
    }
}

/// Constant collection element visible to nested function bodies.
#[derive(Debug, Clone)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "split lowering modules share this internal type through the private parent module"
)]
pub(crate) struct ConstCollectionItem {
    /// HIR expression template to recreate at each read site.
    value: ConstCollectionValue,
    /// HIR type of the recreated expression.
    ty: smelt_hir::TypeId,
}

/// Reusable collection element value.
#[derive(Debug, Clone)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "split lowering modules share this internal enum through the private parent module"
)]
pub(crate) enum ConstCollectionValue {
    /// A self-contained expression kind with no references to body-local expr ids.
    Expr(ExprKind),
    /// A JavaScript `null` represented as erased unknown.
    UnknownNull,
}

/// Literal collection value visible to nested function bodies in the same module.
#[derive(Debug, Clone)]
pub struct ConstCollection {
    /// Literal elements in source order.
    items: Vec<ConstCollectionItem>,
    /// HIR type of the collection value.
    ty: smelt_hir::TypeId,
    /// Whether the collection should lower as a `Set` instead of an array.
    is_set: bool,
    /// The declaring module-level initializer (`None` until the collection is
    /// registered under a binding). It names the ONE array or set the source
    /// builds, so every read shares its slot (see
    /// `lowering::module_init::identity_slots`).
    site: Option<Span>,
}

/// Optional build-time inputs for TypeScript frontend lowering.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrontendOptions<'manifest> {
    /// Materialized definition-time structure for this source graph.
    pub specialization: Option<&'manifest smelt_specialize::SpecializationManifest>,
    /// Import specifiers in this file that name modules the manifest excludes.
    ///
    /// `[sources] exclude` prunes the dependency closure, so a relative
    /// specifier can name a module that was deliberately left out of the
    /// crate. Such a specifier is not a missing file and not a host package:
    /// it is a scope decision the manifest recorded, and using a *value* from
    /// it has to say so rather than silently erasing the binding. The
    /// transpiler resolves the mapping (it already resolved every import edge)
    /// and passes the specifiers as written so the message can quote them.
    pub excluded_modules: &'manifest [String],
    /// TypeScript 7 checker facts for the whole program (`smelt-ts-types`).
    /// The transpiler always passes them; `None` is for a unit test of
    /// annotation lowering alone.
    ///
    /// Keyed by the same `path` this module is lowered under. Lowering asks it
    /// for the type the checker resolved at a node's span before re-deriving
    /// a type from annotations, so narrowing, inference, evaluated type
    /// operators and the overload a call reaches come from TypeScript itself.
    pub ts_facts: Option<&'manifest smelt_ts_model::TsTypeFacts>,
    /// Whether the TypeScript checker accepted this source; see [`SourceTrust`].
    pub trust: SourceTrust,
}

/// Whether a type checker accepted the source being lowered.
///
/// Lowering takes a few shortcuts that are sound only for a program the
/// checker accepted: an object spread typed as a record writes every required
/// field, for one. A source nothing vouches for is lowered `Unchecked`, and
/// such a shortcut refuses it with a `smelt::ill-typed-source` error instead of
/// producing silently wrong output. The transpiler decides the trust of each
/// file from the checker's report (`smelt build` refuses ill-typed sources
/// unless type errors are explicitly allowed); a direct frontend caller with no
/// checker gets the default, `Unchecked`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "a checker either accepted the source or it did not"
)]
pub enum SourceTrust {
    /// The checker accepted the source: lowering may rely on what it rules out.
    Checked,
    /// Nothing vouches for the source: checked-program shortcuts refuse it.
    #[default]
    Unchecked,
}

/// Materialized specialization data owned by one source module builder.
#[derive(Debug, Clone)]
struct SpecializationData {
    /// Module-local materialized definitions.
    module: smelt_specialize::ModuleRecord,
    /// Shared reference-preserving value graph.
    values: Vec<smelt_specialize::GraphValue>,
    /// Required opaque adapters.
    required_adapters: Vec<smelt_specialize::AdapterRequirement>,
}

/// A function that narrows one argument after it returns successfully.
#[derive(Debug, Clone, Copy)]
struct AssertionNarrowing {
    /// Positional parameter index narrowed by the assertion.
    param_index: usize,
    /// Type proven for that argument.
    target: smelt_hir::TypeId,
}

/// Source value bound into a `test.each` callback parameter.
#[derive(Debug, Clone, Copy)]
enum TableBindingValue<'a> {
    /// A whole row element, used for ordinary identifier parameters.
    Element(&'a ArrayExpressionElement<'a>),
    /// A property expression extracted from an object-literal row.
    ObjectField(&'a Expression<'a>),
}

impl TableBindingValue<'_> {
    /// Source span of the row value, used to order bindings against setup.
    fn source_span(&self) -> oxc::span::Span {
        use oxc::span::GetSpan as _;
        match self {
            Self::Element(value) => value.span(),
            Self::ObjectField(value) => value.span(),
        }
    }
}

/// A JavaScript/TypeScript rest parameter represented as one list argument.
#[derive(Debug, Clone, Copy)]
pub struct RestParam {
    /// Parameter index of the packed rest list in the lowered closure.
    index: usize,
    /// Element type accepted by each extra source-language argument.
    item_ty: smelt_hir::TypeId,
}

/// The parameters of a constructor or method, as its callers see them.
#[derive(Debug, Clone, Default)]
pub struct DeclaredParams {
    /// The parameter types; a rest parameter's is the type of its list.
    pub types: Vec<smelt_hir::TypeId>,
    /// The position of the rest parameter.
    pub rest: Option<usize>,
}

/// A lowered `extends Parent<Args...>` edge kept for lazy interface field lookup.
#[derive(Debug, Clone)]
pub struct InterfaceHeritageRef {
    /// Parent interface symbol.
    parent: smelt_hir::Symbol,
    /// Lowered type arguments supplied to the parent interface.
    args: Vec<smelt_hir::TypeId>,
}

/// A closure expression prepared for a callback-consuming API.
#[derive(Debug, Clone, Copy)]
struct ClosureCallback {
    /// HIR expression id of the closure value.
    expr: smelt_hir::ExprId,
    /// Return type produced by the closure.
    return_ty: smelt_hir::TypeId,
}

impl TestMatcher {
    /// Parse a source matcher name into a supported test matcher.
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "toBe" => Some(Self::Be),
            "toEqual" => Some(Self::Equal),
            "toStrictEqual" => Some(Self::StrictEqual),
            "toContain" => Some(Self::Contain),
            "toHaveLength" => Some(Self::HaveLength),
            "toHaveProperty" => Some(Self::HaveProperty),
            "toBeInstanceOf" => Some(Self::BeInstanceOf),
            "toMatch" => Some(Self::Match),
            "toBeTypeOf" => Some(Self::BeTypeOf),
            "toBeLessThan" => Some(Self::BeLessThan),
            "toBeLessThanOrEqual" => Some(Self::BeLessThanOrEqual),
            "toBeGreaterThan" => Some(Self::BeGreaterThan),
            "toBeGreaterThanOrEqual" => Some(Self::BeGreaterThanOrEqual),
            _ => None,
        }
    }

    /// Return the source API spelling for diagnostics.
    const fn source_name(self) -> &'static str {
        match self {
            Self::Be => "toBe",
            Self::Equal => "toEqual",
            Self::StrictEqual => "toStrictEqual",
            Self::Contain => "toContain",
            Self::HaveLength => "toHaveLength",
            Self::HaveProperty => "toHaveProperty",
            Self::BeInstanceOf => "toBeInstanceOf",
            Self::Match => "toMatch",
            Self::BeTypeOf => "toBeTypeOf",
            Self::BeLessThan => "toBeLessThan",
            Self::BeLessThanOrEqual => "toBeLessThanOrEqual",
            Self::BeGreaterThan => "toBeGreaterThan",
            Self::BeGreaterThanOrEqual => "toBeGreaterThanOrEqual",
        }
    }
}

/// Check whether an actual class field type satisfies an interface field.
fn field_type_satisfies(
    krate: &smelt_hir::Crate,
    actual: smelt_hir::TypeId,
    required: &Field,
) -> bool {
    if actual == required.ty {
        return true;
    }
    if !required.optional {
        return false;
    }
    matches!(
        krate.types.get(required.ty),
        Some(Type::Optional(inner, _)) if *inner == actual
    )
}

/// Parse TypeScript source code and lower it to HIR.
///
/// # Errors
///
/// Returns a vector of errors if parsing or lowering fails.
pub fn to_hir(
    source: &str,
    file_id: FileId,
    ctx: &mut HirCtx,
) -> Result<ModuleId, Vec<SmeltError>> {
    to_hir_with_options(source, file_id, "<memory>", ctx, FrontendOptions::default())
}

/// Parse TypeScript source code from `path` and lower it to HIR.
///
/// # Errors
///
/// Returns a vector of errors if parsing or lowering fails.
pub fn to_hir_with_path(
    source: &str,
    file_id: FileId,
    path: &str,
    ctx: &mut HirCtx,
) -> Result<ModuleId, Vec<SmeltError>> {
    to_hir_with_options(source, file_id, path, ctx, FrontendOptions::default())
}

/// Parse TypeScript source with option-aware specialization inputs.
///
/// # Errors
///
/// Returns parse, specialization, or lowering diagnostics.
pub fn to_hir_with_options(
    source: &str,
    file_id: FileId,
    path: &str,
    ctx: &mut HirCtx,
    options: FrontendOptions<'_>,
) -> Result<ModuleId, Vec<SmeltError>> {
    if is_generated_declaration_file(path, source) {
        return Ok(ctx.krate.push_module(Module::new(
            "main",
            SourceFile {
                path: path.to_owned(),
                language: Language::TypeScript,
                file: file_id,
            },
        )));
    }
    let allocator = Allocator::default();
    let (mut program, shapes) =
        parse_module(&allocator, source, file_id, path, ctx.rewrites(path))?;
    container_classes::declare_container_classes(&program, ctx)?;
    // `import X = A.B` reads `A.B` where its references stand, which is
    // what JavaScript's copy reads when `A.B` is a namespace object.
    let key = ctx.module_key(path);
    let copied_aliases = shapes
        .imported_aliases
        .iter()
        .filter(|(_, dotted)| !ctx.module_graph.names_namespace(&key, dotted))
        .map(|(span, dotted)| {
            (
                *span,
                format!(
                    "`import .. = {dotted}` names a member of another module that is no \
                     namespace: JavaScript copies its value where the statement stands, \
                     which is not lowered yet"
                ),
            )
        });
    let refusals = shapes
        .refusals
        .iter()
        .cloned()
        .chain(copied_aliases)
        .collect::<Vec<_>>();
    if !refusals.is_empty() {
        return Err(refusals
            .into_iter()
            .map(|(span, reason)| {
                SmeltError::unsupported(Span::new(file_id, span.start, span.end), reason)
            })
            .collect());
    }
    let unwritten = link_module(
        &mut program,
        shapes,
        &allocator,
        (source, path),
        ctx,
        options.ts_facts,
    );
    if !unwritten.is_empty() {
        return Err(unwritten
            .into_iter()
            .map(|(span, reason)| {
                SmeltError::internal(Span::new(file_id, span.start, span.end), reason)
            })
            .collect());
    }
    // Arrow-valued fields the whole program never writes are methods.
    ctx.rewrite_own_method_fields(&mut program, &allocator, path);
    // A module's generic function constants are the functions they name.
    function_consts::rewrite_generic_function_consts(&mut program, &allocator);
    // A global taken apart by a pattern is read member by member.
    global_destructuring::name_destructured_globals(&mut program, &allocator);
    // A `var` nested in a module's blocks is one module binding.
    module_vars::hoist_module_vars(&mut program, &allocator, path);

    if let Some((name, span)) = hoisting::duplicate_function_implementation(&program) {
        return Err(vec![SmeltError::ill_typed(
            Span::new(file_id, span.start, span.end),
            format!("duplicate function implementation `{name}` (TypeScript rejects it: TS2393)"),
        )]);
    }
    // `U.y` read before the block declaring `y` ran finds no such property:
    // `undefined` for a value, a `TypeError` for a call, which no typed
    // member models yet.
    if let Some((start, read)) = ctx
        .early_reads
        .absent_members
        .get(&key)
        .and_then(|reads| reads.first_key_value())
    {
        let end = start.saturating_add(u32::try_from(read.len()).unwrap_or(0));
        let message = if ctx.module_graph.names_namespace(&key, read) {
            format!(
                "`{read}` can be read before its first namespace block runs, when it is \
                 still `undefined`; reading a namespace before its declaration is not \
                 lowered yet"
            )
        } else {
            format!(
                "`{read}` can be read before the namespace block that declares it runs, \
                 when the namespace has no such member yet; reading a member before its \
                 declaration is not lowered yet"
            )
        };
        return Err(vec![SmeltError::unsupported(
            Span::new(file_id, *start, end),
            message,
        )]);
    }
    let mut builder = module_builder(source, file_id, path, ctx, options);
    builder.read_program_facts(&program);
    builder.program(&program)
}

/// The vitest API the module `source` at `path` reaches as globals, as the
/// specifiers of an import from `"vitest"` that binds them.
///
/// Empty unless it is a test-tier module, and never a name it imports or
/// declares itself. Lowering treats exactly these names as the test
/// framework's (`describe`, `expect`, ...; `vi` and its Jest spelling `jest`
/// as the mock namespace), so a type checker given them sees the module as
/// Smelt does. `jest` is vitest's `vi` (`vi as jest`).
///
/// A source that does not parse has none.
#[must_use]
pub fn ambient_test_globals(source: &str, path: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(
        &allocator,
        source,
        SourceType::default().with_typescript(true),
    )
    .with_options(ParseOptions::default())
    .parse();
    if !parsed.diagnostics.is_empty()
        || !module_init::test_tier::is_test_tier(path, &parsed.program)
    {
        return Vec::new();
    }
    let imported = parsed
        .program
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::ImportDeclaration(import) => import.specifiers.as_ref(),
            _ => None,
        })
        .flatten()
        .map(|specifier| specifier.local().name.as_str().to_owned())
        .collect::<HashSet<_>>();
    let is_imported = |name: &str| imported.contains(name);
    let mut specifiers =
        module_init::test_tier::ambient_test_builtin_names(&parsed.program, &is_imported)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
    specifiers.extend(
        module_init::test_tier::ambient_mock_namespaces(&parsed.program, &is_imported)
            .into_iter()
            .map(|name| {
                if name == "vi" {
                    name.to_owned()
                } else {
                    format!("vi as {name}")
                }
            }),
    );
    specifiers
}

/// Declarations, for a type checker, of what this frontend models itself.
///
/// That is what it does not read from a package or the lib: `"bun"`'s
/// `int32`, and the typed `JSON.parse<T>`. The text is a declaration script
/// (no imports or exports), so its `interface` merges into the global one.
#[must_use]
pub fn modeled_module_declarations() -> String {
    format!(
        "{}{}",
        int32::BUN_DECLARATION,
        stdlib::json::JSON_PARSE_DECLARATION
    )
}

/// Predeclare TypeScript aliases and class method surfaces before manifest body lowering.
///
/// Dependency cycles through barrel files can otherwise cause a consumer to be
/// lowered before the module that defines an imported alias. This declaration
/// pass preserves the alias's concrete union/generic shape for every member of
/// the cycle without evaluating module bodies or emitting duplicate modules.
///
/// # Errors
///
/// Returns parse diagnostics when the source is not valid TypeScript.
pub fn predeclare_type_declarations_with_path(
    source: &str,
    file_id: FileId,
    path: &str,
    ctx: &mut HirCtx,
) -> Result<(), Vec<SmeltError>> {
    predeclare_type_declarations_with_facts(source, file_id, path, ctx, None)
}

/// [`predeclare_type_declarations_with_path`] with the TypeScript checker's
/// facts for the crate, which the full lowering of the same module reads too.
///
/// A predeclared class method surface is what a module lowered before the
/// class (an import cycle) sees; without the facts an unannotated method's
/// return erased there although the full lowering takes the checker's
/// inferred return (`checker_declaration_return_type`).
///
/// # Errors
///
/// Returns parse diagnostics when the source is not valid TypeScript.
pub fn predeclare_type_declarations_with_facts(
    source: &str,
    file_id: FileId,
    path: &str,
    ctx: &mut HirCtx,
    ts_facts: Option<&smelt_ts_model::TsTypeFacts>,
) -> Result<(), Vec<SmeltError>> {
    predeclare_due_types(source, file_id, path, ctx, ts_facts, |_| true)
}

/// [`predeclare_type_declarations_with_facts`] for the aliases and interfaces
/// whose place in the source `is_due`.
fn predeclare_due_types(
    source: &str,
    file_id: FileId,
    path: &str,
    ctx: &mut HirCtx,
    ts_facts: Option<&smelt_ts_model::TsTypeFacts>,
    is_due: impl Fn(std::ops::Range<u32>) -> bool,
) -> Result<(), Vec<SmeltError>> {
    if is_generated_declaration_file(path, source) {
        return Ok(());
    }
    let allocator = Allocator::default();
    let (mut program, shapes) =
        parse_module(&allocator, source, file_id, path, ctx.rewrites(path))?;
    container_classes::declare_container_classes(&program, ctx)?;
    let mut builder = predeclaring_builder(
        &mut program,
        shapes,
        &allocator,
        (source, file_id, path),
        ctx,
        ts_facts,
    );
    builder.predeclare_class_method_fields(&program);
    builder.predeclare_interface_additions(&program);
    // An alias may name a generic interface declared below it and leave out what
    // that one defaults, so the defaults are read before the aliases, and again
    // after them for a default that names an alias.
    builder.collect_class_type_parameter_defaults(&program);
    builder.predeclare_type_items(&program, is_due);
    // After the aliases: a call signature routinely names one of its own
    // module's aliases (`headers?: HeaderRecord`), and it must lower to the
    // same type the interface's full lowering will give it.
    builder.predeclare_interface_call_signatures(&program);
    // Class type-parameter DEFAULTS have to be readable crate-wide before any
    // body is lowered: a dependency cycle through a barrel file routinely
    // lowers a consumer before the module that declares the class it
    // references, and a reference that omits defaulted trailing type arguments
    // must still take them. See
    // `ModuleBuilder::collect_class_type_parameter_defaults`.
    builder.collect_class_type_parameter_defaults(&program);
    builder.collect_class_constructor_param_types(&program);
    // The aliases lowered above are bindings an importer ordered before this
    // module already names.
    builder.publish_module_bindings(&[]);
    Ok(())
}

/// The builder that predeclares what `program`, the module `source` at `path`,
/// declares.
fn predeclaring_builder<'a, 'ctx>(
    program: &mut Program<'a>,
    shapes: ModuleShapes,
    allocator: &'a Allocator,
    (source, file_id, path): (&str, FileId, &str),
    ctx: &'ctx mut HirCtx,
    ts_facts: Option<&'ctx smelt_ts_model::TsTypeFacts>,
) -> ModuleBuilder<'ctx> {
    // Lowering the module reports a class that cannot be written.
    drop(link_module(
        program,
        shapes,
        allocator,
        (source, path),
        ctx,
        ts_facts,
    ));
    // Arrow-valued fields the whole program never writes are methods.
    ctx.rewrite_own_method_fields(program, allocator, path);
    // A module's generic function constants are the functions they name.
    function_consts::rewrite_generic_function_consts(program, allocator);
    // A global taken apart by a pattern is read member by member.
    global_destructuring::name_destructured_globals(program, allocator);
    // A `var` nested in a module's blocks is one module binding.
    module_vars::hoist_module_vars(program, allocator, path);
    // The predeclaration pass only records type and method surfaces; it never
    // classifies value imports, so it needs no exclusion list.
    let mut builder = ModuleBuilder::new(
        file_id,
        path.to_owned(),
        source.to_owned(),
        ctx,
        None,
        Vec::new(),
    );
    builder.read_program_facts(program);
    builder.ts_facts = ts_facts.filter(|facts| facts.has_file(path));
    // Import provenance first: every surface below may name an imported
    // ambiguous type, and only provenance lets it ask the rename map for the
    // exporting module's rendering (see `predeclare_import_provenance`).
    builder.predeclare_import_provenance(program);
    builder
}

/// Predeclare the members of the classes of `source` that only the checker types
/// before the classes lower ([`ModuleBuilder::predeclare_inferred_members`]).
fn predeclare_inferred_members(
    source: &str,
    file_id: FileId,
    path: &str,
    ctx: &mut HirCtx,
    facts: &smelt_ts_model::TsTypeFacts,
) -> Result<(), Vec<SmeltError>> {
    if is_generated_declaration_file(path, source) || !facts.has_file(path) {
        return Ok(());
    }
    let allocator = Allocator::default();
    let (mut program, shapes) =
        parse_module(&allocator, source, file_id, path, ctx.rewrites(path))?;
    if module_init::declares_inferred_members(&program) {
        let facts = Some(facts);
        predeclaring_builder(
            &mut program,
            shapes,
            &allocator,
            (source, file_id, path),
            ctx,
            facts,
        )
        .predeclare_inferred_members(&program);
    }
    Ok(())
}

/// [`predeclare_type_declarations_with_facts`] for each of `modules` (its path,
/// its source and its file), in the order they lower.
///
/// A type may need one of a module that lowers after its own, by a type-only
/// import or in an import cycle. It is predeclared again once that one is.
///
/// # Errors
///
/// Returns the path of the first module that is not valid TypeScript, with its
/// parse diagnostics.
pub fn predeclare_program_types(
    modules: &[(&str, &str, FileId)],
    ctx: &mut HirCtx,
    ts_facts: Option<&smelt_ts_model::TsTypeFacts>,
) -> Result<(), (String, Vec<SmeltError>)> {
    let order: Vec<ModuleKey> = modules
        .iter()
        .map(|(path, ..)| ctx.module_key(path))
        .collect();
    if let Some(facts) = ts_facts {
        let paths = modules.iter().map(|(path, ..)| *path);
        ctx.module_graph
            .settle_globals(facts, order.iter().zip(paths));
    }
    let rounds = ctx.module_graph.recursive_aliases().rounds_across(&order);
    let most = order.iter().map(|module| rounds.of(module)).max();
    let additions: Vec<(usize, Vec<(ModuleKey, u32)>)> = order
        .iter()
        .enumerate()
        .map(|(place, module)| (place, ctx.module_graph.interfaces_added_to(module)))
        .filter(|(_, targets)| !targets.is_empty())
        .collect();
    let mut predeclare = |place: usize, is_due: &dyn Fn(std::ops::Range<u32>) -> bool| {
        let Some(&(path, source, file_id)) = modules.get(place) else {
            return Ok(());
        };
        predeclare_due_types(source, file_id, path, ctx, ts_facts, is_due)
            .map_err(|errors| (path.to_owned(), errors))
    };
    // First, so that an interface has what other modules add to it wherever it
    // is lowered.
    for &(place, _) in &additions {
        predeclare(place, &|_| false)?;
    }
    for round in 0..most.unwrap_or_default() {
        for (place, module) in order.iter().enumerate() {
            if round < rounds.of(module) {
                predeclare(place, &|due| round < rounds.within(module, due))?;
            }
        }
    }
    // Every type a `declare module` block names is known now, so what it adds is
    // lowered at the right one.
    for &(place, _) in &additions {
        predeclare(place, &|_| false)?;
    }
    for (module, start) in additions.iter().flat_map(|(_, targets)| targets) {
        if let Some(place) = order.iter().position(|known| known == module) {
            predeclare(place, &|due| due.contains(start))?;
        }
    }
    // And so is every type a member of a class can have.
    if let Some(facts) = ts_facts {
        for &(path, source, file_id) in modules {
            predeclare_inferred_members(source, file_id, path, ctx, facts)
                .map_err(|errors| (path.to_owned(), errors))?;
        }
    }
    Ok(())
}

/// Parse the module at `path`. Nothing of it is changed, except that a statement
/// that gives a prototype several members is one per member.
#[expect(
    clippy::redundant_pub_crate,
    reason = "the scan for replaced classes calls it; `pub` here would be an unreachable_pub"
)]
pub(crate) fn parse_as_written<'a>(
    allocator: &'a Allocator,
    source: &'a str,
    path: &str,
) -> oxc::parser::ParserReturn<'a> {
    let source_type = if is_typescript_declaration_path(path) {
        SourceType::d_ts()
    } else {
        SourceType::default().with_typescript(true)
    };
    let mut parsed = Parser::new(allocator, source, source_type)
        .with_options(ParseOptions::default())
        .parse();
    if parsed.diagnostics.is_empty()
        && source.contains(".prototype")
        && (source.contains("defineProperties") || source.contains("assign"))
    {
        crate::prototype_members::split_definitions(&mut parsed.program, allocator);
    }
    parsed
}

/// Parse the TypeScript module `source` at `path`, its declarations in one shape
/// ([`module_shapes`]). `loaded` says what it does with the modules it asks for
/// while it runs.
fn parse_module<'a>(
    allocator: &'a Allocator,
    source: &'a str,
    file_id: FileId,
    path: &str,
    rewrites: Rewrites<'_>,
) -> Result<(Program<'a>, ModuleShapes), Vec<SmeltError>> {
    let mut parsed = parse_as_written(allocator, source, path);
    if parsed.diagnostics.is_empty() {
        let strict = crate::strict_code::StrictCode::of(&parsed, path);
        if let Some(places) = rewrites.untyped {
            crate::untyped_places::read_untyped(&mut parsed.program, places, allocator);
        }
        crate::untyped_declarations::write_any(&mut parsed.program, allocator);
        crate::commonjs_modules::mark_required_calls(&mut parsed.program, allocator);
        if let Some(uses) = rewrites.members {
            crate::prototype_members::rewrite(&mut parsed.program, uses, allocator);
        }
        if let Some(uses) = rewrites.loaded {
            crate::loaded_modules::read_exports(&mut parsed.program, uses, allocator);
        }
        crate::host_classes::read_by_name(&mut parsed.program, allocator);
        crate::type_imports::declare(&mut parsed.program, allocator);
        crate::asserted_targets::unwrap(&mut parsed.program, allocator);
        // A declaration file says `export =` of a value the crate does not have.
        let is_value = !parsed.program.source_type.is_typescript_definition()
            && crate::commonjs_modules::export_the_value(&mut parsed.program, allocator);
        crate::reflect_calls::rewrite(&mut parsed.program, allocator);
        crate::generator_params::bind_at_call(&mut parsed.program, allocator);
        let mut shapes = module_shapes::normalize(&mut parsed.program, allocator);
        shapes.is_value = is_value;
        shapes.strict = strict;
        crate::merged_interfaces::merge(&mut parsed.program, allocator);
        if let Some((replaced, initializers)) = rewrites.replaced {
            crate::replaced_classes::rewrite(
                &mut parsed.program,
                &replaced.other,
                initializers,
                allocator,
            );
        }
        if let Some(copies) = rewrites.copies {
            crate::class_copies::rewrite(&mut parsed.program, copies, allocator);
        }
        return Ok((parsed.program, shapes));
    }
    Err(parsed
        .diagnostics
        .into_iter()
        .map(|error| {
            SmeltError::parse(
                Span::new(file_id, 0, u32::try_from(source.len()).unwrap_or(u32::MAX)),
                error.to_string(),
            )
        })
        .collect())
}

/// Declare what the modules lowered before this one import from it, so an
/// import cycle's first module calls a function that has an item already; see
/// `lowering::module_init::import_cycles`.
///
/// Does nothing for a module no earlier one imports from
/// ([`HirCtx::find_early_declarations`]). Runs once every module's types are
/// predeclared, right before the first module that imports from it lowers.
///
/// # Errors
///
/// Returns the parse errors of `source`, and the errors of a class of it that
/// cannot be declared.
pub fn declare_early_bindings(
    source: &str,
    file_id: FileId,
    path: &str,
    ctx: &mut HirCtx,
    options: FrontendOptions<'_>,
) -> Result<(), Vec<SmeltError>> {
    let key = ctx.module_key(path);
    let Some(early) = ctx.early_declarations.get(&key).cloned() else {
        return Ok(());
    };
    declare_early(&early, (source, path), file_id, ctx, options)
}

/// Declares the class `class` for the copy of a function in another module that is
/// about to be lowered: what it extends is known only now
/// ([`crate::class_copies`]).
fn declare_given_class(
    class: &crate::context::QualifiedExport,
    ctx: &mut HirCtx,
    ts_facts: Option<&smelt_ts_model::TsTypeFacts>,
    trust: SourceTrust,
) {
    let (Some((path, source)), Some(&file_id)) = (
        ctx.given_sources.get(&class.module).cloned(),
        ctx.module_files.get(&class.module),
    ) else {
        return;
    };
    let options = FrontendOptions {
        specialization: None,
        excluded_modules: &[],
        ts_facts,
        trust,
    };
    let names = std::collections::BTreeSet::from([class.name.clone()]);
    // Lowering the module reports a class that cannot be declared.
    drop(declare_early(
        &names,
        (&source, &path),
        file_id,
        ctx,
        options,
    ));
}

/// Declares what `early` names of the module `source` at `path`.
fn declare_early(
    early: &std::collections::BTreeSet<String>,
    (source, path): (&str, &str),
    file_id: FileId,
    ctx: &mut HirCtx,
    options: FrontendOptions<'_>,
) -> Result<(), Vec<SmeltError>> {
    if is_generated_declaration_file(path, source) {
        return Ok(());
    }
    let allocator = Allocator::default();
    let (mut program, shapes) =
        parse_module(&allocator, source, file_id, path, ctx.rewrites(path))?;
    // Lowering the module reports a class that cannot be written.
    drop(link_module(
        &mut program,
        shapes,
        &allocator,
        (source, path),
        ctx,
        options.ts_facts,
    ));
    ctx.rewrite_own_method_fields(&mut program, &allocator, path);
    let mut builder = module_builder(source, file_id, path, ctx, options);
    builder.read_program_facts(&program);
    builder.declare_early_bindings(&program, early)
}

/// The builder that lowers the module at `path`, with what the checker and the
/// manifest say about it.
fn module_builder<'ctx>(
    source: &str,
    file_id: FileId,
    path: &str,
    ctx: &'ctx mut HirCtx,
    options: FrontendOptions<'ctx>,
) -> ModuleBuilder<'ctx> {
    let specialization = specialization::specialization_for_path(path, options.specialization);
    let mut builder = ModuleBuilder::new(
        file_id,
        path.to_owned(),
        source.to_owned(),
        ctx,
        specialization,
        options.excluded_modules.to_vec(),
    );
    builder.adopt_checker_facts(options.ts_facts, options.trust);
    builder
}

/// The slot that runs a `static { .. }` block of a class.
#[derive(Clone, Copy)]
struct StaticBlockSlot {
    /// How many static fields the class declares before the block.
    after_fields: usize,
    /// The block's place.
    span: Span,
    /// The slot, whose initializer is the block.
    item: smelt_hir::ItemId,
}

/// Record the imports and exports of the module at `path` in the module graph,
/// and write its exports as exports of their declarations
/// ([`module_graph::export_declarations`]) and its accesses of declared
/// members by their names ([`module_shapes::name_constant_keys`]). Answers the
/// decorated classes that could not be written, which is an error of Smelt's
/// ([`decorators::call_decorators`]).
fn link_module<'a>(
    program: &mut Program<'a>,
    shapes: ModuleShapes,
    allocator: &'a Allocator,
    (source, path): (&str, &str),
    ctx: &mut HirCtx,
    checker: Option<&smelt_ts_model::TsTypeFacts>,
) -> Vec<decorators::Unwritten> {
    let mut record = ModuleRecord::collect(program, is_typescript_declaration_path(path), shapes);
    let key = ctx.module_key(path);
    if let Some(recorded) = ctx.module_graph.module(&key) {
        record.adopt_graph_facts(recorded);
    }
    crate::commonjs_modules::import_the_required(
        program,
        |specifier| ctx.module_graph.requires_value(&key, specifier),
        allocator,
    );
    crate::global_declarations::place(program, &key, &ctx.module_graph, allocator);
    crate::global_targets::write_members(
        program,
        |name, declared_here| {
            (declared_here || ctx.module_graph.declares_global_value(name))
                && ambient_globals::is_placed_on_global_object(name)
        },
        allocator,
    );
    module_shapes::name_constant_keys(
        program,
        allocator,
        |dotted| ctx.module_graph.names_namespace(&key, dotted),
        |access| checker?.declared_key(path, access.start, access.end),
    );
    let reads = ctx.early_reads.reads.get(&key);
    module_graph::export_declarations(
        program,
        &record,
        // A read in a function of the initializer happens when that function
        // is called (and is checked there), not where the binding is
        // initialized; an initializer that calls one runs code, and stays
        // where it stands for that.
        |init| {
            let span = init.span();
            let functions = module_graph::function_spans(init);
            reads.is_some_and(|reads| {
                reads.keys().any(|(read, _)| {
                    (span.start..span.end).contains(read)
                        && !functions
                            .iter()
                            .any(|function| (function.start..function.end).contains(read))
                })
            })
        },
        allocator,
    );
    if let Some(vars) = ctx.early_reads.vars.get(&key) {
        module_graph::separate_early_vars(program, vars, allocator);
    }
    ctx.module_graph.record(key.clone(), record);
    decorators::call_decorators(
        program,
        allocator,
        (source, path),
        checker,
        ctx.initializers,
        (ctx.replaced_classes.get(&key)).map(|known| &known.same),
    )
}

/// Record what one TypeScript source imports, exports and names statically,
/// crate-wide, before any module body is lowered.
///
/// The transpiler runs this over every source ahead of
/// [`predeclare_type_declarations_with_path`]: which declaration an import
/// names ([`ModuleGraph`](crate::ModuleGraph)) and which member a module-level
/// unique symbol is (`const K = Symbol()`, see `lowering::symbol_consts`) are
/// fixed by the source text, so a module an import cycle lowers early has the
/// same answers as one lowered last. Parse failures record nothing; the real
/// lowering pass reports them.
pub fn record_module_declarations(source: &str, file_id: FileId, path: &str, ctx: &mut HirCtx) {
    if is_generated_declaration_file(path, source) {
        return;
    }
    let declaration_file = is_typescript_declaration_path(path);
    if !declaration_file && source.contains("addInitializer") {
        ctx.initializers = AddInitializer::Named;
    }
    let allocator = Allocator::default();
    let Ok((program, shapes)) = parse_module(&allocator, source, file_id, path, ctx.rewrites(path))
    else {
        return;
    };
    let key = ctx.module_key(path);
    ctx.module_files.insert(key.clone(), file_id);
    ctx.module_graph.record(
        key,
        ModuleRecord::collect(&program, declaration_file, shapes),
    );
    if !declaration_file {
        symbol_consts::record_unique_symbol_consts(&program, file_id, path, ctx);
    }
}

/// Record the members the program gives to the prototypes of built-ins, and what
/// each module of `sources` (path, source, file) does with them
/// (`crate::prototype_members`).
///
/// Every module must be recorded already ([`record_module_declarations`]); one
/// that uses such a member is recorded again, with the function it calls.
pub fn record_prototype_members(
    sources: &[(&str, &str, FileId)],
    ts_facts: Option<&smelt_ts_model::TsTypeFacts>,
    ctx: &mut HirCtx,
) {
    let mut table = crate::prototype_members::PrototypeMembers::default();
    let each = |keys: &mut HirCtx,
                wanted: &dyn Fn(&str, &str) -> bool,
                visit: &mut dyn FnMut(&Program<'_>, &ModuleKey, &str, &str)| {
        for &(path, source, _) in sources {
            let allocator = Allocator::default();
            if !wanted(path, source) || is_generated_declaration_file(path, source) {
                continue;
            }
            let parsed = parse_as_written(&allocator, source, path);
            if parsed.diagnostics.is_empty() {
                let key = keys.module_key(path);
                visit(&parsed.program, &key, path, source);
            }
        }
    };
    each(
        ctx,
        &|path, source| !is_typescript_declaration_path(path) && source.contains(".prototype"),
        &mut |program, key, _, _| table.read_sites(program, key),
    );
    if table.is_empty() {
        return;
    }
    each(ctx, &|_, _| true, &mut |program, _, _, source| {
        table.read_declarations(program, source);
    });
    each(
        ctx,
        &|path, _| !is_typescript_declaration_path(path),
        &mut |program, key, path, _| table.read_uses(program, (key, path), ts_facts),
    );
    table.settle();
    let specifiers: Vec<_> = table
        .specifiers()
        .map(|(specifier, module)| (specifier, module.clone()))
        .collect();
    ctx.prototype_members = table;
    for &(path, source, file_id) in sources {
        let key = ctx.module_key(path);
        if ctx.prototype_members.uses(&key).is_none() {
            continue;
        }
        for (specifier, module) in &specifiers {
            ctx.module_graph
                .resolve_also(key.clone(), specifier.clone(), module.clone());
        }
        record_module_declarations(source, file_id, path, ctx);
    }
}

/// Record what each module of `sources` (path, source, file) does with the
/// namespaces of `loaded`, the paths of the modules some code asks for and the
/// specifiers of the built-in ones (`crate::loaded_modules`).
///
/// Every module must be recorded already ([`record_module_declarations`]); one
/// that uses such a namespace is recorded again, with the import it reads it by.
pub fn record_loaded_modules(
    sources: &[(&str, &str, FileId)],
    loaded: &[&str],
    ts_facts: Option<&smelt_ts_model::TsTypeFacts>,
    ctx: &mut HirCtx,
) {
    if loaded.is_empty() {
        return;
    }
    let mut modules = Vec::new();
    for path in loaded {
        let module = crate::loaded_modules::built_in(path).unwrap_or_else(|| ctx.module_key(path));
        if !modules.contains(&module) {
            modules.push(module);
        }
    }
    let has_built_in = (modules.iter()).any(|key| smelt_stdlib::is_host_module(key.as_str()));
    let mut table = crate::loaded_modules::LoadedModules::new(modules);
    for &(path, source, file_id) in sources.iter().filter(|_| has_built_in) {
        let allocator = Allocator::default();
        if let Ok((program, _)) =
            parse_module(&allocator, source, file_id, path, Rewrites::default())
        {
            table.read_values(&program, path, ts_facts);
        }
    }
    for &(path, source, file_id) in sources {
        let key = ctx.module_key(path);
        let allocator = Allocator::default();
        if !is_typescript_declaration_path(path)
            && !is_generated_declaration_file(path, source)
            && let Ok((program, _)) =
                parse_module(&allocator, source, file_id, path, Rewrites::default())
        {
            table.read_uses(&program, (&key, path), ts_facts, &ctx.module_graph);
        }
    }
    table.name_imports();
    ctx.loaded_modules = table;
    for &(path, source, file_id) in sources {
        let key = ctx.module_key(path);
        if ctx.loaded_modules.uses(&key).is_none() {
            continue;
        }
        for (specifier, module) in ctx.loaded_modules.specifiers() {
            ctx.module_graph
                .resolve_also(key.clone(), specifier, module.clone());
        }
        record_module_declarations(source, file_id, path, ctx);
    }
}

/// Record the classes of `sources` (path, source, file) whose decorators say what
/// stands in their place (`crate::replaced_classes`).
///
/// Every module must be recorded already ([`record_module_declarations`]); one
/// that has such a class is recorded again, as it is written then.
pub fn record_replaced_classes(
    sources: &[(&str, &str, FileId)],
    ts_facts: Option<&smelt_ts_model::TsTypeFacts>,
    ctx: &mut HirCtx,
) {
    let read: Vec<_> = (sources.iter())
        .map(|(path, source, _)| (*path, *source))
        .collect();
    let replaced = crate::ReplacedClasses::find(&read, ts_facts);
    for &(path, source, file_id) in sources {
        if let Some(known) = replaced.of(path) {
            let key = ctx.module_key(path);
            ctx.replaced_classes.insert(key, known.clone());
            record_module_declarations(source, file_id, path, ctx);
        }
    }
}

/// Record the functions of `sources` (path, source, file) that make a class from a
/// class they are given, and the classes each call gives them
/// (`crate::class_copies`).
///
/// Every module must be recorded already ([`record_module_declarations`]); one
/// that has such a function, call or class is recorded again, with what it writes.
pub fn record_class_copies(sources: &[(&str, &str, FileId)], ctx: &mut HirCtx) {
    let allocator = Allocator::default();
    let has_one = sources.iter().any(|(path, source, _)| {
        source.contains("class")
            && !is_typescript_declaration_path(path)
            && crate::class_copies::may_have_copies(
                &parse_as_written(&allocator, source, path).program,
            )
    });
    if !has_one {
        return;
    }
    let mut programs = Vec::new();
    for &(path, source, file_id) in sources {
        if is_typescript_declaration_path(path) || is_generated_declaration_file(path, source) {
            continue;
        }
        let key = ctx.module_key(path);
        if let Ok((program, _)) =
            parse_module(&allocator, source, file_id, path, ctx.rewrites(path))
        {
            programs.push((key, program));
        }
    }
    ctx.class_copies = crate::class_copies::ClassCopies::find(&programs, &ctx.module_graph);
    let specifiers: Vec<_> = (ctx.class_copies.specifiers())
        .map(|(specifier, module)| (specifier, module.clone()))
        .collect();
    for &(path, source, file_id) in sources {
        let key = ctx.module_key(path);
        if ctx.class_copies.of(&key).is_none() {
            continue;
        }
        if ctx.class_copies.names_class_of(&key) {
            let read = (path.to_owned(), source.to_owned());
            ctx.given_sources.insert(key.clone(), read);
        }
        for (specifier, module) in &specifiers {
            ctx.module_graph
                .resolve_also(key.clone(), specifier.clone(), module.clone());
        }
        record_module_declarations(source, file_id, path, ctx);
    }
}

/// Record which bindings the module at `path` reads, for
/// [`HirCtx::find_early_reads`].
pub fn record_module_references(source: &str, file_id: FileId, path: &str, ctx: &mut HirCtx) {
    if is_typescript_declaration_path(path) || is_generated_declaration_file(path, source) {
        return;
    }
    let allocator = Allocator::default();
    // A module that does not parse is reported when it lowers.
    let Ok((program, shapes)) = parse_module(&allocator, source, file_id, path, ctx.rewrites(path))
    else {
        return;
    };
    let namespaces = shapes
        .namespaces
        .iter()
        .filter(|(namespace_path, namespace)| !namespace_path.contains('.') && !namespace.merged)
        .map(|(namespace_path, _)| namespace_path.clone())
        .collect();
    let key = ctx.module_key(path);
    ctx.module_references
        .insert(key, ModuleReferences::collect(&program, namespaces));
}

/// One way the program runs, for [`analyze_program`].
///
/// Evaluating the modules at `roots` (an entry, a test file) runs the bodies of
/// the modules at `order`, in that order (each module's imports first, each
/// module once).
#[derive(Debug, Clone)]
pub struct ProgramRun<'p> {
    /// The paths of the modules the run starts from.
    pub roots: Vec<&'p str>,
    /// The paths of the modules it evaluates, in evaluation order.
    pub order: Vec<&'p str>,
    /// Whether code outside the program can import the roots: an entry, whose
    /// exports are the crate's surface, and not a test file.
    pub public: bool,
}

/// A module evaluated when code asks for it (`import("./m")`), for
/// [`analyze_program`] and [`HirCtx::find_early_reads`].
#[derive(Debug, Clone)]
pub struct LoadedModule<'p> {
    /// The paths of the modules evaluating it evaluates, in evaluation order,
    /// its own last.
    pub order: Vec<&'p str>,
    /// The paths of the modules that can be running meanwhile, each after what
    /// it imports: those that ask for it, directly or through others.
    pub running: Vec<&'p str>,
    /// Whether evaluating it can run one that asks for it.
    pub cyclic: bool,
}

/// Decide what only the whole program says: which reads of a module `var` or
/// uninitialized `let` find it assigned, and what importers do with an exported
/// object literal (`literal_record_uses`).
///
/// One walk of the whole program per run (`absent_reads`), over every
/// TypeScript `(path, source, file)` of the crate. Runs once every module is
/// recorded in the module graph
/// ([`record_module_declarations`](crate::record_module_declarations)), before
/// any module body lowers; a module it does not cover is walked alone when it
/// lowers.
pub fn analyze_program(
    sources: &[(&str, &str, FileId)],
    runs: &[ProgramRun<'_>],
    loaded: &[LoadedModule<'_>],
    ctx: &mut HirCtx,
) {
    let kept: Vec<_> = sources
        .iter()
        .filter(|(path, source, _)| {
            !is_typescript_declaration_path(path) && !is_generated_declaration_file(path, source)
        })
        .collect();
    let allocators: Vec<Allocator> = kept.iter().map(|_| Allocator::default()).collect();
    // A module that does not parse is reported when it lowers.
    let parsed: Vec<_> = kept
        .iter()
        .zip(&allocators)
        .filter_map(|((path, source, file_id), allocator)| {
            let (program, _) =
                parse_module(allocator, source, *file_id, path, ctx.rewrites(path)).ok()?;
            Some((*path, *source, program))
        })
        .collect();
    let modules: Vec<_> = parsed
        .iter()
        .map(|(path, source, program)| absent_reads::ProgramModule {
            key: ctx.module_key(path),
            path: (*path).to_owned(),
            source,
            program,
        })
        .collect();
    let mut keys = |paths: &[&str]| -> Vec<ModuleKey> {
        paths.iter().map(|path| ctx.module_key(path)).collect()
    };
    let public: Vec<ModuleKey> = runs
        .iter()
        .filter(|run| run.public)
        .flat_map(|run| keys(&run.roots))
        .collect();
    let runs: Vec<_> = runs
        .iter()
        .map(|run| absent_reads::ProgramRun {
            roots: keys(&run.roots),
            order: keys(&run.order),
        })
        .collect();
    let loaded: Vec<_> = loaded
        .iter()
        .map(|module| absent_reads::LoadedModule {
            order: keys(&module.order),
            running: keys(&module.running),
            cyclic: module.cyclic,
        })
        .collect();
    ctx.exported_literals = ExportedLiterals::collect(&ctx.module_graph, &modules, &public);
    ctx.assignment_proofs =
        absent_reads::program_proofs(&ctx.module_graph, &modules, &runs, &loaded);
}

/// Scan one TypeScript source for modeled host constructors it reassigns via
/// `globalThis.<Name> = ...` (or `global.` / `self.`, static or computed).
///
/// This is the per-file half of the crate-level host-global override pre-pass:
/// the transpiler unions these results across every source *before* lowering
/// begins, so a write in a spec file activates the dynamic override machinery
/// (presence guards, `new` dispatch, reads) in the predicate module that lowers
/// first. Only names in the modeled host-object registry are recorded; a write
/// to any other `globalThis` member keeps today's behavior. Parse failures
/// yield an empty set so scanning never blocks a build.
#[must_use]
pub fn scan_written_host_globals(source: &str, path: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    if is_generated_declaration_file(path, source) {
        return names;
    }
    let allocator = Allocator::default();
    let source_type = if is_typescript_declaration_path(path) {
        SourceType::d_ts()
    } else {
        SourceType::default().with_typescript(true)
    };
    let parsed = Parser::new(&allocator, source, source_type)
        .with_options(ParseOptions::default())
        .parse();
    if !parsed.diagnostics.is_empty() {
        return names;
    }
    let mut collector = WrittenHostGlobalCollector { names: &mut names };
    oxc::ast_visit::Visit::visit_program(&mut collector, &parsed.program);
    names
}

/// Whether the module `source` at `path` uses a type the library declares for what
/// a decorator is told (`ClassMethodDecoratorContext`).
///
/// Such a name it neither declares nor imports. A source that does not parse uses
/// none.
#[must_use]
pub fn names_decorator_context(source: &str, path: &str) -> bool {
    const CONTEXT: &str = "DecoratorContext";
    if !source.contains(CONTEXT) {
        return false;
    }
    let allocator = Allocator::default();
    let source_type = if is_typescript_declaration_path(path) {
        SourceType::d_ts()
    } else {
        SourceType::default().with_typescript(true)
    };
    let parsed = Parser::new(&allocator, source, source_type)
        .with_options(ParseOptions::default())
        .parse();
    oxc::semantic::SemanticBuilder::new()
        .build(&parsed.program)
        .semantic
        .scoping()
        .root_unresolved_references()
        .keys()
        .any(|name| name.ends_with(CONTEXT))
}

/// Scan one TypeScript source for a use of an operation that sets an object
/// integrity level: `Object.freeze`, `Object.seal`, `Object.preventExtensions`
/// or `Reflect.preventExtensions`, called or read as a value.
///
/// The per-file half of the crate-level pre-pass behind
/// `HirCtx::sets_integrity_levels`: a module that freezes an object can hand
/// it to another module that writes it, which must then guard the write.
/// Parse failures answer `false`, so scanning never blocks a build.
#[must_use]
pub fn scan_sets_integrity_levels(source: &str, path: &str) -> bool {
    if is_generated_declaration_file(path, source) || is_typescript_declaration_path(path) {
        return false;
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(
        &allocator,
        source,
        SourceType::default().with_typescript(true),
    )
    .with_options(ParseOptions::default())
    .parse();
    if !parsed.diagnostics.is_empty() {
        return false;
    }
    let mut collector = IntegrityLevelCollector { found: false };
    oxc::ast_visit::Visit::visit_program(&mut collector, &parsed.program);
    collector.found
}

/// Finds a member read of an integrity-level setter (`Object.freeze`).
struct IntegrityLevelCollector {
    /// Whether one was found.
    found: bool,
}

impl<'a> oxc::ast_visit::Visit<'a> for IntegrityLevelCollector {
    fn visit_static_member_expression(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'a>,
    ) {
        if let Expression::Identifier(object) = &member.object
            && matches!(
                (object.name.as_str(), member.property.name.as_str()),
                ("Object", "freeze" | "seal" | "preventExtensions")
                    | ("Reflect", "preventExtensions")
            )
        {
            self.found = true;
        }
        oxc::ast_visit::walk::walk_static_member_expression(self, member);
    }
}

/// Scan one TypeScript source for code that makes an iterator of its own.
///
/// That is a `yield`, or the name `iterator` (`[Symbol.iterator]`, `const {
/// iterator } = Symbol`). `Map` and `Set` count too: a walk of one sees what is
/// added and removed on the way, so it is stepped as well.
///
/// The per-file half of the crate-level pre-pass behind
/// `HirCtx::makes_iterators`. Parse failures answer `false`, so scanning never
/// blocks a build.
#[must_use]
pub fn scan_makes_iterators(source: &str, path: &str) -> bool {
    let named = ["yield", "iterator", "asyncIterator", "Map", "Set"]
        .into_iter()
        .any(|name| source.contains(name));
    if !named || is_generated_declaration_file(path, source) || is_typescript_declaration_path(path)
    {
        return false;
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(
        &allocator,
        source,
        SourceType::default().with_typescript(true),
    )
    .with_options(ParseOptions::default())
    .parse();
    if !parsed.diagnostics.is_empty() {
        return false;
    }
    let mut collector = IteratorCollector { found: false };
    oxc::ast_visit::Visit::visit_program(&mut collector, &parsed.program);
    collector.found
}

/// Finds a `yield`, the name `iterator` or `asyncIterator` read, declared or
/// written as a key, or the constructor of a `Map` or a `Set`, whose walk sees what
/// the loop changes.
struct IteratorCollector {
    /// Whether one was found.
    found: bool,
}

impl<'a> oxc::ast_visit::Visit<'a> for IteratorCollector {
    fn visit_yield_expression(&mut self, _: &oxc::ast::ast::YieldExpression<'a>) {
        self.found = true;
    }

    fn visit_identifier_name(&mut self, name: &oxc::ast::ast::IdentifierName<'a>) {
        self.found |= is_iterator_symbol(&name.name);
    }

    fn visit_identifier_reference(&mut self, name: &oxc::ast::ast::IdentifierReference<'a>) {
        self.found |= matches!(name.name.as_str(), "Map" | "Set");
    }

    fn visit_string_literal(&mut self, literal: &oxc::ast::ast::StringLiteral<'a>) {
        self.found |= is_iterator_symbol(&js_str_text(literal.value));
    }
}

/// Whether `name` is that of a well-known symbol an iterator is looked for under.
fn is_iterator_symbol(name: &str) -> bool {
    matches!(name, "iterator" | "asyncIterator")
}

/// Return whether an assignment-target member names a reassigned modeled host
/// global (`globalThis.<Name>` / `global.<Name>` / `self.<Name>`, static or a
/// string-literal computed key), yielding the modeled host constructor name.
fn assignment_target_host_global_name<'a>(
    target: &'a AssignmentTarget<'a>,
) -> Option<Cow<'a, str>> {
    let (object, property) = match target {
        AssignmentTarget::StaticMemberExpression(member) if !member.optional => {
            (&member.object, Cow::Borrowed(member.property.name.as_str()))
        }
        AssignmentTarget::ComputedMemberExpression(member) if !member.optional => {
            let Expression::StringLiteral(key) = &member.expression else {
                return None;
            };
            (&member.object, js_str_text(key.value))
        }
        _ => return None,
    };
    let Expression::Identifier(base) = object else {
        return None;
    };
    if !ambient_globals::is_global_alias_name(base.name.as_str()) {
        return None;
    }
    (smelt_stdlib::host_object_by_class(&property).is_some()).then_some(property)
}

/// Scan one TypeScript source for the type names it declares at its top level and
/// in its namespaces (`Shop.Order`), across every type-level kind: `class`,
/// `interface`, `type` alias and `enum`.
///
/// The crate-level half lives in the transpiler, which unions these across
/// every source before lowering begins and hands back a rename for any name
/// declared by more than one module (see `HirCtx::type_renames`). Doing it as
/// a pre-pass rather than during lowering is what makes the answer independent
/// of lowering order: whether `Node` is ambiguous cannot depend on which module
/// happens to lower first.
///
/// Every kind is scanned by ONE list because a type name is crate-unique across
/// all of them, not per kind: the generated Rust puts a class's struct, an
/// interface's struct, an alias's structural struct and an enum in the same
/// namespace, so two modules declaring `Context` collide whether or not they
/// spelled it the same way. Hono is the case that forced it —
/// `reg-exp-router/node.ts` exports `interface Context { varIndex: number }`
/// while `context.ts` exports `class Context<E, P, I>`, and reads of the
/// interface's field landed on the class struct (437 `E0609`, 222 `E0107` in
/// the whole crate).
///
/// A class EXPRESSION and a declaration nested inside a function or a test
/// closure are deliberately skipped: none is nameable from another module, so
/// none can collide across modules, and each already has its own disambiguation (`anonymous_class_name`,
/// `enter_test_suite_class_scope`). Parse
/// failures yield an empty list so scanning never blocks a build.
#[must_use]
pub fn scan_declared_type_names(source: &str, path: &str) -> ScannedTypeNames {
    if is_generated_declaration_file(path, source) {
        return ScannedTypeNames::default();
    }
    let allocator = Allocator::default();
    // The spans name no file: only the names are read.
    let Ok((program, shapes)) =
        parse_module(&allocator, source, FileId(0), path, Rewrites::default())
    else {
        return ScannedTypeNames::default();
    };
    let record = ModuleRecord::collect(&program, is_typescript_declaration_path(path), shapes);
    let mut mentioned = HostClassCollector::default();
    oxc::ast_visit::Visit::visit_program(&mut mentioned, &program);
    mentioned.names.retain(|name| !record.binds_name(name));
    ScannedTypeNames {
        declared: record.declared_type_names(),
        host_classes: mentioned.names,
    }
}

/// What [`scan_declared_type_names`] reads of a module.
#[derive(Debug, Default)]
pub struct ScannedTypeNames {
    /// The types it declares.
    pub declared: Vec<DeclaredTypeName>,
    /// The host's classes it names (`Map`, `Error`), as values or as types: a
    /// class another module declares by such a name is another class.
    pub host_classes: HashSet<String>,
}

/// Collects the host class names a program mentions.
#[derive(Default)]
struct HostClassCollector {
    /// The names.
    names: HashSet<String>,
}

impl<'a> oxc::ast_visit::Visit<'a> for HostClassCollector {
    fn visit_identifier_reference(&mut self, reference: &oxc::ast::ast::IdentifierReference<'a>) {
        let name = reference.name.as_str();
        if smelt_stdlib::typescript_stdlib_class(name).is_some()
            || smelt_stdlib::instance_of_rule(name).is_some()
        {
            self.names.insert(name.to_owned());
        }
    }
}

/// A type a module declares, as [`scan_declared_type_names`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredTypeName {
    /// The path it is declared by (`Shop.Order`).
    pub path: String,
    /// Whether it is a global of the program: the modules that declare one by
    /// this path declare one type.
    pub is_global: bool,
}

/// AST collector for `globalThis.<HostName> = ...` writes anywhere in a program.
///
/// Walking continues into nested nodes so writes inside function/method bodies,
/// `beforeAll` hooks, and nested test closures are all recorded.
struct WrittenHostGlobalCollector<'names> {
    /// Accumulates each modeled host constructor name written via `globalThis`.
    names: &'names mut HashSet<String>,
}

impl<'a> oxc::ast_visit::Visit<'a> for WrittenHostGlobalCollector<'_> {
    fn visit_assignment_expression(&mut self, assign: &oxc::ast::ast::AssignmentExpression<'a>) {
        if let Some(name) = assignment_target_host_global_name(&assign.left) {
            self.names.insert(name.into_owned());
        }
        oxc::ast_visit::walk::walk_assignment_expression(self, assign);
    }
}

/// Return whether a declaration file was generated by Smelt itself.
fn is_generated_declaration_file(path: &str, source: &str) -> bool {
    is_typescript_declaration_path(path) && source.starts_with(smelt_hir::TS_STUB_HEADER)
}

/// Return whether a path names a TypeScript declaration file.
fn is_typescript_declaration_path(path: &str) -> bool {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            let name = name.to_ascii_lowercase();
            name.ends_with(".d.ts") || name.ends_with(".d.mts") || name.ends_with(".d.cts")
        })
}

/// What a [`ModuleBuilder`] is lowering, where that changes what it emits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Items, and anything else not named below.
    Items,
    /// The module body's own statements, which run once, and not a replay of
    /// them in a test.
    ModuleBody,
    /// A class that is only declared: its members get items with signatures
    /// and no bodies (`module_init::class_shells`).
    ClassShell,
}

/// What an initializer is lowered for (see
/// `ModuleBuilder::initializer_lowering`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum InitializerLowering {
    /// Its value.
    Value,
    /// Its type alone.
    TypeOnly,
}

/// How an empty object type literal (`{}`) lowers (see
/// `ModuleBuilder::empty_literal_lowering`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EmptyLiteralLowering {
    /// The open type every non-nullish value satisfies, as the source means it.
    OpenType,
    /// The zero-field record struct: the checker's type of an empty object
    /// literal, one JavaScript object of known, empty, layout.
    NoFieldRecord,
}

/// How text that spells a checker type names the list a shared tuple is stored
/// as: `__SmeltSharedTuple<[A, B]>`.
const SHARED_TUPLE: &str = "__SmeltSharedTuple";

/// Where a type is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TypeOrigin {
    /// In the module being lowered.
    Module,
    /// In text that spells a checker type: its spans are not the module's.
    Respelled,
}

/// Builder for lowering TypeScript module to HIR.
///
/// Accumulates scoping information, items, and local variables during module construction.
struct ModuleBuilder<'ctx> {
    /// File ID for error reporting.
    file_id: FileId,
    /// Source path for module metadata.
    path: String,
    /// This module's key in the crate-wide export tables.
    module_key: ModuleKey,
    /// Where each early read starts that the expression or statement being lowered
    /// has checked; see `early_reads`.
    checked_early_reads: HashSet<module_graph::ReadPlace>,
    /// Which reads of this module's `var`s and uninitialized `let`s find them
    /// assigned (`absent_reads`).
    assignment_proofs: AssignmentProofs,
    /// The reads of a module `var` or uninitialized `let` not proven assigned
    /// whose consumer has not yet handled the absent value
    /// (`Self::module_global_read`), by span start, span end and expression,
    /// with their refusals.
    unproven_reads: HashMap<(u32, u32, u32), SmeltError>,
    /// Whether this module is in the test tier (`is_test_tier_program`). Set
    /// before any body is lowered.
    test_tier_module: bool,
    /// Source text for diagnostics and spelled-out spans.
    source: String,
    /// The member calls being dispatched, innermost last.
    receiver_frames: Vec<stdlib::call_dispatch::ReceiverFrame>,
    /// One slot per call being lowered, innermost last: the receiver its
    /// owned-member probe lowered and kept (see
    /// [`stdlib::call_dispatch::KeptReceiver`]).
    kept_receivers: Vec<Option<stdlib::call_dispatch::KeptReceiver>>,
    /// The built-in iterators made where a constant is declared and iterated
    /// at the constant's one use, by where that use starts: the constant holds
    /// the collection (`Self::collection_iterated_once`).
    iterated_constants: HashMap<u32, Expr>,
    /// The `enum` whose member initializers are being folded, with the members
    /// folded so far: while it is set, a bare member name (`AB = A | B`) and a
    /// qualified self-reference (`AB = F.A | F.B`) inside any foldable
    /// initializer resolve to those values, as TypeScript's constant enum
    /// expressions do (`decls/enums.rs`).
    enum_folding_scope: Option<(String, HashMap<String, ConstLiteral>)>,
    /// What the builder is lowering: see [`Stage`].
    stage: Stage,
    /// The items added while something is only declared, each with the name it is
    /// declared by (`module_init::class_shells`).
    only_declared: Vec<(String, smelt_hir::ItemId)>,
    /// The bindings of this module an early read checks whose marker the
    /// module body has not set yet (`lowering::early_reads`).
    unmarked_bindings: std::collections::BTreeSet<String>,
    /// What each `enum` declared so far folds to, by its symbol: the
    /// declarations of one enum share it and merge into one object
    /// (`enum E { A } enum E { B = 1 }`), while an enum of an inner scope that
    /// reuses the name is a symbol of its own.
    enums_by_symbol: HashMap<oxc::semantic::SymbolId, std::rc::Rc<EnumFacts>>,
    /// Declarations and reads of this module, from its AST.
    source_facts: source_facts::SourceFacts,
    /// Which unannotated literal bindings of this module may lower to a
    /// record struct, from the uses of each binding.
    literal_record_uses: literal_record_uses::LiteralRecordUses,
    /// How an empty object type literal (`{}`) lowers. `NoFieldRecord` only
    /// while an unannotated literal binding is retyped from the checker
    /// (`checker_record_type`), whose respelling writes `{}` solely for an
    /// empty object literal spelled in place (the binding itself or a
    /// property value of it). Everywhere else `{}` is the open type every
    /// non-nullish value satisfies.
    empty_literal_lowering: EmptyLiteralLowering,
    /// The object types and intersections of this module on the cycle of a
    /// recursive alias, by where they start and end (`crate::recursive_aliases`).
    recursive_literals: HashMap<(u32, u32), crate::recursive_aliases::RecursiveLiteral>,
    /// The checker types that lowered to the whole of a union, by the type and the
    /// union (`checker_types::fewer_arms`): a later read of that type is not
    /// narrowed either. Only where no type parameter is in scope.
    unnarrowed_reads: HashSet<(smelt_ts_model::TsTypeId, smelt_hir::TypeId)>,
    /// Where the type being lowered is written.
    type_origin: TypeOrigin,
    /// The types of the crate that text being lowered names, where it spells a
    /// checker type.
    spelled_declarations: checker_types::SpelledDeclarations,
    /// The intersections of records being combined, outermost first
    /// (`lowering::ty::annotations::record_intersections`).
    open_intersections: Vec<ty::OpenIntersection>,
    /// Values of literal bindings that keep their dictionary for a key-set
    /// use, by the source span of the value, each with the binding's own
    /// record type: such a value is lowered as that record wherever it lands
    /// in a record slot (`kept_map_literal_record`), so the dictionary is
    /// adopted by one record and every record slot views that record.
    literal_adoptions: HashMap<(u32, u32), smelt_hir::TypeId>,
    /// Mutable reference to the HIR context.
    ctx: &'ctx mut HirCtx,
    /// Per-body local state: name bindings, `Date`-identity and explicit-`any`
    /// facts, callable-local property writes, local callbacks, hoisted local
    /// function items, and the flow-narrowing stack.
    ///
    /// Owns the body-scoping and last-write-wins invariants documented on
    /// [`state::local_scope::LocalScope`].
    scope: state::local_scope::LocalScope,
    /// Typed top-level mutable bindings visible from nested function bodies.
    module_globals: HashMap<String, smelt_hir::TypeId>,
    /// Names introduced by an ambient (`declare`) value declaration.
    ///
    /// An ambient declaration contributes a TYPE and nothing else: the host
    /// already provides the binding, so the module must not materialize one.
    /// The names are tracked separately from [`Self::module_globals`] (which
    /// still carries their declared type) so a read can consult the host /
    /// ambient-global resolution path FIRST and only fall back to the declared
    /// type when the target profile models no such global.
    ambient_value_declarations: HashSet<String>,
    /// `TypeOnly` while an initializer is lowered only for its type
    /// (`unannotated_global_type`), before the module's bindings have their
    /// slots: a binding it reads answers its recorded type.
    initializer_lowering: InitializerLowering,
    /// Module-level `let`/`var` bindings lifted to mutable globals, mapped to
    /// their HIR item id. Reads of these names lower to `GlobalGet` and writes
    /// to `GlobalSet` instead of the const-inline or local-assignment paths.
    mutable_global_items: HashMap<String, smelt_hir::ItemId>,
    /// Declared and imported items (functions, classes, interfaces).
    items: HashMap<String, smelt_hir::ItemId>,
    /// Class shapes visible to this module: items, fields, methods, bases,
    /// index-signature value types, lexically scoped type symbols, and the
    /// pending / constructor-function name sets.
    ///
    /// Owns the constructor-function invariant documented on
    /// [`state::class_registry::ClassRegistry`].
    classes: state::class_registry::ClassRegistry,
    /// Interface shapes visible to this module: items, heritage clauses, call and
    /// construct signatures, index-signature value types, and the pending /
    /// locally-lowered name sets.
    ///
    /// Owns the registration invariant documented on
    /// [`state::interface_registry::InterfaceRegistry`].
    interfaces: state::interface_registry::InterfaceRegistry,
    /// Type-level surface: structural alias fields, callable intersection
    /// fields, callable-object aliases, the active namespace path, and the
    /// generic type-parameter scopes.
    ///
    /// Owns the paired type-parameter stack invariant documented on
    /// [`state::type_scope::TypeScope`].
    types: state::type_scope::TypeScope,
    /// Currently processing class name, if any.
    current_class: Option<String>,
    /// The classes around the current place, innermost last, for the private
    /// names they declare ([`private_in`]).
    private_scopes: Vec<private_in::PrivateScope>,
    /// The object a private static is used on that was tested to be its class, by
    /// its place, with the name of the class (`private_in`).
    tested_private_class: Option<(oxc::span::Span, String)>,
    /// What `this` names in a type annotation, inside a class ([`this_types`]).
    this_type: Option<this_types::ThisType>,
    /// The class whose static field initializer is being lowered, if any.
    ///
    /// JavaScript evaluates a static initializer with `this` bound to the
    /// class being defined: always that class, never a subclass (a subclass
    /// runs its own initializers with its own `this`). So inside one, `this`
    /// IS the class name, and `this.count` / `this.make()` lower exactly like
    /// `Box.count` / `Box.make()` (`ModuleBuilder::static_class_receiver`).
    /// A static METHOD does not set this: its `this` is the receiver of the
    /// call, which may be a subclass.
    static_initializer_class: Option<String>,
    /// The class (registry key and symbol) whose STATIC METHOD body is being
    /// lowered, when its `this` is the receiver class of the call: a
    /// non-generic class with module-global statics. `this.count`,
    /// `this.count = v`, `this.m()`, `new this()` and `this` itself lower to
    /// `ExprKind::StaticDispatch` on that receiver (codegen's
    /// `static_receiver`), so `Sub.bump()` running `Base.bump` reaches `Sub`.
    static_method_this: Option<(String, smelt_hir::Symbol)>,
    /// The setter behind each member of `super` lowered so far, by the
    /// member's span, with the receiver it runs on
    /// (`ModuleBuilder::super_store`).
    super_setters: HashMap<Span, (Expr, Expr)>,
    /// The `static { .. }` blocks of each class lowered in this module, in
    /// declaration order: each is a unit-typed module slot whose one-time
    /// initializer is the block, touched where the class definition runs, in
    /// source order with the static field initializers
    /// (`ModuleBuilder::touch_class_static_initializers`).
    class_static_blocks: HashMap<smelt_hir::ItemId, Vec<StaticBlockSlot>>,
    /// What the slots of the class being lowered hold (`lowering::decorators`).
    decorated_slots: decorators::SlotTypes,
    /// The per-evaluation class whose members are being lowered, if any: its
    /// constructor takes the frame, its methods and its frame's methods bind
    /// the class name to it.
    lowering_evaluation_statics: Option<decls::evaluation_statics::EvaluationStatics>,
    /// The context of the function body being lowered: async-ness, return
    /// type, generator types, `arguments` arity, statement sink, postfix-update
    /// mode and specialization receiver.
    ///
    /// Owns the one-body-one-context invariant documented on
    /// [`state::fn_ctx::FnCtx`]; nested bodies are entered only through
    /// `with_fn_ctx`.
    fn_ctx: state::fn_ctx::FnCtx,
    /// AST receivers (by node address) of the array-method calls currently
    /// being lowered.
    ///
    /// A regex match value is a JavaScript array, so `m.indexOf('', 1)` or
    /// `m.slice(1)` is an array method on it. While such a call is lowered its
    /// receiver node is listed here, and [`Self::expression`] lowers that node
    /// to the match's array view (see [`Self::match_array_view`]) instead of
    /// the bare match value, so every array-method rule sees an ordinary list.
    /// Keyed by the node's address because the address identifies exactly the
    /// one receiver node; nested calls push and pop their own entries.
    array_view_receivers: Vec<usize>,
    /// AST nodes answered by a temporary instead of being lowered:
    /// `(node address, temporary, type the read is asserted to)`.
    ///
    /// While an entry is pushed, [`Self::expression`] answers that node with
    /// a read of the temporary at the entry's type. Two users: an optional
    /// builtin call (`f()?.join(",")`) evaluates its receiver once into a
    /// temporary and lowers the call with the receiver narrowed to its
    /// present type (`ModuleBuilder::optional_builtin_receiver_call`); and a
    /// constructor-function field typed from its writes reads `this.<field>`
    /// at an assumed type to reach a fixed point
    /// (`ModuleBuilder::constructor_function_field_type`).
    pinned_nodes: Vec<(usize, smelt_hir::LocalId, smelt_hir::TypeId)>,
    /// How many plain links of an optional chain were lowered on an erased
    /// value so far (`stdlib::optional_call`).
    erased_chain_receivers: usize,
    /// Optional erased calls being lowered (by node address), so the call
    /// re-lowered inside its present arm is not claimed again
    /// (`optional_erased_receiver_call`).
    claimed_optional_calls: Vec<usize>,
    /// Set for the one `function_expression_value` call that lowers a class
    /// METHOD reassigned through `this` (`ClassFieldInit::Method`): that body
    /// keeps the instance's typed `this`, where a `function` expression gets
    /// its own (`own_this`). Cleared by the call it applies to.
    keep_enclosing_this: bool,
    /// Number of vitest asymmetric matchers (`expect.any`, `expect.arrayContaining`,
    /// ...) lowered so far in this module.
    ///
    /// A matcher is a VALUE, so it can sit anywhere inside an expected value —
    /// nested in an object literal, in an array, as one argument of
    /// `toHaveBeenCalledWith`. Its presence is what decides whether a deep
    /// equality matcher compares structurally or asks the matcher; comparing the
    /// counter before and after lowering one operand answers that exactly,
    /// without re-walking the argument's syntax looking for the spelling.
    asymmetric_matchers_lowered: usize,
    /// What the module tests for presence: the locals widened to
    /// `T | undefined` for it, and the reads that keep their absent case; see
    /// `presence_tested_locals`.
    presence_tests: presence_tested_locals::PresenceTests,
    /// Binding span starts of locals whose elements are written with an `any`
    /// value, which hold erased elements; see `any_written_locals`.
    any_written_bindings: HashSet<u32>,
    /// Span starts of the functions that return such a local by name, whose
    /// declared return type widens the same way.
    any_written_returns: HashSet<u32>,
    /// Span starts of the generic function types a declaration returns whose
    /// type parameters it took as its own (`ty/annotations/callables.rs`,
    /// `push_hoisted_return_type_params`): lowering one resolves them there. A
    /// name of such a type is the type given.
    hoisted_return_signatures: HashMap<u32, Option<smelt_hir::TypeId>>,
    /// Span starts of the parameters of functions defined in an object
    /// literal cast `as any`, which accept any value; see `unchecked_params`.
    unchecked_params: HashSet<u32>,
    /// Span starts of the arguments a function holds as callbacks with an
    /// untyped parameter (`...funcs: ((...args: any[]) => any)[]`), whatever its
    /// overload says of them.
    open_callback_arguments: HashSet<u32>,
    /// Those of them in a call that takes an open record (`HirCtx::closed_records`), and what
    /// a promise calls, by span start, with the signature they are called at.
    open_record_callbacks: HashMap<u32, FunctionType>,
    /// Function span start to the `Function.prototype.name` that function
    /// reports; see `function_names`.
    function_names: HashMap<u32, String>,
    /// What the types this module declares require; see `assertion_views`.
    required_members: assertion_views::RequiredMembers,
    /// Where the objects of the `?.` reads are; see `claimed_results`.
    optional_receivers: HashSet<(u32, u32)>,
    /// Expressions whose value only the caller of a generic function says the type of
    /// (`get<string>("name")` of a `get<T>(key: string): T`).
    claimed_by_caller: HashSet<Span>,
    /// Names of the local `function` declarations whose OWN body is currently
    /// being lowered, innermost last.
    ///
    /// A function cannot name itself as a value from inside its own body: the
    /// closure would have to capture the value being constructed, which needs a
    /// self-referential capture Smelt does not have. `this instanceof wrapper`
    /// read from inside `wrapper` (the JavaScript idiom for "was I invoked with
    /// `new`?") is the shape that asks for it, so
    /// [`Self::instanceof_expression`] consults this stack instead of emitting a
    /// reference the body cannot resolve.
    defining_local_functions: Vec<String>,
    /// Whether the test being lowered counts its assertions (`expect.assertions`).
    test_counts_assertions: bool,
    /// The test plan of this module's tests and suite hooks; see
    /// [`testing::TestPlanBuilder`].
    test_plan: testing::TestPlanBuilder,
    /// Whether lowering may index erased unknown metadata, and why; see
    /// [`state::lowering_mode::UnknownIndexAccess`].
    unknown_index_access: state::lowering_mode::UnknownIndexAccess,
    /// Provenance of source names this module did not declare: value,
    /// type-only and namespace imports, test builtins, and `globalThis`
    /// aliases.
    ///
    /// See [`state::import_scope::ImportScope`] for what it does and does not
    /// guarantee about those sets.
    imports: state::import_scope::ImportScope,
    /// Bindings holding one of two classes; see `conditional_base`.
    conditional_bases: HashMap<String, conditional_base::ConditionalBase>,
    /// Classes lowered once per arm of such a binding; see `conditional_base`.
    conditional_classes: HashMap<String, conditional_base::ConditionalClass>,
    /// The name the next class declaration takes instead of its own; set while
    /// one arm of a conditional class is lowered.
    forced_class_name: Option<String>,
    /// The label an unlabelled `break` inside the `switch` being lowered
    /// targets: when that `switch` lowers to a HIR `Match` and holds a
    /// `break` below its case's top level (inside an `if`, a `try`, a block),
    /// or lowers to a `===` chain and holds any `break` of its own. Such a
    /// `break` leaves the switch, not the enclosing loop
    /// (`switch_break_label`). Cleared while a loop is lowered, where `break`
    /// is that loop's.
    switch_break_label: Option<smelt_hir::Symbol>,
    /// Object constants that act as namespace-like API surfaces, each with its
    /// entries in source order.
    object_namespaces:
        crate::context::Published<HashMap<String, IndexMap<String, smelt_hir::ItemId>>>,
    /// Folded constant values visible to this module: literals, `enum` members,
    /// `RegExp` literals, object constants, collections and object-value
    /// projections.
    ///
    /// Owns the single-kind and import-rebinding invariants documented on
    /// [`state::const_registry::ConstRegistry`].
    consts: state::const_registry::ConstRegistry,
    /// Named-function signature knowledge: overloads, rest parameters, hoisted
    /// forward signatures, and the assertion / predicate narrowing tables.
    ///
    /// Owns the overload-ordering and implementation-shadowing invariants
    /// documented on [`state::function_registry::FunctionRegistry`].
    functions: state::function_registry::FunctionRegistry,
    /// Materialized final definitions for this source module.
    specialization: Option<SpecializationData>,
    /// Value imports awaiting host-module classification.
    ///
    /// Filled while the import statements are read and drained once, right
    /// after the last of them, by
    /// `ModuleBuilder::classify_pending_host_imports`. The two-phase shape
    /// exists because the decision depends on the module as a whole (a test
    /// module keeps the erased binding), which is not known until every import
    /// has been seen.
    pending_host_imports: Vec<PendingHostImport>,
    /// Imports of this module's own bindings (`import m from "./self"`) whose
    /// declaration has no item yet, bound as soon as it has one
    /// (`ModuleBuilder::bind_declared_self_imports`).
    pending_self_imports: Vec<(crate::context::QualifiedExport, String)>,
    /// The function items holding this module's overload bodies
    /// (`decls/overload_bodies.rs`), joined to the module's items when it is
    /// finished.
    overload_body_items: Vec<smelt_hir::ItemId>,
    /// The module slots declared as views of a claim that turned out to have the type
    /// claimed, with it (`claimed_results`); the reads lowered before learn it when the
    /// module is finished.
    settled_slots: HashMap<smelt_hir::ItemId, smelt_hir::TypeId>,
    /// The return the instance being lowered claims and the one it keeps
    /// (`decls/overload_bodies.rs`): a type in its body that evaluates to the
    /// first is the second.
    kept_return: Option<(smelt_hir::TypeId, smelt_hir::TypeId)>,
    /// How to lower the instances of this module's generic functions that are
    /// asked for and not settled (`decls/overload_bodies.rs`).
    waiting_instances:
        HashMap<smelt_hir::instances::InstanceId, decls::overload_bodies::RequestedBody>,
    /// The overloaded functions whose overloads may still get no body of their
    /// own, with their names and overloads.
    waiting_overloads: Vec<(smelt_hir::ItemId, String, Vec<crate::OverloadSignature>)>,
    /// The instances that the function being lowered calls and that are not
    /// settled; `None` where nothing lowers it again once they are.
    instance_wants: Option<decls::overload_bodies::Wanted>,
    /// What each `T[K]` is in the body being lowered (`ty/bound_access.rs`).
    named_accesses: Vec<ty::bound_access::NamedAccess>,
    /// The parameters of that body that are keys of a type parameter, with its name
    /// (`ty/bound_access.rs`).
    key_parameters: HashMap<String, String>,
    /// Whose body is being lowered.
    lowered: decls::overload_bodies::LoweredBody,
    /// The items a function expression was lifted to: each belongs to the body
    /// it is written in, and goes with it.
    lifted_functions: HashSet<smelt_hir::ItemId>,
    /// What the function declaration lowered last calls and is not settled, and
    /// the erasures recorded for it.
    unsettled_calls: (decls::overload_bodies::Wanted, std::ops::Range<usize>),
    /// The generic functions of this module that can have instances.
    own_generics: HashSet<smelt_hir::ItemId>,
    /// Import specifiers naming modules the manifest excluded from the crate.
    ///
    /// Consulted by `classify_pending_host_imports`; see
    /// [`FrontendOptions::excluded_modules`].
    excluded_modules: Vec<String>,
    /// TypeScript 7 checker facts covering this module, if the checker ran;
    /// see [`FrontendOptions::ts_facts`] and `lowering/checker_types.rs`.
    ts_facts: Option<&'ctx smelt_ts_model::TsTypeFacts>,
    /// Whether the checker accepted this source; see [`SourceTrust`].
    trust: SourceTrust,
    /// How deep inside a type annotation lowering currently is.
    ///
    /// Bun's `int32` is an int32 only as the WHOLE type of a slot; nested in
    /// another type it is a `number`. `ts_type_to_hir` is re-entered for every
    /// nested type, so depth `0` is exactly the whole-type position. See
    /// `lowering::int32`.
    int32_type_depth: usize,
    /// What the annotation being lowered does with an indexed access over a
    /// type parameter: [`IndexedAccessMode::Defer`] only while a signature's
    /// return is lowered for its callers (`ty/deferred_index.rs`).
    indexed_access_mode: ty::deferred_index::IndexedAccessMode,
    /// Arrow parameter lists (by source span) whose rest parameter is a
    /// fixed-width tuple, with that tuple type; see `lowering::tuple_rest`.
    tuple_rest_arrows: HashMap<(u32, u32), smelt_hir::TypeId>,
    /// Owner path of every type parameter in this module, keyed by the
    /// parameter's span start (see `type_param_owners`): a type parameter's
    /// identity is its declaring item, not its declaration site.
    type_param_owners: HashMap<u32, type_param_owners::TypeParamOwner>,
    /// The type a TYPE ASSERTION gives the call it wraps
    /// (`differenceBy(..) as T[]`), keyed by the call's span so only THAT
    /// call (not one nested in its callee or arguments) reads it. A callee
    /// type parameter the arguments leave unbound takes its instantiation
    /// from it (see `bind_from_asserted_return`).
    asserted_call_return: Option<(oxc::span::Span, smelt_hir::TypeId)>,
    /// The type of the place the name being lowered is read for, keyed by where the
    /// name starts: what a generic function read there is an instance at, where the
    /// checker, for which that place is generic too, says none.
    expected_of_name: Option<(u32, smelt_hir::TypeId)>,
    /// Innermost source node being lowered, where an erasure decision is
    /// recorded when its site has no finer span; see `lowering::erasure`.
    erasure_anchor: Span,
}

/// One value import whose module resolved to no source item.
#[derive(Debug, Clone)]
struct PendingHostImport {
    /// Module specifier as written in source.
    module: String,
    /// Exported name (`"default"` for a default import).
    imported: String,
    /// Local binding the importer sees.
    local: String,
}

/// Concrete types active while lowering a generator body.
#[derive(Debug, Clone, Copy)]
struct GeneratorYieldAccumulator {
    /// Type exposed by each `yield` suspension point.
    yield_ty: smelt_hir::TypeId,
    /// Type accepted from the caller when the suspension is resumed.
    next_ty: smelt_hir::TypeId,
    /// Whether delegated iterators may use the async iterator protocol.
    is_async: bool,
}

// The lowering builder is split into child modules declared below.
mod callbacks;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the context holds the evaluation statics; `pub` here would be an unreachable_pub"
)]
pub(crate) mod decls;
mod expr;
mod guards;
mod host_override;
mod module_init;
mod new_expr;
mod stmt;
mod testing;

impl ModuleBuilder<'_> {
    /// Whether the statements being lowered are the module body's own.
    fn in_module_body(&self) -> bool {
        self.stage == Stage::ModuleBody
    }

    /// Whether the class being lowered is only declared.
    fn declaring_class(&self) -> bool {
        self.stage == Stage::ClassShell
    }
}
