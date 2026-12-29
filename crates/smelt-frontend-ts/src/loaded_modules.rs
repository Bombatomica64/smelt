//! Modules evaluated when code asks for them: `import("./m")`, `require("./m")`,
//! and an `import m = require("./m")` that stands after code that runs.
//!
//! # The rule
//!
//! A module has one namespace object, however code gets to it. So where the
//! checker gives an expression the type of such a module's namespace, a member
//! read off it is a read of the export itself, live, whatever the expression:
//!
//! ```ts
//! const m = await import("./m");
//! m.count;                                  // import#0.count
//! import("./m").then((m) => m.area(2));     // (m) => import#0.area(2)
//! const { Shape } = await import("./m");    // new Shape() is new import#0.Shape()
//! ```
//!
//! `import#0` is an `import * as` of the module added to the program, which
//! evaluates nothing. Classes, generic functions and reassigned bindings then
//! work as through any namespace import. The promise gives the namespace once
//! the module is evaluated, so such a read asks no evaluation marker, unless an
//! import of the namespace has it before
//! ([`ModuleGraph::takes_namespace`]).
//!
//! What passes from hand to hand is a value without content that stands for the
//! namespace (`lowering::namespace_value`). Where the object itself is wanted
//! (`Object.keys(m)`, `{ ...m }`, an argument of another type) it is the
//! namespace of `import#0` used as a value, with the limits stated there.
//!
//! A promise, a function or a collection that holds the namespace can go where
//! one of another type is wanted too (`const load: () => Promise<Page> = () =>
//! import("./page")`). What it holds has to be the object then, wherever it
//! comes from, so all that passes from hand to hand for such a module has its
//! members ([`LoadedModules::is_object`]).
//!
//! # `require`
//!
//! `require("./m")` gives the namespace itself, so its members, and those of a
//! constant bound to it, are read off the import the same way, after what
//! evaluates the module. The checker types it `any`, so it is found by its
//! syntax. A module with an `export =` is its value: `import#0.default`.
//!
//! # A built-in module
//!
//! `import("node:path")` is the same with a module Smelt has in Rust
//! ([`smelt_stdlib::host_module`]): its members are read off an import too, and
//! there is nothing to evaluate. Where such a module says `export =` of one
//! value, that value's type is the namespace's.

#![expect(
    clippy::redundant_pub_crate,
    reason = "parsing and linking a module call it; `pub` here would be an unreachable_pub"
)]

use std::collections::{BTreeSet, HashMap, HashSet};

