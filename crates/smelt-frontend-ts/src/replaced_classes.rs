//! Class decorators that say what stands in the place of their class.
//!
//! A decorator of a class gets the class, and what it returns is what the name of
//! the class means from there on. So the class
//!
//! ```ts
//! @counted export class Shape { static made = start(this); area() { return 1; } }
//! ```
//!
//! is written, before it is lowered, as the class and what is made of it:
//!
//! ```ts
//! let Shape#begin: () => void;
//! class Shape#own {
//!   static made;
//!   area() { return 1; }
//!   static { Shape#begin = () => { Shape#own.made = start(Shape); }; }
//! }
//! export const Shape = counted(Shape#own, { kind: "class", name: "Shape", .. }) ?? Shape#own;
//! export type Shape = Shape#own;
//! Shape#begin();
//! ```
//!
//! That is the order ECMA-262 gives (`ClassDefinitionEvaluation`): the decorator
//! expressions, the class with its members decorated, the calls of the decorators
//! from the last to the first, then the static fields and blocks, in which `this`
//! and the name are what the decorators made while the fields are those of the class
//! itself, and last what the decorators added. The name of the class is a `const`
//! that holds the answer of a call, so the class the decorator makes is written for
//! this one ([`crate::class_copies`]) and typed.
//!
//! A decorator that returns nothing, or the class it got, leaves the class what it is
//! (`lowering::decorators`): where every decorator of a class does, it stays as it is
//! written. One whose function the names do not say is left to the build.

#![expect(
    clippy::redundant_pub_crate,
    reason = "parsing and lowering a module read it; `pub` here would be an unreachable_pub"
)]

use oxc::allocator::{Allocator, Box as ArenaBox, CloneIn as _, TakeIn as _, Vec as ArenaVec};
use oxc::ast::ast::{
    ArrowFunctionExpression, BindingIdentifier, Class, ClassElement, Declaration, ExportSpecifier,
    Expression, FormalParameters, Function, IdentifierReference, ImportNamespaceSpecifier,
    ImportSpecifier, ObjectProperty, Program, PropertyDefinition, PropertyKey, ReturnStatement,
    SimpleAssignmentTarget, Statement, StaticBlock, StaticMemberExpression, VariableDeclaration,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc::span::{GetSpan as _, Span};
use oxc::syntax::scope::ScopeFlags;
use smelt_ts_model::{TsType, TsTypeFacts, TsTypeKind};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use crate::context::{AddInitializer, ModuleKey};
use crate::lowering::static_name_text;
use crate::prototype_members::parse;

/// The class decorators of a program whose answer is known.
#[derive(Debug, Default)]
pub struct ReplacedClasses {
    /// Those of each module that has one, by its path.
    modules: HashMap<String, KnownAnswers>,
}

/// The class decorators of a module whose answer is known, by where each starts.
#[derive(Debug, Clone, Default)]
pub(crate) struct KnownAnswers {
    /// Those whose answer takes the place of the class, and whether each can answer
    /// nothing, which leaves the class.
    pub(crate) other: HashMap<u32, bool>,
    /// Those that answer the class they got, if anything.
    pub(crate) same: HashSet<u32>,
}

impl ReplacedClasses {
    /// Finds them in `sources` (path and source); `facts` is what the checker says of
    /// the program.
    #[must_use]
    pub fn find(sources: &[(&str, &str)], facts: Option<&TsTypeFacts>) -> Self {
        let Some(facts) = facts.filter(|_| sources.iter().any(|(_, source)| source.contains('@')))
        else {
            return Self::default();
        };
        let allocator = Allocator::default();
        let programs: Vec<_> = sources
            .iter()
            .map(|(path, source)| {
                let parsed = crate::lowering::parse_as_written(&allocator, source, path);
                (*path, parsed.program)
            })
            .collect();
        if !programs.iter().any(|(_, program)| {
            (program.body.iter().filter_map(declared_class))
                .any(|class| !class.decorators.is_empty())
        }) {
            return Self::default();
        }
        let functions = Functions::of(&programs, facts);
        let mut modules: HashMap<String, KnownAnswers> = HashMap::new();
        for (path, program) in &programs {
            for class in program.body.iter().filter_map(declared_class) {
                let mut known = KnownAnswers::default();
                let is_known = class.decorators.iter().all(|decorator| {
                    let (start, end) = (decorator.span.start, decorator.span.end);
                    let answer = facts.type_at(path, start, end);
                    if answer.is_some_and(TsType::is_nothing) {
                        return true;
                    }
                    let is_class = answer.is_some_and(|answer| {
                        matches!(
                            answer.kind,
                            TsTypeKind::Object(_) | TsTypeKind::Intersection { .. }
                        )
                    });
                    let Some(function) = functions.called(path, &decorator.expression) else {
                        return false;
                    };
                    if function.is_the_first {
                        known.same.insert(start);
                    } else {
                        known.other.insert(start, !is_class);
                    }
                    true
                });
                if is_known
                    && smelt_specialize::calls_decorators_in_place(class, &|_| true)
                    && (known.other.is_empty() || class.body.body.iter().all(can_begin_later))
                {
                    let answers = modules.entry((*path).to_owned()).or_default();
                    answers.other.extend(known.other);
                    answers.same.extend(known.same);
                }
            }
        }
        Self { modules }
    }

    /// Whether the decorator at `start` of the module at `path` is one.
    #[must_use]
    pub fn has(&self, path: &str, start: u32) -> bool {
        (self.modules.get(path))
            .is_some_and(|known| known.other.contains_key(&start) || known.same.contains(&start))
    }

    /// Those of the module at `path`.
    pub(crate) fn of(&self, path: &str) -> Option<&KnownAnswers> {
        self.modules.get(path)
    }
}

/// The functions of a program, and the names that always mean one.
struct Functions<'f> {
    /// What the checker says.
    facts: &'f TsTypeFacts,
    /// Each, by its module and where it starts.
    all: Vec<(ModuleKey, u32, Answers)>,
    /// The names that can mean another one than the checker shows, which has the same
    /// type.
    unsteady: Unsteady,
    /// The names of module namespaces, each with its module.
    namespaces: HashSet<(ModuleKey, String)>,
}

