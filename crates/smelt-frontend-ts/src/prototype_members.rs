//! Members a program gives to the prototype of a built-in.
//!
//! ```ts
//! Array.prototype.last = function <T>(this: T[]) { return this[this.length - 1]; };
//! xs.last();
//! ```
//!
//! is what these two lines say:
//!
//! ```ts
//! function Array_last<T>(receiver: T[]) { return receiver[receiver.length - 1]; }
//! Array_last(xs);
//! ```
//!
//! The checker's type of `xs` says whose prototype answers. The assignment then
//! only has to say that it ran: a call that can run before it asks, and throws
//! what Node throws. Where the assignment always ran first
//! ([`ModuleGraph::early_reads`]) nothing is left of it.
//!
//! [`PrototypeMembers::read_sites`] finds the assignments, before anything else is
//! known of the program, and [`PrototypeMembers::read_uses`] the uses. Each parse
//! of a module then writes both ([`rewrite`]), so everything after it sees a
//! function and its calls, as if the program had them.
//!
//! The function of a member is one, and has only what a module's top level has.
//! A member that several assignments make, or whose function reads the locals
//! around it, stays a property of the prototype object, and its uses read it
//! there.

#![expect(
    clippy::redundant_pub_crate,
    reason = "parsing and linking a module call it; `pub` here would be an unreachable_pub"
)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use oxc::allocator::{Allocator, Box as ArenaBox, CloneIn as _, TakeIn as _, Vec as ArenaVec};
use oxc::ast::AstKind;
use oxc::ast::ast::{
    Argument, AssignmentExpression, AssignmentTarget, BinaryExpression, BindingIdentifier,
    BindingPattern, CallExpression, ChainElement, Class, ComputedMemberExpression, Declaration,
    ExportDeclaration, Expression, ExpressionStatement, FormalParameter, FormalParameters,
    Function, FunctionType, ImportDeclaration, ImportDeclarationSpecifier, ImportOrExportKind,
    ImportSpecifier, ModuleExportName, ObjectProperty, ObjectPropertyKind, Program, PropertyKind,
    Statement, StaticMemberExpression, StringLiteral, TSGlobalDeclaration, TSInterfaceDeclaration,
    TSMethodSignature, TSSignature, TSType, TSTypeAnnotation, TSTypeName,
    TSTypeParameterDeclaration, TSTypeParameterInstantiation, UnaryExpression,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc::parser::Parser;
use oxc::semantic::{Semantic, SemanticBuilder};
use oxc::span::{GetSpan as _, SourceType, Span};
use oxc::syntax::operator::{AssignmentOperator, BinaryOperator, LogicalOperator, UnaryOperator};
use oxc::syntax::scope::ScopeFlags;
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

use crate::context::ModuleKey;
use crate::lowering::{js_str_text, member_text, static_name_text};

/// What the name of every added function starts with. No source name holds a
/// `#`.
const PREFIX: &str = "prototype#";
/// The call that says the member of the function it names is installed now.
const INSTALL: &str = "prototype#install";
/// The call that asks whether it is.
const INSTALLED: &str = "prototype#installed";
/// The call that gives the prototype object the member: the built-in, the member,
/// its value and whether `for..in` lists it.
const ADD: &str = "prototype#add";
/// The call that takes the member away from it.
const REMOVE: &str = "prototype#remove";
/// How deep the arms and constraints of a type are followed.
const DEPTH: usize = 8;

/// A place in a module's source.
type Place = (u32, u32);

/// Where `expression` is.
fn place_of(expression: &Expression<'_>) -> Place {
    let span = expression.span();
    (span.start, span.end)
}

/// The name the generated function of `name` has, when it is one of a prototype
/// member.
pub(crate) fn written_name(name: &str) -> Option<&str> {
    name.strip_prefix(PREFIX)
}

/// Whether `name` is the function of a prototype member.
pub(crate) fn is_member_function(name: &str) -> bool {
    name.starts_with(PREFIX)
}

/// The function `call` installs.
pub(crate) fn installs(call: &CallExpression<'_>) -> Option<String> {
    marked_function(call, INSTALL)
}

/// The function whose being installed `call` asks.
pub(crate) fn asks_installed(call: &CallExpression<'_>) -> Option<String> {
    marked_function(call, INSTALLED)
}

/// What a call of [`ADD`] or [`REMOVE`] does to the prototype object.
pub(crate) enum ObjectChange<'e, 'a> {
    /// It gets a member.
    Add {
        /// The built-in.
        host: String,
        /// The member.
        member: String,
        /// What the member is.
        value: &'e Expression<'a>,
        /// Whether `for..in` lists it.
        listed: bool,
    },
    /// It loses one.
    Remove {
        /// The built-in.
        host: String,
        /// The member.
        member: String,
    },
}

/// What `call` does to a prototype object, when it is such a call.
pub(crate) fn object_change<'e, 'a>(call: &'e CallExpression<'a>) -> Option<ObjectChange<'e, 'a>> {
    let Expression::Identifier(callee) = &call.callee else {
        return None;
    };
    let text = |argument: &Argument<'_>| match argument {
        Argument::StringLiteral(text) => Some(js_str_text(text.value).into_owned()),
        _ => None,
    };
    match (callee.name.as_str(), call.arguments.as_slice()) {
        (ADD, [host, member, value, Argument::BooleanLiteral(listed)]) => Some(ObjectChange::Add {
            host: text(host)?,
            member: text(member)?,
            value: value.as_expression()?,
            listed: listed.value,
        }),
        (REMOVE, [host, member]) => Some(ObjectChange::Remove {
            host: text(host)?,
            member: text(member)?,
        }),
        _ => None,
    }
}

/// The function the call of `marker` names.
fn marked_function(call: &CallExpression<'_>, marker: &str) -> Option<String> {
    let Expression::Identifier(callee) = &call.callee else {
        return None;
    };
    let [Argument::StringLiteral(name)] = call.arguments.as_slice() else {
        return None;
    };
    (callee.name == marker).then(|| js_str_text(name.value).into_owned())
}

/// The function that is installed once `statement` ran: the marker is the
/// statement, or the first thing it evaluates, or what it evaluates when the
/// function is not installed.
pub(crate) fn installed_by(statement: &Statement<'_>) -> Option<String> {
    match statement {
        Statement::ExpressionStatement(statement) => installed_by_value(&statement.expression),
        Statement::IfStatement(choice) => {
            let Expression::UnaryExpression(test) = &choice.test else {
                return None;
            };
            let Expression::CallExpression(asked) = &test.argument else {
                return None;
            };
            let asked =
                asks_installed(asked).filter(|_| test.operator == UnaryOperator::LogicalNot)?;
            let first = match &choice.consequent {
                Statement::BlockStatement(block) => block.body.first()?,
                other => other,
            };
            installed_by(first).filter(|installed| *installed == asked)
        }
        _ => None,
    }
}

/// The same, once `value` was evaluated.
fn installed_by_value(value: &Expression<'_>) -> Option<String> {
    match value {
        Expression::SequenceExpression(sequence) => {
            installed_by_value(sequence.expressions.first()?)
        }
        Expression::CallExpression(call) => installs(call),
        Expression::LogicalExpression(choice) => {
            let Expression::CallExpression(asked) = &choice.left else {
                return None;
            };
            let asked = asks_installed(asked).filter(|_| choice.operator == LogicalOperator::Or)?;
            installed_by_value(&choice.right).filter(|installed| *installed == asked)
        }
        _ => None,
    }
}

/// How a place changes a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    /// It assigns it.
    Assigned,
    /// It assigns it where the operator finds none (`??=`, `||=`).
    Filled(LogicalOperator),
    /// It defines the value it has; `for..in` lists it when this says so.
    Defined(bool),
    /// It defines or assigns it in another way.
    Other,
    /// It deletes it.
    Deleted,
}

/// One place that changes a member of a prototype.
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says a thing of the place that the others do not decide"
)]
struct Site {
    /// What it does.
    change: Change,
    /// Whether it states that the prototype is of another type (`as any`), which
    /// it does for a member the checker does not know.
    cast: bool,
    /// The module it is in.
    module: ModuleKey,
    /// The assignment, or the call of `Object.defineProperty`.
    place: Place,
    /// Whether the value is a function a module's top level could declare.
    hoists: bool,
    /// Whether the member is read by calling the function (`get`).
    getter: bool,
    /// Whether the site is a statement, so nothing reads its value.
    statement: bool,
}

/// A member of a prototype.
#[derive(Debug, Clone, Default)]
struct Member {
    /// What makes it.
    sites: Vec<Site>,
    /// The text of the interface that declares it, where the program does.
    declared: Option<String>,
    /// The text of the interface the library declares it in, where the member
    /// has one signature there.
    built_in: Option<String>,
    /// Whether something reads the prototype object's own property.
    erased: bool,
}

impl Member {
    /// Whether the built-in `host` has a member `name` of its own, which the
    /// program replaces.
    fn replaces(&self, (host, name): &MemberName) -> bool {
        self.declared.is_none()
            && !self.sites.iter().any(|site| site.cast)
            && match host.as_str() {
                "Array" => smelt_stdlib::erased_array_prototype_method(name).is_some(),
                "String" => smelt_stdlib::erased_string_prototype_method(name).is_some(),
                "Number" => smelt_stdlib::erased_number_prototype_method(name).is_some(),
                "Object" => smelt_stdlib::is_object_prototype_member(name),
                _ => true,
            }
    }

    /// Whether `for..in` lists the member: it was assigned, and is not one the
    /// built-in has.
    fn is_listed(&self, name: &MemberName) -> bool {
        let is_new = !self.replaces(name);
        self.sites.iter().any(|site| match site.change {
            Change::Assigned | Change::Filled(_) => is_new,
            Change::Defined(listed) => listed,
            Change::Other | Change::Deleted => false,
        })
    }

