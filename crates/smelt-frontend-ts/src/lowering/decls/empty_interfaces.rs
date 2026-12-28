//! An interface that asks for no member is the type `{}`.
//!
//! ```ts
//! interface Anything {}
//! const n: Anything = 7;
//! ```
//!
//! Every value but `null` and `undefined` is of it, so no struct can stand for
//! it. It is declared as another name of `{}`
//! ([`crate::lowering::ModuleBuilder::interface_dictionary`]).
//!
//! Declarations of one name in one scope are one type. An interface another
//! declaration adds a member to, or that a class or an enum shares its name with,
//! is not empty.

use std::collections::{HashMap, HashSet};

use oxc::allocator::Vec as ArenaVec;
use oxc::ast::ast::{
    Declaration, ExportDefaultDeclarationKind, Program, Statement, TSInterfaceDeclaration,
};
use oxc::ast_visit::{Visit, walk};

/// Where each interface of `program` that is `{}` starts.
pub(in crate::lowering) fn empty_interfaces(program: &Program<'_>) -> HashSet<u32> {
    let mut found = EmptyInterfaces::default();
    found.visit_program(program);
    found.starts
}

/// The empty interfaces of the statements visited.
#[derive(Default)]
struct EmptyInterfaces {
    /// Where each starts.
    starts: HashSet<u32>,
}

impl<'a> Visit<'a> for EmptyInterfaces {
    fn visit_statements(&mut self, statements: &ArenaVec<'a, Statement<'a>>) {
        // By name, where its one declaration starts, `None` for a name that has
        // more to it.
        let mut named: HashMap<&str, Option<u32>> = HashMap::new();
        for declared in statements.iter().filter_map(declared_type) {
            named
                .entry(declared.name)
                .and_modify(|start| *start = None)
                .or_insert_with(|| declared.empty_at);
        }
        self.starts.extend(named.into_values().flatten());
        walk::walk_statements(self, statements);
    }
}

/// A declaration that a type is named by.
struct DeclaredType<'ast> {
    /// The name.
    name: &'ast str,
    /// Where it starts, for an interface without a member or a parent.
    empty_at: Option<u32>,
}

/// The type `statement` declares.
fn declared_type<'ast>(statement: &'ast Statement<'_>) -> Option<DeclaredType<'ast>> {
    let other = |name| DeclaredType {
        name,
        empty_at: None,
    };
    if let Statement::ExportDefaultDeclaration(export) = statement {
        return match &export.declaration {
            ExportDefaultDeclarationKind::TSInterfaceDeclaration(interface) => {
                Some(declared_interface(interface))
            }
            ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                class.id.as_ref().map(|id| other(id.name.as_str()))
            }
            _ => None,
        };
    }
    let declaration = if let Statement::ExportDeclaration(export) = statement {
        &export.declaration
    } else {
        statement.as_declaration()?
    };
    match declaration {
        Declaration::TSInterfaceDeclaration(interface) => Some(declared_interface(interface)),
        Declaration::ClassDeclaration(class) => class.id.as_ref().map(|id| other(id.name.as_str())),
        Declaration::TSEnumDeclaration(declared) => Some(other(declared.id.name.as_str())),
        _ => None,
    }
}

/// The type `interface` declares.
fn declared_interface<'ast>(interface: &'ast TSInterfaceDeclaration<'_>) -> DeclaredType<'ast> {
    let is_empty = interface.body.body.is_empty() && interface.extends.is_empty();
    DeclaredType {
        name: interface.id.name.as_str(),
        empty_at: is_empty.then_some(interface.span.start),
    }
}