/// Names, in any module, of what can be another function than the checker shows.
#[derive(Debug, Default)]
struct Unsteady {
    /// Of variables.
    variables: HashSet<String>,
    /// Of members, whatever object they are of.
    members: HashSet<String>,
    /// Of objects whose members can: one read as more than the object of
    /// `name.member`, as what gets it can change it, and one not written where it is
    /// named.
    objects: HashSet<String>,
}

impl Unsteady {
    /// How many there are.
    fn count(&self) -> usize {
        [&self.variables, &self.members, &self.objects]
            .map(HashSet::len)
            .iter()
            .sum()
    }
}

impl<'f> Functions<'f> {
    /// Those of `programs`.
    fn of(programs: &[(&str, Program<'_>)], facts: &'f TsTypeFacts) -> Self {
        let mut all = Vec::new();
        let mut found = FoundFunctions::default();
        let mut namespaces = HashSet::new();
        for (path, program) in programs {
            found.visit_program(program);
            let key = ModuleKey::of_path(path);
            namespaces.extend(found.namespaces.drain(..).map(|name| (key.clone(), name)));
            all.extend((found.done.drain(..)).map(|(start, one)| (key.clone(), start, one)));
        }
        let mut unsteady = found.unsteady;
        // A module that hands such a name on can give it another.
        loop {
            let before = unsteady.count();
            for (_, program) in programs {
                RenamedNames(&mut unsteady).visit_program(program);
            }
            if unsteady.count() == before {
                break;
            }
        }
        Self {
            facts,
            all,
            unsteady,
            namespaces,
        }
    }

    /// The function `callee` of the module at `path` is: a name says it, or the call of
    /// one that answers the one function it writes (`tag("t")`).
    fn called(&self, path: &str, callee: &Expression<'_>) -> Option<&Answers> {
        let declared = |of: &Expression<'_>| {
            let span = of.span();
            let ty = self.facts.type_at(path, span.start, span.end)?;
            let TsTypeKind::Object(object) = &ty.kind else {
                return None;
            };
            let place = object.symbol.as_ref()?.declaration.as_ref()?;
            // The place of an exported function starts at `export`.
            let (_, start, found) = (self.all.iter())
                .filter(|(module, start, found)| {
                    place.start <= *start
                        && found.end == place.end
                        && crate::declared_types::same_file(&place.file, module)
                })
                .min_by_key(|(_, start, _)| *start)?;
            Some((*start, found))
        };
        let is_steady = |name: &str| !self.unsteady.variables.contains(name);
        // Nothing writes to a namespace: its members are the variables of its module.
        let keeps = |object: &str, member: &str| {
            (self.namespaces).contains(&(ModuleKey::of_path(path), object.to_owned()))
                || !(self.unsteady.members.contains(member)
                    || self.unsteady.objects.contains(object))
        };
        match callee.get_inner_expression() {
            Expression::Identifier(name) if is_steady(&name.name) => Some(declared(callee)?.1),
            Expression::StaticMemberExpression(member)
                if is_steady(&member.property.name)
                    && matches!(&member.object, Expression::Identifier(object)
                        if keeps(&object.name, &member.property.name)) =>
            {
                Some(declared(callee)?.1)
            }
            Expression::CallExpression(call) => {
                let maker = self.called(path, &call.callee)?;
                let (start, made) = declared(callee)?;
                (maker.only_function == Some(start)).then_some(made)
            }
            _ => None,
        }
    }
}

/// What a function answers.
#[derive(Debug, Default)]
struct Answers {
    /// Where it ends.
    end: u32,
    /// Its first parameter.
    first: Option<String>,
    /// Whether it answers nothing but that, or nothing at all.
    is_the_first: bool,
    /// How many times it answers.
    count: usize,
    /// The function it writes as its one answer.
    only_function: Option<u32>,
}

impl Answers {
    /// What a function with `parameters` answers before anything of it is read.
    fn of(end: u32, parameters: &FormalParameters<'_>, is_plain: bool) -> Self {
        let first = (parameters.items.first())
            .filter(|first| first.initializer.is_none())
            .and_then(|first| first.pattern.get_identifier_name());
        Self {
            end,
            is_the_first: is_plain && first.is_some(),
            first: first.map(|name| name.to_string()),
            count: 0,
            only_function: None,
        }
    }

