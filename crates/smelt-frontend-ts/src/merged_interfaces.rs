//! One declaration for each interface of a module.
//!
//! TypeScript merges the interfaces one scope declares under one name:
//! `interface Conf { a: number }` and `interface Conf { b: string }` are one
//! interface with both properties. The later ones are written into the first
//! here, which is the declaration the checker names the type by, so nothing
//! after this has to know.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate's entry points call it; `pub` here would be an unreachable_pub"
)]

use std::collections::HashMap;

use oxc::allocator::{Allocator, Vec as ArenaVec};
use oxc::ast::ast::{
    Declaration, Program, Statement, TSInterfaceDeclaration, TSModuleBlock, TSNamespaceDeclaration,
    TSNamespaceDeclarationBody, TSSignature,
};

/// Merge the interfaces of `program`, those of its namespaces included.
pub(crate) fn merge<'a>(program: &mut Program<'a>, allocator: &'a Allocator) {
    merge_statements(&mut program.body, allocator);
}

/// Merge the interfaces `statements` declare under one name.
fn merge_statements<'a>(statements: &mut ArenaVec<'a, Statement<'a>>, allocator: &'a Allocator) {
    let mut declared = HashMap::<String, usize>::new();
    let mut repeats = false;
    for statement in statements.iter_mut() {
        if let Some(interface) = interface_of(statement) {
            let times = declared.entry(interface.id.name.to_string()).or_default();
            *times = times.saturating_add(1);
            repeats |= *times > 1;
        }
        if let Some(block) = block_of(statement) {
            merge_statements(&mut block.body, allocator);
        }
    }
    if !repeats {
        return;
    }
    let mut first = HashMap::<String, usize>::new();
    let body = std::mem::replace(statements, ArenaVec::new_in(&allocator));
    for mut statement in body {
        if let Some(interface) = interface_of(&mut statement) {
            let name = interface.id.name.to_string();
            let known = first
                .get(&name)
                .and_then(|place| statements.get_mut(*place))
                .and_then(interface_of);
            if let Some(earlier) = known {
                add(earlier, interface, allocator);
                continue;
            }
            first.insert(name, statements.len());
        }
        statements.push(statement);
    }
}

/// Write what `later` declares into `first`.
///
/// Its signatures come before those already there: the overloads of a later
/// declaration are tried first.
fn add<'a>(
    first: &mut TSInterfaceDeclaration<'a>,
    later: &mut TSInterfaceDeclaration<'a>,
    allocator: &'a Allocator,
) {
    let take = |members: &mut ArenaVec<'a, TSSignature<'a>>| {
        std::mem::replace(members, ArenaVec::new_in(&allocator))
    };
    let known = take(&mut first.body.body);
    let (signatures, properties): (Vec<_>, Vec<_>) = take(&mut later.body.body)
        .into_iter()
        .partition(|member| !matches!(member, TSSignature::TSPropertySignature(_)));
    first.body.body.extend(signatures);
    first.body.body.extend(known);
    first.body.body.extend(properties);
    first.extends.extend(std::mem::replace(
        &mut later.extends,
        ArenaVec::new_in(&allocator),
    ));
}

/// The interface `statement` declares.
fn interface_of<'s, 'a>(
    statement: &'s mut Statement<'a>,
) -> Option<&'s mut TSInterfaceDeclaration<'a>> {
    match statement {
        Statement::TSInterfaceDeclaration(interface) => Some(interface),
        Statement::ExportDeclaration(export) => match &mut export.declaration {
            Declaration::TSInterfaceDeclaration(interface) => Some(interface),
            _ => None,
        },
        _ => None,
    }
}

/// The statements of the namespace `statement` declares.
fn block_of<'s, 'a>(statement: &'s mut Statement<'a>) -> Option<&'s mut TSModuleBlock<'a>> {
    let mut namespace: &mut TSNamespaceDeclaration<'a> = match statement {
        Statement::TSNamespaceDeclaration(namespace) => namespace,
        Statement::ExportDeclaration(export) => match &mut export.declaration {
            Declaration::TSNamespaceDeclaration(namespace) => namespace,
            _ => return None,
        },
        _ => return None,
    };
    loop {
        match &mut namespace.body {
            TSNamespaceDeclarationBody::TSModuleBlock(block) => return Some(block),
            TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => namespace = inner,
        }
    }
}