    /// The site whose function is the member's.
    fn function(&self) -> Option<&Site> {
        match self.sites.as_slice() {
            [site] if site.hoists => Some(site),
            _ => None,
        }
    }
}

/// The name of a built-in class and of a member of its prototype.
type MemberName = (String, String);

/// Every member the program gives to a built-in's prototype, and what each
/// module does with them.
#[derive(Debug, Default)]
pub(crate) struct PrototypeMembers {
    /// The members.
    members: BTreeMap<MemberName, Member>,
    /// The names of members a class or an interface of the program declares.
    declared: HashSet<String>,
    /// What each module writes.
    uses: HashMap<ModuleKey, MemberUses>,
    /// The functions some module asks to be installed, other than by calling.
    pub(crate) asked: HashSet<String>,
    /// Whether a `for..in` can list a member.
    pub(crate) listed: bool,
}

/// What one module does with the members.
#[derive(Debug, Clone, Default)]
pub(crate) struct MemberUses {
    /// The assignments, and what each becomes.
    sites: HashMap<Place, WrittenSite>,
    /// The calls (and the reads of a getter) that become calls of a function.
    calls: HashMap<Place, WrittenCall>,
    /// The values asked for a member of the prototype object.
    erased: HashSet<Place>,
    /// The expressions that only ask whether a member is there.
    asks: HashMap<Place, (String, Asked)>,
    /// The functions of other modules it calls, and where each is.
    imports: BTreeMap<String, String>,
    /// What the use whose member's name starts here throws when the member is
    /// not installed. One that has the built-in's own member then throws
    /// nothing.
    missing: HashMap<u32, String>,
}

/// What an assignment becomes.
#[derive(Debug, Clone)]
struct WrittenSite {
    /// What it does.
    change: Change,
    /// Whether nothing reads its value.
    statement: bool,
    /// Whether `for..in` lists the member.
    listed: bool,
    /// The function, when the member has one.
    function: Option<String>,
    /// The built-in and the member.
    member: MemberName,
    /// Whether the prototype object has to hold the member too.
    erased: bool,
    /// The interface that declares the member.
    declared: Option<String>,
}

/// What a call of a member becomes.
#[derive(Debug, Clone)]
struct WrittenCall {
    /// The function.
    function: String,
    /// What the use finds before the assignment runs.
    before: Before,
    /// Whether it is behind a `?.`, whose object can be read twice.
    optional: bool,
}

/// What the use of a member finds before the member is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Before {
    /// Nothing, so it throws ([`MemberUses::missing`]).
    Nothing,
    /// `undefined`, which the type of the read says it can be.
    Undefined,
    /// The member the built-in has itself.
    BuiltIn,
}

/// What a use wants to know of a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// Whether it is there.
    Present,
    /// Whether it is not.
    Absent,
    /// The text `typeof` gives.
    TypeOf,
}

impl PrototypeMembers {
    /// Whether the program gives no built-in a member.
    pub(crate) fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// What the module does with the members.
    pub(crate) fn uses(&self, module: &ModuleKey) -> Option<&MemberUses> {
        self.uses.get(module)
    }

    /// The specifier by which modules import from `module`, for each module that
    /// has a function.
    pub(crate) fn specifiers(&self) -> impl Iterator<Item = (String, &ModuleKey)> {
        self.members
            .values()
            .filter_map(Member::function)
            .map(|site| (specifier(&site.module), &site.module))
    }

    /// The module of `function`.
    pub(crate) fn module_of(&self, function: &str) -> Option<&ModuleKey> {
        self.members
            .iter()
            .find(|(name, _)| function_name(name) == function)
            .and_then(|(_, member)| member.function())
            .map(|site| &site.module)
    }

    /// Find the assignments of `program`, the module `key`.
    pub(crate) fn read_sites(&mut self, program: &Program<'_>, key: &ModuleKey) {
        let semantic = SemanticBuilder::new()
            .with_build_nodes(true)
            .build(program)
            .semantic;
        SiteReader {
            table: self,
            key,
            semantic: &semantic,
        }
        .visit_program(program);
    }

    /// Find what declares the members in `program`, whose text is `source`.
    pub(crate) fn read_declarations(&mut self, program: &Program<'_>, source: &str) {
        DeclarationReader {
            table: self,
            source,
            global: false,
        }
        .visit_program(program);
    }

    /// Find what `program`, the module `key` at `path`, does with the members.
    pub(crate) fn read_uses(
        &mut self,
        program: &Program<'_>,
        (key, path): (&ModuleKey, &str),
        facts: Option<&TsTypeFacts>,
    ) {
        let semantic = SemanticBuilder::new()
            .with_build_nodes(true)
            .build(program)
            .semantic;
        let mut reader = MemberReader {
            table: self,
            key,
            path,
            facts,
            semantic: &semantic,
            uses: MemberUses::default(),
            erased: BTreeSet::new(),
            asked: HashSet::new(),
        };
        reader.visit_program(program);
        let MemberReader {
            uses,
            erased,
            asked,
            ..
        } = reader;
        for name in erased {
            if let Some(member) = self.members.get_mut(&name) {
                member.erased = true;
            }
        }
        for ((host, name), member) in &mut self.members {
            if member.built_in.is_none() {
                member.built_in = facts
                    .and_then(|facts| facts.built_in_signature(host, name))
                    .map(str::to_owned);
            }
        }
        self.asked.extend(asked);
        self.uses.insert(key.clone(), uses);
    }

    /// Settle what each assignment becomes, once every use is known.
    pub(crate) fn settle(&mut self) {
        self.listed = self
            .members
            .iter()
            .any(|(name, member)| member.erased && member.is_listed(name));
        for (name, member) in &self.members {
            for site in &member.sites {
                let Some(uses) = self.uses.get_mut(&site.module) else {
                    continue;
                };
                let function = member.function().map(|_| function_name(name));
                uses.sites.insert(
                    site.place,
                    WrittenSite {
                        change: site.change,
                        statement: site.statement,
                        listed: member.is_listed(name),
                        // `JSON.stringify` reads this one.
                        erased: member.erased || !site.statement || name.1 == "toJSON",
                        function,
                        member: name.clone(),
                        declared: member.declared.clone().or_else(|| member.built_in.clone()),
                    },
                );
            }
        }
        self.uses.retain(|_, uses| !uses.is_empty());
    }
}

impl MemberUses {
    /// What the use at `start` throws when its member is not installed.
    pub(crate) fn missing(&self, start: u32) -> Option<&str> {
        self.missing.get(&start).map(String::as_str)
    }

    /// Whether the module does nothing with the members.
    fn is_empty(&self) -> bool {
        self.sites.is_empty()
            && self.calls.is_empty()
            && self.erased.is_empty()
            && self.asks.is_empty()
    }
}

/// The function of the member `name` of the built-in `host`.
fn function_name((host, name): &MemberName) -> String {
    let member = name
        .chars()
        .map(|letter| {
            if letter.is_alphanumeric() {
                letter
            } else {
                '_'
            }
        })
        .collect::<String>();
    format!("{PREFIX}{host}_{member}")
}

/// What an import of the functions of `module` is from.
fn specifier(module: &ModuleKey) -> String {
    format!("{PREFIX}{}", module.as_str())
}

/// `X.prototype`, where `X` is a built-in: its name.
fn built_in_prototype<'e>(
    expression: &'e Expression<'_>,
    semantic: &Semantic<'_>,
) -> Option<&'e str> {
    let Expression::StaticMemberExpression(member) = expression.get_inner_expression() else {
        return None;
    };
    let Expression::Identifier(host) = member.object.get_inner_expression() else {
        return None;
    };
    (member.property.name == "prototype" && is_global(host, semantic, host.name.as_str()))
        .then_some(host.name.as_str())
        .filter(|name| smelt_stdlib::is_global_function_value(name))
}

/// Whether `target` writes to a prototype it states is of another type.
fn is_cast(target: &AssignmentTarget<'_>) -> bool {
    let object = match target {
        AssignmentTarget::StaticMemberExpression(member) => &member.object,
        AssignmentTarget::ComputedMemberExpression(member) => &member.object,
        _ => return false,
    };
    let written = match object {
        Expression::ParenthesizedExpression(inner) => &inner.expression,
        other => other,
    };
    matches!(
        written,
        Expression::TSAsExpression(_) | Expression::TSTypeAssertion(_)
    )
}

/// Whether `identifier` is the global `name`.
fn is_global(
    identifier: &oxc::ast::ast::IdentifierReference<'_>,
    semantic: &Semantic<'_>,
    name: &str,
) -> bool {
    identifier.name == name
        && identifier.reference_id.get().is_none_or(|reference| {
            semantic
                .scoping()
                .get_reference(reference)
                .symbol_id()
                .is_none()
        })
}

/// The built-in and the member `X.prototype.m` (or `X.prototype["m"]`) names.
fn prototype_member(expression: &Expression<'_>, semantic: &Semantic<'_>) -> Option<MemberName> {
    let (object, name) = match expression.get_inner_expression() {
        Expression::StaticMemberExpression(member) => {
            (&member.object, member.property.name.to_string())
        }
        Expression::ComputedMemberExpression(member) => {
            let Expression::StringLiteral(name) = &member.expression else {
                return None;
            };
            (&member.object, js_str_text(name.value).into_owned())
        }
        _ => return None,
    };
    Some((built_in_prototype(object, semantic)?.to_owned(), name))
}

