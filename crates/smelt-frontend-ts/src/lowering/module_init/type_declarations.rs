//! Module type declarations: the names of the program's classes, interfaces and
//! type declarations, enum member literals, and type alias items, all collected
//! before any body is lowered.

use super::super::ModuleBuilder;
use oxc::ast::ast::{Declaration, Program, Statement, TSInterfaceDeclaration, TSSignature};
use oxc::span::GetSpan;
use std::collections::HashSet;
use std::ops::Range;

impl ModuleBuilder<'_> {
    /// Collect class names declared in the current module before lowering eager arrow bodies.
    pub(in crate::lowering) fn program_class_names(program: &Program<'_>) -> HashSet<String> {
        let mut names = HashSet::new();
        for statement in &program.body {
            let exported = match statement {
                Statement::ExportDeclaration(export) => Some(&export.declaration),
                _ => None,
            };
            let class = match (statement, exported) {
                (Statement::ClassDeclaration(class), _) => Some(class.as_ref()),
                (_, Some(Declaration::ClassDeclaration(class))) => Some(class.as_ref()),
                _ => None,
            };
            if let Some(id) = class.and_then(|class| class.id.as_ref()) {
                names.insert(id.name.to_string());
            }
            // `const Foo = class { … }` declares a class named `Foo` (see
            // `ModuleBuilder::class_declaration_named`), so the name is
            // pending from the prepass exactly like a `class Foo {}`
            // declaration and a `new Foo()` lowered earlier in the module still
            // resolves nominally.
            let variable = match (statement, exported) {
                (Statement::VariableDeclaration(variable), _) => Some(variable.as_ref()),
                (_, Some(Declaration::VariableDeclaration(variable))) => Some(variable.as_ref()),
                _ => None,
            };
            for declarator in variable.iter().flat_map(|variable| &variable.declarations) {
                if let Some((name, _)) = Self::const_class_expression(declarator) {
                    names.insert(name.to_owned());
                }
            }
        }
        names
    }

    /// Collect the names of every TYPE the module declares at top level.
    ///
    /// These are the declarations that bind a name in the module's type
    /// namespace: `interface`, `type`, `class` and `enum`, written bare or under
    /// `export`. A `const Foo = class {}` binds only a VALUE, so it is not
    /// collected here even though `program_class_names` registers it as a class.
    /// Ambient `declare` forms bind the name just the same and are included.
    pub(in crate::lowering) fn program_type_declaration_names(
        program: &Program<'_>,
    ) -> HashSet<String> {
        let mut names = HashSet::new();
        for statement in &program.body {
            let declaration = match statement {
                Statement::ExportDeclaration(export) => Some(&export.declaration),
                _ => None,
            };
            let name = match (statement, declaration) {
                (Statement::TSInterfaceDeclaration(interface), _)
                | (_, Some(Declaration::TSInterfaceDeclaration(interface))) => {
                    Some(interface.id.name.as_str())
                }
                (Statement::TSTypeAliasDeclaration(alias), _)
                | (_, Some(Declaration::TSTypeAliasDeclaration(alias))) => {
                    Some(alias.id.name.as_str())
                }
                (Statement::ClassDeclaration(class), _)
                | (_, Some(Declaration::ClassDeclaration(class))) => {
                    class.id.as_ref().map(|id| id.name.as_str())
                }
                (Statement::TSEnumDeclaration(declaration), _)
                | (_, Some(Declaration::TSEnumDeclaration(declaration))) => {
                    Some(declaration.id.name.as_str())
                }
                _ => None,
            };
            if let Some(name) = name {
                names.insert(name.to_owned());
            }
        }
        names
    }

    /// Collect interface names declared in the current module before lowering.
    ///
    /// This distinguishes lexically local interfaces, including forward
    /// declarations, from imported or ambient names that happen to share a
    /// symbol with an interface lowered from another source file.
    pub(in crate::lowering) fn program_interface_names(program: &Program<'_>) -> HashSet<String> {
        program
            .body
            .iter()
            .filter_map(|statement| {
                let interface = match statement {
                    Statement::TSInterfaceDeclaration(interface) => interface,
                    Statement::ExportDeclaration(export) => {
                        let Declaration::TSInterfaceDeclaration(interface) = &export.declaration
                        else {
                            return None;
                        };
                        interface
                    }
                    _ => return None,
                };
                Some(interface.id.name.to_string())
            })
            .collect()
    }

    /// Const-fold every top-level `enum` declaration so member references and
    /// `case EnumName.Member:` labels can inline the member's literal.
    ///
    /// Runs during the collection phase, before function bodies and switch
    /// statements are lowered, because TypeScript hoists enum declarations: a
    /// member may be referenced textually before the `enum` appears. Handles
    /// both bare `enum E {}` and `export enum E {}` forms.
    pub(in crate::lowering) fn collect_module_enums(&mut self, program: &Program<'_>) {
        for statement in &program.body {
            match statement {
                Statement::TSEnumDeclaration(decl) => {
                    self.collect_enum_declaration(decl);
                }
                Statement::ExportDeclaration(export) => {
                    if let Declaration::TSEnumDeclaration(decl) = &export.declaration {
                        self.collect_enum_declaration(decl);
                    }
                }
                _ => {}
            }
        }
    }

    /// Lower the module's type aliases and interfaces early, so that hoisted
    /// function signatures can use them, and so can the modules that lower before
    /// it: a value of an interface reaches a module that never names it.
    ///
    /// TypeScript hoists types: each may name one declared further down, and an
    /// intersection is the right type only once the records it names are
    /// lowered. The declarations are lowered in
    /// source order, each as many times as that takes
    /// (`crate::recursive_aliases`), and an alias twice at least.
    ///
    /// An interface that says no more than how it is called stands for its
    /// function type wherever it is named (`interface_function_type`), as an
    /// alias would: a module binding `held: { call: Call }` whose type was
    /// lowered before `Call` holds a record no function is. So those are
    /// lowered ahead of the aliases, and once more when they name one, and the
    /// aliases after them once more too.
    ///
    /// `is_due` says of the place of a declaration whether to lower it at all.
    pub(in crate::lowering) fn predeclare_type_items(
        &mut self,
        program: &Program<'_>,
        is_due: impl Fn(Range<u32>) -> bool,
    ) {
        let mut due = Vec::new();
        let mut functions = Vec::new();
        for statement in &program.body {
            let declaration = match statement {
                Statement::ExportDeclaration(export) => Some(&export.declaration),
                _ => statement.as_declaration(),
            };
            let Some(declaration) = declaration else {
                continue;
            };
            let place = declaration.span().start..declaration.span().end;
            if let Declaration::TSInterfaceDeclaration(interface) = declaration
                && Self::declares_only_a_function(program, interface)
            {
                if is_due(place) {
                    functions.push((declaration, 2));
                }
                continue;
            }
            let aliases = self.ctx.module_graph.recursive_aliases();
            let least = match declaration {
                Declaration::TSTypeAliasDeclaration(_) | Declaration::TSNamespaceDeclaration(_) => {
                    2
                }
                Declaration::TSInterfaceDeclaration(_) => 1,
                _ => continue,
            };
            if is_due(place.clone()) {
                let needed = aliases.rounds_in_modules().within(&self.module_key, place);
                due.push((declaration, needed.max(least)));
            }
        }
        if !functions.is_empty() {
            for (_, rounds) in &mut due {
                *rounds = (*rounds).max(3);
            }
            functions.append(&mut due);
            due = functions;
        }
        let most = due.iter().map(|(_, rounds)| *rounds).max();
        for round in 0..most.unwrap_or_default() {
            for (declaration, rounds) in &due {
                if round < *rounds {
                    self.predeclare_type_item(declaration);
                }
            }
        }
    }

    /// Lower what the module's `declare module` and `declare global` blocks add
    /// to interfaces of other modules. The blocks lower again at their own
    /// statements, which reports their errors and records their erasures.
    pub(in crate::lowering) fn predeclare_interface_additions(&mut self, program: &Program<'_>) {
        let erasures = self.ctx.krate.erasures.len();
        for statement in &program.body {
            match statement {
                Statement::TSExternalModuleDeclaration(block) => {
                    drop(self.interface_additions(block));
                }
                Statement::TSGlobalDeclaration(global) => {
                    drop(self.global_additions(&global.body.body));
                }
                _ => {}
            }
        }
        self.ctx.krate.erasures.truncate(erasures);
    }

    /// Whether `interface`, the one declaration of its name in `program`, declares
    /// one call signature and beside it only what every function has.
    fn declares_only_a_function(
        program: &Program<'_>,
        interface: &TSInterfaceDeclaration<'_>,
    ) -> bool {
        let mut calls = 0_usize;
        let of_a_function = interface.body.body.iter().all(|member| match member {
            TSSignature::TSCallSignatureDeclaration(_) => {
                calls = calls.saturating_add(1);
                true
            }
            TSSignature::TSPropertySignature(property) => property
                .key
                .static_name()
                .is_some_and(|key| matches!(key.as_str(), Some("name" | "length"))),
            _ => false,
        });
        let name = interface.id.name.as_str();
        let declared = program
            .body
            .iter()
            .filter(|statement| {
                let declaration = match statement {
                    Statement::ExportDeclaration(export) => Some(&export.declaration),
                    _ => statement.as_declaration(),
                };
                match declaration {
                    Some(Declaration::TSInterfaceDeclaration(other)) => other.id.name == name,
                    Some(Declaration::ClassDeclaration(class)) => {
                        class.id.as_ref().is_some_and(|id| id.name == name)
                    }
                    _ => false,
                }
            })
            .count();
        of_a_function && calls == 1 && interface.extends.is_empty() && declared == 1
    }

    /// Lower the types `declaration` declares. What cannot be lowered yet is
    /// reported when the module itself is lowered.
    fn predeclare_type_item(&mut self, declaration: &Declaration<'_>) {
        match declaration {
            Declaration::TSTypeAliasDeclaration(alias) => {
                drop(self.type_alias_declaration(alias));
            }
            Declaration::TSInterfaceDeclaration(interface) => {
                drop(self.interface_declaration(interface));
            }
            Declaration::TSNamespaceDeclaration(namespace) => {
                drop(self.type_namespace_declaration(namespace));
            }
            _ => {}
        }
    }

    /// Lower the module's interfaces before any body that reads a member of one.
    ///
    /// A type has no place in the order a module runs in, but a forward-lifted
    /// arrow (`forward_arrows`) lowers ahead of the statements around it, and a
    /// function may stand above the interface it reads: `s.size += 1` had no
    /// type there. An interface is lowered after the module's own ones it
    /// extends, whose members it copies.
    ///
    /// The declaration lowers again at its own statement, with everything above
    /// it known, and replaces this item (`push_lowered_interface`). That lowering
    /// reports its errors and records its erasures.
    pub(in crate::lowering) fn predeclare_interfaces(&mut self, program: &Program<'_>) {
        let erasures = self.ctx.krate.erasures.len();
        let mut pending = program
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::TSInterfaceDeclaration(interface) => Some(interface),
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::TSInterfaceDeclaration(interface) => Some(interface),
                    _ => None,
                },
                _ => None,
            })
            .collect::<Vec<_>>();
        while !pending.is_empty() {
            let names = pending
                .iter()
                .map(|interface| interface.id.name.as_str())
                .collect::<HashSet<_>>();
            let (waiting, ready): (Vec<_>, Vec<_>) = pending.into_iter().partition(|interface| {
                interface.extends.iter().any(|heritage| {
                    let parent = heritage.type_name.get_identifier_reference();
                    parent.is_some_and(|parent| {
                        parent.name != interface.id.name && names.contains(parent.name.as_str())
                    })
                })
            });
            // Only a cycle, which TypeScript refuses, leaves none ready.
            let (waiting, ready) = if ready.is_empty() {
                (ready, waiting)
            } else {
                (waiting, ready)
            };
            for interface in ready {
                drop(self.interface_declaration(interface));
            }
            pending = waiting;
        }
        self.ctx.krate.erasures.truncate(erasures);
    }
}
