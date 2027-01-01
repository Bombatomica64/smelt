//! The part of each package's published code that a program reaches.
//!
//! ```js
//! // main.ts: import { add } from "maths";
//! export function add(a, b) { return a + b; }  // reached
//! export function sub(a, b) { return a - b; }  // not reached: left out
//! globalThis.loaded = true;                    // runs when the module does: kept
//! ```
//!
//! A package holds far more than a program uses, and what nothing reaches need not
//! compile. A statement at the top level of a module is reached when it is of the
//! program itself, when a reached statement names what it declares, as a value or as a
//! type, and when the module is evaluated and the statement may do something then: only
//! one that is known to do nothing (`oxc_ecmascript::side_effects`, which bundlers
//! decide by) waits for a name.
//!
//! What is not reached is blanked out of the module's text, so that every place in the
//! rest stays where it was.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;

use oxc::allocator::Allocator;
use oxc::ast::AstKind;
use oxc::ast::ast::{
    Class, Declaration, ExportDefaultDeclarationKind, Expression, IdentifierReference,
    ImportDeclaration, ImportExpression, ImportOrExportKind, Program, Statement, TSImportType,
    TSImportTypeQualifier,
};
use oxc::ast_visit::{Visit, walk};
use oxc::semantic::{IsGlobalReference as _, Semantic, SemanticBuilder};
use oxc::span::{GetSpan as _, Span};
use oxc_ecmascript::GlobalContext;
use oxc_ecmascript::side_effects::{
    MayHaveSideEffects, MayHaveSideEffectsContext, PropertyReadSideEffects,
};
use smelt_hir::FileId;
use smelt_ts_model::AskedBy;

use crate::context::{HirCtx, ModuleKey, QualifiedExport};
use crate::lowering::{
    js_str_text, module_export_name, parse_as_written, record_module_declarations,
};
use crate::module_graph::{DEFAULT_EXPORT, ExportTarget, ModuleGraph};

/// A module of a program, with what its imports name.
#[derive(Debug)]
pub struct ProgramModule<'a> {
    /// Where it is.
    pub path: String,
    /// Its text.
    pub source: &'a str,
    /// Whether it is a package's published code, of which only what is reached counts.
    pub published: bool,
    /// Whether the program evaluates it, and not only takes types from it.
    pub evaluated: bool,
    /// Each specifier it asks for, how, and the path of the module that is.
    pub imports: Vec<(&'a str, AskedBy, String)>,
}

/// How much of a module a program reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(clippy::exhaustive_enums, reason = "whoever asks handles each answer")]
pub enum Reached {
    /// All of it.
    Whole,
    /// What this text still holds.
    Part(String),
    /// Nothing, and it is not evaluated.
    Nothing,
}

