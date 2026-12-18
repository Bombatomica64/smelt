//! One shape for the declarations of a module, whichever way it spells them.
//!
//! Lowering declares what a module binds at its top level. Two spellings bind
//! something there without being such a declaration, and [`normalize`] rewrites
//! them to the one that is, right after a module is parsed:
//!
//! * `const Box = class { .. }` is `class Box { .. }`, and so is a `let` nothing
//!   writes. The name a class
//!   expression gives itself (`class Inner { .. }`) is visible in its own body
//!   only, where it is the same class, so it becomes `Box` too;
//! * a `namespace Util { .. }` that holds values runs its body where it stands,
//!   once, like the statements around it. Its declarations become declarations
//!   of the module under their dotted path (`Util.f`, which no source binding
//!   can be named), and every reference to one, from inside the namespace or as
//!   a member of it, names that. [`ModuleShapes`] keeps which paths are the
//!   members of which namespace, so [`crate::module_graph`] can answer what a
//!   member of an imported namespace is.
//!
//! A namespace of types alone has no body to run, and lowers as a scope of type
//! names (`type_namespace_declaration`). Spans are kept.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the module graph and lowering read them; `pub` here would be an unreachable_pub"
)]

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;
use oxc::allocator::{Allocator, Box as ArenaBox, GetAllocator, Vec as ArenaVec};
use oxc::ast::ast::{
    AssignmentTarget, AssignmentTargetMaybeDefault, AssignmentTargetProperty,
    AssignmentTargetPropertyProperty, AssignmentTargetWithDefault, BindingIdentifier,
    BindingPattern, BindingProperty, Class, ClassElement, ClassType, Declaration,
    ExportDeclaration, ExportDefaultDeclarationKind, Expression, IdentifierReference,
    MemberExpression, ObjectProperty, Program, PropertyKey, SimpleAssignmentTarget, Statement,
    TSModuleReference, TSNamespaceDeclaration, TSNamespaceDeclarationBody, TSType, TSTypeName,
    VariableDeclaration, VariableDeclarationKind, VariableDeclarator,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{VisitMut, walk_mut};
use oxc::semantic::{Scoping, SemanticBuilder, SymbolFlags, SymbolId};
use oxc::syntax::scope::ScopeId;

use crate::lowering::js_str_text;
use crate::module_graph::runs_code;

/// A namespace that holds values.
#[derive(Debug, Clone, Default)]
pub(crate) struct ValueNamespace {
    /// The path of each exported member, by the name it is exported under.
    pub(crate) members: IndexMap<String, String>,
    /// Whether a class, function or enum has the same name, whose members these
    /// also are.
    pub(crate) merged: bool,
    /// Whether the module exports the namespace where it declares it. Only a
    /// namespace at the top level of a module.
    pub(crate) exported: bool,
    /// Where its first block starts in the source.
    pub(crate) start: Option<u32>,
}

/// What [`normalize`] took out of a module: the names that stand for others.
#[derive(Debug, Clone, Default)]
pub(crate) struct ModuleShapes {
    /// The namespaces that hold values, by path.
    pub(crate) namespaces: IndexMap<String, ValueNamespace>,
    /// What each exported `import alias = Util.f` names, by the alias.
    pub(crate) exported_aliases: IndexMap<String, String>,
    /// The name JavaScript gives the function or class each rewritten
    /// declaration makes, when it is not the name it is declared by here:
    /// `f` for `Util.f`, `Inner` for `const Box = class Inner {}`.
    pub(crate) js_names: IndexMap<String, String>,
}

/// Rewrite the declarations of `program` to one shape; see the module docs.
pub(crate) fn normalize<'a>(program: &mut Program<'a>, allocator: &'a Allocator) -> ModuleShapes {
    split_declarations(
        program,
        |variable| {
            variable
                .declarations
                .iter()
                .any(|declarator| bound_class(declarator).is_some())
        },
        allocator,
    );
    if !program.body.iter().any(|statement| {
        value_namespace(statement).is_some()
            || bound_class_statement(statement).is_some()
            || aliased_class_statement(statement).is_some()
    }) {
        return ModuleShapes::default();
    }
    let scoping = SemanticBuilder::new()
        .build(program)
        .semantic
        .into_scoping();
    let mut members = Members {
        scoping: &scoping,
        names: HashMap::new(),
        paths: HashMap::new(),
        scopes: HashMap::new(),
        classes: HashSet::new(),
        aliases: HashSet::new(),
        settled: HashSet::new(),
        blocks: HashMap::new(),
        shapes: ModuleShapes::default(),
    };
    members.collect(&program.body, None);
    let mut rewrite = Rewrite {
        builder: AstBuilder::new(allocator),
        members,
        enclosing: Vec::new(),
    };
    rewrite.visit_program(program);
    let Members {
        shapes,
        classes,
        aliases,
        ..
    } = rewrite.members;
    let body = std::mem::replace(&mut program.body, ArenaVec::new_in(&allocator));
    let bindings = Bindings { classes, aliases };
    for statement in body {
        hoist(statement, false, &bindings, &mut program.body, allocator);
    }
    shapes
}

