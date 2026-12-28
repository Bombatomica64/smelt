//! The classes of the built-in modules, each read by its own name.
//!
//! A class of a module Smelt has in Rust ([`smelt_stdlib::host_module`]) is one
//! class, however an import names it:
//!
//! ```ts
//! import { URL as Link } from "node:url";   // new Link(..) is new URL(..)
//! import * as events from "node:events";    // events.EventEmitter is EventEmitter
//! ```
//!
//! The lowering knows such a class by the name it has as a global, so every
//! other read of it is written as that name, bound by an import of its own. A
//! read where the name is bound to something else stays as it is.

#![expect(
    clippy::redundant_pub_crate,
    reason = "parsing a module calls it; `pub` here would be an unreachable_pub"
)]

use std::collections::{BTreeMap, HashMap};

use oxc::allocator::{Allocator, Vec as ArenaVec};
use oxc::ast::AstKind;
use oxc::ast::ast::{
    BindingIdentifier, Expression, ImportDeclaration, ImportDeclarationSpecifier,
    ImportOrExportKind, ImportSpecifier, ModuleExportName, ObjectProperty, Program, Statement,
    StringLiteral,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{VisitMut, walk_mut};
use oxc::semantic::{ScopeId, Scoping, SemanticBuilder, SymbolId};
use oxc::span::{GetSpan as _, Span};
use smelt_stdlib::{HostExportKind, HostModule};

use crate::lowering::{js_str_text, module_export_name};

/// Write each read of a built-in module's class in `program` as its own name.
pub(crate) fn read_by_name<'a>(program: &mut Program<'a>, allocator: &'a Allocator) {
    let imports = renaming_imports(program);
    if imports.is_empty() {
        return;
    }
    let mut reads = ClassReads {
        names: HashMap::new(),
        members: HashMap::new(),
        builder: AstBuilder::new(allocator),
    };
    let added = reads.find(program, &imports);
    if reads.names.is_empty() && reads.members.is_empty() {
        return;
    }
    reads.visit_program(program);
    let span = Span::new(0, 0);
    let builder = &reads.builder;
    let declarations = added.into_iter().map(|(name, specifier)| {
        let imported = ModuleExportName::new_identifier_name(span, name, builder);
        let local = BindingIdentifier::new(span, name, builder);
        let named = ImportDeclarationSpecifier::ImportSpecifier(ImportSpecifier::boxed(
            span,
            imported,
            local,
            ImportOrExportKind::Value,
            builder,
        ));
        Statement::ImportDeclaration(ImportDeclaration::boxed(
            span,
            Some(ArenaVec::from_array_in([named], &allocator)),
            StringLiteral::new(span, specifier, None, builder),
            None,
            None,
            ImportOrExportKind::Value,
            builder,
        ))
    });
    let mut body = ArenaVec::from_iter_in(declarations, &allocator);
    body.extend(std::mem::replace(
        &mut program.body,
        ArenaVec::new_in(&allocator),
    ));
    program.body = body;
}

/// What an import binds of a built-in module.
enum Binding {
    /// The module itself: a default or a namespace import.
    Module(&'static HostModule),
    /// The class of that name, under another.
    Class(&'static str, &'static HostModule),
}

/// The value imports of `program` through which a class of a built-in module is
/// read by another name than its own, by the name each binds.
fn renaming_imports(program: &Program<'_>) -> HashMap<String, Binding> {
    let mut found = HashMap::new();
    for statement in &program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        let Some(module) = smelt_stdlib::host_module(&js_str_text(import.source.value)) else {
            continue;
        };
        if import.import_kind == ImportOrExportKind::Type {
            continue;
        }
        for specifier in import.specifiers.iter().flatten() {
            let (local, binding) = match specifier {
                ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => {
                    (&default.local, Binding::Module(module))
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(namespace) => {
                    (&namespace.local, Binding::Module(module))
                }
                ImportDeclarationSpecifier::ImportSpecifier(named) => {
                    let name = module_export_name(&named.imported);
                    match class_named(module, &name) {
                        Some(class) if named.local.name != class => {
                            (&named.local, Binding::Class(class, module))
                        }
                        _ => continue,
                    }
                }
            };
            found.insert(local.name.to_string(), binding);
        }
    }
    found
}

/// The class `name` of `module`.
fn class_named(module: &HostModule, name: &str) -> Option<&'static str> {
    module
        .exports
        .iter()
        .find(|export| export.name == name && export.kind == HostExportKind::ValueAndType)
        .map(|export| export.name)
}