/// How much of each of `modules`, which are a whole program, is reached.
#[must_use]
pub fn reached_code(modules: &[ProgramModule<'_>]) -> Vec<Reached> {
    if !modules.iter().any(|module| module.published) {
        return modules.iter().map(|_| Reached::Whole).collect();
    }
    let mut ctx = HirCtx::default();
    for module in modules {
        let importer = ctx.module_key(&module.path);
        let targets: Vec<_> = module
            .imports
            .iter()
            .map(|(specifier, by, target)| (*specifier, *by, ctx.module_key(target)))
            .collect();
        ctx.module_graph.resolve_imports(importer, targets);
        // The spans name no file: only the names are read.
        record_module_declarations(module.source, FileId(0), &module.path, &mut ctx);
    }
    let allocator = Allocator::default();
    let outlines: Vec<_> = modules
        .iter()
        .map(|module| {
            let parsed = parse_as_written(&allocator, module.source, &module.path);
            (ctx.module_key(&module.path), Outline::of(&parsed.program))
        })
        .collect();
    let mut reach = Reach::new(modules, &outlines, &ctx.module_graph);
    reach.follow();
    (0..modules.len()).map(|module| reach.of(module)).collect()
}

/// The top level of a module.
#[derive(Debug, Default)]
struct Outline {
    /// Its statements that are not only imports or exports of names, in source order.
    statements: Vec<Outlined>,
    /// The names it imports and exports in lists, in source order.
    links: Vec<Link>,
}

/// A statement of the top level of a module.
#[derive(Debug)]
struct Outlined {
    /// Where it is.
    span: Span,
    /// The names it declares.
    declares: Vec<String>,
    /// What it names of its module and of others.
    uses: Vec<Use>,
    /// Whether evaluating it may do something.
    has_effect: bool,
}

/// What a statement names.
#[derive(Debug)]
enum Use {
    /// A name of the module, one it declares or imports; of a name for a whole module,
    /// the member that is read.
    Name(String, Option<String>),
    /// An export of the module that is asked for by this specifier, or all of them.
    Module(String, AskedBy, Option<String>),
}

/// An `import` or `export` of names.
#[derive(Debug)]
struct Link {
    /// Where the statement is.
    span: Span,
    /// The names it brings in or hands out, each with where it is written.
    names: Vec<(Span, LinkedName)>,
    /// Whether it is an import.
    is_import: bool,
    /// For an import that also evaluates the module, the part between `import` and the
    /// specifier.
    clause: Option<Span>,
}

/// A name of a [`Link`].
#[derive(Debug)]
enum LinkedName {
    /// The name of the module that is imported, or exported again.
    Local(String),
    /// The name another module exports, by its specifier.
    Foreign(String, String),
    /// Everything another module exports.
    All(String),
}

impl Outline {
    /// The top level of `program`.
    fn of(program: &Program<'_>) -> Self {
        let semantic = SemanticBuilder::new()
            .with_build_nodes(true)
            .build(program)
            .semantic;
        let mut outline = Self::default();
        for statement in &program.body {
            match Link::of(statement) {
                Some(link) => outline.links.push(link),
                None => outline.statements.push(Outlined::of(statement, &semantic)),
            }
        }
        outline.read_names(&semantic);
        outline
    }

    /// Note which statement names which binding of the module.
    fn read_names(&mut self, semantic: &Semantic<'_>) {
        let scoping = semantic.scoping();
        let nodes = semantic.nodes();
        for symbol in scoping.iter_bindings_in(scoping.root_scope_id()) {
            for reference in scoping.get_resolved_references(symbol) {
                let place = nodes.kind(reference.node_id()).span();
                let after = self
                    .statements
                    .partition_point(|one| one.span.start <= place.start);
                let Some(statement) = after
                    .checked_sub(1)
                    .and_then(|index| self.statements.get_mut(index))
                    .filter(|statement| place.end <= statement.span.end)
                else {
                    continue;
                };
                let member = match nodes.parent_kind(reference.node_id()) {
                    AstKind::StaticMemberExpression(member) if member.object.span() == place => {
                        Some(member.property.name.to_string())
                    }
                    AstKind::TSQualifiedName(name) if name.left.span() == place => {
                        Some(name.right.name.to_string())
                    }
                    _ => None,
                };
                let name = scoping.symbol_name(symbol).to_owned();
                statement.uses.push(Use::Name(name, member));
            }
        }
    }
}

impl Outlined {
    /// The statement `statement`, without the names of the module it reads.
    fn of(statement: &Statement<'_>, semantic: &Semantic<'_>) -> Self {
        let mut asked = AskedModules(Vec::new());
        asked.visit_statement(statement);
        let mut declares: Vec<_> = declared_names(statement);
        if matches!(statement, Statement::ExportDefaultDeclaration(_)) {
            declares.push(DEFAULT_EXPORT.to_owned());
        }
        Self {
            span: statement.span(),
            declares,
            uses: asked.0,
            has_effect: may_do_something(statement, &Globals(semantic)),
        }
    }
}

impl Link {
    /// `statement` if it does nothing but import or export names.
    fn of(statement: &Statement<'_>) -> Option<Self> {
        let (names, clause) = match statement {
            Statement::ImportDeclaration(import) => {
                let names = import.specifiers.iter().flatten();
                let names = names.map(|specifier| {
                    let local = specifier.local().name.to_string();
                    (specifier.span(), LinkedName::Local(local))
                });
                (names.collect(), import_clause(import))
            }
            Statement::ExportNamedDeclaration(export) => {
                let names = export.specifiers.iter().map(|specifier| {
                    let local = module_export_name(&specifier.local);
                    (specifier.span, LinkedName::Local(local))
                });
                (names.collect(), None)
            }
            Statement::ExportFromDeclaration(export) => {
                let names = export.specifiers.iter().map(|specifier| {
                    let name = module_export_name(&specifier.local);
                    let source = js_str_text(export.source.value).into_owned();
                    (specifier.span, LinkedName::Foreign(source, name))
                });
                (names.collect(), None)
            }
            Statement::ExportAllDeclaration(export) => {
                let source = js_str_text(export.source.value).into_owned();
                (vec![(export.span, LinkedName::All(source))], None)
            }
            _ => return None,
        };
        Some(Self {
            span: statement.span(),
            names,
            is_import: matches!(statement, Statement::ImportDeclaration(_)),
            clause,
        })
    }
}

/// The part of `import` that names what it imports, when the module it asks for is
/// evaluated without it too.
fn import_clause(import: &ImportDeclaration<'_>) -> Option<Span> {
    /// The length of the keyword `import`.
    const KEYWORD: u32 = 6;
    (import.import_kind != ImportOrExportKind::Type).then(|| {
        Span::new(
            import.span.start.saturating_add(KEYWORD),
            import.source.span.start,
        )
    })
}

/// The declaration in `statement`, exported or not.
fn declaration_in<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s Declaration<'a>> {
    match statement {
        Statement::ExportDeclaration(export) => Some(&export.declaration),
        other => other.as_declaration(),
    }
}

