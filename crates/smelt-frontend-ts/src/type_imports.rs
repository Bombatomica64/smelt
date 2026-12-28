//! `import("./m").Shape` as a type, written as the declaration that means the
//! same:
//!
//! ```ignore
//! import type * as m from "./m";   // m is a name no source can write
//! m.Shape
//! ```
//!
//! The type is then looked up as any other name of a namespace, and the module
//! is not evaluated for it. A `typeof import("./m")` without a name is the type
//! of the namespace object itself (`lowering::ty::annotations`).

#![expect(
    clippy::redundant_pub_crate,
    reason = "parsing a module and scanning its requests call it; `pub` here would be an unreachable_pub"
)]

use oxc::allocator::{Allocator, Box as ArenaBox, TakeIn, Vec as ArenaVec};
use oxc::ast::ast::{
    BindingIdentifier, IdentifierName, ImportDeclaration, ImportDeclarationSpecifier,
    ImportNamespaceSpecifier, ImportOrExportKind, Program, Statement, StringLiteral, TSImportType,
    TSImportTypeQualifier, TSQualifiedName, TSType, TSTypeName, TSTypeQueryExprName,
    TSTypeReference,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc::span::Span;

use crate::lowering::js_str_text;

/// What the names of the imports start with, before a number: no source can
/// write it.
const PREFIX: &str = "import type#";

/// The specifiers of the modules `program` names a type of in an `import(..)`.
pub(crate) fn specifiers(program: &Program<'_>) -> Vec<String> {
    let mut found = Specifiers(Vec::new());
    found.visit_program(program);
    found.0
}

/// The visitor of [`specifiers`].
struct Specifiers(Vec<String>);

impl<'a> Visit<'a> for Specifiers {
    fn visit_ts_import_type(&mut self, import: &TSImportType<'a>) {
        if import.qualifier.is_some() {
            self.0.push(js_str_text(import.source.value).into_owned());
        }
        walk::walk_ts_import_type(self, import);
    }
}

/// Write each `import("./m").Shape` of `program` as a name of a namespace
/// imported for its types.
pub(crate) fn declare<'a>(program: &mut Program<'a>, allocator: &'a Allocator) {
    let mut names = TypeNames {
        allocator,
        builder: AstBuilder::new(allocator),
        imports: Vec::new(),
    };
    names.visit_program(program);
    if names.imports.is_empty() {
        return;
    }
    let mut body = ArenaVec::from_iter_in(names.imports, &allocator);
    body.extend(std::mem::replace(
        &mut program.body,
        ArenaVec::new_in(&allocator),
    ));
    program.body = body;
}

/// The visitor of [`declare`].
struct TypeNames<'a> {
    /// Holds what is written.
    allocator: &'a Allocator,
    /// Builds it.
    builder: AstBuilder<'a>,
    /// The import declarations the names need.
    imports: Vec<Statement<'a>>,
}

impl<'a> TypeNames<'a> {
    /// `import` as a name of its module's namespace; `None` when it names none.
    fn name(&mut self, import: &mut TSImportType<'a>) -> Option<ArenaBox<'a, TSQualifiedName<'a>>> {
        let qualifier = import.qualifier.take()?;
        let declared = self.imports.iter().position(|statement| {
            matches!(statement, Statement::ImportDeclaration(declared)
                if declared.source.value == import.source.value)
        });
        let index = declared.unwrap_or(self.imports.len());
        let local: &'a str = self.allocator.alloc_str(&format!("{PREFIX}{index}"));
        if declared.is_none() {
            self.import(local, import.source.take_in(&self.allocator));
        }
        Some(self.member(local, qualifier))
    }

    /// Add `import type * as local from source`.
    fn import(&mut self, local: &'a str, source: StringLiteral<'a>) {
        let span = Span::new(0, 0);
        let imported =
            ImportDeclarationSpecifier::ImportNamespaceSpecifier(ImportNamespaceSpecifier::boxed(
                span,
                BindingIdentifier::new(span, local, &self.builder),
                &self.builder,
            ));
        self.imports
            .push(Statement::ImportDeclaration(ImportDeclaration::boxed(
                span,
                Some(ArenaVec::from_array_in([imported], &self.allocator)),
                source,
                None,
                None,
                ImportOrExportKind::Type,
                &self.builder,
            )));
    }

    /// `local.qualifier`.
    fn member(
        &self,
        local: &'a str,
        qualifier: TSImportTypeQualifier<'a>,
    ) -> ArenaBox<'a, TSQualifiedName<'a>> {
        let (span, left, right): (Span, TSTypeName<'a>, IdentifierName<'a>) = match qualifier {
            TSImportTypeQualifier::Identifier(name) => {
                let name = name.unbox();
                let namespace =
                    TSTypeName::new_identifier_reference(name.span, local, &self.builder);
                (name.span, namespace, name)
            }
            TSImportTypeQualifier::QualifiedName(name) => {
                let name = name.unbox();
                let left = TSTypeName::QualifiedName(self.member(local, name.left));
                (name.span, left, name.right)
            }
        };
        TSQualifiedName::boxed(span, left, right, &self.builder)
    }
}

impl<'a> VisitMut<'a> for TypeNames<'a> {
    fn visit_ts_type(&mut self, ty: &mut TSType<'a>) {
        walk_mut::walk_ts_type(self, ty);
        if let TSType::TSImportType(import) = ty
            && let Some(name) = self.name(import)
        {
            *ty = TSType::TSTypeReference(TSTypeReference::boxed(
                import.span,
                TSTypeName::QualifiedName(name),
                import.type_arguments.take(),
                &self.builder,
            ));
        }
    }

    fn visit_ts_type_query_expr_name(&mut self, name: &mut TSTypeQueryExprName<'a>) {
        walk_mut::walk_ts_type_query_expr_name(self, name);
        if let TSTypeQueryExprName::TSImportType(import) = name
            && let Some(member) = self.name(import)
        {
            *name = TSTypeQueryExprName::QualifiedName(member);
        }
    }
}
