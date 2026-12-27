//! What crosses a module boundary: how a lowered module publishes its exported
//! bindings, and how an import binds its local name to one.
//!
//! Which declaration an import names is the module graph's answer
//! (`crate::module_graph`), and every table here is keyed by that declaration.
//! An importer therefore never looks a name up: two modules exporting the same
//! name are two keys.

use super::super::support::const_literal_from_item;
use super::super::{AssertionNarrowing, ModuleBuilder};
use crate::context::{ModuleKey, QualifiedExport};
use crate::lowering::scoped_references::statement_name_uses;
use crate::lowering::support::source_spelling;
use crate::module_graph::{ExportResolution, ExportTarget};
use oxc::ast::ast::{Declaration, Program, Statement, VariableDeclarator};
use smelt_hir::{Item, Type};
use std::collections::{HashMap, HashSet};

impl ModuleBuilder<'_> {
    /// The crate-wide key of this module's binding `name`.
    pub(in crate::lowering) fn export_key(&self, name: impl Into<String>) -> QualifiedExport {
        QualifiedExport {
            module: self.module_key.clone(),
            name: name.into(),
        }
    }

    /// Publish `value` for this module's binding `name` in one crate-wide
    /// table (`table` picks it out of the context).
    pub(in crate::lowering) fn publish_export<V: Clone>(
        &mut self,
        table: impl FnOnce(&mut crate::HirCtx) -> &mut crate::context::ExportTable<V>,
        name: impl Into<String>,
        value: V,
    ) {
        let key = self.export_key(name);
        table(self.ctx).write().insert(key, value);
    }

    /// What importing `imported` from `source` names; `None` when `source` is
    /// no module of the crate.
    pub(in crate::lowering) fn resolve_import(
        &self,
        source: &str,
        imported: &str,
    ) -> Option<ExportResolution> {
        self.ctx
            .module_graph
            .resolve_import(&self.module_key, source, imported)
    }

    /// The declaration the imported name `path` names, if it is in the crate;
    /// see [`ModuleGraph::imported_declaration`](crate::ModuleGraph). Text that
    /// spells a checker type imports what it names.
    pub(in crate::lowering) fn imported_declaration(&self, path: &str) -> Option<QualifiedExport> {
        if let Some(declared) = self.spelled_declarations.declaration(path) {
            return Some(declared.clone());
        }
        self.ctx
            .module_graph
            .imported_declaration(&self.module_key, path)
    }

    /// Bind `local` to the declaration `declared`: its item, the statics hung
    /// off it (`partial.placeholder`) and every fact its module published.
    ///
    /// Binds nothing when the declaring module has published no item for it: Smelt
    /// has none for that declaration. A module an import cycle lowers later has
    /// reserved its items (`import_cycles`).
    pub(in crate::lowering) fn bind_declaration(
        &mut self,
        declared: &QualifiedExport,
        local: &str,
    ) {
        let statics = format!("{}.", declared.name);
        let items = self
            .ctx
            .module_bindings
            .get(&declared.module)
            .map_or_default(|bindings| {
                let own = bindings.get_key_value(&declared.name);
                let hung = bindings
                    .range(statics.clone()..)
                    .take_while(|(name, _)| name.starts_with(&statics));
                own.into_iter()
                    .chain(hung)
                    .map(|(name, item)| (name.clone(), *item))
                    .collect::<Vec<_>>()
            });
        for (name, item) in items {
            let member = name.get(declared.name.len()..).unwrap_or_default();
            self.bind_item(format!("{local}{member}"), item);
            let key = QualifiedExport {
                module: declared.module.clone(),
                name: name.clone(),
            };
            self.adopt_declaration_facts(&key, &format!("{local}{member}"));
        }
        self.adopt_declaration_facts(declared, local);
        // What a namespace of the same name adds to a class or function.
        let added = declared.module.namespace(&declared.name);
        if self.ctx.module_graph.contains(&added) {
            self.bind_namespace(&added, local);
        }
    }

    /// Bind `local` to the item `item` in every table a name of its kind is
    /// read from.
    fn bind_item(&mut self, local: String, item: smelt_hir::ItemId) {
        self.items.insert(local.clone(), item);
        self.adopt_imported_predicate(item, &local);
        match self.item_ref(item) {
            Item::Class(_) => self.classes.register(local, item),
            Item::Interface(_) => self.interfaces.register_alias(local, item),
            // An imported primitive constant (`export const stringTag =
            // '[object String]'`) folds in the importer, so it can be a switch
            // case label and fill other constant positions.
            Item::Const(const_item) => {
                if let Some(value) = const_literal_from_item(&self.ctx.krate, const_item) {
                    self.consts.set_literal(local, value);
                }
            }
            Item::Function(_) | Item::TypeAlias(_) | Item::MutableGlobal(_) => {}
        }
    }

    /// Bind `local` to the namespace object of `module`: each export `name`
    /// becomes `local.name`, and a namespace it exports becomes
    /// `local.name.member`.
    pub(in crate::lowering) fn bind_namespace(&mut self, module: &ModuleKey, local: &str) {
        self.bind_namespace_members(module, local, &mut Vec::new());
    }

    /// Bind each export of `module` under its own name.
    pub(super) fn bind_module_exports(&mut self, module: &ModuleKey) {
        for (name, target) in self.ctx.module_graph.namespace_exports(module) {
            if let ExportTarget::Binding(declared) = target {
                self.bind_declaration(&declared, &name);
            }
        }
    }

    /// [`Self::bind_namespace`], inside the namespaces `open`: a module whose
    /// namespace reaches itself is bound once.
    fn bind_namespace_members(
        &mut self,
        module: &ModuleKey,
        local: &str,
        open: &mut Vec<ModuleKey>,
    ) {
        if open.contains(module) {
            return;
        }
        open.push(module.clone());
        for (name, target) in self.ctx.module_graph.namespace_exports(module) {
            let member = format!("{local}.{name}");
            match target {
                ExportTarget::Binding(declared) => self.bind_declaration(&declared, &member),
                ExportTarget::Namespace(nested) => {
                    self.imports.mark_namespace(member.clone());
                    self.bind_namespace_members(&nested, &member, open);
                }
            }
        }
        open.pop();
    }

    /// Copy the facts published about `declared` into this module's tables
    /// under the local binding `local`: an object constant and its value
    /// projection, a collection, an enum, a namespace object, overloads
    /// and a rest parameter.
    fn adopt_declaration_facts(&mut self, declared: &QualifiedExport, local: &str) {
        let local = local.to_owned();
        if let Some(value) = self.ctx.object_consts.get(declared).cloned() {
            self.consts.set_object(local.clone(), value);
        }
        if let Some(value) = self.ctx.object_value_collections.get(declared).cloned() {
            self.consts
                .set_object_value_collection(local.clone(), value);
        }
        if let Some(value) = self.ctx.const_collections.get(declared).cloned() {
            self.consts.set_collection(local.clone(), value);
        }
        if let Some(value) = self.ctx.const_literals.get(declared).cloned() {
            self.consts.set_literal(local.clone(), value);
        }
        if let Some(facts) = self.ctx.enums.get(declared).cloned() {
            self.consts.set_enum(local.clone(), facts);
        }
        if let Some(namespace) = self.ctx.object_namespaces.get(declared).cloned() {
            self.object_namespaces
                .write()
                .insert(local.clone(), namespace);
        }
        if let Some(overloads) = self.ctx.overloads.get(declared).cloned() {
            self.functions.set_overloads(local.clone(), overloads);
        }
        if let Some(rest) = self.ctx.function_rests.get(declared).copied() {
            self.functions.set_rest(local, rest);
        }
    }

    /// The bindings this module's variable statements declare and an export
    /// specifier exports.
    pub(super) fn specifier_exported_names(&self, program: &Program<'_>) -> Vec<String> {
        let Some(record) = self.ctx.module_graph.module(&self.module_key) else {
            return Vec::new();
        };
        let exported = record.exported_bindings();
        program
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::VariableDeclaration(variable) => Some(&variable.declarations),
                _ => None,
            })
            .flatten()
            .flat_map(|declarator| declarator.id.get_binding_identifiers())
            .map(|binding| binding.name.to_string())
            .filter(|name| exported.contains(name))
            .collect()
    }

    /// The declarators of the bindings this module exports with an `export`
    /// declaration (`export const box = make()`): the declarations whose one
    /// value every importer reads. A binding an export specifier names
    /// (`const box = make(); export { box }`) already reads through its slot,
    /// made where its declaration runs (`register_class_value_global_decl`).
    pub(super) fn exported_declarators<'p, 'a>(
        program: &'p Program<'a>,
    ) -> Vec<&'p VariableDeclarator<'a>> {
        program
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::VariableDeclaration(variable) if !variable.declare => {
                        Some(&variable.declarations)
                    }
                    _ => None,
                },
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// Publish the item of every binding this module exports, with the statics
    /// hung off it and what it proves if it is a type predicate. `items` are the
    /// items the module lowered.
    pub(in crate::lowering) fn publish_module_bindings(&mut self, items: &[smelt_hir::ItemId]) {
        let Some(record) = self.ctx.module_graph.module(&self.module_key) else {
            return;
        };
        let ambient = record.is_ambient();
        let exported = record.exported_bindings();
        let globals = record.global_paths();
        for name in exported.iter().chain(&globals) {
            self.publish_binding(name, items);
        }
        if ambient {
            self.ctx.ambient_modules.insert(self.module_key.clone());
        }
        self.publish_global_object_aliases();
    }

    /// List the functions among `items` whose every call is in this module: it
    /// publishes them neither by name nor as a static of another export, and
    /// `program` only ever calls them. A function that is read as a value, for a
    /// callback, an object member or `f.call(..)`, may be called with anything.
    pub(super) fn record_private_functions(
        &mut self,
        program: &Program<'_>,
        items: &[smelt_hir::ItemId],
    ) {
        let own: HashSet<smelt_hir::ItemId> = items.iter().copied().collect();
        let functions: HashMap<&str, smelt_hir::ItemId> = self
            .items
            .iter()
            .filter(|(_, item)| {
                own.contains(*item) && matches!(self.item_ref(**item), Item::Function(_))
            })
            .map(|(name, item)| (name.as_str(), *item))
            .collect();
        let names: HashSet<&str> = functions.keys().copied().collect();
        let mut public: HashSet<smelt_hir::ItemId> = self
            .ctx
            .module_bindings
            .get(&self.module_key)
            .into_iter()
            .flat_map(std::collections::BTreeMap::values)
            .copied()
            .collect();
        for statement in &program.body {
            let uses = statement_name_uses(statement, &names);
            public.extend(
                uses.valued
                    .iter()
                    .filter_map(|name| functions.get(name.as_str())),
            );
        }
        let bound: HashSet<smelt_hir::ItemId> = functions.values().copied().collect();
        let private = items
            .iter()
            .filter(|item| bound.contains(*item) && !public.contains(*item));
        let private: Vec<_> = private.copied().collect();
        self.ctx.krate.private_functions.extend(private);
    }

    /// Publish the item of this module's binding `name`, if it has one, and of
    /// the statics hung off it.
    fn publish_binding(&mut self, name: &str, items: &[smelt_hir::ItemId]) {
        // Either registry can hold the declaration: a class lives in the class
        // registry, everything else in the item map.
        let own = self
            .items
            .get(name)
            .copied()
            .or_else(|| self.classes.item(name))
            .or_else(|| self.interfaces.item(name));
        // A name can declare both a value and a type (`export const matcher =
        // ..; export type matcher = typeof matcher`). An importer finds the type
        // by its symbol, so the item a name binds is the value's.
        let own = own.map(|item| {
            if !self.is_type_only_item(item) {
                return item;
            }
            items
                .iter()
                .copied()
                .find(|other| !self.is_type_only_item(*other) && self.item_is_named(*other, name))
                .unwrap_or(item)
        });
        if let Some(item) = own {
            self.publish_exported_predicate(name, item);
        }
        let statics = format!("{name}.");
        let bindings = self
            .ctx
            .module_bindings
            .entry(self.module_key.clone())
            .or_default();
        bindings.extend(own.map(|item| (name.to_owned(), item)));
        bindings.extend(
            self.items
                .iter()
                .filter(|(key, _)| key.starts_with(&statics))
                .map(|(key, item)| (key.clone(), *item)),
        );
    }

    /// Whether `item` declares a type and no value.
    fn is_type_only_item(&self, item: smelt_hir::ItemId) -> bool {
        matches!(self.item_ref(item), Item::TypeAlias(_) | Item::Interface(_))
    }

    /// Whether the source spells the name of `item` `name`.
    fn item_is_named(&self, item: smelt_hir::ItemId, name: &str) -> bool {
        let symbol = match self.item_ref(item) {
            Item::Function(function) => function.name,
            Item::Class(class) => class.name,
            Item::Interface(interface) => interface.name,
            Item::TypeAlias(alias) => alias.name,
            Item::Const(constant) => constant.name,
            Item::MutableGlobal(global) => global.name,
        };
        source_spelling(&self.ctx.krate, symbol) == Some(name)
    }

    /// Publish what the exported type predicate `local` proves, for importing
    /// modules.
    ///
    /// A predicate whose target has no concrete carrier (`value is any[]`,
    /// `value is PropertyKey`) gives an importer no type to read at, only a cast
    /// into one more erased value per read, so it stays with the module that
    /// spells it.
    fn publish_exported_predicate(&mut self, local: &str, item: smelt_hir::ItemId) {
        let proof = self
            .functions
            .predicate(local)
            .map(|narrowing| (false, narrowing))
            .or_else(|| {
                self.functions
                    .assertion(local)
                    .map(|narrowing| (true, narrowing))
            });
        if let Some((is_assertion, narrowing)) = proof
            && self.has_concrete_carrier(narrowing.target)
        {
            self.ctx.item_predicates.insert(
                item,
                crate::context::ItemPredicate {
                    is_assertion,
                    param_index: narrowing.param_index,
                    target: narrowing.target,
                },
            );
        }
    }

    /// Whether a value of `ty` reaches Rust at a concrete type: a primitive, a
    /// class this crate declares, or a list or option of one.
    fn has_concrete_carrier(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::String | Type::Float | Type::Int | Type::Bool) => true,
            Some(Type::List(item) | Type::Optional(item, _)) => self.has_concrete_carrier(*item),
            Some(Type::Class { name, args }) => {
                args.is_empty()
                    && source_spelling(&self.ctx.krate, *name)
                        .is_some_and(|class| self.classes.item(class).is_some())
            }
            _ => false,
        }
    }

    /// Adopt the type predicate of an imported item under its local name.
    pub(super) fn adopt_imported_predicate(&mut self, item: smelt_hir::ItemId, local: &str) {
        let Some(predicate) = self.ctx.item_predicates.get(&item).copied() else {
            return;
        };
        let narrowing = AssertionNarrowing {
            param_index: predicate.param_index,
            target: predicate.target,
        };
        if predicate.is_assertion {
            self.functions.set_assertion(local.to_owned(), narrowing);
        } else {
            self.functions
                .set_imported_predicate(local.to_owned(), narrowing);
        }
    }

    /// Publish this module's bindings that alias the ambient global object.
    ///
    /// A module that binds the ambient global object (`const g = globalThis;` or
    /// the portable `(typeof globalThis === 'object' && globalThis) || …`
    /// detection chain) and exports that binding hands importers the global
    /// object itself, so `globalThis.Buffer.isBuffer(x)` resolves against the
    /// modeled global whether the source reaches it through the bare spelling or
    /// through a shim module.
    fn publish_global_object_aliases(&mut self) {
        let keys = self
            .imports
            .global_object_alias_names()
            .iter()
            .map(|name| self.export_key(name.as_str()))
            .collect::<Vec<_>>();
        self.ctx.global_object_aliases.extend(keys);
    }
}