use oxc::allocator::{Allocator, Box as ArenaBox, Vec as ArenaVec};
use oxc::ast::AstKind;
use oxc::ast::ast::{
    Argument, ArrowFunctionBody, ArrowFunctionExpression, AssignmentExpression, AssignmentTarget,
    BinaryExpression, BindingIdentifier, BindingPattern, ChainElement, Declaration, Expression,
    ExpressionStatement, FormalParameters, Function, FunctionBody, IdentifierName,
    IdentifierReference, ImportDeclaration, ImportDeclarationSpecifier, ImportExpression,
    ImportNamespaceSpecifier, ImportOrExportKind, ImportPhase, ObjectPattern, ObjectProperty,
    ObjectPropertyKind, Program, PropertyDefinition, ReturnStatement, Statement, StringLiteral,
    TSType, TSTypeAnnotation, TSTypeQuery, TSTypeQueryExprName, VariableDeclaration,
    VariableDeclarationKind, VariableDeclarator,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc::semantic::{NodeId, Semantic, SemanticBuilder, SymbolId};
use oxc::span::{GetSpan, Span};
use oxc::syntax::operator::BinaryOperator;
use oxc::syntax::scope::ScopeFlags;
use smelt_ts_model::model::{TsSignature, TsSymbolRef};
use smelt_ts_model::{AskedBy, TsTypeFacts, TsTypeId, TsTypeKind};

use crate::ModuleGraph;
use crate::context::ModuleKey;
use crate::declared_types::same_file;
use crate::lowering::{js_str_text, static_name_text};

/// What the name of every added namespace import starts with. No source name
/// holds a `#`.
const PREFIX: &str = "import#";

/// Whether `path`, a name or a dotted path, starts at the namespace of a module
/// that code asked for.
pub(crate) fn is_loaded_namespace(path: &str) -> bool {
    path.starts_with(PREFIX)
}

/// `path` without the added import it is read through: `late` for
/// `import#0.late`.
pub(crate) fn export_name(path: &str) -> &str {
    match path.split_once('.') {
        Some((import, name)) if is_loaded_namespace(import) => name,
        _ => path,
    }
}

/// Whether `import` evaluates its module where it stands: a `require`
/// (`commonjs_modules`).
pub(crate) fn evaluates_here(import: &ImportExpression<'_>) -> bool {
    import.phase.is_some()
}

/// What asks for the module of `import`.
pub(crate) fn asked_by(import: &ImportExpression<'_>) -> AskedBy {
    if evaluates_here(import) {
        AskedBy::Require
    } else {
        AskedBy::Import
    }
}

/// Whether `import` is a `require` whose module is the value wanted, not only
/// evaluated.
pub(crate) fn gives_required(import: &ImportExpression<'_>) -> bool {
    import.phase == Some(ImportPhase::Source)
}

/// What `expression` requires, when it is a `require` that gives its module.
fn required<'e, 'a>(expression: &'e Expression<'a>) -> Option<&'e ImportExpression<'a>> {
    match expression.get_inner_expression() {
        Expression::ImportExpression(import) if gives_required(import) => Some(import),
        _ => None,
    }
}

/// The start and end of a node.
type Place = (u32, u32);

/// The place of `node`.
fn place(node: &impl GetSpan) -> Place {
    let span = node.span();
    (span.start, span.end)
}

/// The modules some code of the crate asks for, and where each module of the
/// crate holds their namespaces.
#[derive(Debug, Default)]
pub(crate) struct LoadedModules {
    /// The modules asked for: `import#0` is the first.
    modules: Vec<ModuleKey>,
    /// The types of the built-in ones among them that are one value.
    values: Vec<(TsSymbolRef, usize)>,
    /// What each module does with their namespaces.
    uses: HashMap<ModuleKey, NamespaceUses>,
    /// Those a `require` gives the namespace of, and no `import(..)`.
    required: BTreeSet<usize>,
    /// Those whose namespace goes, inside a promise, a function or a
    /// collection, where a value of another type is wanted.
    objects: BTreeSet<usize>,
}

impl LoadedModules {
    /// The table for `modules`, with no uses yet.
    pub(crate) fn new(modules: Vec<ModuleKey>) -> Self {
        Self {
            modules,
            values: Vec::new(),
            uses: HashMap::new(),
            required: BTreeSet::new(),
            objects: BTreeSet::new(),
        }
    }

    /// The modules asked for.
    pub(crate) fn modules(&self) -> &[ModuleKey] {
        &self.modules
    }

    /// Which of the modules asked for `module` is.
    fn position(&self, module: &ModuleKey) -> Option<usize> {
        self.modules.iter().position(|key| key == module)
    }

    /// Whether some code asks for `module`.
    pub(crate) fn contains(&self, module: &ModuleKey) -> bool {
        self.modules.contains(module)
    }

    /// Whether what passes from hand to hand for the namespace of `module` has
    /// its members; see the module docs.
    pub(crate) fn is_object(&self, module: &ModuleKey) -> bool {
        self.position(module)
            .is_some_and(|index| self.objects.contains(&index))
    }

    /// The module whose namespace the added import `name` is, when only
    /// `require` gives it.
    pub(crate) fn required_by_name(&self, name: &str) -> Option<&ModuleKey> {
        let index = name.strip_prefix(PREFIX)?.parse().ok()?;
        self.modules
            .get(index)
            .filter(|_| self.required.contains(&index))
    }

    /// The name of the import added for `module`.
    pub(crate) fn import_name(&self, module: &ModuleKey) -> Option<String> {
        self.position(module)
            .map(|index| format!("{PREFIX}{index}"))
    }

    /// The module asked for whose namespace `symbol` is the type of.
    fn namespace_of(&self, symbol: &TsSymbolRef) -> Option<&ModuleKey> {
        // The checker names a declared module by its quoted specifier. What an
        // `import(..)` makes of one that is a value has that name in full only.
        let declared = [&symbol.name, &symbol.qualified_name]
            .into_iter()
            .find_map(|name| built_in(name.strip_prefix('"')?.strip_suffix('"')?));
        if let Some(module) = declared {
            return self.modules.iter().find(|key| **key == module);
        }
        // And a module of the program by its quoted path.
        if !symbol.name.starts_with('"') {
            let (_, index) = self.values.iter().find(|(value, _)| value == symbol)?;
            return self.modules.get(*index);
        }
        let file = &symbol.declaration.as_ref()?.file;
        self.modules.iter().find(|key| same_file(file, key))
    }

    /// The module asked for whose namespace a value of the type `kind` is.
    pub(crate) fn namespace_typed(&self, kind: &TsTypeKind) -> Option<&ModuleKey> {
        match kind {
            TsTypeKind::Object(object) => self.namespace_of(object.symbol.as_ref()?),
            TsTypeKind::Named { symbol, .. } => self.namespace_of(symbol),
            _ => None,
        }
    }

    /// The module asked for that `specifier` names in `importer` when `by` asks.
    fn asked_for(
        &self,
        graph: &ModuleGraph,
        importer: &ModuleKey,
        (specifier, by): (&str, AskedBy),
    ) -> Option<usize> {
        let module = graph
            .resolve_specifier(importer, specifier, by)
            .or_else(|| built_in(specifier))?;
        self.position(&module)
    }

    /// Record the types of the built-in modules that are one value, as `facts`
    /// give them to each `typeof import(..)` of `program`, the module at `path`.
    /// A class is left out: what has its type is most often the class itself.
    pub(crate) fn read_values(
        &mut self,
        program: &Program<'_>,
        path: &str,
        facts: Option<&TsTypeFacts>,
    ) {
        let mut found = BuiltInTypes(Vec::new());
        found.visit_program(program);
        for (module, span) in found.0 {
            let ty = facts.and_then(|facts| facts.type_node_at(path, span.start, span.end));
            let symbol = match ty.map(|ty| &ty.kind) {
                Some(TsTypeKind::Object(object)) if object.construct_signatures.is_empty() => {
                    object.symbol.clone()
                }
                Some(TsTypeKind::Named { symbol, .. }) => Some(symbol.clone()),
                _ => None,
            };
            if let (Some(symbol), Some(index)) = (symbol, self.position(&module))
                && self.namespace_of(&symbol).is_none()
            {
                self.values.push((symbol, index));
            }
        }
    }

    /// Each module asked for, with the specifier its added import names it by.
    pub(crate) fn specifiers(&self) -> impl Iterator<Item = (String, &ModuleKey)> {
        self.modules
            .iter()
            .enumerate()
            .map(|(index, module)| (specifier(index, module.as_str()), module))
    }

    /// What `module` does with the namespaces, if anything.
    pub(crate) fn uses(&self, module: &ModuleKey) -> Option<&NamespaceUses> {
        self.uses.get(module)
    }

    /// Record what `program`, the module `key` at `path`, does with the
    /// namespaces, as `facts` type it.
    pub(crate) fn read_uses(
        &mut self,
        program: &Program<'_>,
        (key, path): (&ModuleKey, &str),
        facts: Option<&TsTypeFacts>,
        graph: &ModuleGraph,
    ) {
        let semantic = SemanticBuilder::new()
            .with_build_nodes(true)
            .build(program)
            .semantic;
        let mut reader = UseReader {
            types: NamespaceTypes {
                modules: self,
                facts,
                path,
            },
            graph,
            key,
            semantic: &semantic,
            returned: Vec::new(),
            expected: HashMap::new(),
            settled: HashSet::new(),
            converted: BTreeSet::new(),
            uses: NamespaceUses::default(),
        };
        reader.visit_program(program);
        let (uses, converted) = (reader.uses, reader.converted);
        self.objects.extend(converted);
        self.required.extend(uses.asked.difference(&uses.promised));
        if !uses.held.is_empty() || !uses.asked.is_empty() {
            self.uses.insert(key.clone(), uses);
        }
    }

    /// Once every module is read: name the imports each one needs. What builds
    /// the namespace of a module for a promise reads it by an import too.
    pub(crate) fn name_imports(&mut self) {
        let Self {
            modules,
            uses,
            objects,
            required,
            ..
        } = self;
        for promised in uses.values().flat_map(|uses| &uses.promised) {
            required.remove(promised);
        }
        uses.retain(|_, uses| {
            let held = uses.held.values().map(|held| held.module());
            let built = uses.asked.intersection(objects).copied();
            let values = uses.values.values().copied();
            let named: BTreeSet<usize> = held.chain(built).chain(values).collect();
            uses.imports = named
                .into_iter()
                .filter_map(|index| Some((index, specifier(index, modules.get(index)?.as_str()))))
                .collect();
            !uses.imports.is_empty()
        });
    }
}

/// The specifier of the import added for the module `index` at `path`. It ends
/// as the path does, which names the namespace's struct. A built-in module is
/// known by its own.
fn specifier(index: usize, path: &str) -> String {
    if smelt_stdlib::is_host_module(path) {
        return path.to_owned();
    }
    format!("{PREFIX}{index}{path}")
}

/// The built-in module `specifier` names, by the first of its names.
pub(crate) fn built_in(specifier: &str) -> Option<ModuleKey> {
    let module = smelt_stdlib::host_module(specifier)?;
    module.specifiers.first().copied().map(ModuleKey::built_in)
}

/// Finds each `typeof import(..)` of a built-in module, and where it stands.
struct BuiltInTypes(Vec<(ModuleKey, Span)>);

impl<'a> Visit<'a> for BuiltInTypes {
    fn visit_ts_type_query(&mut self, query: &TSTypeQuery<'a>) {
        if let TSTypeQueryExprName::TSImportType(import) = &query.expr_name
            && import.qualifier.is_none()
            && let Some(module) = built_in(&js_str_text(import.source.value))
        {
            self.0.push((module, query.span));
        }
        walk::walk_ts_type_query(self, query);
    }
}

/// `text` in Pascal case, as a type name starts.
pub(crate) fn pascal_name(text: &str) -> String {
    let mut pascal = String::new();
    let mut upper = true;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            if upper {
                pascal.push(ch.to_ascii_uppercase());
            } else {
                pascal.push(ch);
            }
            upper = false;
        } else {
            upper = true;
        }
    }
    if pascal.is_empty() || pascal.starts_with(|ch: char| ch.is_ascii_digit()) {
        pascal.insert_str(0, "Module");
    }
    pascal
}

/// The name of the type that stands for the namespace of `module`:
/// `ShapesModule` for `src/shapes.ts` and `src/shapes/index.ts`.
pub(crate) fn stand_in_name(module: &ModuleKey) -> String {
    let mut parts = module.as_str().rsplit('/');
    let stem = |part: &str| part.split('.').next().unwrap_or_default().to_owned();
    let file = parts.next().map_or_else(String::new, stem);
    let named = if file == "index" {
        parts.next().map_or(file, stem)
    } else {
        file
    };
    format!("{}Module", pascal_name(&named))
}

/// What a `require` gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Required {
    /// The namespace of the module.
    Namespace,
    /// The value of its `export =`.
    Value,
}

/// Which namespace an expression holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// That of a module.
    Namespace(usize),
    /// That of a module, `null` or `undefined`.
    OrAbsent(usize),
}

impl Held {
    /// The module, by position.
    const fn module(self) -> usize {
        match self {
            Self::Namespace(module) | Self::OrAbsent(module) => module,
        }
    }
}

/// Where a module holds the namespaces of modules code asks for.
#[derive(Debug, Default)]
pub(crate) struct NamespaceUses {
    /// Each expression and parameter pattern that holds one.
    held: HashMap<Place, Held>,
    /// The expressions among them whose object is wanted, not only a member of
    /// it.
    objects: HashSet<Place>,
    /// Those a `require` gives where nothing says which type is wanted: `any`, as
    /// the checker has it.
    erased: HashSet<Place>,
    /// Each reference to a name destructured off a namespace that is a second
    /// name of the export, with the export's name.
    renamed: HashMap<Place, (usize, String)>,
    /// The destructured names those references are to, by where each is
    /// declared.
    second_names: HashSet<u32>,
    /// Each `require` that gives the value of an `export =`.
    values: HashMap<Place, usize>,
    /// The names read off a module that it does not export, with the module.
    missing: HashSet<(usize, String)>,
    /// The modules the module asks for.
    asked: BTreeSet<usize>,
    /// Those of them an `import("./m")` asks for.
    promised: BTreeSet<usize>,
    /// The namespace imports to add, by module, with their specifiers.
    imports: Vec<(usize, String)>,
}