/// Where a module reads the classes, and by which name.
struct ClassReads<'a> {
    /// The identifiers that read one, by place.
    names: HashMap<Span, &'static str>,
    /// The members that read one, by place.
    members: HashMap<Span, &'static str>,
    /// Builds what is written.
    builder: AstBuilder<'a>,
}

impl ClassReads<'_> {
    /// Find the reads through `imports` in `program`: the classes to import, by
    /// name, with their modules.
    fn find(
        &mut self,
        program: &Program<'_>,
        imports: &HashMap<String, Binding>,
    ) -> BTreeMap<&'static str, &'static str> {
        let semantic = SemanticBuilder::new()
            .with_build_nodes(true)
            .build(program)
            .semantic;
        let scoping = semantic.scoping();
        let mut added = BTreeMap::new();
        for symbol in scoping.symbol_ids() {
            let Some(binding) = imports.get(scoping.symbol_name(symbol)) else {
                continue;
            };
            if !scoping.symbol_flags(symbol).is_import() {
                continue;
            }
            for reference in semantic.symbol_references(symbol) {
                let place = semantic.reference_span(reference);
                let parent = semantic.nodes().parent_kind(reference.node_id());
                let (read, class, module) = match (binding, parent) {
                    (Binding::Class(class, module), parent)
                        if reference.is_value()
                            && !matches!(parent, AstKind::ExportSpecifier(_)) =>
                    {
                        (&mut self.names, *class, *module)
                    }
                    (Binding::Module(module), AstKind::StaticMemberExpression(member))
                        if member.object.span() == place =>
                    {
                        let Some(class) = class_named(module, &member.property.name) else {
                            continue;
                        };
                        (&mut self.members, class, *module)
                    }
                    _ => continue,
                };
                let Some(specifier) = module.specifiers.first() else {
                    continue;
                };
                match own_name(scoping, reference.scope_id(), class) {
                    OwnName::Free => {
                        added.insert(class, *specifier);
                    }
                    OwnName::Import(own) if imports_class(&semantic, own, class, module) => {}
                    OwnName::Import(_) | OwnName::Taken => continue,
                }
                let place = match parent {
                    AstKind::StaticMemberExpression(member)
                        if matches!(binding, Binding::Module(_)) =>
                    {
                        member.span
                    }
                    _ => place,
                };
                read.insert(place, class);
            }
        }
        added
    }
}

/// What the name of a class is bound to where one is read.
enum OwnName {
    /// Nothing.
    Free,
    /// An import.
    Import(SymbolId),
    /// Something else.
    Taken,
}

/// What `name` is bound to where the scope `scope` reads it.
fn own_name(scoping: &Scoping, scope: ScopeId, name: &str) -> OwnName {
    match scoping.find_binding(scope, name.into()) {
        None => OwnName::Free,
        Some(symbol) if scoping.symbol_flags(symbol).is_import() => OwnName::Import(symbol),
        Some(_) => OwnName::Taken,
    }
}

/// Whether the import `symbol` is that of the class `name` of `module`.
fn imports_class(
    semantic: &oxc::semantic::Semantic<'_>,
    symbol: SymbolId,
    name: &str,
    module: &HostModule,
) -> bool {
    let node = semantic.scoping().symbol_declaration(symbol);
    let AstKind::ImportSpecifier(named) = semantic.nodes().kind(node) else {
        return false;
    };
    let AstKind::ImportDeclaration(import) = semantic.nodes().parent_kind(node) else {
        return false;
    };
    named.import_kind != ImportOrExportKind::Type
        && import.import_kind != ImportOrExportKind::Type
        && module_export_name(&named.imported) == name
        && smelt_stdlib::host_module_id(&js_str_text(import.source.value)) == Some(module.id)
}

impl<'a> VisitMut<'a> for ClassReads<'a> {
    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        let span = expression.span();
        let class = match expression {
            Expression::Identifier(_) => self.names.get(&span),
            Expression::StaticMemberExpression(_) => self.members.get(&span),
            _ => None,
        };
        match class {
            Some(class) => *expression = Expression::new_identifier(span, *class, &self.builder),
            None => walk_mut::walk_expression(self, expression),
        }
    }

    fn visit_object_property(&mut self, property: &mut ObjectProperty<'a>) {
        walk_mut::walk_object_property(self, property);
        property.shorthand &= matches!(
            (&property.value, property.key.static_name()),
            (Expression::Identifier(value), Some(key)) if key == value.name.as_str()
        );
    }
}