/// The same, of what an assignment writes.
fn assigned_member(target: &AssignmentTarget<'_>, semantic: &Semantic<'_>) -> Option<MemberName> {
    let (object, name) = match target {
        AssignmentTarget::StaticMemberExpression(member) => {
            (&member.object, member.property.name.to_string())
        }
        AssignmentTarget::ComputedMemberExpression(member) => {
            let Expression::StringLiteral(name) = &member.expression else {
                return None;
            };
            (&member.object, js_str_text(name.value).into_owned())
        }
        _ => return None,
    };
    Some((built_in_prototype(object, semantic)?.to_owned(), name))
}

/// The function `value` is, when it is written there.
fn written_function<'e, 'a>(value: &'e Expression<'a>) -> Option<&'e Function<'a>> {
    match value.get_inner_expression() {
        Expression::FunctionExpression(function) => Some(function),
        _ => None,
    }
}

/// What `Object.defineProperty(X.prototype, "m", { value: function () {} })`
/// gives: the member, its function and whether that is a getter, and how it is
/// defined.
fn defined_member<'e, 'a>(
    call: &'e CallExpression<'a>,
    semantic: &Semantic<'_>,
) -> Option<(MemberName, Option<(&'e Function<'a>, bool)>, Change)> {
    let Expression::StaticMemberExpression(callee) = &call.callee else {
        return None;
    };
    let Expression::Identifier(object) = &callee.object else {
        return None;
    };
    if callee.property.name != "defineProperty" || !is_global(object, semantic, "Object") {
        return None;
    }
    let [
        target,
        Argument::StringLiteral(name),
        Argument::ObjectExpression(descriptor),
    ] = call.arguments.as_slice()
    else {
        return None;
    };
    let host = built_in_prototype(target.as_expression()?, semantic)?;
    let member = (host.to_owned(), js_str_text(name.value).into_owned());
    let mut function = None;
    let mut change = Change::Other;
    let mut listed = false;
    for property in &descriptor.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return Some((member, None, Change::Other));
        };
        match property.key.static_name().map(static_name_text).as_deref() {
            Some("value") => {
                function = written_function(&property.value).map(|written| (written, false));
                change = Change::Defined(false);
            }
            Some("enumerable") => {
                listed = matches!(&property.value, Expression::BooleanLiteral(is) if is.value);
            }
            Some("get") => {
                function = written_function(&property.value).map(|written| (written, true));
            }
            Some("set") => return Some((member, None, Change::Other)),
            _ => {}
        }
    }
    if let Change::Defined(is_listed) = &mut change {
        *is_listed = listed;
    }
    Some((member, function, change))
}

/// Write each statement of `program` that gives a prototype several members at
/// once, `Object.defineProperties(X.prototype, { m: { value: f } })` or
/// `Object.assign(X.prototype, { m() {} })`, as one statement per member. One
/// whose members are not all written there stays as it is.
pub(crate) fn split_definitions<'a>(program: &mut Program<'a>, allocator: &'a Allocator) {
    let mut found = Definitions {
        semantic: &SemanticBuilder::new().build(program).semantic,
        places: HashSet::new(),
    };
    found.visit_program(program);
    let places = found.places;
    if !places.is_empty() {
        DefinitionSplitter {
            places,
            allocator,
            builder: AstBuilder::new(allocator),
        }
        .visit_program(program);
    }
}

/// The method of `Object` that gives a prototype several members, and what it
/// is given.
fn definitions<'e, 'a>(
    call: &'e CallExpression<'a>,
    semantic: &Semantic<'_>,
) -> Option<(&'e str, Vec<&'e ArenaBox<'a, ObjectProperty<'a>>>)> {
    let Expression::StaticMemberExpression(callee) = &call.callee else {
        return None;
    };
    let Expression::Identifier(object) = &callee.object else {
        return None;
    };
    let method = callee.property.name.as_str();
    let [target, given @ ..] = call.arguments.as_slice() else {
        return None;
    };
    if !is_global(object, semantic, "Object")
        || !(method == "assign" || method == "defineProperties" && given.len() == 1)
    {
        return None;
    }
    built_in_prototype(target.as_expression()?, semantic)?;
    let mut members = Vec::new();
    for argument in given {
        let Argument::ObjectExpression(literal) = argument else {
            return None;
        };
        for member in &literal.properties {
            let ObjectPropertyKind::ObjectProperty(member) = member else {
                return None;
            };
            // What is written there runs no code, so its order is not seen.
            let is_plain = match &member.value {
                Expression::ObjectExpression(descriptor) if method == "defineProperties" => {
                    descriptor.properties.iter().all(|property| match property {
                        ObjectPropertyKind::ObjectProperty(property) => {
                            !property.computed && runs_nothing(&property.value)
                        }
                        ObjectPropertyKind::SpreadProperty(_) => false,
                    })
                }
                value => method == "assign" && runs_nothing(value),
            };
            if !is_plain || member.kind != PropertyKind::Init || member.key.static_name().is_none()
            {
                return None;
            }
            members.push(member);
        }
    }
    Some((method, members))
}

/// Whether `call`, one of [`definitions`], defines its members.
fn is_defined(call: &CallExpression<'_>) -> bool {
    matches!(&call.callee, Expression::StaticMemberExpression(callee) if callee.property.name == "defineProperties")
}

/// Whether evaluating `value` runs no code of the program.
fn runs_nothing(value: &Expression<'_>) -> bool {
    matches!(
        value.get_inner_expression(),
        Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
    )
}

/// The visitor of [`split_definitions`] that finds them.
struct Definitions<'s, 'a> {
    /// The module's scopes and references.
    semantic: &'s Semantic<'a>,
    /// Where each call is.
    places: HashSet<Place>,
}

impl<'a> Visit<'a> for Definitions<'_, 'a> {
    fn visit_expression_statement(&mut self, statement: &ExpressionStatement<'a>) {
        if let Expression::CallExpression(call) = &statement.expression
            && definitions(call, self.semantic).is_some()
        {
            self.places.insert((call.span.start, call.span.end));
        }
        walk::walk_expression_statement(self, statement);
    }
}

/// The visitor of [`split_definitions`] that writes them.
struct DefinitionSplitter<'a> {
    /// Where the calls to write are.
    places: HashSet<Place>,
    /// Holds what is written.
    allocator: &'a Allocator,
    /// Builds it.
    builder: AstBuilder<'a>,
}

impl<'a> DefinitionSplitter<'a> {
    /// The statements that `statement` is, when it is one to split.
    fn split(&self, statement: &Statement<'a>) -> Option<Vec<Statement<'a>>> {
        let Statement::ExpressionStatement(whole) = statement else {
            return None;
        };
        let Expression::CallExpression(call) = &whole.expression else {
            return None;
        };
        if !self.places.contains(&(call.span.start, call.span.end)) {
            return None;
        }
        let builder = &self.builder;
        let (target, given) = call.arguments.split_first()?;
        let mut statements = Vec::new();
        for argument in given {
            let Argument::ObjectExpression(literal) = argument else {
                continue;
            };
            for member in &literal.properties {
                let ObjectPropertyKind::ObjectProperty(member) = member else {
                    continue;
                };
                let name = member.key.static_name().map(static_name_text)?;
                let name = Expression::new_string_literal(
                    member.key.span(),
                    self.allocator.alloc_str(&name),
                    None,
                    builder,
                );
                let value = member.value.clone_in(self.allocator);
                let expression = if is_defined(call) {
                    self.defined(
                        call,
                        [target.clone_in(self.allocator), name.into(), value.into()],
                        member.span,
                    )
                } else {
                    let place = ComputedMemberExpression::boxed(
                        member.key.span(),
                        target.as_expression()?.clone_in(self.allocator),
                        name,
                        false,
                        builder,
                    );
                    Expression::new_assignment_expression(
                        member.span,
                        AssignmentOperator::Assign,
                        AssignmentTarget::ComputedMemberExpression(place),
                        value,
                        builder,
                    )
                };
                statements.push(Statement::new_expression_statement(
                    member.span,
                    expression,
                    builder,
                ));
            }
        }
        Some(statements)
    }

    /// `Object.defineProperty` of `arguments`, where `call` calls
    /// `Object.defineProperties`.
    fn defined(
        &self,
        call: &CallExpression<'a>,
        arguments: [Argument<'a>; 3],
        span: Span,
    ) -> Expression<'a> {
        let mut callee = call.callee.clone_in(self.allocator);
        if let Expression::StaticMemberExpression(member) = &mut callee {
            member.property.name = "defineProperty".into();
        }
        let none: Option<ArenaBox<'a, TSTypeParameterInstantiation<'a>>> = None;
        let arguments = ArenaVec::from_array_in(arguments, &self.allocator);
        Expression::new_call_expression(span, callee, none, arguments, false, &self.builder)
    }
}

impl<'a> VisitMut<'a> for DefinitionSplitter<'a> {
    fn visit_statements(&mut self, statements: &mut ArenaVec<'a, Statement<'a>>) {
        let written = std::mem::replace(statements, ArenaVec::new_in(&self.allocator));
        for statement in written {
            match self.split(&statement) {
                Some(split) => statements.extend(split),
                None => statements.push(statement),
            }
        }
        walk_mut::walk_statements(self, statements);
    }

    fn visit_statement(&mut self, statement: &mut Statement<'a>) {
        if let Some(split) = self.split(statement) {
            let body = ArenaVec::from_iter_in(split, &self.allocator);
            *statement = Statement::new_block_statement(statement.span(), body, &self.builder);
        }
        walk_mut::walk_statement(self, statement);
    }
}

/// The visitor of [`PrototypeMembers::read_sites`].
struct SiteReader<'t, 's, 'a> {
    /// What it fills.
    table: &'t mut PrototypeMembers,
    /// The module read.
    key: &'t ModuleKey,
    /// The module's scopes and references.
    semantic: &'s Semantic<'a>,
}