/// Reads which types are namespaces of the modules asked for.
struct NamespaceTypes<'f> {
    /// The modules asked for.
    modules: &'f LoadedModules,
    /// The checker's types, when it ran.
    facts: Option<&'f TsTypeFacts>,
    /// The path of the module read.
    path: &'f str,
}

impl NamespaceTypes<'_> {
    /// The structure of the type `id`.
    fn kind(&self, id: TsTypeId) -> Option<&TsTypeKind> {
        self.facts?.types.get(id).map(|ty| &ty.kind)
    }

    /// The namespace a value of the type `id` is.
    fn held_by(&self, id: TsTypeId) -> Option<Held> {
        match self.kind(id)? {
            TsTypeKind::Union { members, .. } => {
                let mut found = None;
                for member in members {
                    match self.kind(*member)? {
                        TsTypeKind::Undefined | TsTypeKind::Null | TsTypeKind::Void => {}
                        _ => match (self.held_by(*member)?, found) {
                            (Held::Namespace(module), None) => found = Some(module),
                            _ => return None,
                        },
                    }
                }
                found.map(Held::OrAbsent)
            }
            kind => {
                let module = self.modules.namespace_typed(kind)?;
                self.modules.position(module).map(Held::Namespace)
            }
        }
    }

    /// The type of the node at `span`.
    fn type_at(&self, span: Span) -> Option<TsTypeId> {
        self.facts?.type_id_at(self.path, span.start, span.end)
    }

    /// The namespace the node at `span` is.
    fn held_at(&self, span: Span) -> Option<Held> {
        self.held_by(self.type_at(span)?)
    }

    /// Whether a value of the type `from` has to be converted to be one of the
    /// type `to`, because one of them holds the namespace of `module` where the
    /// other holds something else. A type `depth` levels further inside is not
    /// looked at.
    fn converts(&self, from: TsTypeId, to: TsTypeId, module: usize, depth: usize) -> bool {
        let Some(depth) = depth.checked_sub(1).filter(|_| from != to) else {
            return false;
        };
        let (Some(source), Some(target)) = (self.kind(from), self.kind(to)) else {
            return false;
        };
        let inner = |given, taken| self.converts(given, taken, module, depth);
        // Nothing is converted for a type to come, nor for a value to drop.
        if matches!(
            target,
            TsTypeKind::TypeParameter { .. }
                | TsTypeKind::Deferred(_)
                | TsTypeKind::Void
                | TsTypeKind::Undefined
        ) {
            return false;
        }
        if let TsTypeKind::Union { members, .. } = source {
            return members.iter().any(|member| inner(*member, to));
        }
        if let TsTypeKind::Union { members, .. } = target {
            return members.iter().all(|member| {
                matches!(
                    self.kind(*member),
                    Some(TsTypeKind::Undefined | TsTypeKind::Null | TsTypeKind::Void)
                ) || inner(from, *member)
            }) && self.mentions(from, module, depth);
        }
        let namespaces = [self.held_by(from), self.held_by(to)]
            .map(|held| held.is_some_and(|held| held.module() == module));
        if namespaces.contains(&true) {
            return namespaces != [true, true];
        }
        match (source, target) {
            (
                TsTypeKind::Array { element: given, .. },
                TsTypeKind::Array { element: taken, .. },
            ) => inner(*given, *taken),
            (
                TsTypeKind::Named {
                    symbol: own,
                    type_arguments: given,
                    ..
                },
                TsTypeKind::Named {
                    symbol: other,
                    type_arguments: taken,
                    ..
                },
            ) if given.len() == taken.len()
                && (own == other || (is_promise(own) && is_promise(other))) =>
            {
                (given.iter().zip(taken)).any(|(argument, wanted)| inner(*argument, *wanted))
            }
            (TsTypeKind::Object(given), TsTypeKind::Object(taken)) => {
                let signatures = given.call_signatures.iter().zip(&taken.call_signatures);
                let mut properties = taken.properties.iter().filter_map(|property| {
                    let own = given
                        .properties
                        .iter()
                        .find(|own| own.name == property.name)?;
                    Some((own.ty, property.ty))
                });
                let indexed = taken.index_signatures.iter().any(|index| {
                    given
                        .properties
                        .iter()
                        .any(|own| inner(own.ty, index.value))
                });
                indexed
                    || properties.any(|(own, wanted)| inner(own, wanted))
                    || signatures.into_iter().any(|(own, wanted)| {
                        inner(own.return_type, wanted.return_type)
                            || (wanted.parameters.iter().zip(&own.parameters))
                                .any(|(passed, parameter)| inner(passed.ty, parameter.ty))
                    })
            }
            _ => self.mentions(from, module, depth) || self.mentions(to, module, depth),
        }
    }

    /// Whether a value of the type `id` can hold the namespace of `module`
    /// inside it.
    fn mentions(&self, id: TsTypeId, module: usize, depth: usize) -> bool {
        let Some(depth) = depth.checked_sub(1) else {
            return false;
        };
        let inner = |part: &TsTypeId| self.mentions(*part, module, depth);
        if self.held_by(id).is_some_and(|held| held.module() == module) {
            return true;
        }
        match self.kind(id) {
            Some(TsTypeKind::Array { element, .. }) => inner(element),
            Some(TsTypeKind::Tuple { elements, .. }) => {
                elements.iter().any(|element| inner(&element.ty))
            }
            Some(TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members)) => {
                members.iter().any(inner)
            }
            Some(TsTypeKind::Named { type_arguments, .. }) => type_arguments.iter().any(inner),
            Some(TsTypeKind::Object(object)) => {
                let signatures = object.call_signatures.iter().any(|signature| {
                    inner(&signature.return_type)
                        || (signature.parameters.iter()).any(|parameter| inner(&parameter.ty))
                });
                signatures || object.properties.iter().any(|property| inner(&property.ty))
            }
            _ => false,
        }
    }

    /// The call signatures of a value of the type `id`, or those it is
    /// constructed by when it is not called.
    fn signatures(&self, id: TsTypeId) -> &[TsSignature] {
        match self.kind(id) {
            Some(TsTypeKind::Object(object)) if object.call_signatures.is_empty() => {
                &object.construct_signatures
            }
            Some(TsTypeKind::Object(object)) => &object.call_signatures,
            Some(TsTypeKind::Named {
                call_signatures, ..
            }) => call_signatures,
            Some(TsTypeKind::Union { members, .. }) => members
                .iter()
                .map(|member| self.signatures(*member))
                .find(|signatures| !signatures.is_empty())
                .unwrap_or_default(),
            _ => &[],
        }
    }

    /// The type the argument `index` of the call at `call` of the value at
    /// `callee` is wanted as. Of the overloads of a library function, which the
    /// checker does not say the choice of, one that takes any type is meant.
    fn parameter(&self, call: Span, callee: Span, index: usize) -> Option<TsTypeId> {
        let callee = self.type_at(callee)?;
        if matches!(self.kind(callee), Some(TsTypeKind::Any)) {
            return Some(callee);
        }
        let resolved = self.facts?.overload_call(self.path, call.start, call.end);
        let signatures = resolved.map_or_else(
            || self.signatures(callee),
            |resolved| std::slice::from_ref(&resolved.signature),
        );
        let wanted = |signature: &TsSignature| {
            let last = signature.parameters.len().checked_sub(1)?;
            let parameter = signature.parameters.get(index.min(last))?.ty;
            match self.kind(parameter) {
                Some(TsTypeKind::Array { element, .. }) if signature.has_rest && index >= last => {
                    Some(*element)
                }
                _ => Some(parameter),
            }
        };
        let mut types = signatures.iter().filter_map(wanted);
        types
            .clone()
            .find(|id| self.is_open(*id, DEPTH))
            .or_else(|| types.next())
    }

    /// What a promise of the type `id` gives, or `id` itself.
    fn awaited(&self, id: TsTypeId) -> TsTypeId {
        match self.kind(id) {
            Some(TsTypeKind::Named {
                symbol,
                type_arguments,
                ..
            }) if is_promise(symbol) => type_arguments.first().copied().unwrap_or(id),
            _ => id,
        }
    }

    /// The type the element `index` of an array literal put where a value of the
    /// type `id` is wanted has to be; `id` when it says nothing of it.
    fn element(&self, id: TsTypeId, index: usize) -> TsTypeId {
        self.part(id, &|kind| match kind {
            TsTypeKind::Array { element, .. } => Some(*element),
            TsTypeKind::Tuple { elements, .. } => elements.get(index).map(|element| element.ty),
            // `Iterable<T>`, `ReadonlyArray<T>`.
            TsTypeKind::Named { type_arguments, .. } => type_arguments.first().copied(),
            _ => None,
        })
    }

    /// The type the property `name` of an object literal put where a value of
    /// the type `id` is wanted has to be; `id` when it says nothing of it.
    fn property(&self, id: TsTypeId, name: Option<&str>) -> TsTypeId {
        self.part(id, &|kind| match kind {
            TsTypeKind::Object(object) => object
                .properties
                .iter()
                .find(|property| Some(property.name.as_str()) == name)
                .map(|property| property.ty)
                .or_else(|| object.index_signatures.first().map(|index| index.value)),
            _ => None,
        })
    }

    /// What `read` finds in the type `id`, or in a member of that union, or
    /// `id`.
    fn part(&self, id: TsTypeId, read: &dyn Fn(&TsTypeKind) -> Option<TsTypeId>) -> TsTypeId {
        let found = match self.kind(id) {
            Some(TsTypeKind::Union { members, .. }) => {
                (members.iter()).find_map(|member| read(self.kind(*member)?))
            }
            Some(kind) => read(kind),
            None => None,
        };
        found.unwrap_or(id)
    }

    /// Whether a type parameter is wanted at `id`, or inside it.
    fn is_open(&self, id: TsTypeId, depth: usize) -> bool {
        let Some(depth) = depth.checked_sub(1) else {
            return false;
        };
        let inner = |part: &TsTypeId| self.is_open(*part, depth);
        match self.kind(id) {
            Some(TsTypeKind::TypeParameter { .. } | TsTypeKind::Deferred(_)) => true,
            Some(TsTypeKind::Array { element, .. }) => inner(element),
            Some(TsTypeKind::Union { members, .. }) => members.iter().any(inner),
            Some(TsTypeKind::Named { type_arguments, .. }) => type_arguments.iter().any(inner),
            _ => false,
        }
    }
}