    /// Adds an answer.
    fn add(&mut self, answer: &Expression<'_>) {
        self.count = self.count.saturating_add(1);
        let answer = answer.get_inner_expression();
        self.is_the_first &= matches!(answer, Expression::Identifier(name)
            if self.first.as_deref() == Some(name.name.as_str()));
        self.only_function = (self.count == 1 && answer.is_function()).then(|| answer.span().start);
    }
}

/// The visitor behind [`Functions::of`].
#[derive(Default)]
struct FoundFunctions {
    /// Those around what is visited.
    around: Vec<Answers>,
    /// Those visited, by where each starts.
    done: Vec<(u32, Answers)>,
    /// See [`Functions::unsteady`].
    unsteady: Unsteady,
    /// The module namespaces of the module that is visited.
    namespaces: Vec<String>,
}

impl FoundFunctions {
    /// Marks the parameter `name` as one that can hold something else.
    fn changed(&mut self, name: &str) {
        for function in &mut self.around {
            function.is_the_first &= function.first.as_deref() != Some(name);
        }
        self.unsteady.variables.insert(name.to_owned());
    }

    /// Marks the member `key` as one that can hold something else, unless `value` is a
    /// function or the name of one ([`RenamedNames`] follows that).
    fn member(&mut self, key: &PropertyKey<'_>, value: &Expression<'_>) {
        let value = value.get_inner_expression();
        if !value.is_function() && !matches!(value, Expression::Identifier(_)) {
            let name = key.static_name().map(static_name_text);
            self.unsteady.members.extend(name.map(Cow::into_owned));
        }
    }
}

impl<'a> Visit<'a> for FoundFunctions {
    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let is_plain = !function.r#async && !function.generator;
        self.around
            .push(Answers::of(function.span.end, &function.params, is_plain));
        walk::walk_function(self, function, flags);
        let done = self.around.pop();
        self.done
            .extend(done.map(|done| (function.span.start, done)));
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let mut answers = Answers::of(arrow.span.end, &arrow.params, !arrow.r#async);
        if let Some(value) = arrow.body.as_expression() {
            answers.add(value);
        }
        self.around.push(answers);
        walk::walk_arrow_function_expression(self, arrow);
        let done = self.around.pop();
        self.done.extend(done.map(|done| (arrow.span.start, done)));
    }

