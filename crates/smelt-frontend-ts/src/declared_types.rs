//! The types a crate declares, by where they are declared.
//!
//! The TypeScript checker says which declaration a type is of by its file and
//! its place there. The same place names the type in the module's syntax tree,
//! so nothing has to look for it by its name: a name can be imported under
//! another one, exported again, declared by two modules, or not imported at all
//! where a value of the type is used.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the module graph and lowering read it; `pub` here would be an unreachable_pub"
)]

use std::collections::BTreeMap;

use oxc::ast::ast::{
    BindingIdentifier, Declaration, ExportDefaultDeclarationKind, Program, Statement,
    TSNamespaceDeclaration, TSNamespaceDeclarationBody,
};
use smelt_ts_model::model::TsLocation;

use crate::context::ModuleKey;

/// Virtual root the checker bridge places program files under (`smelt-ts-types`).
const PROGRAM_ROOT: &str = "/smelt/";

/// The classes, interfaces, aliases and enums a module declares, at its top
/// level and in its namespaces: the path each is declared by (`Shop.Order` in
/// `namespace Shop`), by where its name stands.
#[derive(Debug, Clone, Default)]
pub(crate) struct DeclaredTypes(BTreeMap<u32, String>);

impl DeclaredTypes {
    /// Those of `program`.
    pub(crate) fn collect(program: &Program<'_>) -> Self {
        let mut found = Self::default();
        found.statements(&program.body, "");
        found
    }

    /// The path of the type declared at `place`.
    ///
    /// The name of a declaration comes before everything inside it, so a type
    /// declared in the body of a class does not hide the class, and one declared
    /// in a function is none of these.
    pub(crate) fn at(&self, place: &TsLocation) -> Option<&str> {
        let (_, path) = self.0.range(place.start..place.end).next()?;
        Some(path)
    }

    /// Whether the module declares a type by the path `path`.
    pub(crate) fn declares(&self, path: &str) -> bool {
        self.0.values().any(|declared| declared == path)
    }

    /// Where the name of the type `path` stands in its first declaration.
    pub(crate) fn place_of(&self, path: &str) -> Option<u32> {
        self.0
            .iter()
            .find(|(_, declared)| *declared == path)
            .map(|(start, _)| *start)
    }

    /// Add those `statements` declare in the namespace `namespace`, which is
    /// empty at the top level.
    fn statements(&mut self, statements: &[Statement<'_>], namespace: &str) {
        for statement in statements {
            match statement {
                Statement::ExportDeclaration(export) => {
                    self.declaration(&export.declaration, namespace);
                }
                Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                    ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                        self.named(class.id.as_ref(), namespace);
                    }
                    ExportDefaultDeclarationKind::TSInterfaceDeclaration(interface) => {
                        self.named(Some(&interface.id), namespace);
                    }
                    _ => {}
                },
                other => {
                    if let Some(declaration) = other.as_declaration() {
                        self.declaration(declaration, namespace);
                    }
                }
            }
        }
    }

    /// Add those `declaration` declares.
    fn declaration(&mut self, declaration: &Declaration<'_>, namespace: &str) {
        match declaration {
            Declaration::ClassDeclaration(class) => self.named(class.id.as_ref(), namespace),
            Declaration::TSInterfaceDeclaration(interface) => {
                self.named(Some(&interface.id), namespace);
            }
            Declaration::TSTypeAliasDeclaration(alias) => self.named(Some(&alias.id), namespace),
            Declaration::TSEnumDeclaration(declared) => self.named(Some(&declared.id), namespace),
            Declaration::TSNamespaceDeclaration(inner) => self.namespace(inner, namespace),
            _ => {}
        }
    }

    /// Add those `inner`, declared in `namespace`, declares.
    fn namespace(&mut self, inner: &TSNamespaceDeclaration<'_>, namespace: &str) {
        let path = member_path(namespace, &inner.id.name);
        match &inner.body {
            TSNamespaceDeclarationBody::TSNamespaceDeclaration(nested) => {
                self.namespace(nested, &path);
            }
            TSNamespaceDeclarationBody::TSModuleBlock(block) => self.statements(&block.body, &path),
        }
    }

    /// Add the type `id` names in `namespace`.
    fn named(&mut self, id: Option<&BindingIdentifier<'_>>, namespace: &str) {
        if let Some(id) = id {
            self.0
                .insert(id.span.start, member_path(namespace, &id.name));
        }
    }
}

/// The path of the member `name` of `namespace`.
fn member_path(namespace: &str, name: &str) -> String {
    if namespace.is_empty() {
        name.to_owned()
    } else {
        format!("{namespace}.{name}")
    }
}

/// Whether `file` is one of the TypeScript lib declaration files.
pub(crate) fn is_lib_file(file: &str) -> bool {
    file.rsplit('/')
        .next()
        .is_some_and(|base| base.starts_with("lib.") && base.ends_with(".d.ts"))
        && !file.starts_with(PROGRAM_ROOT)
}

/// `path` as the checker bridge places it: relative to its program root.
pub(crate) fn program_relative(path: &str) -> String {
    let relative = path
        .strip_prefix(PROGRAM_ROOT)
        .unwrap_or(path)
        .replace('\\', "/");
    let mut segments: Vec<&str> = Vec::new();
    for segment in relative.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    segments.join("/")
}

/// `module` as the bridge places it: canonical (the transpiler locates program
/// files at the canonical path of their source, so a file reached through a
/// symlink is the one file it names), normalized. A path that does not exist
/// (an in-memory source) is made absolute instead, as the bridge does.
pub(crate) fn module_program_relative(module: &ModuleKey) -> String {
    let path = module.as_str();
    let located = std::path::absolute(path)
        .map_or_else(|_| path.to_owned(), |path| path.display().to_string());
    program_relative(&located)
}

/// Whether the checker's program `file` is `module`.
pub(crate) fn same_file(file: &str, module: &ModuleKey) -> bool {
    program_relative(file) == module_program_relative(module)
}