/// The namespace `statement` declares, when it holds values.
///
/// `declare namespace` states what exists elsewhere; it has no values here.
fn value_namespace<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s TSNamespaceDeclaration<'a>> {
    let namespace = declared_namespace(statement)?;
    (!namespace.declare && holds_values(namespace)).then_some(namespace)
}

/// The namespace `statement` declares.
fn declared_namespace<'s, 'a>(
    statement: &'s Statement<'a>,
) -> Option<&'s TSNamespaceDeclaration<'a>> {
    match statement {
        Statement::TSNamespaceDeclaration(namespace) => Some(namespace),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::TSNamespaceDeclaration(namespace) => Some(namespace),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `namespace` declares anything but types.
fn holds_values(namespace: &TSNamespaceDeclaration<'_>) -> bool {
    match &namespace.body {
        TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => holds_values(inner),
        TSNamespaceDeclarationBody::TSModuleBlock(block) => block.body.iter().any(|statement| {
            if let Some(inner) = declared_namespace(statement) {
                return !inner.declare && holds_values(inner);
            }
            let declaration = match statement {
                Statement::ExportDeclaration(export) => Some(&export.declaration),
                other => other.as_declaration(),
            };
            !declaration.is_some_and(|declaration| declaration.is_type() || declaration.declare())
        }),
    }
}

/// The class expression a declarator binds to a name.
fn bound_class<'s, 'a>(
    declarator: &'s VariableDeclarator<'a>,
) -> Option<(&'s BindingIdentifier<'a>, &'s Class<'a>)> {
    let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
        return None;
    };
    match declarator.init.as_ref()?.get_inner_expression() {
        Expression::ClassExpression(class) => Some((binding, class)),
        _ => None,
    }
}

/// [`bound_class`] of a statement that declares nothing else.
fn bound_class_statement<'s, 'a>(
    statement: &'s Statement<'a>,
) -> Option<(&'s BindingIdentifier<'a>, &'s Class<'a>)> {
    let variable = match statement {
        Statement::VariableDeclaration(variable) => variable,
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::VariableDeclaration(variable) => variable,
            _ => return None,
        },
        _ => return None,
    };
    match variable.declarations.as_slice() {
        [declarator] => bound_class(declarator),
        _ => None,
    }
}

/// The `const alias = Name` a statement declares, and nothing else: the
/// binding and the name it copies.
///
/// A type the declaration gives the alias (`const C: any = Box`, `Box as
/// any`) makes it another value to the program, read the way that type is
/// read, so such a constant is not an alias; `typeof Base`, the type of a
/// class, keeps it one.
fn aliased_class_statement<'s, 'a>(
    statement: &'s Statement<'a>,
) -> Option<(&'s BindingIdentifier<'a>, &'s IdentifierReference<'a>)> {
    let variable = match statement {
        Statement::VariableDeclaration(variable) => variable,
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::VariableDeclaration(variable) => variable,
            _ => return None,
        },
        _ => return None,
    };
    aliased_name(variable)
}

/// The `const alias = Name` `variable` declares, and nothing else: the binding
/// and the name it copies; see [`aliased_class_statement`].
pub(crate) fn aliased_name<'s, 'a>(
    variable: &'s VariableDeclaration<'a>,
) -> Option<(&'s BindingIdentifier<'a>, &'s IdentifierReference<'a>)> {
    let ([declarator], VariableDeclarationKind::Const) =
        (variable.declarations.as_slice(), variable.kind)
    else {
        return None;
    };
    let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
        return None;
    };
    // `typeof Base` is the type of a class itself: the constant still names
    // the class it holds.
    if declarator
        .type_annotation
        .as_ref()
        .is_some_and(|annotation| !matches!(annotation.type_annotation, TSType::TSTypeQuery(_)))
    {
        return None;
    }
    match declarator.init.as_ref()?.without_parentheses() {
        Expression::Identifier(name) => Some((binding, name)),
        _ => None,
    }
}