impl SiteReader<'_, '_, '_> {
    /// Record the site at `span`, whose value is `function`.
    fn site(
        &mut self,
        member: MemberName,
        span: Span,
        function: Option<(&Function<'_>, bool)>,
        (change, cast, statement): (Change, bool, bool),
    ) {
        let hoists = function.is_some_and(|(function, _)| self.hoists(function))
            && (statement || !matches!(change, Change::Filled(_)));
        let site = Site {
            change,
            cast,
            module: self.key.clone(),
            place: (span.start, span.end),
            hoists,
            getter: function.is_some_and(|(_, getter)| getter),
            statement,
        };
        self.table
            .members
            .entry(member)
            .or_default()
            .sites
            .push(site);
    }

    /// Whether a module's top level could declare `function`: it reads no local
    /// around it, not its own name and not its argument list.
    fn hoists(&self, function: &Function<'_>) -> bool {
        let mut body = HoistedBody {
            semantic: self.semantic,
            span: function.span,
            own_name: function.id.as_ref().map(|id| id.span),
            depth: 0,
            stands_alone: true,
        };
        walk::walk_function(&mut body, function, ScopeFlags::Function);
        body.stands_alone && !function.generator
    }

    /// Whether the node that `kind` is stands as a statement.
    fn is_statement(&self, node: oxc::semantic::NodeId) -> bool {
        matches!(
            self.semantic.nodes().parent_kind(node),
            AstKind::ExpressionStatement(_)
        )
    }
}

impl<'a> Visit<'a> for SiteReader<'_, '_, 'a> {
    fn visit_assignment_expression(&mut self, assign: &AssignmentExpression<'a>) {
        if let Some(member) = assigned_member(&assign.left, self.semantic) {
            let change = match assign.operator {
                AssignmentOperator::Assign => Change::Assigned,
                AssignmentOperator::LogicalOr => Change::Filled(LogicalOperator::Or),
                AssignmentOperator::LogicalNullish => Change::Filled(LogicalOperator::Coalesce),
                _ => Change::Other,
            };
            let function = written_function(&assign.right)
                .filter(|_| change != Change::Other)
                .map(|function| (function, false));
            let statement = self.is_statement(assign.node_id.get());
            let how = (change, is_cast(&assign.left), statement);
            self.site(member, assign.span, function, how);
        }
        walk::walk_assignment_expression(self, assign);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Some((member, function, change)) = defined_member(call, self.semantic) {
            let statement = self.is_statement(call.node_id.get());
            self.site(member, call.span, function, (change, false, statement));
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete
            && let Some(member) = prototype_member(&unary.argument, self.semantic)
        {
            self.site(member, unary.span, None, (Change::Deleted, false, true));
        }
        walk::walk_unary_expression(self, unary);
    }
}

/// The visitor of [`SiteReader::hoists`].
struct HoistedBody<'s, 'a> {
    /// The module's scopes and references.
    semantic: &'s Semantic<'a>,
    /// The function.
    span: Span,
    /// Its name, which only its own body reads.
    own_name: Option<Span>,
    /// How many functions with an argument list of their own are around.
    depth: usize,
    /// Whether nothing met so far belongs to where the function stands.
    stands_alone: bool,
}

impl<'a> Visit<'a> for HoistedBody<'_, 'a> {
    fn visit_identifier_reference(&mut self, name: &oxc::ast::ast::IdentifierReference<'a>) {
        let scoping = self.semantic.scoping();
        let symbol = name
            .reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id());
        match symbol {
            Some(symbol) => {
                let declared = scoping.symbol_span(symbol);
                let inside =
                    self.span.contains_inclusive(declared) && self.own_name != Some(declared);
                let at_top = scoping.symbol_scope_id(symbol) == scoping.root_scope_id();
                self.stands_alone &= inside || at_top;
            }
            None => self.stands_alone &= self.depth > 0 || name.name != "arguments",
        }
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.depth = self.depth.saturating_add(1);
        walk::walk_function(self, function, flags);
        self.depth = self.depth.saturating_sub(1);
    }
}

/// The visitor of [`PrototypeMembers::read_declarations`].
struct DeclarationReader<'t, 'x> {
    /// What it fills.
    table: &'t mut PrototypeMembers,
    /// The text of the module.
    source: &'x str,
    /// Whether what is visited declares globals.
    global: bool,
}

/// The name a member signature declares.
fn signature_name(signature: &TSSignature<'_>) -> Option<String> {
    let key = match signature {
        TSSignature::TSMethodSignature(method) => &method.key,
        TSSignature::TSPropertySignature(property) => &property.key,
        _ => return None,
    };
    key.static_name()
        .map(|name| static_name_text(name).into_owned())
}

impl<'a> Visit<'a> for DeclarationReader<'_, '_> {
    fn visit_program(&mut self, program: &Program<'a>) {
        self.global = !program.body.iter().any(Statement::is_module_declaration);
        walk::walk_program(self, program);
    }

    fn visit_ts_global_declaration(&mut self, global: &TSGlobalDeclaration<'a>) {
        let outer = std::mem::replace(&mut self.global, true);
        walk::walk_ts_global_declaration(self, global);
        self.global = outer;
    }

    fn visit_ts_interface_declaration(&mut self, interface: &TSInterfaceDeclaration<'a>) {
        for signature in &interface.body.body {
            let Some(name) = signature_name(signature) else {
                continue;
            };
            let host = smelt_ts_model::prototype_host(interface.id.name.as_str());
            let member = (host.to_owned(), name);
            match self.table.members.get_mut(&member).filter(|_| self.global) {
                Some(found) => {
                    let text = |span: Span| {
                        usize::try_from(span.start)
                            .ok()
                            .zip(usize::try_from(span.end).ok())
                            .and_then(|(start, end)| self.source.get(start..end))
                            .unwrap_or_default()
                    };
                    let parameters = interface
                        .type_parameters
                        .as_ref()
                        .map_or("", |parameters| text(parameters.span));
                    found.declared = Some(format!(
                        "interface {}{parameters} {{ {} }}",
                        member.0,
                        text(signature.span())
                    ));
                }
                None => {
                    self.table.declared.insert(member.1);
                }
            }
        }
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        for element in &class.body.body {
            if let Some(name) = element.static_name() {
                self.table
                    .declared
                    .insert(static_name_text(name).into_owned());
            }
        }
        walk::walk_class(self, class);
    }
}

/// The visitor of [`PrototypeMembers::read_uses`].
struct MemberReader<'t, 's, 'a> {
    /// The members.
    table: &'t PrototypeMembers,
    /// The module read.
    key: &'t ModuleKey,
    /// Its path.
    path: &'t str,
    /// What the checker says.
    facts: Option<&'t TsTypeFacts>,
    /// The module's scopes and references.
    semantic: &'s Semantic<'a>,
    /// What was found.
    uses: MemberUses,
    /// The members read off the prototype object.
    erased: BTreeSet<MemberName>,
    /// The functions asked after.
    asked: HashSet<String>,
}

/// Whose prototype answers for a value.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answers {
    /// That of the built-in.
    BuiltIn(String),
    /// The one of plain objects, or one of the program before it.
    Object,
    /// Only the value says.
    Unknown,
    /// Nothing is there to ask: `null`, `undefined`.
    Nothing,
}

