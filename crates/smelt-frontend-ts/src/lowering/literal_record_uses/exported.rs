//! The uses other modules make of an exported literal binding.
//!
//! `export const point = { x: 1 }` is one object for the whole program: its
//! own module and every importer read the one binding. Which record it is
//! built as depends on all of their uses, and a module lowers on its own, so
//! they are gathered here once, over the parsed program, before any lowers.
//!
//! An exported flow is followed by the module graph to the names that read it:
//!
//! - a named or default import, whose references are classified as the
//!   binding's own are ([`Analysis::symbol_flows`]);
//! - a member read off a namespace import (`points.point`), which is a
//!   reference to the binding; any other use of a namespace object that holds
//!   it hands the whole object on, and the binding with it;
//! - an exported alias of it (`export const again = point`), whose importers
//!   are followed in turn.
//!
//! # What stays out
//!
//! A binding code outside the program can import has uses nobody can list. It
//! keeps the dictionary it always had: every export of an entry module, and of
//! a module some code loads by name at run time (`import("./points")`). So
//! does one whose importers observe its key set: a kept dictionary is shared
//! with records through its own module only ([`LiteralRecordUses::kept_map_slots`]).
//!
//! # Requirements
//!
//! - **Behavior**: an exported literal that takes a record is the same object
//!   to every module: identity, writes both ways and key order are what Node
//!   shows.
//! - **Type preservation**: the binding, the uses of its importers and the
//!   parameters it is handed to have one type.
//! - **Conservative**: a use that cannot be listed or classified keeps the
//!   dictionary.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use oxc::ast::AstKind;
use oxc::ast::ast::{Argument, Expression, Program, Statement};
use oxc::semantic::{Semantic, SemanticBuilder};
use oxc::span::GetSpan;
use smelt_ts_model::AskedBy;

use super::{Analysis, Disqualifier, Shape, SlotFile, SlotUse, candidate, holds_object_literal};
use crate::ModuleGraph;
use crate::context::{ModuleKey, QualifiedExport};
use crate::lowering::absent_reads::ProgramModule;
use crate::lowering::js_text::js_str_text;
use crate::module_graph::ExportTarget;

/// What the importers of one exported literal do with it: the declared slots
/// it lands in there, or why it keeps its dictionary.
pub(super) type ImportedUses = Result<Vec<SlotUse>, Disqualifier>;

/// The uses importers make of the exported literal bindings of a crate.
#[derive(Debug, Default)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the crate's context holds it, outside this private module"
)]
pub(crate) struct ExportedLiterals {
    /// The path of each module, by its [`SlotFile::Module`] index.
    files: Vec<(ModuleKey, String)>,
    /// The imported uses of each module's exported literals, by the start of
    /// the binding identifier.
    uses: HashMap<ModuleKey, HashMap<u32, ImportedUses>>,
}

impl ExportedLiterals {
    /// Gather them over the modules of a program.
    pub(in crate::lowering) fn collect(program: &ProgramUses<'_, '_>) -> Self {
        let modules = program.modules;
        let mut uses = HashMap::new();
        for (index, module) in modules.iter().enumerate() {
            if declares_literal(module.program)
                && let Some(found) = program.exported_literals(index)
                && !found.is_empty()
            {
                uses.insert(module.key.clone(), found);
            }
        }
        Self {
            files: modules
                .iter()
                .map(|module| (module.key.clone(), module.path.clone()))
                .collect(),
            uses,
        }
    }

    /// The imported uses of the literals the module `key` exports.
    pub(super) fn of_module(&self, key: &ModuleKey) -> Option<&HashMap<u32, ImportedUses>> {
        self.uses.get(key)
    }

    /// The path of the module numbered `index`.
    pub(in crate::lowering) fn path(&self, index: usize) -> Option<&str> {
        self.files.get(index).map(|(_, path)| path.as_str())
    }
}

/// Whether `program` declares, at its top level, a binding that holds an
/// object literal.
fn declares_literal(program: &Program<'_>) -> bool {
    program.body.iter().any(|statement| {
        let variables = match statement {
            Statement::VariableDeclaration(variables) => Some(&**variables),
            Statement::ExportDeclaration(export) => match &export.declaration {
                oxc::ast::ast::Declaration::VariableDeclaration(variables) => Some(&**variables),
                _ => None,
            },
            _ => None,
        };
        variables.is_some_and(|variables| {
            variables.declarations.iter().any(|declarator| {
                declarator.type_annotation.is_none()
                    && declarator.init.as_ref().is_some_and(holds_object_literal)
            })
        })
    })
}