/// Whether running `statement` can run code of the program, which could read a
/// binding the statements after it declare.
fn statement_runs_code(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::ExportDeclaration(export) => declaration_runs_code(&export.declaration),
        Statement::ExportDefaultDeclaration(export) => match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(_)
            | ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => false,
            ExportDefaultDeclarationKind::ClassDeclaration(class) => class_runs_code(class),
            other => other.as_expression().is_none_or(runs_code),
        },
        // `later = 9`: a binding written with a value that runs nothing.
        Statement::ExpressionStatement(statement) => match &statement.expression {
            Expression::AssignmentExpression(assignment) => {
                !matches!(
                    assignment.left,
                    AssignmentTarget::AssignmentTargetIdentifier(_)
                ) || runs_code(&assignment.right)
            }
            other => runs_code(other),
        },
        Statement::ImportDeclaration(_)
        | Statement::ExportAllDeclaration(_)
        | Statement::ExportNamedDeclaration(_)
        | Statement::ExportFromDeclaration(_)
        | Statement::EmptyStatement(_) => false,
        other => other.as_declaration().is_none_or(declaration_runs_code),
    }
}

/// [`statement_runs_code`] of a declaration.
fn declaration_runs_code(declaration: &Declaration<'_>) -> bool {
    match declaration {
        Declaration::VariableDeclaration(variable) => {
            variable.declarations.iter().any(|declarator| {
                // A pattern reads properties, which a getter answers.
                !matches!(declarator.id, BindingPattern::BindingIdentifier(_))
                    || declarator.init.as_ref().is_some_and(runs_code)
            })
        }
        Declaration::FunctionDeclaration(_)
        | Declaration::TSTypeAliasDeclaration(_)
        | Declaration::TSInterfaceDeclaration(_)
        | Declaration::TSGlobalDeclaration(_) => false,
        Declaration::ClassDeclaration(class) => class_runs_code(class),
        Declaration::TSEnumDeclaration(enumeration) => enumeration
            .body
            .members
            .iter()
            .any(|member| member.initializer.as_ref().is_some_and(runs_code)),
        // A namespace body is collected statement by statement where it runs.
        Declaration::TSNamespaceDeclaration(_) | Declaration::TSImportEqualsDeclaration(_) => false,
        Declaration::TSExternalModuleDeclaration(_) => true,
    }
}

/// Whether declaring `class` runs code: its base class or a static member is
/// computed by it.
fn class_runs_code(class: &Class<'_>) -> bool {
    class
        .heritage
        .as_ref()
        .is_some_and(|heritage| runs_code(&heritage.expression))
        || class.body.body.iter().any(|element| match element {
            ClassElement::StaticBlock(_) => true,
            ClassElement::PropertyDefinition(property) => {
                property.r#static && property.value.as_ref().is_some_and(runs_code)
            }
            ClassElement::AccessorProperty(property) => {
                property.r#static && property.value.as_ref().is_some_and(runs_code)
            }
            ClassElement::MethodDefinition(_) | ClassElement::TSIndexSignature(_) => false,
        })
}

/// What the value namespaces and class expressions of a module name.
struct Members<'s> {
    /// The module's scopes and symbols.
    scoping: &'s Scoping,
    /// The name each rewritten symbol is declared by: the path of a member of a
    /// namespace, or the binding a class expression initializes.
    names: HashMap<SymbolId, String>,
    /// The path of each namespace, by its symbol.
    paths: HashMap<SymbolId, String>,
    /// The path of each namespace body, by its scope.
    scopes: HashMap<ScopeId, String>,
    /// The bindings that name one class expression for good, which are class
    /// declarations.
    classes: HashSet<SymbolId>,
    /// The `const alias = Class` bindings, whose references name the class.
    aliases: HashSet<SymbolId>,
    /// The classes (and aliases) declared with no code run since, in the order
    /// the module runs its top level and its namespace bodies: a `const` that
    /// copies one is an alias, as nothing can read the `const` before it is
    /// set.
    settled: HashSet<SymbolId>,
    /// How many blocks of each namespace, by path, were collected so far.
    blocks: HashMap<String, usize>,
    /// The namespaces and aliases found.
    shapes: ModuleShapes,
}