impl MemberReader<'_, '_, '_> {
    /// Whose prototype answers for a value of the type `id`.
    fn answers(&self, id: TsTypeId, depth: usize) -> Answers {
        let built_in = |name: &str| Answers::BuiltIn(name.to_owned());
        let Some(ty) = self.facts.and_then(|facts| facts.types.get(id)) else {
            return Answers::Unknown;
        };
        if depth == 0 {
            return Answers::Unknown;
        }
        match &ty.kind {
            TsTypeKind::String | TsTypeKind::StringLiteral(_) => built_in("String"),
            TsTypeKind::Number | TsTypeKind::NumberLiteral(_) => built_in("Number"),
            TsTypeKind::Boolean | TsTypeKind::BooleanLiteral(_) => built_in("Boolean"),
            TsTypeKind::BigInt | TsTypeKind::BigIntLiteral(_) => built_in("BigInt"),
            TsTypeKind::Symbol | TsTypeKind::UniqueSymbol => built_in("Symbol"),
            TsTypeKind::Array { .. } | TsTypeKind::Tuple { .. } => built_in("Array"),
            TsTypeKind::Null | TsTypeKind::Undefined | TsTypeKind::Void | TsTypeKind::Never => {
                Answers::Nothing
            }
            TsTypeKind::EnumMember { value, .. } => self.answers(*value, depth.saturating_sub(1)),
            TsTypeKind::Union { members, .. } => {
                let mut arms = members
                    .iter()
                    .map(|member| self.answers(*member, depth.saturating_sub(1)))
                    .filter(|answers| *answers != Answers::Nothing);
                let Some(first) = arms.next() else {
                    return Answers::Nothing;
                };
                if arms.all(|arm| arm == first) {
                    first
                } else {
                    Answers::Unknown
                }
            }
            TsTypeKind::TypeParameter {
                constraint: Some(constraint),
                ..
            } => self.answers(*constraint, depth.saturating_sub(1)),
            TsTypeKind::Named { symbol, .. }
                if symbol.qualified_name == symbol.name
                    && smelt_stdlib::is_global_function_value(&symbol.name) =>
            {
                built_in(&symbol.name)
            }
            TsTypeKind::Named { .. } => Answers::Object,
            TsTypeKind::Object(object)
                if !object.call_signatures.is_empty()
                    || !object.construct_signatures.is_empty() =>
            {
                built_in("Function")
            }
            TsTypeKind::Object(_) => Answers::Object,
            TsTypeKind::Any
            | TsTypeKind::Unknown
            | TsTypeKind::NonPrimitive
            | TsTypeKind::TypeParameter { .. }
            | TsTypeKind::Intersection(_)
            | TsTypeKind::Deferred(_)
            | TsTypeKind::Truncated => Answers::Unknown,
        }
    }

    /// The member `name` of what `object` is; `None` for one the program gave to
    /// no prototype of it.
    ///
    /// `start` is where the name is, which says to the checker what it resolves
    /// to; there is none where the name is a text.
    fn member(&self, object: &Expression<'_>, name: &str, start: Option<u32>) -> Option<Found> {
        if !self.table.members.keys().any(|(_, member)| member == name) {
            return None;
        }
        let owner = start.and_then(|start| {
            self.facts
                .and_then(|facts| facts.prototype_owner(self.path, start))
        });
        if let Some(owner) = owner {
            let member = (owner.to_owned(), name.to_owned());
            return self
                .table
                .members
                .contains_key(&member)
                .then_some(Found::Member(member));
        }
        let span = object.span();
        let answers = self
            .facts
            .and_then(|facts| facts.type_id_at(self.path, span.start, span.end))
            .map_or(Answers::Unknown, |id| self.answers(id, DEPTH));
        let of = |host: &str| (host.to_owned(), name.to_owned());
        let found = match &answers {
            Answers::BuiltIn(host) => [of(host), of("Object")]
                .into_iter()
                .find(|member| self.table.members.contains_key(member))?,
            // It has a member of its own.
            Answers::Object if start.is_some() => return None,
            // It can have one.
            Answers::Object if self.table.declared.contains(name) => return Some(Found::Erased),
            Answers::Object => {
                Some(of("Object")).filter(|member| self.table.members.contains_key(member))?
            }
            Answers::Unknown => return Some(Found::Erased),
            Answers::Nothing => return None,
        };
        Some(Found::Member(found))
    }

    /// Record that `place` calls `read`, or reads it, which is a use when it is a
    /// getter.
    fn used(&mut self, read: &StaticMemberExpression<'_>, place: Place, how: How) {
        let (object, name) = (&read.object, read.property.name.as_str());
        match self.member(object, name, Some(read.property.span.start)) {
            None => {}
            Some(Found::Erased) => {
                // A union asks the value it holds.
                self.uses.erased.insert(place_of(object));
                self.read_erased(name);
            }
            Some(Found::Member(member)) => {
                let Some(found) = self.table.members.get(&member) else {
                    return;
                };
                match found.function() {
                    Some(site) if site.getter != how.called => {
                        let function = function_name(&member);
                        if site.module != *self.key {
                            self.uses
                                .imports
                                .insert(function.clone(), specifier(&site.module));
                        }
                        let before = if found.replaces(&member) {
                            Before::BuiltIn
                        } else if !how.called && self.can_be_undefined(place) {
                            Before::Undefined
                        } else {
                            Before::Nothing
                        };
                        if before == Before::Nothing {
                            let text = member_text(read, self.semantic.source_text());
                            let missing = if how.called {
                                format!("{text} is not a function")
                            } else {
                                format!("{text} is undefined")
                            };
                            self.uses.missing.insert(read.property.span.start, missing);
                        }
                        self.uses.calls.insert(
                            place,
                            WrittenCall {
                                function,
                                before,
                                optional: how.optional,
                            },
                        );
                    }
                    _ => {
                        self.uses.erased.insert(place_of(object));
                        self.erased.insert(member);
                    }
                }
            }
        }
    }

    /// Whether the checker's type of the expression at `place` has `undefined`.
    fn can_be_undefined(&self, (start, end): Place) -> bool {
        let Some(facts) = self.facts else {
            return false;
        };
        let kind = |id| facts.types.get(id).map(|ty| &ty.kind);
        match facts.type_id_at(self.path, start, end).and_then(kind) {
            Some(TsTypeKind::Undefined) => true,
            Some(TsTypeKind::Union { members, .. }) => members
                .iter()
                .any(|arm| matches!(kind(*arm), Some(TsTypeKind::Undefined))),
            _ => false,
        }
    }

    /// Record that a value without a type is asked for the member `name`.
    fn read_erased(&mut self, name: &str) {
        let read = self
            .table
            .members
            .keys()
            .filter(|(_, member)| member == name);
        self.erased.extend(read.cloned());
    }

    /// Record that the expression at `span` only asks after `X.prototype.m`.
    fn ask(&mut self, member: &Expression<'_>, span: Span, asked: Asked) -> bool {
        let Some(member) = prototype_member(member, self.semantic) else {
            return false;
        };
        self.ask_member(&member, span, asked)
    }

    /// The same, of `member`. Only one that is not there before the program adds it
    /// is asked after.
    fn ask_member(&mut self, member: &MemberName, span: Span, asked: Asked) -> bool {
        let Some(found) = self.table.members.get(member) else {
            return false;
        };
        if found.function().is_none() || found.replaces(member) {
            return false;
        }
        let function = function_name(member);
        self.asked.insert(function.clone());
        self.uses
            .asks
            .insert((span.start, span.end), (function, asked));
        true
    }

    /// Record what the test `test` asks after.
    fn test(&mut self, test: &Expression<'_>) {
        self.ask(test, test.span(), Asked::Present);
    }
}

/// How a member is used.
#[derive(Debug, Clone, Copy)]
struct How {
    /// Whether it is called, rather than read.
    called: bool,
    /// Whether that is behind a `?.`.
    optional: bool,
}

/// Whether reading `expression` twice is reading it once.
fn reads_only(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::Identifier(_) | Expression::ThisExpression(_) => true,
        Expression::StaticMemberExpression(member) => {
            !member.optional && reads_only(&member.object)
        }
        _ => false,
    }
}

/// What the read of a member finds.
enum Found {
    /// The member of a prototype.
    Member(MemberName),
    /// What the value has by the name when it is read.
    Erased,
}

impl<'a> Visit<'a> for MemberReader<'_, '_, 'a> {
    fn visit_chain_expression(&mut self, chain: &oxc::ast::ast::ChainExpression<'a>) {
        let (member, rest) = match &chain.expression {
            ChainElement::CallExpression(call) if !call.optional => match &call.callee {
                Expression::StaticMemberExpression(member) => (&**member, Some(&call.arguments)),
                _ => return walk::walk_chain_expression(self, chain),
            },
            ChainElement::StaticMemberExpression(member) => (&**member, None),
            _ => return walk::walk_chain_expression(self, chain),
        };
        let name = member.property.name.as_str();
        if member.optional && reads_only(&member.object) {
            let how = How {
                called: rest.is_some(),
                optional: true,
            };
            let place = (chain.span.start, chain.span.end);
            self.used(member, place, how);
        } else if let Some(Found::Member(found)) =
            self.member(&member.object, name, Some(member.property.span.start))
        {
            self.uses.erased.insert(place_of(&member.object));
            self.erased.insert(found);
        } else {
            self.read_erased(name);
        }
        self.visit_expression(&member.object);
        for argument in rest.into_iter().flatten() {
            self.visit_argument(argument);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            walk::walk_call_expression(self, call);
            return;
        };
        self.used(
            member,
            (call.span.start, call.span.end),
            How {
                called: true,
                optional: false,
            },
        );
        self.visit_expression(&member.object);
        self.visit_arguments(&call.arguments);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        let whole = (member.span.start, member.span.end);
        if self.uses.asks.contains_key(&whole) {
            return;
        }
        let name = member.property.name.as_str();
        match built_in_prototype(&member.object, self.semantic) {
            Some(host) => {
                self.erased.insert((host.to_owned(), name.to_owned()));
            }
            None => self.used(
                member,
                whole,
                How {
                    called: false,
                    optional: false,
                },
            ),
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if let Expression::StringLiteral(name) = &member.expression {
            let name = js_str_text(name.value);
            if self.member(&member.object, &name, None).is_some() {
                self.uses.erased.insert(place_of(&member.object));
                self.read_erased(&name);
            }
            walk::walk_computed_member_expression(self, member);
            return;
        }
        // Any name can be behind the key.
        let span = member.object.span();
        let answers = self
            .facts
            .and_then(|facts| facts.type_id_at(self.path, span.start, span.end))
            .map_or(Answers::Unknown, |id| self.answers(id, DEPTH));
        if answers == Answers::Unknown {
            self.erased.extend(self.table.members.keys().cloned());
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_assignment_expression(&mut self, assign: &AssignmentExpression<'a>) {
        if assigned_member(&assign.left, self.semantic).is_some() {
            self.visit_expression(&assign.right);
        } else {
            walk::walk_assignment_expression(self, assign);
        }
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        let asked = match unary.operator {
            UnaryOperator::LogicalNot => self.ask(&unary.argument, unary.span, Asked::Absent),
            UnaryOperator::Typeof => self.ask(&unary.argument, unary.span, Asked::TypeOf),
            _ => false,
        };
        if !asked {
            walk::walk_unary_expression(self, unary);
        }
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        if binary.operator == BinaryOperator::In
            && let Expression::StringLiteral(name) = &binary.left
        {
            let name = js_str_text(name.value);
            match self.member(&binary.right, &name, None) {
                Some(Found::Member(member))
                    if self.ask_member(&member, binary.span, Asked::Present) =>
                {
                    self.visit_expression(&binary.right);
                    return;
                }
                Some(_) => {
                    self.uses.erased.insert(place_of(&binary.right));
                    self.read_erased(&name);
                }
                None => {}
            }
        }
        walk::walk_binary_expression(self, binary);
    }

    fn visit_for_in_statement(&mut self, statement: &oxc::ast::ast::ForInStatement<'a>) {
        let span = statement.right.span();
        let answers = self
            .facts
            .and_then(|facts| facts.type_id_at(self.path, span.start, span.end))
            .map_or(Answers::Unknown, |id| self.answers(id, DEPTH));
        let listed = self.table.members.iter().filter(|(name, member)| {
            let reaches = match &answers {
                Answers::BuiltIn(host) => name.0 == *host || name.0 == "Object",
                Answers::Object => name.0 == "Object",
                Answers::Unknown => true,
                Answers::Nothing => false,
            };
            reaches && member.is_listed(name)
        });
        self.erased.extend(listed.map(|(name, _)| name.clone()));
        walk::walk_for_in_statement(self, statement);
    }

    fn visit_if_statement(&mut self, statement: &oxc::ast::ast::IfStatement<'a>) {
        self.test(&statement.test);
        walk::walk_if_statement(self, statement);
    }

    fn visit_conditional_expression(&mut self, choice: &oxc::ast::ast::ConditionalExpression<'a>) {
        self.test(&choice.test);
        walk::walk_conditional_expression(self, choice);
    }
}

/// Write what `uses` says of `program`; see the module docs.
pub(crate) fn rewrite<'a>(program: &mut Program<'a>, uses: &MemberUses, allocator: &'a Allocator) {
    let mut writer = MemberWriter {
        uses,
        allocator,
        builder: AstBuilder::new(allocator),
        functions: Vec::new(),
    };
    writer.visit_program(program);
    let functions = std::mem::take(&mut writer.functions);
    let imports = imports(&uses.imports, allocator);
    let mut body = ArenaVec::from_iter_in(imports, &allocator);
    body.extend(std::mem::replace(
        &mut program.body,
        ArenaVec::new_in(&allocator),
    ));
    body.extend(functions);
    program.body = body;
}

/// The imports `names` says: each name, by itself, from its specifier.
pub(crate) fn imports<'a>(
    names: &BTreeMap<String, String>,
    allocator: &'a Allocator,
) -> Vec<Statement<'a>> {
    let span = Span::new(0, 0);
    let builder = &AstBuilder::new(allocator);
    let mut statements = Vec::new();
    for (name, from) in names {
        let name = allocator.alloc_str(name);
        let imported = ImportDeclarationSpecifier::ImportSpecifier(ImportSpecifier::boxed(
            span,
            ModuleExportName::new_identifier_name(span, name, builder),
            BindingIdentifier::new(span, name, builder),
            ImportOrExportKind::Value,
            builder,
        ));
        let source = StringLiteral::new(span, allocator.alloc_str(from), None, builder);
        statements.push(Statement::ImportDeclaration(ImportDeclaration::boxed(
            span,
            Some(ArenaVec::from_array_in([imported], &allocator)),
            source,
            None,
            None,
            ImportOrExportKind::Value,
            builder,
        )));
    }
    statements
}

