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
//! names (`type_namespace_declaration`), unless it is written in several blocks:
//! those share what they export and nothing else, so its types take their paths
//! like the members of a namespace that holds values. Spans are kept.
//!
//! What a `declare global { .. }` block declares is declared by the module like
//! anything else, and [`ModuleShapes::globals`] says which names the whole
//! program sees. One the module has a declaration of its own for is `global.X`.
//!
//! What an assignment writes has one shape too ([`PlainTargets`]): the types a
//! target is asserted to (`grid[0]![1] = 2`, `(box.size as number) += 1`) say
//! nothing at run time, and `({ a } = pair)` writes `({ a: a } = pair)`.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the module graph and lowering read them; `pub` here would be an unreachable_pub"
)]

use std::collections::{BTreeSet, HashMap, HashSet};

use indexmap::IndexMap;
use oxc::allocator::{Allocator, Box as ArenaBox, GetAllocator, TakeIn, Vec as ArenaVec};
use oxc::ast::ast::{
    AssignmentTarget, AssignmentTargetMaybeDefault, AssignmentTargetProperty,
    AssignmentTargetPropertyIdentifier, AssignmentTargetPropertyProperty,
    AssignmentTargetWithDefault, BindingIdentifier, BindingPattern, BindingProperty, ChainElement,
    Class, ClassElement, ClassType, Declaration, ExportDeclaration, ExportDefaultDeclarationKind,
    Expression, IdentifierName, IdentifierReference, MemberExpression, ObjectProperty, Program,
    PropertyKey, SimpleAssignmentTarget, Statement, TSEnumDeclaration, TSGlobalDeclaration,
    TSImportEqualsDeclaration, TSModuleReference, TSNamespaceDeclaration,
    TSNamespaceDeclarationBody, TSType, TSTypeName, VariableDeclaration, VariableDeclarationKind,
    VariableDeclarator,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, VisitMut, walk, walk_mut};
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
    /// The namespaces whose members the module declares, by path.
    pub(crate) namespaces: IndexMap<String, ValueNamespace>,
    /// What each exported `import alias = Util.f` names, by the alias.
    pub(crate) exported_aliases: IndexMap<String, String>,
    /// The name JavaScript gives the function or class each rewritten
    /// declaration makes, when it is not the name it is declared by here:
    /// `f` for `Util.f`, `Inner` for `const Box = class Inner {}`.
    pub(crate) js_names: IndexMap<String, String>,
    /// Where the block declaring each member of a namespace starts, by the
    /// member's path: a function of the block exists from there.
    pub(crate) member_blocks: HashMap<String, u32>,
    /// What the `declare global` blocks of the module declare, by the name the
    /// program knows it by: the name it is declared by here.
    pub(crate) globals: IndexMap<String, String>,
    /// What the module declares that lowering has no correct shape for yet,
    /// where it stands and why.
    pub(crate) refusals: Vec<(oxc::span::Span, String)>,
    /// Each `import X = A.B` whose `A` is an import, where it stands and the
    /// dotted name it names: its references read `A.B` itself, which is exact
    /// when `A.B` is a namespace object (lowering checks that it is).
    pub(crate) imported_aliases: Vec<(oxc::span::Span, String)>,
    /// Whether the module is the value of its `export =`, which is its default
    /// export here.
    pub(crate) is_value: bool,
    /// Which of its code is strict, as it is written.
    pub(crate) strict: crate::strict_code::StrictCode,
}

/// Rewrite the declarations of `program` to one shape; see the module docs.
pub(crate) fn normalize<'a>(program: &mut Program<'a>, allocator: &'a Allocator) -> ModuleShapes {
    PlainTargets {
        builder: AstBuilder::new(allocator),
    }
    .visit_program(program);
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
    let shadowed = shadowed_names(program);
    let written_in_blocks = split_namespaces(&program.body);
    let mut own_names = OwnClassNames::default();
    own_names.visit_program(program);
    if shadowed.is_empty()
        && !own_names.found
        && !program.body.iter().any(|statement| {
            flattened_namespace(statement, &written_in_blocks).is_some()
                || matches!(statement, Statement::TSGlobalDeclaration(_))
                || bound_class_statement(statement).is_some()
                || aliased_class_statement(statement).is_some()
                || import_equals(statement).is_some()
        })
    {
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
        kinds: HashMap::new(),
        mutable: HashSet::new(),
        copies: HashMap::new(),
        import_aliases: HashSet::new(),
        imported_aliases: HashMap::new(),
        split: written_in_blocks,
        shapes: ModuleShapes::default(),
    };
    members.collect(&program.body, None);
    members.visit_program(program);
    for name in &shadowed {
        members.rename_shadowing(
            scoping.root_scope_id(),
            name,
            None,
            SymbolFlags::Class | SymbolFlags::Enum,
        );
    }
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
        copies,
        import_aliases,
        split,
        ..
    } = rewrite.members;
    let body = std::mem::replace(&mut program.body, ArenaVec::new_in(&allocator));
    let bindings = Bindings {
        classes,
        aliases,
        copies,
        import_aliases,
        split,
    };
    for statement in body {
        hoist(statement, false, &bindings, &mut program.body, allocator);
    }
    shapes
}