impl Members<'_> {
    /// Collect what `body` declares; `outer` is the path of the namespace it is
    /// the body of, if any.
    fn collect(&mut self, body: &[Statement<'_>], outer: Option<&str>) {
        for statement in body {
            let exported = matches!(statement, Statement::ExportDeclaration(_));
            if exported
                && let (Some(outer), Statement::ExportDeclaration(export)) = (outer, statement)
            {
                self.collect_exported_names(&export.declaration, outer);
            }
            self.collect_alias(statement, outer, exported);
            let class = bound_class_statement(statement).and_then(|(binding, class)| {
                let symbol = binding.symbol_id.get()?;
                // A `let` the program writes holds another class later.
                (!self.scoping.symbol_is_mutated(symbol)).then_some((symbol, binding, class))
            });
            if let Some((symbol, _, _)) = class {
                self.classes.insert(symbol);
            }
            if let Some((_, binding, class)) = class
                && let Some(inner) = class.id.as_ref().and_then(|id| id.symbol_id.get())
            {
                let name = qualified(outer, binding.name.as_str());
                self.shapes
                    .js_names
                    .insert(name.clone(), self.scoping.symbol_name(inner).to_owned());
                self.names.insert(inner, name);
            }
            let namespace = if outer.is_some() {
                declared_namespace(statement).filter(|namespace| !namespace.declare)
            } else {
                value_namespace(statement)
            };
            if let Some(namespace) = namespace {
                // A namespace a block keeps to itself has the block's path.
                let path = namespace
                    .id
                    .symbol_id
                    .get()
                    .and_then(|symbol| self.names.get(&symbol).cloned())
                    .unwrap_or_else(|| qualified(outer, namespace.id.name.as_str()));
                self.collect_namespace(namespace, &path, outer.is_none() && exported);
            }
            let import = match statement {
                Statement::TSImportEqualsDeclaration(import) => Some(import),
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::TSImportEqualsDeclaration(import) => Some(import),
                    _ => None,
                },
                _ => None,
            };
            if let Some(import) = import
                && let Some(symbol) = import.id.symbol_id.get()
                && let Some(target) = self.reference_path(&import.module_reference)
            {
                if self.shapes.namespaces.contains_key(&target) {
                    self.paths.insert(symbol, target.clone());
                }
                if exported && outer.is_none() {
                    self.shapes
                        .exported_aliases
                        .insert(import.id.name.to_string(), target.clone());
                }
                self.names.insert(symbol, target);
            }
        }
    }

    /// Record `statement` as an alias when it is a `const alias = Class` of a
    /// class in [`Self::settled`], and keep that set to the classes declared
    /// since code last ran.
    ///
    /// The alias is the class: the same value for good, read where the class
    /// is. It names the class by the class's name, so only a name no other
    /// declaration of the module takes, which no scope can shadow.
    fn collect_alias(&mut self, statement: &Statement<'_>, outer: Option<&str>, exported: bool) {
        if let Some((binding, class)) = aliased_class_statement(statement)
            && let (Some(alias), Some(class)) = (binding.symbol_id.get(), self.symbol(class))
            && self.settled.contains(&class)
        {
            let target = self
                .names
                .get(&class)
                .cloned()
                .unwrap_or_else(|| self.scoping.symbol_name(class).to_owned());
            let unique = target.contains('.')
                || self
                    .scoping
                    .symbol_names()
                    .filter(|name| *name == target)
                    .count()
                    == 1;
            if unique {
                if exported {
                    match outer {
                        None => {
                            self.shapes
                                .exported_aliases
                                .insert(binding.name.to_string(), target.clone());
                        }
                        Some(outer) => {
                            if let Some(namespace) = self.shapes.namespaces.get_mut(outer) {
                                namespace
                                    .members
                                    .insert(binding.name.to_string(), target.clone());
                            }
                        }
                    }
                }
                self.names.insert(alias, target);
                self.aliases.insert(alias);
                self.settled.insert(alias);
                return;
            }
        }
        if statement_runs_code(statement) {
            self.settled.clear();
            return;
        }
        let declared = match statement {
            Statement::ClassDeclaration(class) => Some(class),
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::ClassDeclaration(class) => Some(class),
                _ => None,
            },
            _ => None,
        };
        if let Some(symbol) = declared
            .and_then(|class| class.id.as_ref())
            .and_then(|id| id.symbol_id.get())
            .or_else(|| bound_class_statement(statement)?.0.symbol_id.get())
        {
            self.settled.insert(symbol);
        }
    }

    /// The path `import alias = reference` names, when it is in a value
    /// namespace.
    fn reference_path(&self, reference: &TSModuleReference<'_>) -> Option<String> {
        let name = match reference {
            TSModuleReference::QualifiedName(name) => {
                let left = self.type_name_path(&name.left)?;
                return self
                    .shapes
                    .namespaces
                    .get(&left)?
                    .members
                    .get(name.right.name.as_str())
                    .cloned();
            }
            TSModuleReference::IdentifierReference(name) => name,
            TSModuleReference::ExternalModuleReference(_) => return None,
        };
        self.paths.get(&self.symbol(name)?).cloned()
    }

    /// The path of the namespace `name` names.
    fn type_name_path(&self, name: &TSTypeName<'_>) -> Option<String> {
        match name {
            TSTypeName::IdentifierReference(name) => self.paths.get(&self.symbol(name)?).cloned(),
            TSTypeName::QualifiedName(name) => self
                .shapes
                .namespaces
                .get(&self.type_name_path(&name.left)?)?
                .members
                .get(name.right.name.as_str())
                .filter(|path| self.shapes.namespaces.contains_key(*path))
                .cloned(),
            TSTypeName::ThisExpression(_) => None,
        }
    }

    /// Collect the members of `namespace`, whose path is `path`; `exported`
    /// when the module exports it.
    ///
    /// Each block of a namespace is a scope of its own: what one block declares
    /// without exporting it is that block's alone, and another block may
    /// declare the same name. Such a declaration takes the path of its block,
    /// `Util.2.t` in the second block of `Util`, which no member read can
    /// name; what a block exports is the namespace's, `Util.t`, in every block.
    fn collect_namespace(
        &mut self,
        namespace: &TSNamespaceDeclaration<'_>,
        path: &str,
        exported: bool,
    ) {
        let symbol = namespace.id.symbol_id.get();
        let merged = symbol.is_some_and(|symbol| {
            self.scoping
                .symbol_flags(symbol)
                .intersects(SymbolFlags::Class | SymbolFlags::Function | SymbolFlags::RegularEnum)
        });
        if let Some(symbol) = symbol {
            self.paths.insert(symbol, path.to_owned());
        }
        let entry = self.shapes.namespaces.entry(path.to_owned()).or_default();
        entry.merged |= merged;
        entry.exported |= exported;
        entry.start.get_or_insert(namespace.span.start);
        let ordinal = self.blocks.entry(path.to_owned()).or_default();
        *ordinal += 1;
        let block_path = format!("{path}.{ordinal}");
        if let Some(scope) = namespace.scope_id.get() {
            self.scopes.insert(scope, path.to_owned());
            let exports = block_exports(&namespace.body);
            for member in self.scoping.iter_bindings_in(scope) {
                let source = self.scoping.symbol_name(member);
                let owner = if exports.contains(source) {
                    path
                } else {
                    &block_path
                };
                let name = qualified(Some(owner), source);
                self.shapes.js_names.insert(name.clone(), source.to_owned());
                self.names.insert(member, name);
            }
        }
        match &namespace.body {
            TSNamespaceDeclarationBody::TSModuleBlock(block) => {
                self.collect(&block.body, Some(path));
            }
            // `namespace A.B { .. }` exports `B` from `A`.
            TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
                let name = inner.id.name.as_str();
                if let Some(outer_namespace) = self.shapes.namespaces.get_mut(path) {
                    outer_namespace
                        .members
                        .insert(name.to_owned(), qualified(Some(path), name));
                }
                let inner_path = qualified(Some(path), name);
                self.collect_namespace(inner, &inner_path, false);
            }
        }
    }

    /// Record the names `declaration` exports from the namespace `path`.
    fn collect_exported_names(&mut self, declaration: &Declaration<'_>, path: &str) {
        let mut exports = Vec::new();
        match declaration {
            Declaration::VariableDeclaration(variable) => {
                for declarator in &variable.declarations {
                    for binding in declarator.id.get_binding_identifiers() {
                        exports.push((binding.name.as_str(), None));
                    }
                }
            }
            Declaration::TSImportEqualsDeclaration(import) => {
                exports.push((
                    import.id.name.as_str(),
                    self.reference_path(&import.module_reference),
                ));
            }
            other => {
                if let Some(id) = other.id() {
                    exports.push((id.name.as_str(), None));
                }
            }
        }
        if let Some(entry) = self.shapes.namespaces.get_mut(path) {
            for (name, target) in exports {
                entry.members.insert(
                    name.to_owned(),
                    target.unwrap_or_else(|| qualified(Some(path), name)),
                );
            }
        }
    }

    /// The symbol `reference` resolves to.
    fn symbol(&self, reference: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.scoping
            .get_reference(reference.reference_id.get()?)
            .symbol_id()
    }
}