/// The visitor of [`rewrite`]: it writes each node after its children.
struct MemberWriter<'u, 'a> {
    /// What to write.
    uses: &'u MemberUses,
    /// Holds what is written.
    allocator: &'a Allocator,
    /// Builds it.
    builder: AstBuilder<'a>,
    /// The functions to declare.
    functions: Vec<Statement<'a>>,
}

impl<'a> MemberWriter<'_, 'a> {
    /// The call of `callee` with `arguments` at `span`, the callee standing at
    /// `at`.
    fn call(
        &self,
        callee: &str,
        at: Span,
        arguments: ArenaVec<'a, Argument<'a>>,
        span: Span,
    ) -> Expression<'a> {
        let builder = &self.builder;
        let callee = Expression::new_identifier(at, self.allocator.alloc_str(callee), builder);
        let none: Option<ArenaBox<'a, TSTypeParameterInstantiation<'a>>> = None;
        Expression::new_call_expression(span, callee, none, arguments, false, builder)
    }

    /// The call of `marker` for `function` at `span`.
    fn marker(&self, marker: &str, function: &str, span: Span) -> Expression<'a> {
        let name = Expression::new_string_literal(
            span,
            self.allocator.alloc_str(function),
            None,
            &self.builder,
        );
        let arguments = ArenaVec::from_array_in([Argument::from(name)], &self.allocator);
        self.call(marker, span, arguments, span)
    }

    /// What asking after `function` becomes.
    fn asked(&self, function: &str, asked: Asked, span: Span) -> Expression<'a> {
        let builder = &self.builder;
        let present = self.marker(INSTALLED, function, span);
        let text = |text| Expression::new_string_literal(span, text, None, builder);
        match asked {
            Asked::Present => present,
            Asked::Absent => {
                Expression::new_unary_expression(span, UnaryOperator::LogicalNot, present, builder)
            }
            Asked::TypeOf => Expression::new_conditional_expression(
                span,
                present,
                text("function"),
                text("undefined"),
                builder,
            ),
        }
    }

    /// Write `expression`, the use of a member, as the call `call` of its function.
    fn write_call(&self, expression: &mut Expression<'a>, call: &WrittenCall) {
        let span = expression.span();
        let Some((member, rest)) = used_member(expression) else {
            return;
        };
        let builder = &self.builder;
        let property = member.property.span;
        let mut object = member.object.clone_in(self.allocator);
        if call.optional {
            object = Expression::new_ts_non_null_expression(object.span(), object, builder);
        }
        let mut arguments = ArenaVec::new_in(&self.allocator);
        arguments.push(Argument::from(object));
        for argument in rest.into_iter().flatten() {
            arguments.push(argument.clone_in(self.allocator));
        }
        let mut written = self.call(&call.function, property, arguments, span);
        let original = match call.before {
            Before::Nothing => None,
            Before::Undefined => Some(Expression::new_identifier(property, "undefined", builder)),
            Before::BuiltIn => Some(expression.clone_in(self.allocator)),
        };
        if let Some(original) = original {
            let test = self.marker(INSTALLED, &call.function, property);
            written =
                Expression::new_conditional_expression(span, test, written, original, builder);
        }
        if call.optional
            && let Some((asked, _)) = used_member(expression)
        {
            let absent = Expression::new_binary_expression(
                property,
                asked.object.clone_in(self.allocator),
                BinaryOperator::Equality,
                Expression::new_null_literal(property, builder),
                builder,
            );
            let nothing = Expression::new_identifier(property, "undefined", builder);
            written =
                Expression::new_conditional_expression(span, absent, nothing, written, builder);
        }
        *expression = written;
    }

    /// Declare the function of `site` and give what stands in its place: the
    /// marker, and the assignment to the prototype object where something reads
    /// it there.
    fn hoist(&mut self, whole: &mut Expression<'a>, name: &str, site: &WrittenSite) {
        let span = whole.span();
        let Some(slot) = function_slot(whole) else {
            return;
        };
        let mut function =
            std::mem::replace(slot, Expression::new_null_literal(span, &self.builder));
        let Some(written) = function_of(&mut function) else {
            return;
        };
        let mut declared = written.take_in(&self.allocator);
        let declaration = site
            .declared
            .as_ref()
            .and_then(|text| declared_signature(text, self.allocator));
        let shape = PassedParameters::of(&declared.params);
        self.take_receiver(&mut declared, &site.member.0, declaration);
        declared.r#type = FunctionType::FunctionDeclaration;
        declared.id = Some(BindingIdentifier::new(
            declared.span,
            self.allocator.alloc_str(name),
            &self.builder,
        ));
        let declared =
            Declaration::FunctionDeclaration(ArenaBox::new_in(declared, &self.allocator));
        self.functions
            .push(Statement::ExportDeclaration(ExportDeclaration::boxed(
                span,
                declared,
                &self.builder,
            )));
        let mut marker = self.marker(INSTALL, name, span);
        if site.erased {
            if let Some(value) = function_slot(whole) {
                *value = self.adapter(name, shape, span);
            }
            let change = if matches!(site.change, Change::Filled(_)) {
                self.added(whole, site)
            } else {
                self.change_object(whole, site);
                whole.take_in(&self.allocator)
            };
            marker = Expression::new_sequence_expression(
                span,
                ArenaVec::from_array_in([marker, change], &self.allocator),
                &self.builder,
            );
        }
        if matches!(site.change, Change::Filled(_)) {
            let present = self.marker(INSTALLED, name, span);
            let or = LogicalOperator::Or;
            marker = Expression::new_logical_expression(span, present, or, marker, &self.builder);
        }
        *whole = marker;
    }

    /// Give the prototype object the member that `whole`, the assignment or
    /// definition of `site`, gives it.
    fn added(&self, whole: &mut Expression<'a>, site: &WrittenSite) -> Expression<'a> {
        let span = whole.span();
        let builder = &self.builder;
        let value = function_slot(whole).map_or_else(
            || Expression::new_null_literal(span, builder),
            |slot| slot.take_in(&self.allocator),
        );
        let listed = Expression::new_boolean_literal(span, site.listed, builder);
        let [host, member] = self.names(site, span);
        let arguments = [host, member, Argument::from(value), Argument::from(listed)];
        let arguments = ArenaVec::from_array_in(arguments, &self.allocator);
        self.call(ADD, span, arguments, span)
    }

    /// The built-in and the member of `site`, as arguments.
    fn names(&self, site: &WrittenSite, span: Span) -> [Argument<'a>; 2] {
        [&site.member.0, &site.member.1].map(|text| {
            let text = self.allocator.alloc_str(text);
            Argument::from(Expression::new_string_literal(
                span,
                text,
                None,
                &self.builder,
            ))
        })
    }

    /// Write `whole`, the place of `site`, as what it does to the prototype
    /// object.
    fn change_object(&self, whole: &mut Expression<'a>, site: &WrittenSite) {
        let span = whole.span();
        match site.change {
            Change::Assigned => *whole = self.added(whole, site),
            // Its value is the prototype.
            Change::Defined(_) if site.statement => *whole = self.added(whole, site),
            Change::Filled(operator) => {
                let Some(read) = self.assigned_place(whole) else {
                    return;
                };
                let added = self.added(whole, site);
                *whole =
                    Expression::new_logical_expression(span, read, operator, added, &self.builder);
            }
            Change::Deleted => {
                let arguments = ArenaVec::from_array_in(self.names(site, span), &self.allocator);
                *whole = self.call(REMOVE, span, arguments, span);
            }
            Change::Defined(_) | Change::Other => {}
        }
    }

    /// The read of what the assignment `whole` writes.
    fn assigned_place(&self, whole: &Expression<'a>) -> Option<Expression<'a>> {
        let Expression::AssignmentExpression(assign) = whole else {
            return None;
        };
        let builder = &self.builder;
        match &assign.left {
            AssignmentTarget::StaticMemberExpression(member) => {
                Some(Expression::new_static_member_expression(
                    member.span,
                    member.object.clone_in(self.allocator),
                    member.property.clone_in(self.allocator),
                    false,
                    builder,
                ))
            }
            AssignmentTarget::ComputedMemberExpression(member) => {
                Some(Expression::new_computed_member_expression(
                    member.span,
                    member.object.clone_in(self.allocator),
                    member.expression.clone_in(self.allocator),
                    false,
                    builder,
                ))
            }
            _ => None,
        }
    }

    /// `function (this: any, a: any) { return f(this, a) }`, of the parameters
    /// `shape`: what the prototype object holds.
    fn adapter(&self, function: &str, shape: PassedParameters, span: Span) -> Expression<'a> {
        let mut parameters = String::new();
        let mut given = String::new();
        for index in 0..shape.count {
            let default = if index < shape.length {
                ""
            } else {
                " = undefined"
            };
            let name = format!(", argument{index}");
            parameters.extend([name.as_str(), ": any", default]);
            given.push_str(&name);
        }
        if shape.rest {
            parameters.push_str(", ...rest: any[]");
            given.push_str(", ...rest");
        }
        let text = format!("(function (this: any{parameters}) {{ return callee(this{given}); }})");
        let mut parsed = parse(&text, self.allocator);
        Placed(Span::empty(0)).visit_program(&mut parsed);
        Renamed {
            from: "callee",
            to: self.allocator.alloc_str(function),
        }
        .visit_program(&mut parsed);
        match parsed.body.into_iter().next() {
            Some(Statement::ExpressionStatement(mut statement)) => {
                statement.expression.take_in(&self.allocator)
            }
            _ => Expression::new_null_literal(span, &self.builder),
        }
    }

    /// Make the `this` of `function`, a member of `host`, its first parameter,
    /// and take the types its declaration gives.
    fn take_receiver(
        &self,
        function: &mut Function<'a>,
        host: &str,
        declaration: Option<Signature<'a>>,
    ) {
        let builder = &self.builder;
        let span = Span::new(0, 0);
        let mut names = Names::default();
        walk::walk_function(&mut names, function, ScopeFlags::Function);
        let mut receiver = "receiver".to_owned();
        while names.0.contains(&receiver) {
            receiver.push('_');
        }
        let receiver = self.allocator.alloc_str(&receiver);
        let mut written = Receiver {
            name: receiver,
            builder: AstBuilder::new(self.allocator),
        };
        // A default can read it too.
        written.visit_formal_parameters(&mut function.params);
        if let Some(body) = &mut function.body {
            written.visit_function_body(body);
        }
        let given = function
            .this_param
            .take()
            .and_then(|this| this.unbox().type_annotation);
        let receiver_type = match (&given, &declaration) {
            (Some(given), _) => given.type_annotation.clone_in(self.allocator),
            (None, Some(signature)) if function.type_parameters.is_none() => {
                signature.receiver(host, builder, self.allocator)
            }
            (None, _) => primitive(host, span, builder)
                .unwrap_or_else(|| TSType::new_ts_any_keyword(span, builder)),
        };
        if let Some(signature) = declaration {
            let is_stated = given.is_some() || function.type_parameters.is_some();
            signature.complete(function, &receiver_type, is_stated, self.allocator);
        }
        let annotation =
            given.or_else(|| Some(TSTypeAnnotation::boxed(span, receiver_type, builder)));
        let binding = BindingPattern::new_binding_identifier(span, receiver, builder);
        let parameter = FormalParameter::new(
            span,
            ArenaVec::new_in(&self.allocator),
            binding,
            annotation,
            None::<ArenaBox<'a, Expression<'a>>>,
            false,
            None,
            false,
            false,
            builder,
        );
        function.params.items.insert(0, parameter);
    }
}

