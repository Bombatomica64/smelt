//! The types a program declares for all of its modules.
//!
//! A `declare global { interface Extra { .. } }` block and a declaration file
//! with no import or export declare globals. TypeScript merges the interfaces
//! they declare under one name, across files. The first of them is the
//! interface's *home* here: that module declares it, and the others add their
//! members to it, like a `declare module` block adds to an interface of another
//! module (`ModuleBuilder::interface_additions`).
//!
//! An interface that the TypeScript lib or a package outside the crate declares
//! has no home in the crate: its type is not the crate's to declare, and what
//! the program adds to it says nothing about what exists at run time.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the module graph and lowering read it; `pub` here would be an unreachable_pub"
)]

use std::collections::HashMap;

use oxc::allocator::{Allocator, Vec as ArenaVec};
use oxc::ast::ast::{
    Declaration, Program, Statement, TSGlobalDeclaration, TSModuleBlock, TSNamespaceDeclaration,
    TSNamespaceDeclarationBody,
};
use oxc::ast::builder::AstBuilder;

use crate::context::{ModuleKey, QualifiedExport};
use crate::module_graph::ModuleGraph;

/// The global types of a crate, by the name the program knows each by.
#[derive(Debug, Default)]
pub(crate) struct GlobalTypes(HashMap<String, Home>);

/// Where a global type is declared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Home {
    /// In a module of the crate.
    Declared(QualifiedExport),
    /// Outside the crate.
    Outside,
}

impl GlobalTypes {
    /// Those `declared` lists, each with the name the program knows it by, in the
    /// order in which the first one is the home. `outside` says which names are
    /// declared outside the crate too.
    pub(crate) fn new(
        declared: impl IntoIterator<Item = (String, QualifiedExport)>,
        outside: impl Fn(&str) -> bool,
    ) -> Self {
        let mut homes = HashMap::new();
        for (name, declaration) in declared {
            if !homes.contains_key(&name) {
                let home = if outside(&name) {
                    Home::Outside
                } else {
                    Home::Declared(declaration)
                };
                homes.insert(name, home);
            }
        }
        Self(homes)
    }

    /// The home of the global type `name`.
    pub(crate) fn home(&self, name: &str) -> Option<&Home> {
        self.0.get(name)
    }

    /// The global types the crate declares, by name.
    pub(crate) fn declared(&self) -> Vec<(String, QualifiedExport)> {
        let mut found: Vec<_> = self
            .0
            .iter()
            .filter_map(|(name, home)| match home {
                Home::Declared(declared) => Some((name.clone(), declared.clone())),
                Home::Outside => None,
            })
            .collect();
        found.sort_by(|(left, _), (right, _)| left.cmp(right));
        found
    }
}

/// Leave in `program`, the module `module`, the declarations of the global
/// interfaces whose home it is. The ones it adds to go to a `declare global`
/// block at its end, and those with a home outside the crate go.
pub(crate) fn place<'a>(
    program: &mut Program<'a>,
    module: &ModuleKey,
    graph: &ModuleGraph,
    allocator: &'a Allocator,
) {
    let placing = Placing { module, graph };
    if !graph.declares_globals(module) {
        return;
    }
    let mut added = ArenaVec::new_in(&allocator);
    placing.take_out(&mut program.body, "", &mut added, allocator);
    if !added.is_empty() {
        let builder = AstBuilder::new(allocator);
        let span = program.span;
        let body = TSModuleBlock::new(span, ArenaVec::new_in(&allocator), added, &builder);
        program
            .body
            .push(Statement::TSGlobalDeclaration(TSGlobalDeclaration::boxed(
                span, span, body, true, &builder,
            )));
    }
}

/// What [`place`] asks about each declaration.
struct Placing<'g> {
    /// The module read.
    module: &'g ModuleKey,
    /// The links between the modules.
    graph: &'g ModuleGraph,
}

impl Placing<'_> {
    /// Take the interfaces out of `statements`, in the namespace `namespace`,
    /// that are not declared here, and push those added to elsewhere to `added`.
    fn take_out<'a>(
        &self,
        statements: &mut ArenaVec<'a, Statement<'a>>,
        namespace: &str,
        added: &mut ArenaVec<'a, Statement<'a>>,
        allocator: &'a Allocator,
    ) {
        let body = std::mem::replace(statements, ArenaVec::new_in(&allocator));
        for mut statement in body {
            let path = |name: &str| crate::declared_types::member_path(namespace, name);
            match declaration_of(&mut statement) {
                Some(Declaration::TSInterfaceDeclaration(interface)) => {
                    let name = path(&interface.id.name);
                    match self.graph.global_home(self.module, &name) {
                        Some(Home::Outside) => continue,
                        Some(Home::Declared(home))
                            if home.module != *self.module || home.name != name =>
                        {
                            added.push(statement);
                            continue;
                        }
                        _ => {}
                    }
                }
                Some(Declaration::TSNamespaceDeclaration(inner)) => {
                    let name = path(&inner.id.name);
                    self.take_out_of_namespace(inner, &name, added, allocator);
                }
                _ => {}
            }
            statements.push(statement);
        }
    }

    /// [`Self::take_out`] of the namespace `namespace`, whose path is `path`:
    /// what is added elsewhere stays in a namespace of that name.
    fn take_out_of_namespace<'a>(
        &self,
        namespace: &mut TSNamespaceDeclaration<'a>,
        path: &str,
        added: &mut ArenaVec<'a, Statement<'a>>,
        allocator: &'a Allocator,
    ) {
        let mut inside = ArenaVec::new_in(&allocator);
        match &mut namespace.body {
            TSNamespaceDeclarationBody::TSModuleBlock(block) => {
                self.take_out(&mut block.body, path, &mut inside, allocator);
            }
            TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
                let name = crate::declared_types::member_path(path, &inner.id.name);
                self.take_out_of_namespace(inner, &name, &mut inside, allocator);
            }
        }
        if inside.is_empty() {
            return;
        }
        let builder = AstBuilder::new(allocator);
        let span = namespace.span;
        let id =
            oxc::ast::ast::BindingIdentifier::new(namespace.id.span, namespace.id.name, &builder);
        let block = TSModuleBlock::boxed(span, ArenaVec::new_in(&allocator), inside, &builder);
        added.push(Statement::TSNamespaceDeclaration(
            TSNamespaceDeclaration::boxed(
                span,
                id,
                TSNamespaceDeclarationBody::TSModuleBlock(block),
                namespace.kind,
                true,
                &builder,
            ),
        ));
    }
}

/// The declaration `statement` is, exported or not.
fn declaration_of<'s, 'a>(statement: &'s mut Statement<'a>) -> Option<&'s mut Declaration<'a>> {
    match statement {
        Statement::ExportDeclaration(export) => Some(&mut export.declaration),
        other => other.as_declaration_mut(),
    }
}