/// The names that `statement` declares.
fn declared_names(statement: &Statement<'_>) -> Vec<String> {
    let named = match statement {
        Statement::ExportDefaultDeclaration(export) => match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => function.id.as_ref(),
            ExportDefaultDeclarationKind::ClassDeclaration(class) => class.id.as_ref(),
            ExportDefaultDeclarationKind::TSInterfaceDeclaration(shape) => Some(&shape.id),
            _ => None,
        },
        other => match declaration_in(other) {
            Some(Declaration::VariableDeclaration(variables)) => {
                return variables
                    .declarations
                    .iter()
                    .flat_map(|declared| declared.id.get_binding_identifiers())
                    .map(|name| name.name.to_string())
                    .collect();
            }
            Some(declaration) => declaration.id(),
            None => None,
        },
    };
    named
        .map(|name| name.name.to_string())
        .into_iter()
        .collect()
}

/// Whether evaluating `statement` may do more than bind what it declares.
fn may_do_something<'a>(statement: &Statement<'a>, globals: &Globals<'_, 'a>) -> bool {
    let class = |class: &Class<'a>| !class.declare && class.may_have_side_effects(globals);
    if let Statement::ExportDefaultDeclaration(export) = statement {
        return match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(_)
            | ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => false,
            ExportDefaultDeclarationKind::ClassDeclaration(declared) => class(declared),
            value => value
                .as_expression()
                .is_none_or(|value| value.may_have_side_effects(globals)),
        };
    }
    match declaration_in(statement) {
        Some(
            Declaration::FunctionDeclaration(_)
            | Declaration::TSInterfaceDeclaration(_)
            | Declaration::TSTypeAliasDeclaration(_)
            | Declaration::TSEnumDeclaration(_),
        ) => false,
        Some(Declaration::ClassDeclaration(declared)) => class(declared),
        Some(Declaration::VariableDeclaration(variables)) => {
            !variables.declare && variables.may_have_side_effects(globals)
        }
        Some(Declaration::TSNamespaceDeclaration(namespace)) => !namespace.declare,
        // One adds to the types of the whole program.
        Some(
            Declaration::TSGlobalDeclaration(_)
            | Declaration::TSExternalModuleDeclaration(_)
            | Declaration::TSImportEqualsDeclaration(_),
        ) => true,
        None => statement.may_have_side_effects(globals),
    }
}

/// What the analysis of side effects asks of a module: which names are globals. All else
/// is as careful as a bundler is without options.
struct Globals<'s, 'a>(&'s Semantic<'a>);