/// The parameters a function that only passes its arguments on has.
#[derive(Debug, Clone, Copy)]
struct PassedParameters {
    /// How many there are, the rest parameter left out.
    count: usize,
    /// How many the function's `length` counts.
    length: usize,
    /// Whether there is a rest parameter.
    rest: bool,
}

impl PassedParameters {
    /// Those `parameters` need.
    fn of(parameters: &FormalParameters<'_>) -> Self {
        let has_default = |parameter: &FormalParameter<'_>| parameter.initializer.is_some();
        let count = parameters.items.len();
        Self {
            count,
            length: parameters
                .items
                .iter()
                .position(has_default)
                .unwrap_or(count),
            rest: parameters.rest.is_some(),
        }
    }
}

/// The member `expression` reads or calls, and what it is called with.
fn used_member<'e, 'a>(
    expression: &'e Expression<'a>,
) -> Option<(
    &'e StaticMemberExpression<'a>,
    Option<&'e ArenaVec<'a, Argument<'a>>>,
)> {
    let call = match expression {
        Expression::StaticMemberExpression(member) => return Some((member, None)),
        Expression::CallExpression(call) => call,
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(member) => return Some((member, None)),
            ChainElement::CallExpression(call) => call,
            _ => return None,
        },
        _ => return None,
    };
    match &call.callee {
        Expression::StaticMemberExpression(member) => Some((member, Some(&call.arguments))),
        _ => None,
    }
}

/// The type of a value whose prototype is that of `host`, when it is a
/// primitive.
fn primitive<'a>(host: &str, span: Span, builder: &AstBuilder<'a>) -> Option<TSType<'a>> {
    Some(match host {
        "String" => TSType::new_ts_string_keyword(span, builder),
        "Number" => TSType::new_ts_number_keyword(span, builder),
        "Boolean" => TSType::new_ts_boolean_keyword(span, builder),
        "BigInt" => TSType::new_ts_big_int_keyword(span, builder),
        "Symbol" => TSType::new_ts_symbol_keyword(span, builder),
        _ => return None,
    })
}

/// Where the assignment or definition `whole` has the function.
fn function_slot<'e, 'a>(whole: &'e mut Expression<'a>) -> Option<&'e mut Expression<'a>> {
    match whole {
        Expression::AssignmentExpression(assign) => Some(&mut assign.right),
        Expression::CallExpression(call) => {
            let Some(Argument::ObjectExpression(descriptor)) = call.arguments.get_mut(2) else {
                return None;
            };
            descriptor
                .properties
                .iter_mut()
                .find_map(|property| match property {
                    ObjectPropertyKind::ObjectProperty(property)
                        if matches!(
                            property.key.static_name().map(static_name_text).as_deref(),
                            Some("value" | "get")
                        ) =>
                    {
                        Some(&mut property.value)
                    }
                    _ => None,
                })
        }
        _ => None,
    }
}

/// The function `value` is.
fn function_of<'e, 'a>(value: &'e mut Expression<'a>) -> Option<&'e mut Function<'a>> {
    match value.get_inner_expression_mut() {
        Expression::FunctionExpression(function) => Some(function),
        _ => None,
    }
}

/// `text`, parsed.
pub(crate) fn parse<'a>(text: &str, allocator: &'a Allocator) -> Program<'a> {
    let source = SourceType::default().with_typescript(true);
    Parser::new(allocator, allocator.alloc_str(text), source)
        .parse()
        .program
}

/// How an interface of the program declares a member.
struct Signature<'a> {
    /// The type parameters of the interface.
    interface: Option<ArenaBox<'a, TSTypeParameterDeclaration<'a>>>,
    /// The type parameters of the member.
    own: Option<ArenaBox<'a, TSTypeParameterDeclaration<'a>>>,
    /// Its parameters.
    parameters: ArenaBox<'a, FormalParameters<'a>>,
    /// What it returns.
    returns: Option<ArenaBox<'a, TSTypeAnnotation<'a>>>,
}

/// The member the interface `text` declares.
fn declared_signature<'a>(text: &str, allocator: &'a Allocator) -> Option<Signature<'a>> {
    let program = parse(text, allocator);
    let Some(Statement::TSInterfaceDeclaration(interface)) = program.body.into_iter().next() else {
        return None;
    };
    let mut interface = interface.unbox();
    let builder = AstBuilder::new(allocator);
    let (own, parameters, returns) = match interface.body.body.pop()? {
        TSSignature::TSMethodSignature(method) => {
            let TSMethodSignature {
                type_parameters,
                params,
                return_type,
                ..
            } = method.unbox();
            (type_parameters, params, return_type)
        }
        TSSignature::TSPropertySignature(property) => {
            let annotation = property.unbox().type_annotation?;
            match annotation.unbox().type_annotation {
                TSType::TSFunctionType(function) => {
                    let function = function.unbox();
                    (
                        function.type_parameters,
                        function.params,
                        Some(function.return_type),
                    )
                }
                // What a getter gives.
                other => {
                    let span = Span::new(0, 0);
                    let none = ArenaVec::new_in(&allocator);
                    let kind = oxc::ast::ast::FormalParameterKind::FormalParameter;
                    let parameters = FormalParameters::boxed(
                        span,
                        kind,
                        none,
                        None::<ArenaBox<'a, oxc::ast::ast::FormalParameterRest<'a>>>,
                        &builder,
                    );
                    let returns = TSTypeAnnotation::boxed(span, other, &builder);
                    (None, parameters, Some(returns))
                }
            }
        }
        _ => return None,
    };
    Some(Signature {
        interface: interface.type_parameters.take(),
        own,
        parameters,
        returns,
    })
}