/// The names of the module's imports and of built-ins that a class or enum
/// declared in a function or a block takes too.
///
/// Lowering registers such a class or enum for the whole module, where the name
/// reads the import or the built-in, so [`normalize`] gives it a name of its own.
fn shadowed_names(program: &Program<'_>) -> BTreeSet<String> {
    let imported = program
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::ImportDeclaration(import) => import.specifiers.as_ref(),
            _ => None,
        })
        .flatten()
        .map(|specifier| specifier.local().name.as_str())
        .collect::<HashSet<_>>();
    let mut nested = NestedDeclarations {
        imported,
        shadowed: BTreeSet::new(),
    };
    nested.visit_program(program);
    nested.shadowed
}

/// What [`shadowed_names`] looks for.
struct NestedDeclarations<'s> {
    /// The local names of the module's imports.
    imported: HashSet<&'s str>,
    /// The ones a class or enum takes.
    shadowed: BTreeSet<String>,
}

impl NestedDeclarations<'_> {
    /// Note that a class or enum has the name `name`: one that is `declared`
    /// has it around it too, where it can stand for a built-in.
    fn takes(&mut self, name: &str, declared: bool) {
        let is_built_in = smelt_stdlib::is_javascript_global_builtin(name)
            || smelt_stdlib::is_global_function_value(name);
        if self.imported.contains(name) || (declared && is_built_in) {
            self.shadowed.insert(name.to_owned());
        }
    }
}

impl<'a> Visit<'a> for NestedDeclarations<'_> {
    fn visit_class(&mut self, class: &Class<'a>) {
        if let Some(id) = &class.id {
            self.takes(id.name.as_str(), class.is_declaration());
        }
        walk::walk_class(self, class);
    }

    fn visit_ts_enum_declaration(&mut self, enumeration: &TSEnumDeclaration<'a>) {
        self.takes(enumeration.id.name.as_str(), true);
        walk::walk_ts_enum_declaration(self, enumeration);
    }
}

/// The namespace `statement` declares, when its members become declarations of
/// the module: it holds values, or it is one of `split`.
///
/// `declare namespace` states what exists elsewhere; it has no values here.
fn flattened_namespace<'s, 'a>(
    statement: &'s Statement<'a>,
    split: &HashSet<String>,
) -> Option<&'s TSNamespaceDeclaration<'a>> {
    let namespace = declared_namespace(statement)?;
    (!namespace.declare && (holds_values(namespace) || split.contains(namespace.id.name.as_str())))
        .then_some(namespace)
}

/// The namespaces `statements` declare in several blocks, and those with such a
/// one inside.
fn split_namespaces(statements: &[Statement<'_>]) -> HashSet<String> {
    let mut seen = HashSet::new();
    let mut split = HashSet::new();
    let blocks = statements
        .iter()
        .filter_map(declared_namespace)
        .filter(|namespace| !namespace.declare);
    for namespace in blocks {
        let mut body = &namespace.body;
        while let TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) = body {
            body = &inner.body;
        }
        let splits_inside = matches!(
            body,
            TSNamespaceDeclarationBody::TSModuleBlock(block)
                if !split_namespaces(&block.body).is_empty()
        );
        let name = namespace.id.name.as_str();
        if !seen.insert(name) || splits_inside {
            split.insert(name.to_owned());
        }
    }
    split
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
    let (binding, Expression::Identifier(name)) = aliased_statement(statement)? else {
        return None;
    };
    Some((binding, name))
}

/// The `const alias = Name` or `const alias = NS.Name` a statement declares,
/// and nothing else: the binding and the expression it copies.
fn aliased_statement<'s, 'a>(
    statement: &'s Statement<'a>,
) -> Option<(&'s BindingIdentifier<'a>, &'s Expression<'a>)> {
    let variable = match statement {
        Statement::VariableDeclaration(variable) => variable,
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::VariableDeclaration(variable) => variable,
            _ => return None,
        },
        _ => return None,
    };
    let (binding, init) = aliased_init(variable)?;
    match init {
        Expression::Identifier(_) => Some((binding, init)),
        Expression::StaticMemberExpression(member)
            if !member.optional && matches!(member.object, Expression::Identifier(_)) =>
        {
            Some((binding, init))
        }
        _ => None,
    }
}

/// The `const alias = Name` `variable` declares, and nothing else: the binding
/// and the name it copies; see [`aliased_class_statement`].
pub(crate) fn aliased_name<'s, 'a>(
    variable: &'s VariableDeclaration<'a>,
) -> Option<(&'s BindingIdentifier<'a>, &'s IdentifierReference<'a>)> {
    let (binding, Expression::Identifier(name)) = aliased_init(variable)? else {
        return None;
    };
    Some((binding, name))
}

/// The single `const` declarator of `variable` with no type of its own, and
/// what it is initialized with.
fn aliased_init<'s, 'a>(
    variable: &'s VariableDeclaration<'a>,
) -> Option<(&'s BindingIdentifier<'a>, &'s Expression<'a>)> {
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
    Some((binding, declarator.init.as_ref()?.without_parentheses()))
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
    /// What each member path declares: a value, a type, or both.
    kinds: HashMap<String, SymbolFlags>,
    /// The members declared by `let` or `var`, by path: another value later.
    mutable: HashSet<String>,
    /// The `import alias = A.x` of a member in [`Self::mutable`], by symbol,
    /// with the member's path: JavaScript copies the member where the
    /// statement stands, so the alias is a binding of its own.
    copies: HashMap<SymbolId, String>,
    /// The `import alias = A.B` whose references name the target instead.
    import_aliases: HashSet<SymbolId>,
    /// The `import alias = A.B` of an imported `A`, by symbol, with `A.B`:
    /// their references are rewritten to that dotted name.
    imported_aliases: HashMap<SymbolId, String>,
    /// See [`split_namespaces`].
    split: HashSet<String>,
    /// The namespaces and aliases found.
    shapes: ModuleShapes,
}