    fn visit_return_statement(&mut self, returned: &ReturnStatement<'a>) {
        if let (Some(function), Some(answer)) = (self.around.last_mut(), &returned.argument) {
            function.add(answer);
        }
        walk::walk_return_statement(self, returned);
    }

    fn visit_variable_declaration(&mut self, variable: &VariableDeclaration<'a>) {
        for declarator in &variable.declarations {
            let is_function = variable.kind.is_const()
                && (declarator.init.as_ref()).is_some_and(Expression::is_function);
            let is_object = (declarator.init.as_ref()).is_some_and(|value| {
                matches!(
                    value.get_inner_expression(),
                    Expression::ObjectExpression(_)
                )
            });
            for name in declarator.id.get_binding_identifiers() {
                if !is_object {
                    self.unsteady.objects.insert(name.name.to_string());
                }
                if !is_function {
                    self.changed(&name.name);
                } else if let Some(function) = self.around.last_mut() {
                    // It hides a parameter of that name.
                    function.is_the_first &= function.first.as_deref() != Some(name.name.as_str());
                }
            }
        }
        walk::walk_variable_declaration(self, variable);
    }

    fn visit_import_namespace_specifier(&mut self, namespace: &ImportNamespaceSpecifier<'a>) {
        self.namespaces.push(namespace.local.name.to_string());
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        self.member(&property.key, &property.value);
        walk::walk_object_property(self, property);
    }

    fn visit_property_definition(&mut self, field: &PropertyDefinition<'a>) {
        if let Some(value) = &field.value {
            self.member(&field.key, value);
        }
        walk::walk_property_definition(self, field);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if !matches!(member.object, Expression::Identifier(_)) {
            walk::walk_static_member_expression(self, member);
        }
    }

    fn visit_identifier_reference(&mut self, name: &IdentifierReference<'a>) {
        self.unsteady.objects.insert(name.name.to_string());
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(name) = target {
            self.changed(&name.name);
        } else if let Some(member) = target.get_identifier_name() {
            self.unsteady.members.insert(member.to_owned());
        }
        walk::walk_simple_assignment_target(self, target);
    }
}

/// The visitor that finds the names by which modules import and export the unsteady
/// ones, and by which objects hold them.
struct RenamedNames<'n>(&'n mut Unsteady);

impl RenamedNames<'_> {
    /// `from` is `to` on the other side.
    fn renamed(&mut self, from: &str, to: &str) {
        for names in [&mut self.0.variables, &mut self.0.objects] {
            if names.contains(from) {
                names.insert(to.to_owned());
            }
        }
    }
}

impl<'a> Visit<'a> for RenamedNames<'_> {
    fn visit_import_specifier(&mut self, specifier: &ImportSpecifier<'a>) {
        self.renamed(&specifier.imported.name(), &specifier.local.name);
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if let (Some(key), Expression::Identifier(name)) = (
            property.key.static_name(),
            property.value.get_inner_expression(),
        ) {
            if self.0.variables.contains(name.name.as_str()) {
                self.0.members.insert(static_name_text(key).into_owned());
            }
        }
        walk::walk_object_property(self, property);
    }

    fn visit_export_specifier(&mut self, specifier: &ExportSpecifier<'a>) {
        self.renamed(&specifier.local.name(), &specifier.exported.name());
    }
}

/// The class that `statement` declares.
fn declared_class<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s Class<'a>> {
    match statement {
        Statement::ClassDeclaration(class) => Some(class),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::ClassDeclaration(class) => Some(class),
            _ => None,
        },
        _ => None,
    }
}

/// Whether the static part of `element` can run after the class is evaluated.
fn can_begin_later(element: &ClassElement<'_>) -> bool {
    match element {
        ClassElement::PropertyDefinition(field) if field.r#static => {
            field.decorators.is_empty() && !(field.computed && field.key.static_name().is_none())
        }
        ClassElement::AccessorProperty(field) if field.r#static => {
            field.decorators.is_empty() && !(field.computed && field.key.static_name().is_none())
        }
        _ => true,
    }
}