/// The names a namespace block exports: what it declares under `export`, and
/// for `namespace A.B { .. }` the namespace `B`, which `A` exports.
fn block_exports<'s>(body: &'s TSNamespaceDeclarationBody<'_>) -> HashSet<&'s str> {
    let block = match body {
        TSNamespaceDeclarationBody::TSModuleBlock(block) => block,
        TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
            return HashSet::from([inner.id.name.as_str()]);
        }
    };
    let mut names = HashSet::new();
    for statement in &block.body {
        let Statement::ExportDeclaration(export) = statement else {
            continue;
        };
        match &export.declaration {
            Declaration::VariableDeclaration(variable) => {
                for declarator in &variable.declarations {
                    names.extend(
                        declarator
                            .id
                            .get_binding_identifiers()
                            .into_iter()
                            .map(|binding| binding.name.as_str()),
                    );
                }
            }
            other => names.extend(other.id().map(|id| id.name.as_str())),
        }
    }
    names
}

/// `name` in the namespace `outer`.
fn qualified(outer: Option<&str>, name: &str) -> String {
    outer.map_or_else(|| name.to_owned(), |outer| format!("{outer}.{name}"))
}

/// Renames the members of the value namespaces to their paths.
struct Rewrite<'a, 's> {
    /// Builds the new nodes.
    builder: AstBuilder<'a>,
    /// What to rename.
    members: Members<'s>,
    /// The bodies of namespaces around the node being visited, outermost first.
    enclosing: Vec<ScopeId>,
}