impl<'a> GlobalContext<'a> for Globals<'_, 'a> {
    fn is_global_reference(&self, reference: &IdentifierReference<'a>) -> bool {
        reference.is_global_reference(self.0.scoping())
    }
}

impl<'a> MayHaveSideEffectsContext<'a> for Globals<'_, 'a> {
    fn annotations(&self) -> bool {
        false
    }

    fn manual_pure_functions(&self, _callee: &Expression<'_>) -> bool {
        false
    }

    fn property_read_side_effects(&self) -> PropertyReadSideEffects {
        PropertyReadSideEffects::All
    }

    fn unknown_global_side_effects(&self) -> bool {
        true
    }
}

/// The modules a statement asks for while it runs, or names a type of.
struct AskedModules(Vec<Use>);

impl<'a> Visit<'a> for AskedModules {
    fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
        if let Expression::StringLiteral(source) = &import.source {
            let source = js_str_text(source.value).into_owned();
            self.0.push(Use::Module(source, AskedBy::Import, None));
        }
        walk::walk_import_expression(self, import);
    }

    fn visit_call_expression(&mut self, call: &oxc::ast::ast::CallExpression<'a>) {
        if let Some(source) = call.common_js_require() {
            let source = js_str_text(source.value).into_owned();
            self.0.push(Use::Module(source, AskedBy::Require, None));
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_ts_import_type(&mut self, import: &TSImportType<'a>) {
        let source = js_str_text(import.source.value).into_owned();
        let name = import.qualifier.as_ref().map(first_name);
        self.0.push(Use::Module(source, AskedBy::Import, name));
        walk::walk_ts_import_type(self, import);
    }
}

/// The first name of `qualifier`.
fn first_name(qualifier: &TSImportTypeQualifier<'_>) -> String {
    match qualifier {
        TSImportTypeQualifier::Identifier(name) => name.name.to_string(),
        TSImportTypeQualifier::QualifiedName(name) => first_name(&name.left),
    }
}

/// A statement of a program: the place of its module, and its own in that.
type Place = (usize, usize);

/// What of a program is reached.
struct Reach<'m> {
    /// The modules of the program.
    modules: &'m [ProgramModule<'m>],
    /// The key and the top level of each.
    outlines: &'m [(ModuleKey, Outline)],
    /// Says what each name of a module is.
    graph: &'m ModuleGraph,
    /// The place of each module.
    places: HashMap<&'m ModuleKey, usize>,
    /// The statements that declare each name of each module.
    declared: HashMap<(usize, &'m str), Vec<usize>>,
    /// The statements reached so far.
    reached: HashSet<Place>,
    /// Those whose own names are still to follow.
    pending: VecDeque<Place>,
}