/// Writes the classes of `program` that one of the decorators `replaced` takes the
/// place of; see the module docs. `initializers` says whether a decorator can add one.
pub(crate) fn rewrite<'a>(
    program: &mut Program<'a>,
    replaced: &HashMap<u32, bool>,
    initializers: AddInitializer,
    allocator: &'a Allocator,
) {
    let own = program.body.take_in(&allocator);
    let mut free = program.span.end;
    for mut statement in own {
        let is_replaced = declared_class(&statement).is_some_and(|class| {
            (class.decorators.iter()).any(|one| replaced.contains_key(&one.span.start))
        });
        if !is_replaced {
            program.body.push(statement);
            continue;
        }
        let exported = matches!(statement, Statement::ExportDeclaration(_));
        let class = match &mut statement {
            Statement::ClassDeclaration(class) => class.take_in(&allocator),
            Statement::ExportDeclaration(export) => match &mut export.declaration {
                Declaration::ClassDeclaration(class) => class.take_in(&allocator),
                _ => continue,
            },
            _ => continue,
        };
        let writer = Writer {
            allocator,
            builder: AstBuilder::new(allocator),
            initializers,
            replaced,
        };
        writer.write((class, exported), &mut free, &mut program.body);
    }
}

/// Writes one class.
struct Writer<'r, 'a> {
    /// Holds what is written.
    allocator: &'a Allocator,
    /// Builds it.
    builder: AstBuilder<'a>,
    /// Whether a decorator can add an initializer.
    initializers: AddInitializer,
    /// See [`KnownAnswers::other`].
    replaced: &'r HashMap<u32, bool>,
}