/// How far inside a type a namespace is looked for.
const DEPTH: usize = 8;

/// Whether `symbol` is a promise of the standard library.
fn is_promise(symbol: &TsSymbolRef) -> bool {
    matches!(symbol.name.as_str(), "Promise" | "PromiseLike")
}

/// Collects the [`NamespaceUses`] of a module.
struct UseReader<'f, 's, 'a> {
    /// Which types are namespaces.
    types: NamespaceTypes<'f>,
    /// How the modules link.
    graph: &'f ModuleGraph,
    /// The module read.
    key: &'f ModuleKey,
    /// The module's scopes and references.
    semantic: &'s Semantic<'a>,
    /// The type each enclosing function has to return, where something says.
    returned: Vec<Option<TsTypeId>>,
    /// The type a function written where one of a known type is wanted has to
    /// return.
    expected: HashMap<Place, TsTypeId>,
    /// The required namespaces put where one is wanted.
    settled: HashSet<Place>,
    /// The modules whose namespace is converted inside another value.
    converted: BTreeSet<usize>,
    /// What was found.
    uses: NamespaceUses,
}

impl UseReader<'_, '_, '_> {
    /// The namespace `expression` is. What an awaited `import("./m")` gives is
    /// plain without its type.
    fn held(&self, expression: &Expression<'_>) -> Option<Held> {
        if let Expression::AwaitExpression(awaited) = expression
            && let Expression::ImportExpression(import) = &awaited.argument
            && let Expression::StringLiteral(source) = &import.source
        {
            let specifier = js_str_text(source.value);
            return (self.types.modules)
                .asked_for(self.graph, self.key, (&specifier, asked_by(import)))
                .map(Held::Namespace);
        }
        let required = match expression {
            Expression::Identifier(name) => self.required_name(name),
            _ => self.required(expression),
        };
        match required {
            Some((module, Required::Namespace)) => Some(Held::Namespace(module)),
            Some((_, Required::Value)) => None,
            None => self.types.held_at(expression.span()),
        }
    }

    /// The module the `require` that `expression` is gives, and as what.
    fn required(&self, expression: &Expression<'_>) -> Option<(usize, Required)> {
        let Expression::StringLiteral(source) = &required(expression)?.source else {
            return None;
        };
        let specifier = js_str_text(source.value);
        let module =
            (self.types.modules).asked_for(self.graph, self.key, (&specifier, AskedBy::Require))?;
        let is_value =
            built_in(&specifier).is_none() && self.graph.requires_value(self.key, &specifier);
        Some((
            module,
            if is_value {
                Required::Value
            } else {
                Required::Namespace
            },
        ))
    }

    /// The module `name` is bound to by a `const m = require("./m")`, or by one
    /// that no code assigns again.
    fn required_name(&self, name: &IdentifierReference<'_>) -> Option<(usize, Required)> {
        let scoping = self.semantic.scoping();
        let symbol = scoping
            .get_reference(name.reference_id.get()?)
            .symbol_id()?;
        let declared = scoping.symbol_declaration(symbol);
        let AstKind::VariableDeclarator(declarator) = self.semantic.nodes().kind(declared) else {
            return None;
        };
        let required = self.required_declarator(declarator)?;
        self.only_read(symbol).then_some(required)
    }

    /// The module `declarator` binds a name to. Its type is what a cast or an
    /// annotation says, if one does.
    fn required_declarator(
        &self,
        declarator: &VariableDeclarator<'_>,
    ) -> Option<(usize, Required)> {
        let is_name = matches!(&declarator.id, BindingPattern::BindingIdentifier(_))
            && declarator.type_annotation.is_none();
        match declarator.init.as_ref().filter(|_| is_name)? {
            init @ Expression::ImportExpression(_) => self.required(init),
            _ => None,
        }
    }

    /// The namespace a `require` gives at `expression`, itself or by the name
    /// bound to it, and the node it is.
    fn required_node(&self, expression: &Expression<'_>) -> Option<NodeId> {
        let (required, node) = match expression {
            Expression::Identifier(name) => (self.required_name(name), name.node_id.get()),
            Expression::ImportExpression(import) => {
                (self.required(expression), import.node_id.get())
            }
            _ => return None,
        };
        matches!(required, Some((_, Required::Namespace))).then_some(node)
    }

    /// Whether the namespace that the node `node` gives is taken as the object
    /// it is, not only read a member of, compared or tested.
    fn is_handed_on(&self, node: NodeId, place: Place) -> bool {
        let parent = self
            .semantic
            .nodes()
            .ancestor_kinds(node)
            .find(|kind| !matches!(kind, AstKind::ParenthesizedExpression(_)));
        let is_test = |test: &Expression<'_>| self::place(test.without_parentheses()) == place;
        match parent {
            Some(
                AstKind::ExpressionStatement(_)
                | AstKind::StaticMemberExpression(_)
                | AstKind::UnaryExpression(_)
                | AstKind::TSAsExpression(_),
            ) => false,
            // A key that only the run knows is looked up in the object.
            Some(AstKind::ComputedMemberExpression(member)) => {
                !is_test(&member.object)
                    || !matches!(member.expression, Expression::StringLiteral(_))
            }
            Some(AstKind::ConditionalExpression(choice)) => !is_test(&choice.test),
            Some(AstKind::IfStatement(choice)) => !is_test(&choice.test),
            Some(AstKind::BinaryExpression(binary)) => {
                !binary.operator.is_equality()
                    || self.held(&binary.left).is_none()
                    || self.held(&binary.right).is_none()
            }
            Some(AstKind::VariableDeclarator(declarator)) => match &declarator.id {
                BindingPattern::ObjectPattern(pattern) => !is_split(pattern),
                _ => true,
            },
            _ => true,
        }
    }

    /// Record the uses of the name `declarator` binds to a required module, when
    /// each is a use of that module. Where nothing but its members is read, the
    /// name itself is not needed.
    fn required_uses(&mut self, declarator: &VariableDeclarator<'_>) -> bool {
        let BindingPattern::BindingIdentifier(name) = &declarator.id else {
            return false;
        };
        let (Some((module, kind)), Some(symbol)) =
            (self.required_declarator(declarator), name.symbol_id.get())
        else {
            return false;
        };
        if !self.only_read(symbol) {
            return false;
        }
        let nodes = self.semantic.nodes();
        let unneeded = match kind {
            Required::Value => {
                for reference in self.semantic.symbol_references(symbol) {
                    let read = self.semantic.reference_span(reference);
                    (self.uses.renamed).insert(
                        (read.start, read.end),
                        (module, crate::module_graph::DEFAULT_EXPORT.to_owned()),
                    );
                }
                true
            }
            Required::Namespace => self.semantic.symbol_references(symbol).all(|reference| {
                let read = self.semantic.reference_span(reference);
                matches!(
                    nodes.parent_kind(reference.node_id()),
                    AstKind::StaticMemberExpression(member)
                        if member.object.span() == read && !member.optional
                )
            }),
        };
        let exported = nodes
            .ancestor_kinds(declarator.node_id.get())
            .take(3)
            .any(|around| matches!(around, AstKind::ExportDeclaration(_)));
        if unneeded && !exported {
            self.uses.second_names.insert(name.span.start);
        }
        true
    }

    /// Record that `expression`'s object is wanted, if it holds a namespace.
    fn object(&mut self, expression: &Expression<'_>) {
        match self.held(expression) {
            Some(Held::Namespace(_)) => {
                self.uses.objects.insert(place(expression));
            }
            Some(Held::OrAbsent(module)) => {
                self.converted.insert(module);
            }
            None => {}
        }
    }

    /// Record what putting `value` where a value of the type `slot` is wanted
    /// makes of the namespaces it holds.
    fn flow(&mut self, value: &Expression<'_>, slot: Option<TsTypeId>) {
        let Some(slot) = slot else { return };
        match value {
            Expression::ParenthesizedExpression(inner) => {
                self.flow(&inner.expression, Some(slot));
                return;
            }
            Expression::ConditionalExpression(choice) => {
                self.flow(&choice.consequent, Some(slot));
                self.flow(&choice.alternate, Some(slot));
                return;
            }
            Expression::LogicalExpression(choice) => {
                self.flow(&choice.left, Some(slot));
                self.flow(&choice.right, Some(slot));
                return;
            }
            Expression::ArrayExpression(list) => {
                for (index, element) in list.elements.iter().enumerate() {
                    if let Some(element) = element.as_expression() {
                        self.flow(element, Some(self.types.element(slot, index)));
                    }
                }
                return;
            }
            Expression::ObjectExpression(object) => {
                for property in &object.properties {
                    if let ObjectPropertyKind::ObjectProperty(property) = property {
                        let name = property.key.static_name().map(static_name_text);
                        let part = self.types.property(slot, name.as_deref());
                        self.flow(&property.value, Some(part));
                    }
                }
                return;
            }
            Expression::ArrowFunctionExpression(arrow) => {
                self.expect(value, arrow.r#async, slot);
            }
            Expression::FunctionExpression(function) => {
                self.expect(value, function.r#async, slot);
            }
            _ => {}
        }
        let indices = 0..self.types.modules.modules.len();
        if let Some(Held::Namespace(module)) = self.held(value) {
            let takes = self.types.kind(slot).is_none_or(|kind| match kind {
                TsTypeKind::TypeParameter { .. } | TsTypeKind::Deferred(_) => true,
                _ => self.types.mentions(slot, module, DEPTH),
            });
            let is_any = matches!(self.types.kind(slot), Some(TsTypeKind::Any));
            if is_any && self.required_node(value).is_some() {
                self.uses.erased.insert(place(value));
            } else if !takes {
                self.object(value);
            } else if self.required_node(value).is_some() {
                self.settled.insert(place(value));
            }
        } else if let Some(from) = self.types.type_at(value.span()) {
            let types = &self.types;
            let converted = indices.filter(|module| types.converts(from, slot, *module, DEPTH));
            self.converted.extend(converted);
        }
    }

    /// Record that the function `value`, put where one of the type `slot` is
    /// wanted, has to return what `slot` does.
    fn expect(&mut self, value: &Expression<'_>, is_async: bool, slot: TsTypeId) {
        let returned = match self.types.signatures(slot) {
            [signature, ..] => signature.return_type,
            [] => slot,
        };
        let returned = if is_async {
            self.types.awaited(returned)
        } else {
            returned
        };
        self.expected.insert(place(value), returned);
    }

    /// Record that `name` is read off the namespace of `module`.
    fn member(&mut self, module: usize, name: &str) {
        let missing = self.types.modules.modules.get(module).is_some_and(|key| {
            !smelt_stdlib::is_host_module(key.as_str()) && self.graph.is_missing(key, name)
        });
        if missing {
            self.uses.missing.insert((module, name.to_owned()));
        }
    }

    /// Record the names `pattern` takes off the namespace of `module`: which of
    /// them are second names of the export.
    fn destructured(&mut self, pattern: &ObjectPattern<'_>, module: usize, exported: bool) {
        let Some(key) = self.types.modules.modules.get(module) else {
            return;
        };
        for property in &pattern.properties {
            let Some(name) = property.key.static_name().map(static_name_text) else {
                continue;
            };
            self.member(module, &name);
            let BindingPattern::BindingIdentifier(local) = &property.value else {
                continue;
            };
            let Some(symbol) = local.symbol_id.get() else {
                continue;
            };
            let may_change =
                || !smelt_stdlib::is_host_module(key.as_str()) && self.graph.may_change(key, &name);
            if exported || !self.only_read(symbol) || may_change() {
                continue;
            }
            self.uses.second_names.insert(local.span.start);
            for reference in self.semantic.symbol_references(symbol) {
                let read = self.semantic.reference_span(reference);
                self.uses
                    .renamed
                    .insert((read.start, read.end), (module, name.to_string()));
            }
        }
    }

    /// Whether `expression` is the name of an import whose member is read: that
    /// names the export already.
    fn is_import_read(&self, expression: &Expression<'_>) -> bool {
        let Expression::Identifier(name) = expression else {
            return false;
        };
        let Some(reference) = name.reference_id.get() else {
            return false;
        };
        let scoping = self.semantic.scoping();
        let reference = scoping.get_reference(reference);
        reference
            .symbol_id()
            .is_some_and(|symbol| scoping.symbol_flags(symbol).is_import())
            && matches!(
                self.semantic.nodes().parent_kind(reference.node_id()),
                AstKind::StaticMemberExpression(_)
            )
    }

    /// Whether every reference to `symbol` reads it as an expression.
    fn only_read(&self, symbol: SymbolId) -> bool {
        self.semantic.symbol_references(symbol).all(|reference| {
            reference.is_read()
                && !reference.is_write()
                && !matches!(
                    self.semantic.nodes().parent_kind(reference.node_id()),
                    AstKind::ExportSpecifier(_) | AstKind::TSTypeQuery(_)
                )
        })
    }

    /// Record the parameters of a function that take a namespace apart.
    fn parameters(&mut self, parameters: &FormalParameters<'_>) {
        for parameter in &parameters.items {
            if let BindingPattern::ObjectPattern(pattern) = &parameter.pattern
                && parameter.initializer.is_none()
                && let Some(held @ Held::Namespace(module)) = self.types.held_at(pattern.span)
            {
                self.uses.held.insert(place(&**pattern), held);
                self.destructured(pattern, module, false);
            }
        }
    }

    /// The type annotated at `annotation`.
    fn annotated(&self, annotation: Option<&TSTypeAnnotation<'_>>) -> Option<TsTypeId> {
        let span = annotation?.type_annotation.span();
        let facts = self.types.facts?;
        facts.type_node_id_at(self.types.path, span.start, span.end)
    }

    /// The type the function at `span` has to return: what it is annotated
    /// with, or what the place it is written at wants.
    fn returns(
        &self,
        span: Span,
        annotation: Option<&TSTypeAnnotation<'_>>,
        is_async: bool,
    ) -> Option<TsTypeId> {
        match self.annotated(annotation) {
            Some(id) if is_async => Some(self.types.awaited(id)),
            Some(id) => Some(id),
            None => self.expected.get(&(span.start, span.end)).copied(),
        }
    }

    /// Record what the `arguments` of a call of `callee` make of the namespaces
    /// they hold.
    fn arguments(&mut self, call: Span, callee: Span, arguments: &[Argument<'_>]) {
        for (index, argument) in arguments.iter().enumerate() {
            if let Some(argument) = argument.as_expression() {
                self.flow(argument, self.types.parameter(call, callee, index));
            }
        }
    }
}

impl<'a> Visit<'a> for UseReader<'_, '_, 'a> {
    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if let Some(held) = self.held(expression)
            && !self.is_import_read(expression)
        {
            self.uses.held.insert(place(expression), held);
        }
        if let Some(node) = self.required_node(expression)
            && !self.settled.contains(&place(expression))
            && !self.uses.objects.contains(&place(expression))
            && self.is_handed_on(node, place(expression))
        {
            self.uses.erased.insert(place(expression));
        }
        if let Expression::StaticMemberExpression(member) = expression
            && let Some(held) = self.held(&member.object)
        {
            self.member(held.module(), &member.property.name);
        }
        if let Some((module, Required::Value)) = self.required(expression) {
            self.uses.values.insert(place(expression), module);
        }
        match expression {
            Expression::CallExpression(call) => {
                self.arguments(call.span, call.callee.span(), &call.arguments);
            }
            Expression::NewExpression(new) => {
                self.arguments(new.span, new.callee.span(), &new.arguments);
            }
            Expression::TSAsExpression(cast) => {
                self.flow(&cast.expression, self.types.type_at(cast.span));
            }
            Expression::ImportExpression(import) => {
                if let Expression::StringLiteral(source) = &import.source {
                    let text = js_str_text(source.value);
                    let module = self
                        .graph
                        .resolve_specifier(self.key, &text, asked_by(import));
                    let index = module.and_then(|module| self.types.modules.position(&module));
                    self.uses.asked.extend(index);
                    if !evaluates_here(import) {
                        self.uses.promised.extend(index);
                    }
                }
            }
            _ => {}
        }
        walk::walk_expression(self, expression);
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        if binary.operator == BinaryOperator::In {
            self.object(&binary.right);
        }
        walk::walk_binary_expression(self, binary);
    }

    fn visit_spread_element(&mut self, spread: &oxc::ast::ast::SpreadElement<'a>) {
        self.object(&spread.argument);
        walk::walk_spread_element(self, spread);
    }

    fn visit_for_in_statement(&mut self, statement: &oxc::ast::ast::ForInStatement<'a>) {
        self.object(&statement.right);
        walk::walk_for_in_statement(self, statement);
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if matches!(assignment.left, AssignmentTarget::ObjectAssignmentTarget(_)) {
            self.object(&assignment.right);
        } else {
            self.flow(
                &assignment.right,
                self.types.type_at(assignment.left.span()),
            );
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        if let Some(value) = &property.value {
            self.flow(value, self.annotated(property.type_annotation.as_deref()));
        }
        walk::walk_property_definition(self, property);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let Some(init) = &declarator.init {
            let slot = self.annotated(declarator.type_annotation.as_deref());
            match (&declarator.id, self.held(init)) {
                (BindingPattern::ObjectPattern(pattern), Some(Held::Namespace(module)))
                    if is_split(pattern) =>
                {
                    let nodes = self.semantic.nodes();
                    let exported = nodes
                        .ancestor_kinds(declarator.node_id.get())
                        .take(3)
                        .any(|kind| matches!(kind, AstKind::ExportDeclaration(_)));
                    self.destructured(pattern, module, exported);
                }
                (BindingPattern::BindingIdentifier(_), _) if self.required_uses(declarator) => {
                    self.settled.insert(place(init));
                }
                (BindingPattern::BindingIdentifier(name), _) => {
                    self.flow(init, slot.or_else(|| self.types.type_at(name.span)));
                }
                (_, Some(_)) => self.object(init),
                (_, None) => self.flow(init, slot),
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.parameters(&function.params);
        let annotation = function.return_type.as_deref();
        self.returned
            .push(self.returns(function.span, annotation, function.r#async));
        walk::walk_function(self, function, flags);
        self.returned.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.parameters(&arrow.params);
        let returned = self.returns(arrow.span, arrow.return_type.as_deref(), arrow.r#async);
        if let Some(value) = arrow.body.as_expression() {
            self.flow(value, returned);
        }
        self.returned.push(returned);
        walk::walk_arrow_function_expression(self, arrow);
        self.returned.pop();
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        if let Some(value) = &statement.argument {
            self.flow(value, self.returned.last().copied().flatten());
        }
        walk::walk_return_statement(self, statement);
    }
}

/// Whether each name `pattern` takes can be read off the namespace by itself.
fn is_split(pattern: &ObjectPattern<'_>) -> bool {
    pattern.rest.is_none()
        && pattern
            .properties
            .iter()
            .all(|property| property.key.static_name().is_some())
}

/// Write the reads `uses` found in `program` as reads of the namespace imports
/// it adds; see the module docs.
pub(crate) fn read_exports<'a>(
    program: &mut Program<'a>,
    uses: &NamespaceUses,
    allocator: &'a Allocator,
) {
    let mut reads = ExportReads {
        uses,
        allocator,
        builder: AstBuilder::new(allocator),
    };
    reads.visit_program(program);
    let span = Span::new(0, 0);
    let builder = &reads.builder;
    let imports = uses.imports.iter().map(|(index, specifier)| {
        let name = allocator.alloc_str(&format!("{PREFIX}{index}"));
        let local = BindingIdentifier::new(span, name, builder);
        let imported = ImportDeclarationSpecifier::ImportNamespaceSpecifier(
            ImportNamespaceSpecifier::boxed(span, local, builder),
        );
        let source = StringLiteral::new(span, allocator.alloc_str(specifier), None, builder);
        Statement::ImportDeclaration(ImportDeclaration::boxed(
            span,
            Some(ArenaVec::from_array_in([imported], &allocator)),
            source,
            None,
            None,
            ImportOrExportKind::Value,
            builder,
        ))
    });
    let mut body = ArenaVec::from_iter_in(imports, &allocator);
    body.extend(std::mem::replace(
        &mut program.body,
        ArenaVec::new_in(&allocator),
    ));
    program.body = body;
}

/// Leave of the `require` that `expression` may be the evaluation of its module.
fn only_evaluate(expression: &mut Expression<'_>) {
    if let Expression::ImportExpression(import) = expression.get_inner_expression_mut()
        && gives_required(import)
    {
        import.phase = Some(ImportPhase::Defer);
    }
}

/// What of `required`, written as [`ExportReads`] writes a `require`, evaluates
/// the module.
fn first_evaluated(mut required: Expression<'_>) -> Expression<'_> {
    if let Expression::SequenceExpression(sequence) = &mut required {
        sequence.expressions.truncate(1);
        if let Some(first) = sequence.expressions.pop() {
            return first;
        }
    }
    only_evaluate(&mut required);
    required
}

/// Whether `link` has a `?.` of the chain it is a part of.
fn is_optional(link: &Expression<'_>) -> bool {
    match link {
        Expression::CallExpression(call) => call.optional || is_optional(&call.callee),
        Expression::StaticMemberExpression(member) => {
            member.optional || is_optional(&member.object)
        }
        Expression::ComputedMemberExpression(member) => {
            member.optional || is_optional(&member.object)
        }
        Expression::TSNonNullExpression(inner) => is_optional(&inner.expression),
        _ => false,
    }
}

/// The visitor of [`read_exports`]: it writes each node after its children.
struct ExportReads<'u, 'a> {
    /// What to write.
    uses: &'u NamespaceUses,
    /// Holds what is written.
    allocator: &'a Allocator,
    /// Builds it.
    builder: AstBuilder<'a>,
}

impl<'a> ExportReads<'_, 'a> {
    /// The namespace `expression` holds.
    fn held(&self, expression: &Expression<'_>) -> Option<Held> {
        let inner = expression.get_inner_expression();
        [expression.span(), inner.span()]
            .iter()
            .find_map(|span| self.uses.held.get(&(span.start, span.end)))
            .copied()
    }

    /// The module whose namespace `expression` is.
    fn namespace(&self, expression: &Expression<'_>) -> Option<usize> {
        match self.held(expression)? {
            Held::Namespace(module) => Some(module),
            Held::OrAbsent(_) => None,
        }
    }

    /// `import#N` at `span`.
    fn import(&self, module: usize, span: Span) -> Expression<'a> {
        let name = self.allocator.alloc_str(&format!("{PREFIX}{module}"));
        Expression::new_identifier(span, name, &self.builder)
    }

    /// `import#N.name` at `span`, or `undefined` when the module has no such
    /// export.
    fn export(&self, module: usize, name: &str, span: Span) -> Expression<'a> {
        if self.uses.missing.contains(&(module, name.to_owned())) {
            let undefined = Expression::new_identifier(span, "undefined", &self.builder);
            let any = TSType::new_ts_any_keyword(span, &self.builder);
            return Expression::new_ts_as_expression(span, undefined, any, &self.builder);
        }
        let property = IdentifierName::new(span, self.allocator.alloc_str(name), &self.builder);
        let object = self.import(module, span);
        Expression::new_static_member_expression(span, object, property, false, &self.builder)
    }

    /// Put `import#N` in place of `object`: what evaluating `object` does
    /// besides, if anything.
    fn replace_object(&self, object: &mut Expression<'a>, module: usize) -> Option<Expression<'a>> {
        let import = self.import(module, object.span());
        let mut taken = std::mem::replace(object, import);
        only_evaluate(&mut taken);
        (!matches!(taken.get_inner_expression(), Expression::Identifier(_))).then_some(taken)
    }

    /// `(first, value)`, or `value` when there is no `first`.
    fn after(&self, first: Option<Expression<'a>>, value: Expression<'a>) -> Expression<'a> {
        let Some(first) = first else {
            return value;
        };
        let span = value.span();
        let items = ArenaVec::from_array_in([first, value], &self.allocator);
        Expression::new_sequence_expression(span, items, &self.builder)
    }

    /// Take `expression` out of its place.
    fn take(&self, expression: &mut Expression<'a>) -> Expression<'a> {
        let empty = Expression::new_null_literal(expression.span(), &self.builder);
        std::mem::replace(expression, empty)
    }

    /// Read the member `expression` is, or calls, off the import, when its
    /// object is a namespace: what evaluating the object does besides.
    fn read_member(&self, expression: &mut Expression<'a>) -> Option<Expression<'a>> {
        match expression {
            Expression::StaticMemberExpression(member) if !member.optional => {
                let module = self.namespace(&member.object)?;
                let evaluated = self.replace_object(&mut member.object, module);
                let name = member.property.name.as_str();
                if self.uses.missing.contains(&(module, name.to_owned())) {
                    *expression = self.export(module, name, member.span);
                }
                evaluated
            }
            Expression::ComputedMemberExpression(member) if !member.optional => {
                if self.uses.erased.contains(&place(&member.object)) {
                    return None;
                }
                let module = self.namespace(&member.object)?;
                self.replace_object(&mut member.object, module)
            }
            Expression::ParenthesizedExpression(inner) => self.read_member(&mut inner.expression),
            Expression::TSNonNullExpression(inner) => self.read_member(&mut inner.expression),
            _ => None,
        }
    }

    /// What `callee`, written already as `(await m, import#0.f)`, evaluates
    /// before the export it reads. The call then names the export itself.
    fn evaluated_before(callee: &mut Expression<'a>) -> Option<Expression<'a>> {
        let Expression::SequenceExpression(sequence) = callee.get_inner_expression_mut() else {
            return None;
        };
        let [_, read] = sequence.expressions.as_slice() else {
            return None;
        };
        let object = match read {
            Expression::StaticMemberExpression(member) => &member.object,
            Expression::ComputedMemberExpression(member) => &member.object,
            _ => return None,
        };
        if !matches!(object, Expression::Identifier(name) if is_loaded_namespace(&name.name)) {
            return None;
        }
        let export = sequence.expressions.pop()?;
        let first = sequence.expressions.pop()?;
        *callee = export;
        Some(first)
    }

    /// The object of the `?.` that a chain ending in `element` starts with,
    /// when it holds a namespace or nothing: that object, whose members are read
    /// off the import from then on.
    fn read_optional(&self, element: &mut ChainElement<'a>) -> Option<Expression<'a>> {
        match element {
            ChainElement::CallExpression(call) => self.read_optional_object(&mut call.callee),
            ChainElement::TSNonNullExpression(inner) => {
                self.read_optional_object(&mut inner.expression)
            }
            ChainElement::StaticMemberExpression(member) => {
                let read = &mut **member;
                self.read_optional_member(&mut read.optional, &mut read.object)
            }
            ChainElement::ComputedMemberExpression(member) => {
                let read = &mut **member;
                self.read_optional_member(&mut read.optional, &mut read.object)
            }
            ChainElement::PrivateFieldExpression(member) => {
                self.read_optional_object(&mut member.object)
            }
        }
    }

    /// [`Self::read_optional`] for the chain up to `link`.
    fn read_optional_object(&self, link: &mut Expression<'a>) -> Option<Expression<'a>> {
        match link {
            Expression::CallExpression(call) => self.read_optional_object(&mut call.callee),
            Expression::TSNonNullExpression(inner) => {
                self.read_optional_object(&mut inner.expression)
            }
            Expression::StaticMemberExpression(member) => {
                let read = &mut **member;
                self.read_optional_member(&mut read.optional, &mut read.object)
            }
            Expression::ComputedMemberExpression(member) => {
                let read = &mut **member;
                self.read_optional_member(&mut read.optional, &mut read.object)
            }
            _ => None,
        }
    }

    /// [`Self::read_optional`] for the chain up to a member of `object`.
    fn read_optional_member(
        &self,
        optional: &mut bool,
        object: &mut Expression<'a>,
    ) -> Option<Expression<'a>> {
        match self.held(object) {
            Some(held) if *optional => {
                *optional = false;
                let import = self.import(held.module(), object.span());
                Some(self.chained(std::mem::replace(object, import)))
            }
            _ => self.read_optional_object(object),
        }
    }

    /// `link`, taken out of the chain it is a part of, as a chain of its own.
    fn chained(&self, link: Expression<'a>) -> Expression<'a> {
        if !is_optional(&link) {
            return link;
        }
        let span = link.span();
        let element = match link {
            Expression::CallExpression(call) => ChainElement::CallExpression(call),
            Expression::StaticMemberExpression(member) => {
                ChainElement::StaticMemberExpression(member)
            }
            Expression::ComputedMemberExpression(member) => {
                ChainElement::ComputedMemberExpression(member)
            }
            Expression::TSNonNullExpression(inner) => ChainElement::TSNonNullExpression(inner),
            whole => return whole,
        };
        Expression::new_chain_expression(span, element, &self.builder)
    }

    /// The declarations `pattern = object` makes, for the namespace of
    /// `module`: one for each name that is no second name of its export.
    fn declarators(
        &self,
        pattern: ObjectPattern<'a>,
        module: usize,
    ) -> ArenaVec<'a, VariableDeclarator<'a>> {
        let mut declarators = ArenaVec::new_in(&self.allocator);
        if !is_split(&pattern) {
            let span = pattern.span;
            let object = self.import(module, span);
            let id = BindingPattern::ObjectPattern(ArenaBox::new_in(pattern, &self.allocator));
            declarators.push(VariableDeclarator::new(
                span,
                id,
                None,
                Some(object),
                false,
                &self.builder,
            ));
            return declarators;
        }
        for property in pattern.properties {
            let Some(name) = property.key.static_name().map(static_name_text) else {
                continue;
            };
            let (span, read) = (property.span, property.key.span());
            let (id, init) = match property.value {
                BindingPattern::BindingIdentifier(local)
                    if self.uses.second_names.contains(&local.span.start) =>
                {
                    continue;
                }
                BindingPattern::AssignmentPattern(defaulted) => {
                    let defaulted = defaulted.unbox();
                    let builder = &self.builder;
                    let test = Expression::new_binary_expression(
                        read,
                        self.export(module, &name, read),
                        BinaryOperator::StrictEquality,
                        Expression::new_identifier(read, "undefined", builder),
                        builder,
                    );
                    let value = self.export(module, &name, read);
                    let init = Expression::new_conditional_expression(
                        defaulted.span,
                        test,
                        defaulted.right,
                        value,
                        builder,
                    );
                    (defaulted.left, init)
                }
                other => (other, self.export(module, &name, read)),
            };
            declarators.push(VariableDeclarator::new(
                span,
                id,
                None,
                Some(init),
                false,
                &self.builder,
            ));
        }
        declarators
    }

    /// The statement that evaluates `expression`.
    fn evaluate(&self, expression: Expression<'a>) -> Statement<'a> {
        let span = expression.span();
        Statement::ExpressionStatement(ExpressionStatement::boxed(span, expression, &self.builder))
    }

    /// The statements `declaration` is once each namespace it takes apart is
    /// read off its import; `None` when it takes none apart.
    fn split(
        &self,
        declaration: &mut VariableDeclaration<'a>,
        wrap: impl Fn(Declaration<'a>) -> Statement<'a>,
    ) -> Option<Vec<Statement<'a>>> {
        let taken_apart =
            |declarator: &VariableDeclarator<'a>| match (&declarator.id, &declarator.init) {
                (BindingPattern::ObjectPattern(pattern), Some(init)) if is_split(pattern) => {
                    self.namespace(init)
                }
                _ => None,
            };
        let unneeded = |declarator: &VariableDeclarator<'a>| {
            matches!(&declarator.id, BindingPattern::BindingIdentifier(name)
                if self.uses.second_names.contains(&name.span.start))
        };
        if !declaration
            .declarations
            .iter()
            .any(|declarator| unneeded(declarator) || taken_apart(declarator).is_some())
        {
            return None;
        }
        let (kind, span) = (declaration.kind, declaration.span);
        let declare = |declarators: ArenaVec<'a, VariableDeclarator<'a>>| {
            (!declarators.is_empty()).then(|| {
                wrap(Declaration::VariableDeclaration(
                    VariableDeclaration::boxed(span, kind, declarators, false, &self.builder),
                ))
            })
        };
        let mut statements = Vec::new();
        let empty = ArenaVec::new_in(&self.allocator);
        for declarator in std::mem::replace(&mut declaration.declarations, empty) {
            let module = taken_apart(&declarator);
            if unneeded(&declarator) {
                if let Some(evaluated) = declarator.init.map(first_evaluated) {
                    statements.push(self.evaluate(evaluated));
                }
                continue;
            }
            let (id, init) = match (module, declarator) {
                (
                    Some(_),
                    VariableDeclarator {
                        id: BindingPattern::ObjectPattern(id),
                        init: Some(init),
                        ..
                    },
                ) => (id, init),
                (_, other) => {
                    let one = ArenaVec::from_array_in([other], &self.allocator);
                    statements.extend(declare(one));
                    continue;
                }
            };
            let mut object = init;
            let module = module.unwrap_or_default();
            if let Some(evaluated) = self.replace_object(&mut object, module) {
                statements.push(self.evaluate(evaluated));
            }
            statements.extend(declare(self.declarators(id.unbox(), module)));
        }
        Some(statements)
    }

    /// Put `statements` before those of `body`.
    fn prepend(&self, body: &mut FunctionBody<'a>, statements: Vec<Statement<'a>>) {
        if !statements.is_empty() {
            let own = std::mem::replace(&mut body.statements, ArenaVec::new_in(&self.allocator));
            body.statements.extend(statements);
            body.statements.extend(own);
        }
    }

    /// Give each parameter that takes a namespace apart a name instead: the
    /// declarations of what it took.
    fn split_parameters(&self, parameters: &mut FormalParameters<'a>) -> Vec<Statement<'a>> {
        let mut statements = Vec::new();
        for parameter in &mut parameters.items {
            let BindingPattern::ObjectPattern(pattern) = &parameter.pattern else {
                continue;
            };
            let span = pattern.span;
            let Some(held) = self.uses.held.get(&(span.start, span.end)) else {
                continue;
            };
            let module = held.module();
            let name = self.allocator.alloc_str(&format!("{PREFIX}{module}@"));
            let named = BindingPattern::new_binding_identifier(span, name, &self.builder);
            let BindingPattern::ObjectPattern(taken_apart) =
                std::mem::replace(&mut parameter.pattern, named)
            else {
                continue;
            };
            let declarators = self.declarators(taken_apart.unbox(), module);
            if !declarators.is_empty() {
                statements.push(Statement::VariableDeclaration(VariableDeclaration::boxed(
                    span,
                    VariableDeclarationKind::Let,
                    declarators,
                    false,
                    &self.builder,
                )));
            }
        }
        statements
    }
}

impl<'a> VisitMut<'a> for ExportReads<'_, 'a> {
    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        walk_mut::walk_expression(self, expression);
        let span = expression.span();
        let here = (span.start, span.end);
        if let Expression::Identifier(_) = expression
            && let Some((module, name)) = self.uses.renamed.get(&here)
        {
            *expression = self.export(*module, name, span);
            return;
        }
        if matches!(expression, Expression::ImportExpression(_))
            && let Some(module) = self.uses.values.get(&here)
        {
            let value = self.export(*module, crate::module_graph::DEFAULT_EXPORT, span);
            let mut evaluated = std::mem::replace(expression, value);
            only_evaluate(&mut evaluated);
            let given = self.take(expression);
            *expression = self.after(Some(evaluated), given);
            return;
        }
        let evaluated = match expression {
            Expression::CallExpression(call) if !call.optional => {
                Self::evaluated_before(&mut call.callee)
            }
            Expression::NewExpression(new) => Self::evaluated_before(&mut new.callee),
            Expression::ChainExpression(chain) => {
                if let Some(object) = self.read_optional(&mut chain.expression) {
                    let builder = &self.builder;
                    let test = Expression::new_binary_expression(
                        object.span(),
                        object,
                        BinaryOperator::Equality,
                        Expression::new_null_literal(span, builder),
                        builder,
                    );
                    let absent = Expression::new_identifier(span, "undefined", builder);
                    let read = self.take(expression);
                    *expression =
                        Expression::new_conditional_expression(span, test, absent, read, builder);
                }
                return;
            }
            Expression::BinaryExpression(binary) => {
                // One module has one namespace object.
                let same = self
                    .namespace(&binary.left)
                    .zip(self.namespace(&binary.right));
                let equal = match binary.operator {
                    BinaryOperator::StrictEquality | BinaryOperator::Equality => true,
                    BinaryOperator::StrictInequality | BinaryOperator::Inequality => false,
                    _ => return,
                };
                let Some((left, right)) = same else { return };
                let (first, second) = (
                    self.replace_object(&mut binary.left, left),
                    self.replace_object(&mut binary.right, right),
                );
                let answer =
                    Expression::new_boolean_literal(span, (left == right) == equal, &self.builder);
                let answer = self.after(second, answer);
                *expression = self.after(first, answer);
                return;
            }
            _ => self.read_member(expression),
        };
        if evaluated.is_some() {
            let read = self.take(expression);
            *expression = self.after(evaluated, read);
        }
        let is_erased = self.uses.erased.contains(&here);
        if (is_erased || self.uses.objects.contains(&here))
            && let Some(module) = self.namespace(expression)
        {
            let first = self.replace_object(expression, module);
            let mut object = self.take(expression);
            if is_erased {
                let any = TSType::new_ts_any_keyword(span, &self.builder);
                object = Expression::new_ts_as_expression(span, object, any, &self.builder);
            }
            *expression = self.after(first, object);
        }
    }

    fn visit_object_property(&mut self, property: &mut ObjectProperty<'a>) {
        walk_mut::walk_object_property(self, property);
        property.shorthand &= matches!(property.value, Expression::Identifier(_));
    }

    fn visit_statements(&mut self, statements: &mut ArenaVec<'a, Statement<'a>>) {
        walk_mut::walk_statements(self, statements);
        let written = std::mem::replace(statements, ArenaVec::new_in(&self.allocator));
        for mut statement in written {
            let split = match &mut statement {
                Statement::VariableDeclaration(declaration) => {
                    self.split(declaration, Statement::from)
                }
                Statement::ExportDeclaration(export) => {
                    let span = export.span;
                    match &mut export.declaration {
                        Declaration::VariableDeclaration(declaration) => self
                            .split(declaration, |declared| {
                                crate::module_shapes::export(declared, span, self.allocator)
                            }),
                        _ => None,
                    }
                }
                _ => None,
            };
            match split {
                Some(split) => statements.extend(split),
                None => statements.push(statement),
            }
        }
    }

    fn visit_function(&mut self, function: &mut Function<'a>, flags: ScopeFlags) {
        walk_mut::walk_function(self, function, flags);
        let taken = self.split_parameters(&mut function.params);
        if let Some(body) = &mut function.body {
            self.prepend(body, taken);
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &mut ArrowFunctionExpression<'a>) {
        walk_mut::walk_arrow_function_expression(self, arrow);
        let taken = self.split_parameters(&mut arrow.params);
        if taken.is_empty() {
            return;
        }
        if let Some(value) = arrow.body.as_expression_mut() {
            let value = self.take(value);
            let span = value.span();
            let returned = ReturnStatement::boxed(span, Some(value), &self.builder);
            arrow.body = ArrowFunctionBody::FunctionBody(FunctionBody::boxed(
                span,
                ArenaVec::new_in(&self.allocator),
                ArenaVec::from_array_in([Statement::ReturnStatement(returned)], &self.allocator),
                &self.builder,
            ));
        }
        if let ArrowFunctionBody::FunctionBody(body) = &mut arrow.body {
            self.prepend(body, taken);
        }
    }
}