/// One name a module reads a binding or a namespace object by.
struct Importer {
    /// The importing module, by its place in the program.
    module: usize,
    /// The import's local name.
    local: String,
}

/// The parsed program, and what its modules import from each other.
pub(in crate::lowering) struct ProgramUses<'model, 'ast> {
    /// The links between the modules.
    graph: &'model ModuleGraph,
    /// The modules, parsed.
    modules: &'model [ProgramModule<'ast>],
    /// The place of each module in `modules`.
    places: HashMap<ModuleKey, usize>,
    /// The semantic model of each module, built when a flow reaches it.
    semantics: Vec<OnceCell<Semantic<'ast>>>,
    /// The imports of each binding.
    named: HashMap<QualifiedExport, Vec<Importer>>,
    /// The imports of each namespace object.
    namespaces: BTreeMap<ModuleKey, Vec<Importer>>,
    /// The bindings code nobody lists can read; `None` when that is any.
    exposed: Option<HashSet<QualifiedExport>>,
}

impl<'model, 'ast> ProgramUses<'model, 'ast> {
    /// Index the imports of the `modules` of a program linked by `graph`, whose
    /// `public` modules code outside the program can import.
    pub(in crate::lowering) fn new(
        graph: &'model ModuleGraph,
        modules: &'model [ProgramModule<'ast>],
        public: &[ModuleKey],
    ) -> Self {
        let mut named: HashMap<_, Vec<_>> = HashMap::new();
        let mut namespaces: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (module, record) in modules.iter().enumerate() {
            for (local, target) in graph.value_imports(&record.key) {
                let importer = Importer { module, local };
                match target {
                    ExportTarget::Binding(binding) => {
                        named.entry(binding).or_default().push(importer);
                    }
                    ExportTarget::Namespace(key) => {
                        namespaces.entry(key).or_default().push(importer);
                    }
                }
            }
        }
        let mut exposed = HashSet::new();
        let mut visited = HashSet::new();
        for key in public {
            expose(graph, key, &mut exposed, &mut visited);
        }
        let mut listed = true;
        for module in modules {
            let mut loads = LoadedModules {
                graph,
                importer: &module.key,
                loaded: Vec::new(),
                unknown: false,
            };
            oxc::ast_visit::Visit::visit_program(&mut loads, module.program);
            listed &= !loads.unknown;
            for key in loads.loaded {
                expose(graph, &key, &mut exposed, &mut visited);
            }
        }
        Self {
            graph,
            modules,
            places: modules
                .iter()
                .enumerate()
                .map(|(place, module)| (module.key.clone(), place))
                .collect(),
            semantics: modules.iter().map(|_| OnceCell::new()).collect(),
            named,
            namespaces,
            exposed: listed.then_some(exposed),
        }
    }

    /// The flows of the module at `place`, whose declared slots are named as
    /// its own.
    fn analysis(&self, place: usize) -> Option<Analysis<'_, 'ast>> {
        Some(Analysis::new(
            self.semantic(place)?,
            SlotFile::Module(place),
        ))
    }

    /// The semantic model of the module at `place`.
    pub(in crate::lowering) fn semantic(&self, place: usize) -> Option<&Semantic<'ast>> {
        let module = self.modules.get(place)?;
        Some(self.semantics.get(place)?.get_or_init(|| {
            SemanticBuilder::new()
                .with_build_nodes(true)
                .build(module.program)
                .semantic
        }))
    }

    /// The modules of the program.
    pub(in crate::lowering) const fn modules(&self) -> &'model [ProgramModule<'ast>] {
        self.modules
    }

    /// The modules that import `binding`, each with its own name for it.
    pub(in crate::lowering) fn importers(
        &self,
        binding: &QualifiedExport,
    ) -> impl Iterator<Item = (usize, &str)> {
        self.named
            .get(binding)
            .into_iter()
            .flatten()
            .map(|importer| (importer.module, importer.local.as_str()))
    }

    /// Whether `binding` has uses that [`Self::importers`] does not list: code outside the
    /// program can read it, a namespace object holds it, or a default export its value.
    pub(in crate::lowering) fn is_out_of_sight(&self, binding: &QualifiedExport) -> bool {
        self.graph.default_copies(&binding.module, &binding.name)
            || self
                .exposed
                .as_ref()
                .is_none_or(|exposed| exposed.contains(binding))
            || self
                .namespaces
                .keys()
                .any(|namespace| self.holds(namespace, binding, &mut HashSet::new()))
    }

    /// The imported uses of every literal the module at `place` exports.
    fn exported_literals(&self, place: usize) -> Option<HashMap<u32, ImportedUses>> {
        let analysis = self.analysis(place)?;
        let mut found = HashMap::new();
        for node in analysis.nodes.iter() {
            let Some((binding, init)) = candidate(node.kind()) else {
                continue;
            };
            analysis.clear();
            let decided = analysis.decide(binding.symbol_id.get(), init);
            let left = analysis.left.take();
            // One its own module keeps a dictionary stays that one.
            if left.is_empty() || decided.is_err() {
                continue;
            }
            found.insert(binding.span.start, self.follow(place, left));
        }
        Some(found)
    }

    /// The uses importers make of the flows `left`, exported by the module at
    /// `place` under the names of the bindings that hold them.
    fn follow(&self, place: usize, left: Vec<(String, Shape)>) -> ImportedUses {
        let mut slots = Vec::new();
        let mut seen = HashSet::new();
        let mut pending: Vec<_> = left
            .into_iter()
            .map(|(name, shape)| (place, name, shape))
            .collect();
        while let Some((declaring, name, shape)) = pending.pop() {
            let key = &self.modules.get(declaring).ok_or(Disqualifier::Escape)?.key;
            let binding = QualifiedExport {
                module: key.clone(),
                name,
            };
            // A member of a namespace the module declares (`N.a`) is read
            // through the namespace's own object, and `export default x` of
            // a `let` holds the value under a name of its own.
            if binding.name.contains('.')
                || self.graph.default_copies(key, &binding.name)
                || self
                    .exposed
                    .as_ref()
                    .is_none_or(|exposed| exposed.contains(&binding))
            {
                return Err(Disqualifier::Escape);
            }
            if !seen.insert(binding.clone()) {
                continue;
            }
            for importer in self.named.get(&binding).into_iter().flatten() {
                let analysis = self.analysis(importer.module).ok_or(Disqualifier::Escape)?;
                let symbol = analysis
                    .scoping
                    .get_root_binding(importer.local.as_str().into())
                    .ok_or(Disqualifier::Escape)?;
                let mut visiting = HashSet::new();
                analysis
                    .symbol_flows(symbol, &shape, &mut visiting)
                    .map_err(imported)?;
                self.leave(importer.module, &analysis, &mut slots, &mut pending);
            }
            for (namespace, importers) in &self.namespaces {
                if !self.holds(namespace, &binding, &mut HashSet::new()) {
                    continue;
                }
                for importer in importers {
                    let analysis = self.analysis(importer.module).ok_or(Disqualifier::Escape)?;
                    self.members(&analysis, namespace, &importer.local, &binding, &shape)?;
                    self.leave(importer.module, &analysis, &mut slots, &mut pending);
                }
            }
        }
        Ok(slots)
    }

    /// Take the slots and the exported flows `analysis` found in the module at
    /// `place`.
    fn leave(
        &self,
        place: usize,
        analysis: &Analysis<'_, 'ast>,
        slots: &mut Vec<SlotUse>,
        pending: &mut Vec<(usize, String, Shape)>,
    ) {
        slots.extend(analysis.arguments.take());
        analysis.values.borrow_mut().clear();
        // An import exported again is the binding it imports, whose importers
        // the graph already lists.
        let imports = |name: &str| {
            self.modules
                .get(place)
                .is_some_and(|module| self.graph.imports_name(&module.key, name))
        };
        pending.extend(
            analysis
                .left
                .take()
                .into_iter()
                .filter(|(name, _)| !imports(name))
                .map(|(name, shape)| (place, name, shape)),
        );
    }

    /// Classify every read of `binding`, a flow of `shape`, off the namespace
    /// object `namespace` that the module of `analysis` imports as `local`.
    fn members(
        &self,
        analysis: &Analysis<'_, 'ast>,
        namespace: &ModuleKey,
        local: &str,
        binding: &QualifiedExport,
        shape: &Shape,
    ) -> Result<(), Disqualifier> {
        let symbol = analysis
            .scoping
            .get_root_binding(local.into())
            .ok_or(Disqualifier::Escape)?;
        for reference in analysis.scoping.get_resolved_references(symbol) {
            if reference.is_type() || reference.flags().is_value_as_type() {
                continue;
            }
            let object = analysis.unwrapped(reference.node_id());
            let span = analysis.nodes.kind(object).span();
            let parent = analysis.nodes.parent_id(object);
            let AstKind::StaticMemberExpression(member) = analysis.nodes.kind(parent) else {
                return Err(Disqualifier::Escape);
            };
            if member.object.span() != span {
                return Err(Disqualifier::Escape);
            }
            match self
                .graph
                .exported_binding(namespace, member.property.name.as_str())
            {
                Some(ExportTarget::Binding(read)) if read == *binding => {
                    analysis
                        .classify(parent, shape, &mut HashSet::new())
                        .map_err(imported)?;
                }
                Some(ExportTarget::Namespace(inner))
                    if self.holds(&inner, binding, &mut HashSet::new()) =>
                {
                    return Err(Disqualifier::Escape);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Whether `binding` can be read off the namespace object of `module`, or
    /// off one of the namespace objects it holds.
    fn holds(
        &self,
        module: &ModuleKey,
        binding: &QualifiedExport,
        visited: &mut HashSet<ModuleKey>,
    ) -> bool {
        // A module of the program that exports nothing of the kind is most of
        // them, and one no import names as a namespace is never asked.
        visited.insert(module.clone())
            && self.places.contains_key(&binding.module)
            && self
                .graph
                .namespace_exports(module)
                .into_iter()
                .any(|(_, target)| match target {
                    ExportTarget::Binding(read) => read == *binding,
                    ExportTarget::Namespace(inner) => self.holds(&inner, binding, visited),
                })
    }
}

/// Why an exported literal keeps its dictionary, given why an importer's use
/// does: a dictionary kept for its keys is shared with records through its own
/// module only.
fn imported(disqualifier: Disqualifier) -> Disqualifier {
    match disqualifier {
        Disqualifier::Keys => Disqualifier::Escape,
        other => other,
    }
}

/// Add every binding the namespace object of `module` gives access to.
fn expose(
    graph: &ModuleGraph,
    module: &ModuleKey,
    exposed: &mut HashSet<QualifiedExport>,
    visited: &mut HashSet<ModuleKey>,
) {
    if !visited.insert(module.clone()) {
        return;
    }
    for (_, target) in graph.namespace_exports(module) {
        match target {
            ExportTarget::Binding(binding) => {
                exposed.insert(binding);
            }
            ExportTarget::Namespace(inner) => expose(graph, &inner, exposed, visited),
        }
    }
}

/// The modules a module loads by name while it runs: `import("./points")`, and
/// any call handed the specifier of a module (`require("./points")`).
struct LoadedModules<'model> {
    /// The links between the modules.
    graph: &'model ModuleGraph,
    /// The module read.
    importer: &'model ModuleKey,
    /// The modules it loads.
    loaded: Vec<ModuleKey>,
    /// Whether it loads one its source does not name.
    unknown: bool,
}

impl<'ast> oxc::ast_visit::Visit<'ast> for LoadedModules<'_> {
    fn visit_import_expression(&mut self, import: &oxc::ast::ast::ImportExpression<'ast>) {
        match &import.source {
            Expression::StringLiteral(specifier) => {
                let specifier = js_str_text(specifier.value);
                let by = crate::loaded_modules::asked_by(import);
                match self.graph.resolve_specifier(self.importer, &specifier, by) {
                    Some(module) => self.loaded.push(module),
                    // A package, or a relative module the crate leaves out.
                    None => self.unknown |= specifier.starts_with('.'),
                }
            }
            _ => self.unknown = true,
        }
        oxc::ast_visit::walk::walk_import_expression(self, import);
    }

    fn visit_call_expression(&mut self, call: &oxc::ast::ast::CallExpression<'ast>) {
        for argument in &call.arguments {
            if let Argument::StringLiteral(specifier) = argument {
                let specifier = js_str_text(specifier.value);
                self.loaded.extend(
                    [AskedBy::Import, AskedBy::Require].iter().filter_map(|by| {
                        self.graph.resolve_specifier(self.importer, &specifier, *by)
                    }),
                );
            }
        }
        oxc::ast_visit::walk::walk_call_expression(self, call);
    }

    fn visit_ts_import_equals_declaration(
        &mut self,
        import: &oxc::ast::ast::TSImportEqualsDeclaration<'ast>,
    ) {
        if let oxc::ast::ast::TSModuleReference::ExternalModuleReference(module) =
            &import.module_reference
        {
            let specifier = js_str_text(module.expression.value);
            self.loaded.extend(self.graph.resolve_specifier(
                self.importer,
                &specifier,
                AskedBy::Require,
            ));
        }
        oxc::ast_visit::walk::walk_ts_import_equals_declaration(self, import);
    }
}