impl Members<'_> {
    /// Collect what `body` declares; `outer` is the path of the namespace it is
    /// the body of, if any.
    fn collect(&mut self, body: &[Statement<'_>], outer: Option<&str>) {
        for statement in body {
            if let Statement::TSGlobalDeclaration(global) = statement {
                self.collect_globals(global);
            }
            let exported = matches!(statement, Statement::ExportDeclaration(_));
            if let Some(outer) = outer {
                self.refuse_this_function(statement, outer);
            }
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
            if let Some((_, binding, class)) = class {
                self.name_by_binding(binding, class, &qualified(outer, binding.name.as_str()));
            }
            let namespace = if outer.is_some() {
                declared_namespace(statement).filter(|namespace| !namespace.declare)
            } else {
                flattened_namespace(statement, &self.split)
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
            // In a namespace block too: the alias is the block's own name for
            // the import's member, not a member of the namespace.
            if let Some(import) = import
                && let Some(symbol) = import.id.symbol_id.get()
                && !exported
                && let TSModuleReference::QualifiedName(name) = &import.module_reference
                && let Some(left) = self.imported_path(&name.left)
            {
                let dotted = format!("{left}.{}", name.right.name);
                self.names.remove(&symbol);
                self.import_aliases.insert(symbol);
                self.imported_aliases.insert(symbol, dotted.clone());
                self.shapes.imported_aliases.push((import.span, dotted));
                continue;
            }
            if let Some(import) = import
                && let Some(symbol) = import.id.symbol_id.get()
                && let Some(target) = self.reference_path(&import.module_reference)
            {
                if self.mutable.contains(&target) {
                    self.copies.insert(symbol, target);
                    continue;
                }
                self.import_aliases.insert(symbol);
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

    /// Collect what `global` declares for the whole program.
    fn collect_globals(&mut self, global: &TSGlobalDeclaration<'_>) {
        let Some(scope) = global.scope_id.get() else {
            return;
        };
        for symbol in self.scoping.iter_bindings_in(scope) {
            let name = self.scoping.symbol_name(symbol).to_owned();
            let is_taken = self
                .scoping
                .iter_bindings_in(self.scoping.root_scope_id())
                .any(|own| self.scoping.symbol_name(own) == name);
            let declared = if is_taken {
                let path = qualified(Some("global"), &name);
                self.names.insert(symbol, path.clone());
                path
            } else {
                name.clone()
            };
            self.shapes.globals.insert(name, declared);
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
        if let Some((binding, class)) = aliased_statement(statement)
            && let (Some(alias), Some(class)) = (binding.symbol_id.get(), self.copied(class))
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
            if !path.contains('.') {
                self.rename_shadowing(
                    self.scoping.root_scope_id(),
                    path,
                    Some(symbol),
                    SymbolFlags::all(),
                );
            }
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
                self.shapes
                    .member_blocks
                    .entry(name.clone())
                    .or_insert(namespace.span.start);
                let flags = self.scoping.symbol_flags(member);
                *self
                    .kinds
                    .entry(name.clone())
                    .or_insert(SymbolFlags::empty()) |= flags;
                if flags.is_variable() && !flags.is_const_variable() {
                    self.mutable.insert(name.clone());
                }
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

    /// Refuse a function of the namespace `path` that declares `this`.
    ///
    /// A call through the namespace (`N.get()`) passes the namespace object as
    /// `this`, and the members of a namespace are declarations of the module
    /// here, with no such object to pass.
    fn refuse_this_function(&mut self, statement: &Statement<'_>, path: &str) {
        let function = match statement {
            Statement::FunctionDeclaration(function) => function,
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::FunctionDeclaration(function) => function,
                _ => return,
            },
            _ => return,
        };
        if let (Some(this), Some(id)) = (&function.this_param, &function.id) {
            self.shapes.refusals.push((
                this.span,
                format!(
                    "the function `{}` of namespace `{path}` declares `this`: a call through \
                     the namespace passes the namespace object as `this`, which is not \
                     lowered yet",
                    id.name
                ),
            ));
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
                // An alias of a member that changes is a member of its own.
                exports.push((
                    import.id.name.as_str(),
                    self.reference_path(&import.module_reference)
                        .filter(|target| !self.mutable.contains(target)),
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

    /// Name `class`, which has a name of its own, by the `binding` it initializes:
    /// `name`. JavaScript still calls it by its own.
    fn name_by_binding(&mut self, binding: &BindingIdentifier<'_>, class: &Class<'_>, name: &str) {
        let Some(inner) = class.id.as_ref().and_then(|id| id.symbol_id.get()) else {
            return;
        };
        self.shapes
            .js_names
            .insert(name.to_owned(), self.scoping.symbol_name(inner).to_owned());
        self.names.insert(inner, name.to_owned());
        if let Some(scope) = class.scope_id.get() {
            self.rename_shadowing(scope, name, binding.symbol_id.get(), SymbolFlags::all());
        }
    }

    /// `name`, numbered, as no binding of the module is called.
    fn fresh_name(&self, name: &str) -> String {
        let taken = |candidate: &str| {
            self.scoping
                .symbol_names()
                .any(|declared| declared == candidate)
                || self.names.values().any(|renamed| renamed == candidate)
        };
        let mut ordinal = 1_u32;
        loop {
            let candidate = format!("{name}_{ordinal}");
            if !taken(&candidate) {
                return candidate;
            }
            ordinal += 1;
        }
    }

    /// Give every binding declared in a scope nested in `scope` under the name
    /// `name` a name no binding of the module has. Code there reads `name` as
    /// a declaration of the module now (the class a class body reads by its
    /// binding's name, the members `name.x` of a namespace), which such a
    /// binding would capture.
    /// Only the bindings whose flags intersect `kinds` are renamed.
    fn rename_shadowing(
        &mut self,
        scope: ScopeId,
        name: &str,
        own: Option<SymbolId>,
        kinds: SymbolFlags,
    ) {
        let shadowing = self
            .scoping
            .symbol_ids()
            .filter(|symbol| Some(*symbol) != own && self.scoping.symbol_name(*symbol) == name)
            .filter(|symbol| self.scoping.symbol_flags(*symbol).intersects(kinds))
            // Renamed already, by what it is (a class expression's own name).
            .filter(|symbol| !self.names.contains_key(symbol))
            .filter(|symbol| {
                let declared = self.scoping.symbol_scope_id(*symbol);
                declared != scope && self.scoping.scope_is_descendant_of(declared, scope)
            })
            .collect::<Vec<_>>();
        for symbol in shadowing {
            let fresh = self.fresh_name(name);
            if self
                .scoping
                .symbol_flags(symbol)
                .intersects(SymbolFlags::Class | SymbolFlags::Function)
            {
                self.shapes.js_names.insert(fresh.clone(), name.to_owned());
            }
            self.names.insert(symbol, fresh);
        }
    }

    /// Whether the member `path` is something `reference` can name: a type in
    /// a type position, a value anywhere else. Types and values are two name
    /// spaces, and a namespace may declare a type named like an outer value.
    fn fits(&self, path: &str, reference: &IdentifierReference<'_>) -> bool {
        let Some(kind) = self.kinds.get(path) else {
            return true;
        };
        let in_type = reference
            .reference_id
            .get()
            .is_some_and(|id| self.scoping.get_reference(id).flags().is_type_only());
        if in_type {
            kind.intersects(SymbolFlags::Type | SymbolFlags::Namespace | SymbolFlags::Import)
        } else {
            kind.is_value()
        }
    }

    /// The declaration `copied` names: what a name resolves to, or the member
    /// `NS.Name` of a value namespace, whichever way it is spelled.
    fn copied(&self, copied: &Expression<'_>) -> Option<SymbolId> {
        match copied {
            Expression::Identifier(name) => self.symbol(name),
            Expression::StaticMemberExpression(member) => {
                let Expression::Identifier(object) = &member.object else {
                    return None;
                };
                let path = self
                    .shapes
                    .namespaces
                    .get(self.paths.get(&self.symbol(object)?)?)?
                    .members
                    .get(member.property.name.as_str())?;
                #[expect(
                    clippy::iter_over_hash_type,
                    reason = "one symbol is declared under a member's path"
                )]
                for (symbol, name) in &self.names {
                    if name == path {
                        return Some(*symbol);
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// The dotted name `name` spells, when it starts at an import of the
    /// module.
    fn imported_path(&self, name: &TSTypeName<'_>) -> Option<String> {
        match name {
            TSTypeName::IdentifierReference(root) => self
                .symbol(root)
                .filter(|symbol| {
                    self.scoping
                        .symbol_flags(*symbol)
                        .contains(SymbolFlags::Import)
                })
                .map(|_| root.name.to_string()),
            TSTypeName::QualifiedName(name) => Some(format!(
                "{}.{}",
                self.imported_path(&name.left)?,
                name.right.name
            )),
            TSTypeName::ThisExpression(_) => None,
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

/// Finds whether a class that initializes a binding has a name of its own.
#[derive(Default)]
struct OwnClassNames {
    /// Whether one was found.
    found: bool,
}

impl<'a> Visit<'a> for OwnClassNames {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        self.found |= bound_class(declarator).is_some_and(|(_, class)| class.id.is_some());
        walk::walk_variable_declarator(self, declarator);
    }
}

/// Finds the classes declared in function bodies and other blocks that
/// [`Members::name_by_binding`] names: the statements of the module are collected.
impl<'a> Visit<'a> for Members<'_> {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let Some((binding, class)) = bound_class(declarator)
            && let Some(symbol) = binding.symbol_id.get()
            && !self.classes.contains(&symbol)
            && !self.scoping.symbol_is_mutated(symbol)
            && class.id.is_some()
        {
            // Two functions can each have a `C`, and the class is known by its name.
            let name = self.names.get(&symbol).cloned().unwrap_or_else(|| {
                let source = binding.name.as_str();
                if self
                    .scoping
                    .symbol_names()
                    .filter(|name| *name == source)
                    .count()
                    > 1
                {
                    self.fresh_name(source)
                } else {
                    source.to_owned()
                }
            });
            self.name_by_binding(binding, class, &name);
            self.names.insert(symbol, name);
        }
        walk::walk_variable_declarator(self, declarator);
    }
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
                && self.members.fits(member, reference)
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
        if let Expression::Identifier(name) = expression
            && let Some(dotted) = self
                .members
                .symbol(name)
                .and_then(|symbol| self.members.imported_aliases.get(&symbol))
        {
            let span = name.span;
            let mut segments = dotted.split('.');
            let root = segments.next().unwrap_or_default();
            let mut chain = Expression::new_identifier(span, self.name(root), &self.builder);
            for segment in segments {
                let property = IdentifierName::new(span, self.name(segment), &self.builder);
                chain = Expression::new_static_member_expression(
                    span,
                    chain,
                    property,
                    false,
                    &self.builder,
                );
            }
            *expression = chain;
            return;
        }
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
        if let TSTypeName::IdentifierReference(alias) = name
            && let Some(dotted) = self
                .members
                .symbol(alias)
                .and_then(|symbol| self.members.imported_aliases.get(&symbol))
        {
            let span = alias.span;
            let mut segments = dotted.split('.');
            let root = segments.next().unwrap_or_default();
            let mut chain = TSTypeName::IdentifierReference(IdentifierReference::boxed(
                span,
                self.name(root),
                &self.builder,
            ));
            for segment in segments {
                let right = IdentifierName::new(span, self.name(segment), &self.builder);
                chain = TSTypeName::new_qualified_name(span, chain, right, &self.builder);
            }
            *name = chain;
            return;
        }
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
        if property.shorthand {
            property.shorthand = matches!(
                (&property.key, &property.value),
                (PropertyKey::StaticIdentifier(key), Expression::Identifier(value))
                    if key.name == value.name
            );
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
}

/// The bindings [`hoist`] rewrites or drops.
struct Bindings {
    /// See [`Members::classes`].
    classes: HashSet<SymbolId>,
    /// See [`Members::aliases`].
    aliases: HashSet<SymbolId>,
    /// See [`Members::copies`].
    copies: HashMap<SymbolId, String>,
    /// See [`Members::import_aliases`].
    import_aliases: HashSet<SymbolId>,
    /// See [`split_namespaces`].
    split: HashSet<String>,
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
        flattened_namespace(&statement, &bindings.split).is_some()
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
    if let Statement::TSGlobalDeclaration(global) = statement {
        for declared in global.unbox().body.body {
            into.extend(ambient_declaration(declared));
        }
        return;
    }
    let aliases_class = aliased_statement(&statement)
        .and_then(|(binding, _)| binding.symbol_id.get())
        .is_some_and(|symbol| bindings.aliases.contains(&symbol));
    if let Some(import) = import_equals(&statement)
        && let Some(target) = import
            .id
            .symbol_id
            .get()
            .and_then(|symbol| bindings.copies.get(&symbol))
    {
        into.push(copy_member(statement, target, allocator));
        return;
    }
    let aliases_import = import_equals(&statement)
        .and_then(|import| import.id.symbol_id.get())
        .is_some_and(|symbol| bindings.import_aliases.contains(&symbol));
    if aliases_import || aliases_class {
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

/// The declaration of `statement`, which stands in a `declare global` block:
/// what it declares exists elsewhere.
fn ambient_declaration(statement: Statement<'_>) -> Option<Statement<'_>> {
    let mut declaration = match statement {
        Statement::ExportDeclaration(export) => export.unbox().declaration,
        other => other.try_into().ok()?,
    };
    match &mut declaration {
        Declaration::VariableDeclaration(variable) => variable.declare = true,
        Declaration::FunctionDeclaration(function) => function.declare = true,
        Declaration::ClassDeclaration(class) => class.declare = true,
        Declaration::TSEnumDeclaration(declared) => declared.declare = true,
        Declaration::TSNamespaceDeclaration(namespace) => namespace.declare = true,
        _ => {}
    }
    Some(declaration.into())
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

/// The `import alias = Path` `statement` is, exported or not.
fn import_equals<'s, 'a>(
    statement: &'s Statement<'a>,
) -> Option<&'s TSImportEqualsDeclaration<'a>> {
    match statement {
        Statement::TSImportEqualsDeclaration(import) => Some(import),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::TSImportEqualsDeclaration(import) => Some(import),
            _ => None,
        },
        _ => None,
    }
}

/// `const alias = <target>` for the `import alias = A.x` `statement`,
/// exported as it is: the member's value where the statement stands, which no
/// code can assign (an import alias is read-only). JavaScript declares it a
/// `var`, which a read before the statement finds `undefined`; here such a
/// read throws, as for any `const`.
fn copy_member<'a>(
    statement: Statement<'a>,
    target: &str,
    allocator: &'a Allocator,
) -> Statement<'a> {
    let builder = AstBuilder::new(allocator);
    let (import, exported) = match statement {
        Statement::TSImportEqualsDeclaration(import) => (import, None),
        Statement::ExportDeclaration(export) => {
            let export = export.unbox();
            match export.declaration {
                Declaration::TSImportEqualsDeclaration(import) => (import, Some(export.span)),
                other => return Statement::from(other),
            }
        }
        other => return other,
    };
    let import = import.unbox();
    let span = import.span;
    let init = Expression::new_identifier(
        oxc::span::GetSpan::span(&import.module_reference),
        oxc::ast::ast::Str::from_str_in(target, &allocator),
        &builder,
    );
    let declarator = VariableDeclarator::new(
        span,
        BindingPattern::BindingIdentifier(ArenaBox::new_in(import.id, &allocator)),
        None,
        Some(init),
        false,
        &builder,
    );
    let mut declarators = ArenaVec::new_in(&allocator);
    declarators.push(declarator);
    let declaration = Declaration::VariableDeclaration(ArenaBox::new_in(
        VariableDeclaration::new(
            span,
            VariableDeclarationKind::Const,
            declarators,
            false,
            &builder,
        ),
        &allocator,
    ));
    match exported {
        Some(export_span) => export(declaration, export_span, allocator),
        None => Statement::from(declaration),
    }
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
pub(crate) fn inner_expression(expression: Expression<'_>) -> Expression<'_> {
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

/// Spell each `x["name"]` of `program` as `x.name` where `"name"` is a constant
/// string that is an identifier name and `x` has that member, and each
/// `{ ["name"]: local }` that destructures one as `{ name: local }`.
///
/// A string key reads, writes, calls and deletes the property `.name` does,
/// whatever the object. The dotted spelling is the one lowering resolves to the
/// member's own storage and type, on every path; a computed key is a lookup.
///
/// `x` has the member when
///
/// * `declared_key` names the one the checker resolved the access to
///   ([`smelt_ts_model::TsTypeFacts::declared_key`]). An index signature's keys
///   stay lookups;
/// * or `x` is a dotted name that `names_namespace` says names a namespace
///   object (`M["x"]` through `import * as M`, `A.B["w"]` of an imported
///   `namespace A.B`), and the key is a literal, a template without
///   substitutions, or a `const` bound to one (`A[key]`). It is the module's
///   binding, by symbol: a parameter, local, catch or loop binding spelled like
///   it is another object.
pub(crate) fn name_constant_keys<'a, 'k>(
    program: &mut Program<'a>,
    allocator: &'a Allocator,
    names_namespace: impl Fn(&str) -> bool,
    declared_key: impl Fn(oxc::span::Span) -> Option<&'k str>,
) {
    let mut candidates = ConstantKeyCandidates {
        names_namespace: &names_namespace,
        declared_key: &declared_key,
        found: false,
    };
    candidates.visit_program(program);
    if !candidates.found {
        return;
    }
    let scoping = SemanticBuilder::new()
        .build(program)
        .semantic
        .into_scoping();
    let mut constants = StringConstants(HashMap::new());
    constants.visit_program(program);
    let mut keys = ConstantKeys {
        builder: AstBuilder::new(allocator),
        names_namespace,
        declared_key,
        scoping: &scoping,
        constants: constants.0,
    };
    keys.visit_program(program);
}

/// The text of a key that is a constant string: a string literal, a template
/// without substitutions, or, through `constants`, a `const` bound to one.
fn constant_key(
    key: &Expression<'_>,
    scoping: Option<&Scoping>,
    constants: &HashMap<SymbolId, String>,
) -> Option<String> {
    match key.without_parentheses() {
        Expression::StringLiteral(literal) => Some(js_str_text(literal.value).to_string()),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => template
            .quasis
            .first()
            .and_then(|quasi| quasi.value.cooked)
            .map(|cooked| js_str_text(cooked).to_string()),
        Expression::Identifier(reference) => {
            let symbol = scoping?
                .get_reference(reference.reference_id.get()?)
                .symbol_id()?;
            constants.get(&symbol).cloned()
        }
        _ => None,
    }
}

/// The `const` bindings of a module initialized by a constant string, by
/// symbol.
struct StringConstants(HashMap<SymbolId, String>);

impl<'a> Visit<'a> for StringConstants {
    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind == VariableDeclarationKind::Const {
            for declarator in &declaration.declarations {
                if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                    && let Some(symbol) = binding.symbol_id.get()
                    && let Some(text) = declarator
                        .init
                        .as_ref()
                        .and_then(|init| constant_key(init, None, &HashMap::new()))
                {
                    self.0.insert(symbol, text);
                }
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }
}

/// Whether a module has a constant key that may name a member, before [`name_constant_keys`] resolves the names it found.
struct ConstantKeyCandidates<'f, F, K> {
    /// Whether a dotted name names a namespace object.
    names_namespace: &'f F,
    /// The declared member an access names, by its span.
    declared_key: &'f K,
    /// Whether one was found.
    found: bool,
}

impl<'a, 'k, F: Fn(&str) -> bool, K: Fn(oxc::span::Span) -> Option<&'k str>> Visit<'a>
    for ConstantKeyCandidates<'_, F, K>
{
    fn visit_computed_member_expression(
        &mut self,
        member: &oxc::ast::ast::ComputedMemberExpression<'a>,
    ) {
        self.found |= (self.declared_key)(member.span).is_some();
        self.found |= matches!(
            member.expression.without_parentheses(),
            Expression::StringLiteral(_)
                | Expression::TemplateLiteral(_)
                | Expression::Identifier(_)
        ) && dotted(&member.object).is_some_and(|path| (self.names_namespace)(&path));
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_binding_property(&mut self, property: &BindingProperty<'a>) {
        self.found |= property.computed
            && (self.declared_key)(oxc::span::GetSpan::span(&property.key)).is_some();
        walk::walk_binding_property(self, property);
    }
}

/// What [`name_constant_keys`] rewrites with.
struct ConstantKeys<'a, 's, F, K> {
    /// Builds the new nodes.
    builder: AstBuilder<'a>,
    /// Whether a dotted name names a namespace object.
    names_namespace: F,
    /// The declared member an access names, by its span.
    declared_key: K,
    /// The module's bindings, which decide what the root of a dotted name is.
    scoping: &'s Scoping,
    /// The `const` bindings holding a constant string, by symbol.
    constants: HashMap<SymbolId, String>,
}

impl<'a, 'k, F: Fn(&str) -> bool, K: Fn(oxc::span::Span) -> Option<&'k str>>
    ConstantKeys<'a, '_, F, K>
{
    /// The property `member` accesses as a static member, when its key is a
    /// constant that names one.
    fn property(
        &self,
        member: &oxc::ast::ast::ComputedMemberExpression<'a>,
    ) -> Option<IdentifierName<'a>> {
        let text = match (self.declared_key)(member.span) {
            Some(declared) => declared.to_owned(),
            None => self.namespace_member(member)?,
        };
        self.name(&text, oxc::span::GetSpan::span(&member.expression))
    }

    /// `text` as the name of a member at `span`, when it can be spelled as one.
    fn name(&self, text: &str, span: oxc::span::Span) -> Option<IdentifierName<'a>> {
        oxc::syntax::identifier::is_identifier_name(text).then(|| {
            IdentifierName::new(
                span,
                oxc::ast::ast::Str::from_str_in(text, &self.builder.allocator()),
                &self.builder,
            )
        })
    }

    /// The constant key of `member`, when its object is a namespace.
    fn namespace_member(
        &self,
        member: &oxc::ast::ast::ComputedMemberExpression<'a>,
    ) -> Option<String> {
        let text = constant_key(&member.expression, Some(self.scoping), &self.constants)?;
        (!member.optional
            && self.module_root(&member.object)
            && dotted(&member.object).is_some_and(|path| (self.names_namespace)(&path)))
        .then_some(text)
    }

    /// Whether the identifier a dotted name starts at is no binding nested in
    /// the module: one of the module's own or none at all (what a namespace
    /// block left after [`normalize`]).
    fn module_root(&self, object: &Expression<'_>) -> bool {
        match object {
            Expression::Identifier(reference) => reference
                .reference_id
                .get()
                .and_then(|id| self.scoping.get_reference(id).symbol_id())
                .is_none_or(|symbol| {
                    self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id()
                }),
            Expression::StaticMemberExpression(member) => self.module_root(&member.object),
            _ => false,
        }
    }

    /// Take the object out of `member`, leaving a placeholder.
    fn object(&self, member: &mut oxc::ast::ast::ComputedMemberExpression<'a>) -> Expression<'a> {
        std::mem::replace(
            &mut member.object,
            Expression::new_null_literal(member.span, &self.builder),
        )
    }
}

impl<'a, 'k, F: Fn(&str) -> bool, K: Fn(oxc::span::Span) -> Option<&'k str>> VisitMut<'a>
    for ConstantKeys<'a, '_, F, K>
{
    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        walk_mut::walk_expression(self, expression);
        if let Expression::ComputedMemberExpression(member) = expression
            && let Some(property) = self.property(member)
        {
            let (span, optional, object) = (member.span, member.optional, self.object(member));
            *expression = Expression::new_static_member_expression(
                span,
                object,
                property,
                optional,
                &self.builder,
            );
        }
    }

    fn visit_binding_property(&mut self, property: &mut BindingProperty<'a>) {
        walk_mut::walk_binding_property(self, property);
        let span = oxc::span::GetSpan::span(&property.key);
        if property.computed
            && let Some(name) = (self.declared_key)(span).and_then(|text| self.name(text, span))
        {
            property.key =
                PropertyKey::StaticIdentifier(ArenaBox::new_in(name, &self.builder.allocator()));
            property.computed = false;
        }
    }

    fn visit_chain_element(&mut self, element: &mut ChainElement<'a>) {
        walk_mut::walk_chain_element(self, element);
        if let ChainElement::ComputedMemberExpression(member) = element
            && let Some(property) = self.property(member)
        {
            let (span, optional, object) = (member.span, member.optional, self.object(member));
            *element = ChainElement::new_static_member_expression(
                span,
                object,
                property,
                optional,
                &self.builder,
            );
        }
    }

    fn visit_simple_assignment_target(&mut self, target: &mut SimpleAssignmentTarget<'a>) {
        walk_mut::walk_simple_assignment_target(self, target);
        if let SimpleAssignmentTarget::ComputedMemberExpression(member) = target
            && let Some(property) = self.property(member)
        {
            let (span, optional, object) = (member.span, member.optional, self.object(member));
            *target = SimpleAssignmentTarget::new_static_member_expression(
                span,
                object,
                property,
                optional,
                &self.builder,
            );
        }
    }

    fn visit_assignment_target(&mut self, target: &mut AssignmentTarget<'a>) {
        walk_mut::walk_assignment_target(self, target);
        if let AssignmentTarget::ComputedMemberExpression(member) = target
            && let Some(property) = self.property(member)
        {
            let (span, optional, object) = (member.span, member.optional, self.object(member));
            *target = AssignmentTarget::new_static_member_expression(
                span,
                object,
                property,
                optional,
                &self.builder,
            );
        }
    }
}

/// Gives every assignment target its plain spelling: without the types it is
/// asserted to, and without object pattern shorthand.
struct PlainTargets<'a> {
    /// Builds the new nodes.
    builder: AstBuilder<'a>,
}

impl<'a> PlainTargets<'a> {
    /// The place a target asserted to a type writes, or `None` for a target
    /// that asserts nothing.
    fn asserted_place(
        &self,
        target: &mut SimpleAssignmentTarget<'a>,
    ) -> Option<SimpleAssignmentTarget<'a>> {
        let allocator = self.builder.allocator();
        let mut place = match target {
            SimpleAssignmentTarget::TSNonNullExpression(asserted) => {
                asserted.expression.take_in(&allocator)
            }
            SimpleAssignmentTarget::TSAsExpression(asserted) => {
                asserted.expression.take_in(&allocator)
            }
            SimpleAssignmentTarget::TSSatisfiesExpression(asserted) => {
                asserted.expression.take_in(&allocator)
            }
            SimpleAssignmentTarget::TSTypeAssertion(asserted) => {
                asserted.expression.take_in(&allocator)
            }
            SimpleAssignmentTarget::AssignmentTargetIdentifier(_)
            | SimpleAssignmentTarget::ComputedMemberExpression(_)
            | SimpleAssignmentTarget::StaticMemberExpression(_)
            | SimpleAssignmentTarget::PrivateFieldExpression(_) => return None,
        };
        loop {
            place = match place {
                Expression::ParenthesizedExpression(mut inner) => {
                    inner.expression.take_in(&allocator)
                }
                Expression::TSNonNullExpression(mut inner) => inner.expression.take_in(&allocator),
                Expression::TSAsExpression(mut inner) => inner.expression.take_in(&allocator),
                Expression::TSSatisfiesExpression(mut inner) => {
                    inner.expression.take_in(&allocator)
                }
                Expression::TSTypeAssertion(mut inner) => inner.expression.take_in(&allocator),
                Expression::Identifier(name) => {
                    return Some(SimpleAssignmentTarget::AssignmentTargetIdentifier(name));
                }
                other => {
                    // The parser accepts nothing else as an assignment target.
                    return MemberExpression::try_from(other)
                        .ok()
                        .map(SimpleAssignmentTarget::from);
                }
            };
        }
    }
}

impl<'a> VisitMut<'a> for PlainTargets<'a> {
    fn visit_simple_assignment_target(&mut self, target: &mut SimpleAssignmentTarget<'a>) {
        if let Some(place) = self.asserted_place(target) {
            *target = place;
        }
        walk_mut::walk_simple_assignment_target(self, target);
    }

    fn visit_assignment_target(&mut self, target: &mut AssignmentTarget<'a>) {
        if let Some(simple) = target.as_simple_assignment_target_mut()
            && let Some(place) = self.asserted_place(simple)
        {
            *target = AssignmentTarget::from(place);
        }
        walk_mut::walk_assignment_target(self, target);
    }

    fn visit_assignment_target_property(&mut self, property: &mut AssignmentTargetProperty<'a>) {
        if let AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(shorthand) = property {
            let name = shorthand.binding.name;
            let target = AssignmentTarget::AssignmentTargetIdentifier(ArenaBox::new_in(
                shorthand.binding.take_in(&self.builder.allocator()),
                &self.builder.allocator(),
            ));
            *property = written_property(shorthand, name, target, &self.builder);
        }
        walk_mut::walk_assignment_target_property(self, property);
    }
}

/// `{ name = init }` in an assignment target, as `{ name: target = init }`.
fn written_property<'a>(
    shorthand: &mut AssignmentTargetPropertyIdentifier<'a>,
    name: oxc::ast::ast::Ident<'a>,
    target: AssignmentTarget<'a>,
    builder: &AstBuilder<'a>,
) -> AssignmentTargetProperty<'a> {
    let allocator = builder.allocator();
    let key = PropertyKey::new_static_identifier(oxc::span::GetSpan::span(&target), name, builder);
    let binding = match shorthand.init.take() {
        Some(init) => AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(ArenaBox::new_in(
            AssignmentTargetWithDefault::new(shorthand.span, target, init, builder),
            &allocator,
        )),
        None => AssignmentTargetMaybeDefault::from(target),
    };
    AssignmentTargetProperty::AssignmentTargetPropertyProperty(ArenaBox::new_in(
        AssignmentTargetPropertyProperty::new(shorthand.span, key, binding, false, builder),
        &allocator,
    ))
}

/// The name a chain of static reads off an identifier spells (`a.b.c`).
fn dotted(expression: &Expression<'_>) -> Option<String> {
    match expression {
        Expression::Identifier(name) => Some(name.name.to_string()),
        Expression::StaticMemberExpression(member) if !member.optional => Some(format!(
            "{}.{}",
            dotted(&member.object)?,
            member.property.name
        )),
        _ => None,
    }
}