impl<'a> Signature<'a> {
    /// The type of the receiver: the interface, at its own parameters.
    fn receiver(
        &self,
        host: &str,
        builder: &AstBuilder<'a>,
        allocator: &'a Allocator,
    ) -> TSType<'a> {
        let span = Span::new(0, 0);
        if let Some(primitive) = primitive(host, span, builder) {
            return primitive;
        }
        if host == "Object" {
            return TSType::new_ts_any_keyword(span, builder);
        }
        let arguments = self.interface.as_ref().map(|parameters| {
            let names = parameters
                .params
                .iter()
                .map(|parameter| named_type(parameter.name.name.as_str(), builder, allocator));
            TSTypeParameterInstantiation::boxed(
                span,
                ArenaVec::from_iter_in(names, &allocator),
                builder,
            )
        });
        let name = TSTypeName::new_identifier_reference(span, allocator.alloc_str(host), builder);
        TSType::new_ts_type_reference(span, name, arguments, builder)
    }

    /// Put what was parsed from another text at `start`, where the function it is
    /// for starts. No type is looked up there, and the type parameters belong to
    /// that function: their place says whose they are
    /// (`crate::lowering::type_param_owners`).
    fn place(&mut self, start: u32) {
        let mut placed = Placed(Span::empty(start));
        for parameters in [&mut self.interface, &mut self.own].into_iter().flatten() {
            placed.visit_ts_type_parameter_declaration(parameters);
        }
        placed.visit_formal_parameters(&mut self.parameters);
        if let Some(returns) = &mut self.returns {
            placed.visit_ts_type_annotation(returns);
        }
    }

    /// Give `function` the types it does not state. `receiver` is the type of its
    /// receiver, which it states itself, or by its type parameters, if `is_stated`.
    ///
    /// The interface and the function each name their type parameters: those of
    /// the interface are what `receiver` has in their place, and those of the
    /// member are the function's, in order.
    fn complete(
        mut self,
        function: &mut Function<'a>,
        receiver: &TSType<'a>,
        is_stated: bool,
        allocator: &'a Allocator,
    ) {
        self.place(function.span.start);
        let mut stated = StatedTypes {
            types: HashMap::new(),
            receiver,
            allocator,
        };
        let mut added = None;
        match self.interface.take() {
            Some(interface) if is_stated => {
                stated.state(&interface, &type_arguments(receiver));
            }
            interface => added = interface,
        }
        match (&mut function.type_parameters, self.own.take()) {
            (Some(written), Some(own)) => {
                let builder = AstBuilder::new(allocator);
                let written: Vec<_> = written
                    .params
                    .iter()
                    .map(|parameter| named_type(parameter.name.name.as_str(), &builder, allocator))
                    .collect();
                stated.state(&own, &written.iter().collect::<Vec<_>>());
            }
            (None, Some(own)) => match &mut added {
                Some(all) => all.params.extend(own.unbox().params),
                None => added = Some(own),
            },
            (_, None) => {}
        }
        if let Some(mut added) = added {
            stated.visit_ts_type_parameter_declaration(&mut added);
            match &mut function.type_parameters {
                Some(written) => written.params.extend(added.unbox().params),
                None => function.type_parameters = Some(added),
            }
        }
        stated.visit_formal_parameters(&mut self.parameters);
        if let Some(returns) = &mut self.returns {
            stated.visit_ts_type_annotation(returns);
        }
        let has_rest = function.params.rest.is_some();
        let parameters = self.parameters.unbox();
        if let Some(rest) = &mut function.params.rest
            && rest.type_annotation.is_none()
            && let Some(declared) = parameters.rest
        {
            rest.type_annotation = declared.unbox().type_annotation;
        }
        for (index, declared) in parameters.items.into_iter().enumerate() {
            match function.params.items.get_mut(index) {
                Some(parameter) if parameter.type_annotation.is_none() => {
                    parameter.type_annotation = declared.type_annotation;
                    parameter.optional |= declared.optional && parameter.initializer.is_none();
                }
                Some(_) => {}
                // A call passes it all the same.
                None if !has_rest => {
                    function.params.items.push(declared);
                }
                None => {}
            }
        }
        if function.return_type.is_none() {
            function.return_type = self.returns;
        }
    }
}

/// The arguments `ty` gives the type it names.
fn type_arguments<'e, 'a>(ty: &'e TSType<'a>) -> Vec<&'e TSType<'a>> {
    match ty {
        TSType::TSArrayType(array) => vec![&array.element_type],
        TSType::TSTypeReference(reference) => reference
            .type_arguments
            .iter()
            .flat_map(|arguments| &arguments.params)
            .collect(),
        _ => Vec::new(),
    }
}

/// The type `name`.
fn named_type<'a>(name: &str, builder: &AstBuilder<'a>, allocator: &'a Allocator) -> TSType<'a> {
    let span = Span::new(0, 0);
    let none: Option<ArenaBox<'a, TSTypeParameterInstantiation<'a>>> = None;
    let name = TSTypeName::new_identifier_reference(span, allocator.alloc_str(name), builder);
    TSType::new_ts_type_reference(span, name, none, builder)
}

/// Writes the types that type parameters stand for.
struct StatedTypes<'e, 'a> {
    /// The type of each.
    types: HashMap<String, TSType<'a>>,
    /// The type of the receiver, which a declaration calls `this`.
    receiver: &'e TSType<'a>,
    /// Holds what is written.
    allocator: &'a Allocator,
}

impl<'a> StatedTypes<'_, 'a> {
    /// State that `parameters` are `types`, or anything where the two differ in
    /// number.
    fn state(&mut self, parameters: &TSTypeParameterDeclaration<'a>, types: &[&TSType<'a>]) {
        let builder = AstBuilder::new(self.allocator);
        for (index, parameter) in parameters.params.iter().enumerate() {
            let ty = types
                .get(index)
                .filter(|_| types.len() == parameters.params.len())
                .map_or_else(
                    || TSType::new_ts_any_keyword(Span::new(0, 0), &builder),
                    |ty| ty.clone_in(self.allocator),
                );
            self.types.insert(parameter.name.name.to_string(), ty);
        }
    }
}

impl<'a> VisitMut<'a> for StatedTypes<'_, 'a> {
    fn visit_ts_type(&mut self, ty: &mut TSType<'a>) {
        if matches!(ty, TSType::TSThisType(_)) {
            *ty = self.receiver.clone_in(self.allocator);
            return;
        }
        if let TSType::TSTypeReference(reference) = ty
            && let TSTypeName::IdentifierReference(name) = &reference.type_name
            && let Some(stated) = self.types.get(name.name.as_str())
        {
            *ty = stated.clone_in(self.allocator);
            return;
        }
        walk_mut::walk_ts_type(self, ty);
    }
}

/// Puts all it visits in one place.
pub(crate) struct Placed(pub(crate) Span);

impl VisitMut<'_> for Placed {
    fn visit_span(&mut self, span: &mut Span) {
        *span = self.0;
    }
}

/// Writes the name `to` for `from`.
struct Renamed<'a> {
    /// The name replaced.
    from: &'static str,
    /// The one written.
    to: &'a str,
}

impl<'a> VisitMut<'a> for Renamed<'a> {
    fn visit_identifier_reference(&mut self, name: &mut oxc::ast::ast::IdentifierReference<'a>) {
        if name.name == self.from {
            name.name = self.to.into();
        }
    }
}

/// Every name a function writes.
#[derive(Default)]
struct Names(HashSet<String>);

impl<'a> Visit<'a> for Names {
    fn visit_identifier_reference(&mut self, name: &oxc::ast::ast::IdentifierReference<'a>) {
        self.0.insert(name.name.to_string());
    }

    fn visit_binding_identifier(&mut self, name: &BindingIdentifier<'a>) {
        self.0.insert(name.name.to_string());
    }
}

/// Writes `this` as the parameter that has it.
struct Receiver<'a> {
    /// The parameter.
    name: &'a str,
    /// Builds its reads.
    builder: AstBuilder<'a>,
}

impl<'a> VisitMut<'a> for Receiver<'a> {
    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        if let Expression::ThisExpression(this) = expression {
            *expression = Expression::new_identifier(this.span, self.name, &self.builder);
        } else {
            walk_mut::walk_expression(self, expression);
        }
    }

    // Each has a `this` of its own.
    fn visit_function(&mut self, _: &mut Function<'a>, _: ScopeFlags) {}

    fn visit_class(&mut self, _: &mut Class<'a>) {}
}

impl<'a> VisitMut<'a> for MemberWriter<'_, 'a> {
    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        let span = expression.span();
        let place = (span.start, span.end);
        if let Some((function, asked)) = self.uses.asks.get(&place) {
            *expression = self.asked(function, *asked, span);
            return;
        }
        walk_mut::walk_expression(self, expression);
        if let Some(site) = self.uses.sites.get(&place) {
            match &site.function {
                Some(function) => self.hoist(expression, function, site),
                None => self.change_object(expression, site),
            }
            return;
        }
        if let Some(call) = self.uses.calls.get(&place) {
            self.write_call(expression, call);
        }
        if self.uses.erased.contains(&place) {
            let object = expression.take_in(&self.allocator);
            let any = TSType::new_ts_any_keyword(Span::new(0, 0), &self.builder);
            *expression = Expression::new_ts_as_expression(span, object, any, &self.builder);
        }
    }
}