impl<'m> Reach<'m> {
    /// Nothing of `modules` reached yet.
    fn new(
        modules: &'m [ProgramModule<'m>],
        outlines: &'m [(ModuleKey, Outline)],
        graph: &'m ModuleGraph,
    ) -> Self {
        let mut declared = HashMap::<_, Vec<_>>::new();
        for (module, (_, outline)) in outlines.iter().enumerate() {
            for (index, statement) in outline.statements.iter().enumerate() {
                for name in &statement.declares {
                    declared
                        .entry((module, name.as_str()))
                        .or_default()
                        .push(index);
                }
            }
        }
        let places = outlines.iter().enumerate();
        Self {
            modules,
            outlines,
            graph,
            places: places.map(|(place, (key, _))| (key, place)).collect(),
            declared,
            reached: HashSet::new(),
            pending: VecDeque::new(),
        }
    }

    /// Reach what runs anyway, and from there all that is named.
    fn follow(&mut self) {
        let (modules, outlines) = (self.modules, self.outlines);
        for (module, (source, (key, outline))) in modules.iter().zip(outlines).enumerate() {
            for (index, statement) in outline.statements.iter().enumerate() {
                if !source.published || source.evaluated && statement.has_effect {
                    self.reach((module, index));
                }
            }
            if !source.published {
                let names = outline.links.iter().flat_map(|link| &link.names);
                for (_, name) in names {
                    self.reach_link(key, name);
                }
            }
        }
        while let Some((module, index)) = self.pending.pop_front() {
            let Some((key, outline)) = outlines.get(module) else {
                continue;
            };
            let uses = outline
                .statements
                .get(index)
                .map(|statement| &statement.uses);
            for used in uses.into_iter().flatten() {
                match used {
                    Use::Name(name, member) => self.reach_name(module, name, member.as_deref()),
                    Use::Module(specifier, by, name) => {
                        let asked = self.graph.resolve_specifier(key, specifier, *by);
                        if let Some(asked) = asked {
                            self.reach_exports(&asked, name.as_deref());
                        }
                    }
                }
            }
        }
    }

    /// Reach the statement at `place`.
    fn reach(&mut self, place: Place) {
        if self.reached.insert(place) {
            self.pending.push_back(place);
        }
    }

    /// Reach what the program's own module `key` imports or exports again as `name`. Of a
    /// whole module imported under a name, only what is read of it is reached.
    fn reach_link(&mut self, key: &ModuleKey, name: &LinkedName) {
        match name {
            LinkedName::Local(local) => {
                if let Some(ExportTarget::Binding(declared)) = self.graph.imported(key, local) {
                    self.reach_declaration(&declared);
                }
            }
            LinkedName::Foreign(specifier, name) => {
                let asked = self
                    .graph
                    .resolve_specifier(key, specifier, AskedBy::Import);
                if let Some(asked) = asked {
                    self.reach_exports(&asked, Some(name));
                }
            }
            LinkedName::All(specifier) => {
                let asked = self
                    .graph
                    .resolve_specifier(key, specifier, AskedBy::Import);
                if let Some(asked) = asked {
                    self.reach_exports(&asked, None);
                }
            }
        }
    }

    /// Reach what `name` is in the module at `module`: of a whole module, its `member`, or
    /// all of it when its object is used.
    fn reach_name(&mut self, module: usize, name: &str, member: Option<&str>) {
        let Some((key, _)) = self.outlines.get(module) else {
            return;
        };
        match self.graph.imported(key, name) {
            Some(ExportTarget::Binding(declared)) => self.reach_declaration(&declared),
            Some(ExportTarget::Namespace(namespace)) => self.reach_exports(&namespace, member),
            None => self.reach_declared(module, name),
        }
    }

    /// Reach what the module `key` exports as `name`, or all it exports.
    fn reach_exports(&mut self, key: &ModuleKey, name: Option<&str>) {
        let Some(name) = name else {
            for (exported, _) in self.graph.namespace_exports(key) {
                self.reach_exports(key, Some(&exported));
            }
            return;
        };
        match self.graph.exported_binding(key, name) {
            Some(ExportTarget::Binding(declared)) => self.reach_declaration(&declared),
            Some(ExportTarget::Namespace(namespace)) => self.reach_exports(&namespace, None),
            None => {}
        }
    }

    /// Reach the statements that declare `declared`.
    fn reach_declaration(&mut self, declared: &QualifiedExport) {
        if let Some((module, name)) = self.declaration(declared) {
            self.reach_declared(module, &name);
        }
    }

    /// Reach the statements of the module at `module` that declare `name`.
    fn reach_declared(&mut self, module: usize, name: &str) {
        let declared = self.declared.get(&(module, name)).cloned();
        for index in declared.unwrap_or_default() {
            self.reach((module, index));
        }
    }

    /// The place of the module that declares `declared`, and the name it has at the top
    /// level there: a member belongs to what holds it.
    fn declaration(&self, declared: &QualifiedExport) -> Option<(usize, String)> {
        let (module, path) = if let Some(module) = self.places.get(&declared.module) {
            (*module, declared.name.as_str())
        } else {
            let (file, namespace) = declared.module.as_str().rsplit_once('#')?;
            (*self.places.get(&ModuleKey::of_path(file))?, namespace)
        };
        let name = path.split('.').next().unwrap_or(path);
        Some((module, name.to_owned()))
    }

    /// Whether `target` is code of a package that nothing reaches.
    fn is_left_out(&self, target: &ExportTarget) -> bool {
        let ExportTarget::Binding(declared) = target else {
            return false;
        };
        self.declaration(declared).is_some_and(|(module, name)| {
            self.declared
                .get(&(module, name.as_str()))
                .is_some_and(|statements| {
                    (statements.iter()).all(|index| !self.reached.contains(&(module, *index)))
                })
        })
    }

    /// Whether `name`, which the module at `module` imports or exports, is of code that
    /// nothing reaches.
    fn names_nothing(&self, module: usize, name: &LinkedName) -> bool {
        let Some((key, _)) = self.outlines.get(module) else {
            return false;
        };
        let target = match name {
            LinkedName::Local(local) => {
                Some(self.graph.imported(key, local).unwrap_or_else(|| {
                    ExportTarget::Binding(QualifiedExport {
                        module: key.clone(),
                        name: local.clone(),
                    })
                }))
            }
            LinkedName::Foreign(specifier, name) => self
                .graph
                .resolve_specifier(key, specifier, AskedBy::Import)
                .and_then(|asked| self.graph.exported_binding(&asked, name)),
            LinkedName::All(_) => None,
        };
        target.is_some_and(|target| self.is_left_out(&target))
    }

    /// How much of the module at `module` is reached.
    fn of(&self, module: usize) -> Reached {
        let (Some(source), Some((_, outline))) =
            (self.modules.get(module), self.outlines.get(module))
        else {
            return Reached::Whole;
        };
        if !source.published {
            return Reached::Whole;
        }
        let unreached: Vec<_> = outline
            .statements
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.reached.contains(&(module, *index)))
            .map(|(_, statement)| statement.span)
            .collect();
        // Names still pass through a module that only exports those of others.
        let hands_out = |link: &Link| {
            let mut names = link.names.iter();
            !link.is_import && names.any(|(_, name)| !self.names_nothing(module, name))
        };
        if !source.evaluated
            && unreached.len() == outline.statements.len()
            && !outline.links.iter().any(hands_out)
        {
            return Reached::Nothing;
        }
        let mut text = Blanked(source.source.as_bytes().to_vec());
        for span in unreached {
            text.blank(span);
        }
        for link in &outline.links {
            let names = link.names.iter().map(|(span, name)| {
                let unused = self.names_nothing(module, name);
                (*span, unused)
            });
            text.blank_names(link, &names.collect::<Vec<_>>());
        }
        text.finish().map_or(Reached::Whole, Reached::Part)
    }
}