impl<'a> Writer<'_, 'a> {
    /// Adds what `class`, `exported` or not, is written as to `body`. `free` is the
    /// first place after the file where nothing stands.
    fn write(
        &self,
        (mut class, exported): (Class<'a>, bool),
        free: &mut u32,
        body: &mut ArenaVec<'a, Statement<'a>>,
    ) {
        let Some(id) = &class.id else {
            return;
        };
        let (name, at) = (id.name.to_string(), id.span);
        let decorators = class.decorators.take_in(&self.allocator);
        let statics = self.take_statics(&mut class, &name);
        let mut before = String::new();
        let mut after = String::new();
        let mut filling = Filling {
            allocator: self.allocator,
            name: name.clone(),
            at,
            expressions: HashMap::new(),
            calls: HashMap::new(),
            block: Some(statics),
            free: *free,
        };
        let begins = filling
            .block
            .as_ref()
            .is_some_and(|block| !block.is_empty());
        let adds = self.initializers == AddInitializer::Named;
        for (index, decorator) in decorators.iter().enumerate() {
            let value = decorator.expression.clone_in(self.allocator);
            filling.expressions.insert(format!("$e{index}"), value);
            if !is_a_name(&decorator.expression) {
                let _ = write!(before, "const $d{index} = $e{index};");
            }
        }
        if begins {
            before.push_str("let $begin: () => void = () => {};");
        }
        if adds {
            after.push_str("const $added: ((this: any) => void)[] = [];");
        }
        let added = if adds { "$added.push(added);" } else { "" };
        let context = format!(
            "{{ kind: \"class\", name: {name:?}, metadata: undefined as any, \
             addInitializer(added: (this: any) => void) {{ {added} }} }}"
        );
        let export = if exported { "export " } else { "" };
        // Every decorator that takes the place of the class gives the next one its
        // answer; the first of the source is the last.
        let mut given = "$own".to_owned();
        let last = (decorators.iter()).position(|one| self.replaced.contains_key(&one.span.start));
        for (index, decorator) in decorators.iter().enumerate().rev() {
            let callee = if is_a_name(&decorator.expression) {
                "$e"
            } else {
                "$d"
            };
            let callee = format!("{callee}{index}");
            filling.calls.insert(callee.clone(), decorator.span);
            let Some(may_be_silent) = self.replaced.get(&decorator.span.start) else {
                let _ = write!(after, "{callee}({given}, {context});");
                continue;
            };
            let other = if *may_be_silent {
                format!(" ?? {given}")
            } else {
                String::new()
            };
            let (export, made) = if Some(index) == last {
                (export, "$class".to_owned())
            } else {
                ("", format!("$m{index}"))
            };
            let _ = write!(
                after,
                "{export}const {made} = {callee}({given}, {context}){other};"
            );
            given = made;
        }
        let parameters = class.type_parameters.as_ref().map(|declared| {
            let names: Vec<_> = declared
                .params
                .iter()
                .map(|one| one.name.name.as_str())
                .collect();
            format!("<{}>", names.join(", "))
        });
        let arguments = parameters.unwrap_or_default();
        let _ = write!(after, "{export}type $class{arguments} = $own{arguments};");
        if begins {
            after.push_str("$begin();");
        }
        if adds {
            after.push_str("for (const run of $added) run.call($class);");
        }
        let declared = class.type_parameters.clone_in(self.allocator);
        class.id = Some(BindingIdentifier::new(
            at,
            self.allocator.alloc_str(&own(&name)),
            &self.builder,
        ));
        let mut written = parse(&before, self.allocator);
        filling.visit_program(&mut written);
        body.extend(written.body);
        if begins {
            let mut parsed = parse(
                "class C { static { $begin = () => { $block; }; } }",
                self.allocator,
            );
            filling.visit_program(&mut parsed);
            if let Some(Statement::ClassDeclaration(mut parsed)) = parsed.body.pop() {
                class
                    .body
                    .body
                    .extend(parsed.body.body.take_in(&self.allocator));
            }
        }
        body.push(Statement::ClassDeclaration(ArenaBox::new_in(
            class,
            &self.allocator,
        )));
        let mut following = parse(&after, self.allocator);
        filling.visit_program(&mut following);
        for statement in &mut following.body {
            let alias = match statement {
                Statement::TSTypeAliasDeclaration(alias) => alias,
                Statement::ExportDeclaration(shared) => match &mut shared.declaration {
                    Declaration::TSTypeAliasDeclaration(alias) => alias,
                    _ => continue,
                },
                _ => continue,
            };
            alias.type_parameters = declared.clone_in(self.allocator);
        }
        body.extend(following.body);
        *free = filling.free;
    }

    /// Takes the values of the static fields of `class`, named `name`, and its static
    /// blocks, as statements that run after it.
    fn take_statics(&self, class: &mut Class<'a>, name: &str) -> ArenaVec<'a, Statement<'a>> {
        let mut statements = ArenaVec::new_in(&self.allocator);
        let elements = class.body.body.take_in(&self.allocator);
        for mut element in elements {
            let span = element.span();
            match &mut element {
                ClassElement::PropertyDefinition(field) if field.r#static => {
                    if let Some(value) = field.value.take() {
                        statements.push(self.stored(&field.key, value, name, span));
                    }
                }
                ClassElement::AccessorProperty(field) if field.r#static => {
                    if let Some(value) = field.value.take() {
                        statements.push(self.stored(&field.key, value, name, span));
                    }
                }
                ClassElement::StaticBlock(block) => {
                    statements.push(self.ran(block, name));
                    continue;
                }
                _ => {}
            }
            class.body.body.push(element);
        }
        statements
    }

    /// `Name#own.key = value`.
    fn stored(
        &self,
        key: &PropertyKey<'a>,
        mut value: Expression<'a>,
        name: &str,
        span: Span,
    ) -> Statement<'a> {
        self.name_this(name).visit_expression(&mut value);
        let read = match key {
            PropertyKey::PrivateIdentifier(id) => format!("$own.#{}", id.name),
            _ => (key.static_name())
                .map_or_else(|| "$own".to_owned(), |key| format!("$own[{key:?}]")),
        };
        let mut parsed = parse(&format!("{read} = $value;"), self.allocator);
        Filling {
            allocator: self.allocator,
            name: name.to_owned(),
            at: span,
            expressions: HashMap::from([("$value".to_owned(), value)]),
            calls: HashMap::new(),
            block: None,
            free: 0,
        }
        .visit_program(&mut parsed);
        parsed
            .body
            .pop()
            .unwrap_or_else(|| Statement::new_empty_statement(span, &self.builder))
    }

    /// The statements of `block`, as one.
    fn ran(&self, block: &mut StaticBlock<'a>, name: &str) -> Statement<'a> {
        let mut statements = block.body.take_in(&self.allocator);
        for statement in &mut statements {
            self.name_this(name).visit_statement(statement);
        }
        Statement::new_block_statement(block.span, statements, &self.builder)
    }

    /// Writes `name` for the `this` of a static part.
    fn name_this(&self, name: &str) -> OwnThis<'a> {
        OwnThis {
            name: self.allocator.alloc_str(name),
            builder: AstBuilder::new(self.allocator),
        }
    }
}