impl<'a> Rewrite<'a, '_> {
    /// The path `reference` names.
    fn path(&self, reference: &IdentifierReference<'_>) -> Option<String> {
        let name = reference.name.as_str();
        let symbol = self.members.symbol(reference);
        let scope = symbol.map(|symbol| self.members.scoping.symbol_scope_id(symbol));
        for enclosing in self.enclosing.iter().rev() {
            if scope == Some(*enclosing) {
                break;
            }
            // A name another declaration of the same namespace exports.
            let shadowed = scope.is_some_and(|scope| {
                self.members
                    .scoping
                    .scope_is_descendant_of(scope, *enclosing)
            });
            if !shadowed
                && let Some(path) = self.members.scopes.get(enclosing)
                && let Some(member) = self
                    .members
                    .shapes
                    .namespaces
                    .get(path)
                    .and_then(|namespace| namespace.members.get(name))
            {
                return Some(member.clone());
            }
        }
        self.members.names.get(&symbol?).cloned()
    }

    /// The path the member `name` of the namespace named by `object` has.
    fn member_path(&self, object: &IdentifierReference<'_>, name: &str) -> Option<String> {
        let path = match self.members.symbol(object) {
            Some(symbol) => self.members.paths.get(&symbol)?.as_str(),
            // Renamed already: a member that is itself a namespace.
            None if object.reference_id.get().is_none() => object.name.as_str(),
            None => return None,
        };
        self.members
            .shapes
            .namespaces
            .get(path)?
            .members
            .get(name)
            .cloned()
    }

    /// The path the member expression names, when it reads a member of a value
    /// namespace.
    fn expression_path(&self, member: &MemberExpression<'_>) -> Option<String> {
        let Expression::Identifier(object) = member.object().without_parentheses() else {
            return None;
        };
        match member {
            MemberExpression::StaticMemberExpression(member) => {
                self.member_path(object, member.property.name.as_str())
            }
            MemberExpression::ComputedMemberExpression(member) => match &member.expression {
                Expression::StringLiteral(name) => {
                    self.member_path(object, &js_str_text(name.value))
                }
                _ => None,
            },
            MemberExpression::PrivateFieldExpression(_) => None,
        }
    }

    /// An identifier naming `path`.
    fn name(&self, path: &str) -> oxc::ast::ast::Str<'a> {
        oxc::ast::ast::Str::from_str_in(path, &self.builder.allocator())
    }
}

impl<'a> VisitMut<'a> for Rewrite<'a, '_> {
    fn visit_ts_namespace_declaration(&mut self, namespace: &mut TSNamespaceDeclaration<'a>) {
        let scope = namespace
            .scope_id
            .get()
            .filter(|scope| self.members.scopes.contains_key(scope));
        self.enclosing.extend(scope);
        walk_mut::walk_ts_namespace_declaration(self, namespace);
        if scope.is_some() {
            self.enclosing.pop();
        }
    }

    fn visit_binding_identifier(&mut self, binding: &mut BindingIdentifier<'a>) {
        if let Some(path) = binding
            .symbol_id
            .get()
            .and_then(|symbol| self.members.names.get(&symbol))
        {
            binding.name = self.name(path).into();
        }
    }