/// Where the bytes of `span` are in its text.
fn bytes_of(span: Span) -> Range<usize> {
    let offset = |at: u32| usize::try_from(at).unwrap_or(usize::MAX);
    offset(span.start)..offset(span.end)
}

/// The text of a module, of which parts are blanked.
struct Blanked(Vec<u8>);

impl Blanked {
    /// Write a space over each byte of `span`. The lines stay.
    fn blank(&mut self, span: Span) {
        let range = bytes_of(span);
        for byte in self.0.get_mut(range).into_iter().flatten() {
            if !matches!(byte, b'\n' | b'\r') {
                *byte = b' ';
            }
        }
    }

    /// Take the names of `link` out that are unused, with the comma behind each.
    fn blank_names(&mut self, link: &Link, names: &[(Span, bool)]) {
        if !names.is_empty() && names.iter().all(|(_, unused)| *unused) {
            match link.clause {
                Some(clause) => self.blank(clause),
                None => self.blank(link.span),
            }
            return;
        }
        for (span, _) in names.iter().filter(|(_, unused)| *unused) {
            let end = bytes_of(*span).end;
            let behind = self.0.get(end..).unwrap_or_default();
            let gap = behind.iter().take_while(|byte| byte.is_ascii_whitespace());
            let next = end.saturating_add(gap.count());
            // A comment in between keeps the name, which does no harm.
            match self.0.get(next) {
                Some(b',') => {
                    self.blank(*span);
                    self.0.splice(next..=next, *b" ");
                }
                Some(b'}') => self.blank(*span),
                _ => {}
            }
        }
    }

    /// The text, which is a module whatever is left of it.
    fn finish(self) -> Option<String> {
        let mut text = String::from_utf8(self.0).ok()?;
        text.push_str("\nexport {};\n");
        Some(text)
    }
}