/// Whether a call can name `decorator` where it stands.
const fn is_a_name(decorator: &Expression<'_>) -> bool {
    matches!(
        decorator,
        Expression::Identifier(_) | Expression::StaticMemberExpression(_)
    )
}

/// The name of the class `name` as it is written, which its decorators get.
fn own(name: &str) -> String {
    format!("{name}#own")
}

/// Writes a name for the `this` around no function of its own.
struct OwnThis<'a> {
    /// The name.
    name: &'a str,
    /// Builds it.
    builder: AstBuilder<'a>,
}

impl<'a> VisitMut<'a> for OwnThis<'a> {
    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        if let Expression::ThisExpression(this) = expression {
            *expression = Expression::new_identifier(this.span, self.name, &self.builder);
            return;
        }
        walk_mut::walk_expression(self, expression);
    }

    fn visit_function(&mut self, _: &mut Function<'a>, _: ScopeFlags) {}

    fn visit_class(&mut self, _: &mut Class<'a>) {}
}

/// Puts the nodes of the class into what was parsed from text about it, and what is
/// left of the text at one place.
struct Filling<'a> {
    /// Holds what is written.
    allocator: &'a Allocator,
    /// The name of the class.
    name: String,
    /// The place.
    at: Span,
    /// The expression each name stands for.
    expressions: HashMap<String, Expression<'a>>,
    /// Where each call of a decorator stands: where the checker says what it answers.
    calls: HashMap<String, Span>,
    /// The statements that `$block` stands for.
    block: Option<ArenaVec<'a, Statement<'a>>>,
    /// The next place after the file. What one decorator answers stands there under its
    /// name, and each read of that or of what the class is replaced by, after its
    /// declaration.
    free: u32,
}

impl<'a> Filling<'a> {
    /// What the name `written` of the text is.
    fn named(&self, written: &str) -> Option<&'a str> {
        let name = &self.name;
        let named = match written.strip_prefix('$')? {
            "class" => name.clone(),
            other => format!("{name}#{other}"),
        };
        Some(self.allocator.alloc_str(&named))
    }

    /// Where the name `written` of the text stands.
    fn place_of(&mut self, written: &str) -> Span {
        if !(written.starts_with("$m") || written.starts_with("$d")) {
            return self.at;
        }
        self.next_place()
    }

    /// The next place after the file.
    const fn next_place(&mut self) -> Span {
        let start = self.free;
        self.free = start.saturating_add(1);
        Span::new(start, self.free)
    }
}

impl<'a> VisitMut<'a> for Filling<'a> {
    fn visit_span(&mut self, span: &mut Span) {
        *span = self.at;
    }

    fn visit_statements(&mut self, statements: &mut ArenaVec<'a, Statement<'a>>) {
        let is_block = matches!(statements.as_slice(), [Statement::ExpressionStatement(only)]
            if matches!(&only.expression, Expression::Identifier(name) if name.name == "$block"));
        if is_block && let Some(block) = self.block.take() {
            *statements = block;
            return;
        }
        walk_mut::walk_statements(self, statements);
    }

    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        if let Expression::Identifier(name) = expression
            && let Some(own) = self.expressions.remove(name.name.as_str())
        {
            *expression = own;
            return;
        }
        let called = match expression {
            Expression::CallExpression(call) => match &call.callee {
                Expression::Identifier(name) => self.calls.get(name.name.as_str()).copied(),
                _ => None,
            },
            _ => None,
        };
        walk_mut::walk_expression(self, expression);
        if let (Some(at), Expression::CallExpression(call)) = (called, expression) {
            call.span = at;
        }
    }

    fn visit_identifier_reference(&mut self, name: &mut IdentifierReference<'a>) {
        walk_mut::walk_identifier_reference(self, name);
        if let Some(named) = self.named(name.name.as_str()) {
            name.span = if name.name == "$class" {
                self.next_place()
            } else {
                self.place_of(name.name.as_str())
            };
            name.name = named.into();
        }
    }

    fn visit_binding_identifier(&mut self, name: &mut BindingIdentifier<'a>) {
        walk_mut::walk_binding_identifier(self, name);
        if let Some(named) = self.named(name.name.as_str()) {
            name.span = self.place_of(name.name.as_str());
            name.name = named.into();
        }
    }
}