    fn visit_identifier_reference(&mut self, reference: &mut IdentifierReference<'a>) {
        if let Some(path) = self.path(reference) {
            reference.name = self.name(&path).into();
            // It names a declaration of the module, not what it resolved to.
            reference.reference_id.set(None);
        }
    }

    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        walk_mut::walk_expression(self, expression);
        if let Some(member) = expression.as_member_expression()
            && let Some(path) = self.expression_path(member)
        {
            let span = oxc::span::GetSpan::span(member);
            *expression = Expression::new_identifier(span, self.name(&path), &self.builder);
        }
    }

    fn visit_simple_assignment_target(&mut self, target: &mut SimpleAssignmentTarget<'a>) {
        walk_mut::walk_simple_assignment_target(self, target);
        if let Some(member) = target.as_member_expression()
            && let Some(path) = self.expression_path(member)
        {
            let span = oxc::span::GetSpan::span(member);
            *target = SimpleAssignmentTarget::AssignmentTargetIdentifier(
                IdentifierReference::boxed(span, self.name(&path), &self.builder),
            );
        }
    }

    fn visit_assignment_target(&mut self, target: &mut AssignmentTarget<'a>) {
        walk_mut::walk_assignment_target(self, target);
        if let Some(member) = target.as_member_expression()
            && let Some(path) = self.expression_path(member)
        {
            let span = oxc::span::GetSpan::span(member);
            *target = AssignmentTarget::AssignmentTargetIdentifier(IdentifierReference::boxed(
                span,
                self.name(&path),
                &self.builder,
            ));
        }
    }

    fn visit_ts_type_name(&mut self, name: &mut TSTypeName<'a>) {
        walk_mut::walk_ts_type_name(self, name);
        if let TSTypeName::QualifiedName(qualified) = name
            && let TSTypeName::IdentifierReference(left) = &qualified.left
            && let Some(path) = self.member_path(left, qualified.right.name.as_str())
        {
            *name = TSTypeName::IdentifierReference(IdentifierReference::boxed(
                qualified.span,
                self.name(&path),
                &self.builder,
            ));
        }
    }

    fn visit_object_property(&mut self, property: &mut ObjectProperty<'a>) {
        walk_mut::walk_object_property(self, property);
        if property.shorthand
            && let (PropertyKey::StaticIdentifier(key), Expression::Identifier(value)) =
                (&property.key, &property.value)
        {
            property.shorthand = key.name == value.name;
        }
    }

    fn visit_binding_property(&mut self, property: &mut BindingProperty<'a>) {
        walk_mut::walk_binding_property(self, property);
        if property.shorthand
            && let PropertyKey::StaticIdentifier(key) = &property.key
            && let Some(binding) = property.value.get_binding_identifier()
        {
            property.shorthand = key.name == binding.name;
        }
    }

    fn visit_assignment_target_property(&mut self, property: &mut AssignmentTargetProperty<'a>) {
        if let AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(shorthand) = property
            && let Some(path) = self.path(&shorthand.binding)
        {
            let allocator = self.builder.allocator();
            let span = shorthand.binding.span;
            let key =
                PropertyKey::new_static_identifier(span, shorthand.binding.name, &self.builder);
            let target = AssignmentTarget::AssignmentTargetIdentifier(IdentifierReference::boxed(
                span,
                self.name(&path),
                &self.builder,
            ));
            let binding = match shorthand.init.take() {
                Some(init) => {
                    AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(ArenaBox::new_in(
                        AssignmentTargetWithDefault::new(
                            shorthand.span,
                            target,
                            init,
                            &self.builder,
                        ),
                        &allocator,
                    ))
                }
                None => AssignmentTargetMaybeDefault::from(target),
            };
            *property =
                AssignmentTargetProperty::AssignmentTargetPropertyProperty(ArenaBox::new_in(
                    AssignmentTargetPropertyProperty::new(
                        shorthand.span,
                        key,
                        binding,
                        false,
                        &self.builder,
                    ),
                    &allocator,
                ));
        }
        walk_mut::walk_assignment_target_property(self, property);
    }
}

/// The bindings [`hoist`] rewrites or drops.
struct Bindings {
    /// See [`Members::classes`].
    classes: HashSet<SymbolId>,
    /// See [`Members::aliases`].
    aliases: HashSet<SymbolId>,
}

/// Push `statement`, which stands in a namespace or at the top level of the
/// module, to the module body `into`: the statements of a value namespace in its
/// place, a class expression bound to a name as the declaration of that
/// class, and nothing for a `const` alias of a class.
fn hoist<'a>(
    statement: Statement<'a>,
    in_namespace: bool,
    bindings: &Bindings,
    into: &mut ArenaVec<'a, Statement<'a>>,
    allocator: &'a Allocator,
) {
    let runs_namespace = if in_namespace {
        declared_namespace(&statement).is_some_and(|namespace| !namespace.declare)
    } else {
        value_namespace(&statement).is_some()
    };
    if runs_namespace {
        let namespace = match statement {
            Statement::TSNamespaceDeclaration(namespace) => namespace,
            Statement::ExportDeclaration(export) => match export.unbox().declaration {
                Declaration::TSNamespaceDeclaration(namespace) => namespace,
                _ => return,
            },
            _ => return,
        };
        hoist_body(namespace.unbox().body, bindings, into, allocator);
        return;
    }
    let aliases_class = aliased_class_statement(&statement)
        .and_then(|(binding, _)| binding.symbol_id.get())
        .is_some_and(|symbol| bindings.aliases.contains(&symbol));
    if is_alias(&statement) || aliases_class {
        return;
    }
    let declares_class = bound_class_statement(&statement)
        .and_then(|(binding, _)| binding.symbol_id.get())
        .is_some_and(|symbol| bindings.classes.contains(&symbol));
    into.push(if declares_class {
        declare_class(statement, allocator)
    } else {
        statement
    });
}

/// Push the statements of a namespace body to `into`.
fn hoist_body<'a>(
    body: TSNamespaceDeclarationBody<'a>,
    bindings: &Bindings,
    into: &mut ArenaVec<'a, Statement<'a>>,
    allocator: &'a Allocator,
) {
    match body {
        TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
            hoist_body(inner.unbox().body, bindings, into, allocator);
        }
        TSNamespaceDeclarationBody::TSModuleBlock(block) => {
            for statement in block.unbox().body {
                hoist(statement, true, bindings, into, allocator);
            }
        }
    }
}

/// Whether `statement` is an `import alias = Path` whose references name the path
/// already: its own name is the path too.
fn is_alias(statement: &Statement<'_>) -> bool {
    let import = match statement {
        Statement::TSImportEqualsDeclaration(import) => import,
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::TSImportEqualsDeclaration(import) => import,
            _ => return false,
        },
        _ => return false,
    };
    import.id.name.contains('.')
}

/// The class declaration a [`bound_class_statement`] makes.
fn declare_class<'a>(statement: Statement<'a>, allocator: &'a Allocator) -> Statement<'a> {
    let (variable, exported) = match statement {
        Statement::VariableDeclaration(variable) => (variable, None),
        Statement::ExportDeclaration(export) => {
            let export = export.unbox();
            match export.declaration {
                Declaration::VariableDeclaration(variable) => (variable, Some(export.span)),
                other => return Statement::from(other),
            }
        }
        other => return other,
    };
    let mut variable = variable.unbox();
    let is_class = matches!(variable.declarations.as_slice(), [declarator]
        if bound_class(declarator).is_some());
    let class = is_class
        .then(|| variable.declarations.pop())
        .flatten()
        .and_then(|declarator| {
            let BindingPattern::BindingIdentifier(binding) = declarator.id else {
                return None;
            };
            let Expression::ClassExpression(mut class) = inner_expression(declarator.init?) else {
                return None;
            };
            class.r#type = ClassType::ClassDeclaration;
            class.id = Some(binding.unbox());
            Some(class)
        });
    let Some(class) = class else {
        return Statement::VariableDeclaration(ArenaBox::new_in(variable, &allocator));
    };
    let declaration = Declaration::ClassDeclaration(class);
    match exported {
        Some(span) => export(declaration, span, allocator),
        None => Statement::from(declaration),
    }
}

/// `expression` without the parentheses and casts around it.
fn inner_expression(expression: Expression<'_>) -> Expression<'_> {
    match expression {
        Expression::ParenthesizedExpression(inner) => inner_expression(inner.unbox().expression),
        Expression::TSAsExpression(inner) => inner_expression(inner.unbox().expression),
        Expression::TSSatisfiesExpression(inner) => inner_expression(inner.unbox().expression),
        Expression::TSTypeAssertion(inner) => inner_expression(inner.unbox().expression),
        Expression::TSNonNullExpression(inner) => inner_expression(inner.unbox().expression),
        Expression::TSInstantiationExpression(inner) => inner_expression(inner.unbox().expression),
        other => other,
    }
}

/// `export declaration`.
pub(crate) fn export<'a>(
    declaration: Declaration<'a>,
    span: oxc::span::Span,
    allocator: &'a Allocator,
) -> Statement<'a> {
    Statement::ExportDeclaration(ArenaBox::new_in(
        ExportDeclaration::new(span, declaration, &AstBuilder::new(allocator)),
        &allocator,
    ))
}

/// Make each declarator of a module-level declaration `splits` picks its own
/// declaration. They evaluate in the same order.
pub(crate) fn split_declarations<'a>(
    program: &mut Program<'a>,
    splits: impl Fn(&VariableDeclaration<'_>) -> bool,
    allocator: &'a Allocator,
) {
    let wants = |statement: &Statement<'_>| {
        let variable = match statement {
            Statement::VariableDeclaration(variable) => variable,
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::VariableDeclaration(variable) => variable,
                _ => return false,
            },
            _ => return false,
        };
        !variable.declare && variable.declarations.len() > 1 && splits(variable)
    };
    if !program.body.iter().any(wants) {
        return;
    }
    let builder = AstBuilder::new(allocator);
    let body = std::mem::replace(&mut program.body, ArenaVec::new_in(&allocator));
    for statement in body {
        if !wants(&statement) {
            program.body.push(statement);
            continue;
        }
        let (variable, exported) = match statement {
            Statement::VariableDeclaration(variable) => (variable, false),
            Statement::ExportDeclaration(export) => match export.unbox().declaration {
                Declaration::VariableDeclaration(variable) => (variable, true),
                other => {
                    program.body.push(Statement::from(other));
                    continue;
                }
            },
            other => {
                program.body.push(other);
                continue;
            }
        };
        let variable = variable.unbox();
        for declarator in variable.declarations {
            let span = declarator.span;
            let mut declarations = ArenaVec::new_in(&allocator);
            declarations.push(declarator);
            let single = ArenaBox::new_in(
                VariableDeclaration::new(span, variable.kind, declarations, false, &builder),
                &allocator,
            );
            program.body.push(if exported {
                export(Declaration::VariableDeclaration(single), span, allocator)
            } else {
                Statement::VariableDeclaration(single)
            });
        }
    }
}
