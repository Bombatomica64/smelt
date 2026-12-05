//! Arrow-valued class fields that lower as methods.
//!
//! `json = <T>(value: T) => …` on a class gives every instance its own
//! function, bound to the instance. A hand port writes it as a method
//! (`fn json<T>(&self, value: T)`), and so does Smelt when the program can
//! never observe the difference: decision F of
//! `docs/design/decisions-2026-12.md` records the problem, the options and the
//! guarantees. The other spelling stores a per-instance `Rc<dyn Fn>` closure,
//! which cannot be generic (`T` erases) and costs an allocation per field per
//! instance.
//!
//! The field and a method differ in what a program can do to the property:
//! the field is an OWN, WRITABLE property. So the rule asks the whole program,
//! before any module is lowered, whether anything could write the property of
//! an instance. A field qualifies when all of these hold:
//!
//! * it is an instance field of a module-level class declaration, named by an
//!   identifier, with no `?`, `!`, `declare`, decorator or `accessor`, whose
//!   initializer is an arrow function that reads neither `arguments` nor
//!   `new.target` (an arrow takes both from the constructor, a method from its
//!   own call);
//! * no other class of its hierarchy (ancestor or descendant) declares an
//!   instance member of that name, so the method neither overrides nor is
//!   overridden where the field would shadow;
//! * nothing writes or deletes a property of that name on a value that may be
//!   an instance: an assignment target (`x.json = …`, `x["json"] += …`, a
//!   destructuring or `for (x.json of …)` target), a `delete`, or
//!   `Object.assign` / `Object.defineProperty` / `Object.defineProperties` /
//!   `Reflect.set` / `Reflect.defineProperty` / `Reflect.deleteProperty` on
//!   such a value. A computed key whose type is not a set of string literals
//!   writes every name. "May be an instance" is decided by the checker's type
//!   of the receiver: an instance of a class of the hierarchy, the polymorphic
//!   `this`, `any`, `unknown`, `object`, an interface, a library type, an
//!   object type, or a type parameter all may; a primitive, an array, a tuple
//!   or an instance of an unrelated class of the program may not.
//!
//! Without checker facts nothing qualifies, and every field keeps today's
//! spelling. The rewrite itself ([`rewrite_own_method_fields`]) turns each
//! qualifying `PropertyDefinition` into a `MethodDefinition` before the module
//! is lowered, so the method takes the whole method pipeline (generic
//! parameters, `this` as the receiver, checker types at the arrow's own spans).

use std::collections::{HashMap, HashSet};

use oxc::allocator::{Allocator, Box as ArenaBox, Vec as ArenaVec};
use oxc::ast::builder::AstBuilder;
use oxc::ast::ast::{
    ArrowFunctionBody, AssignmentTarget, Class, ClassElement, Declaration, Expression,
    ExportDefaultDeclarationKind, FunctionBody, FunctionType, MethodDefinition, MethodDefinitionKind, MethodDefinitionType,
    Program, PropertyDefinition, PropertyDefinitionType, PropertyKey, SimpleAssignmentTarget,
    Statement,
};
use oxc::syntax::operator::UnaryOperator;
use oxc::ast_visit::{Visit, walk};
use oxc::parser::{ParseOptions, Parser};
use oxc::span::{GetSpan, SourceType};
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

/// The qualifying fields of a crate, by source path and the start offset of
/// their `PropertyDefinition`, plus the member names each class lowers as
/// own-property methods.
#[derive(Debug, Default, Clone)]
pub struct OwnMethodFields {
    /// Path -> start offsets of qualifying field declarations.
    by_path: HashMap<String, HashSet<u32>>,
}

impl OwnMethodFields {
    /// Whether the field declared at `start` in `path` lowers as a method.
    #[must_use]
    pub fn contains(&self, path: &str, start: u32) -> bool {
        self.by_path
            .get(path)
            .is_some_and(|starts| starts.contains(&start))
    }

    /// Whether any field of `path` lowers as a method.
    #[must_use]
    pub fn has_path(&self, path: &str) -> bool {
        self.by_path.contains_key(path)
    }

    /// The number of qualifying fields across the crate.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_path.values().map(HashSet::len).sum()
    }

    /// Whether no field qualifies.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }
}

/// A class's identity: the location of its declaration as the checker
/// reports it (`TsSymbolRef::declaration`), the same for the declaration
/// itself and every instance type.
type ClassKey = (String, u32);

/// One class declaration of the program.
struct ClassFacts {
    /// Its identity.
    key: ClassKey,
    /// Its base class, as the checker names it.
    base: Option<ClassKey>,
    /// Whether it extends a value the checker names no class for (a mixin's
    /// `class extends Base` over a type parameter): it may extend any class.
    base_unknown: bool,
    /// Every instance member name it declares (fields, methods, accessors,
    /// parameter properties).
    members: Vec<String>,
    /// Candidate fields: name and the start of the declaration, in `path`.
    candidates: Vec<(String, u32)>,
    /// The source path the class is declared in.
    path: String,
}

/// Which values a written receiver may be.
#[derive(Debug, Clone)]
enum Receiver {
    /// Possibly an instance of any class.
    Open,
    /// Only instances of these classes (an empty list: no class instance).
    Classes(Vec<ClassKey>),
}

/// One property write the program performs.
struct Write {
    /// The property written, or `None` for any name.
    name: Option<String>,
    /// What the written object may be.
    receiver: Receiver,
}

/// Decides which arrow-valued fields of `sources` (path, text) lower as
/// methods; see the module documentation for the rule.
#[must_use]
pub fn analyze_own_method_fields(
    sources: &[(&str, &str)],
    facts: Option<&TsTypeFacts>,
) -> OwnMethodFields {
    let Some(facts) = facts else {
        return OwnMethodFields::default();
    };
    let mut classes = Vec::new();
    let mut writes = Vec::new();
    for (path, text) in sources {
        if !facts.has_file(path) || is_declaration_path(path) {
            continue;
        }
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, text, SourceType::default().with_typescript(true))
            .with_options(ParseOptions::default())
            .parse();
        if !parsed.diagnostics.is_empty() {
            continue;
        }
        collect_classes(&parsed.program, path, facts, &mut classes);
        let mut collector = WriteCollector {
            facts,
            path,
            writes: &mut writes,
        };
        collector.visit_program(&parsed.program);
    }
    decide(&classes, &writes)
}

/// Whether `path` is a declaration file (no classes to rewrite, no writes).
fn is_declaration_path(path: &str) -> bool {
    path.ends_with(".d.ts") || path.ends_with(".d.mts") || path.ends_with(".d.cts")
}

/// The qualifying fields among `classes`, given every write of the program.
fn decide(classes: &[ClassFacts], writes: &[Write]) -> OwnMethodFields {
    let by_key: HashMap<&ClassKey, &ClassFacts> = classes.iter().map(|class| (&class.key, class)).collect();
    let mut result = OwnMethodFields::default();
    for class in classes {
        if class.candidates.is_empty() {
            continue;
        }
        let hierarchy = hierarchy_of(class, classes, &by_key);
        for (name, start) in &class.candidates {
            let declared_elsewhere = classes
                .iter()
                .filter(|other| other.key != class.key)
                .filter(|other| other.base_unknown || hierarchy.contains(&other.key))
                .any(|other| other.members.iter().any(|member| member == name));
            let declared_twice = class.members.iter().filter(|member| *member == name).count() > 1;
            let written = writes.iter().any(|write| {
                write.name.as_ref().is_none_or(|written| written == name)
                    && match &write.receiver {
                        Receiver::Open => true,
                        // A declared type that is no class of the program (an
                        // interface, a library type) may hold any instance.
                        Receiver::Classes(keys) => keys
                            .iter()
                            .any(|key| hierarchy.contains(key) || !by_key.contains_key(key)),
                    }
            });
            if !declared_elsewhere && !declared_twice && !written {
                result
                    .by_path
                    .entry(class.path.clone())
                    .or_default()
                    .insert(*start);
            }
        }
    }
    result
}

/// `class` with its ancestors and descendants among `classes`.
fn hierarchy_of(
    class: &ClassFacts,
    classes: &[ClassFacts],
    by_key: &HashMap<&ClassKey, &ClassFacts>,
) -> HashSet<ClassKey> {
    let mut hierarchy = HashSet::from([class.key.clone()]);
    let mut ancestor = class.base.clone();
    while let Some(key) = ancestor {
        if !hierarchy.insert(key.clone()) {
            break;
        }
        ancestor = by_key.get(&key).and_then(|base| base.base.clone());
    }
    // Descendants: repeat until no class whose base is in the set is added.
    loop {
        let before = hierarchy.len();
        for other in classes {
            if other
                .base
                .as_ref()
                .is_some_and(|base| hierarchy.contains(base))
                && is_descendant(other, &class.key, by_key)
            {
                hierarchy.insert(other.key.clone());
            }
        }
        if hierarchy.len() == before {
            break;
        }
    }
    hierarchy
}

/// Whether `class` derives (directly or not) from `ancestor`.
fn is_descendant(
    class: &ClassFacts,
    ancestor: &ClassKey,
    by_key: &HashMap<&ClassKey, &ClassFacts>,
) -> bool {
    let mut seen = HashSet::new();
    let mut base = class.base.clone();
    while let Some(key) = base {
        if &key == ancestor {
            return true;
        }
        if !seen.insert(key.clone()) {
            return false;
        }
        base = by_key.get(&key).and_then(|parent| parent.base.clone());
    }
    false
}

/// The class key the checker gives the declaration named at `span` (a class
/// name, or the expression a heritage clause extends).
fn class_key_at(facts: &TsTypeFacts, path: &str, start: u32, end: u32) -> Option<ClassKey> {
    let ty = facts.type_at(path, start, end)?;
    let symbol = match &ty.kind {
        TsTypeKind::Named { symbol, .. } => symbol,
        TsTypeKind::Object(object) => object.symbol.as_ref()?,
        _ => return None,
    };
    let declaration = symbol.declaration.as_ref()?;
    Some((declaration.file.clone(), declaration.start))
}

/// Records every class of `program`, at any depth: module-level class
/// declarations hold the candidates, every class (a nested declaration, a
/// class expression, a mixin's `class extends Base`) may extend one.
fn collect_classes(
    program: &Program<'_>,
    path: &str,
    facts: &TsTypeFacts,
    classes: &mut Vec<ClassFacts>,
) {
    let mut top_level = HashSet::new();
    for statement in &program.body {
        let class = match statement {
            Statement::ClassDeclaration(class) => class,
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::ClassDeclaration(class) => class,
                _ => continue,
            },
            Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                ExportDefaultDeclarationKind::ClassDeclaration(class) => class,
                _ => continue,
            },
            _ => continue,
        };
        top_level.insert(class.span.start);
    }
    let mut collector = ClassCollector {
        facts,
        path,
        top_level: &top_level,
        classes,
    };
    collector.visit_program(program);
}

/// Visits every class of a module (see [`collect_classes`]).
struct ClassCollector<'facts, 'out> {
    /// The checker's types.
    facts: &'facts TsTypeFacts,
    /// The module's path in the facts.
    path: &'out str,
    /// Start offsets of the module-level class declarations.
    top_level: &'out HashSet<u32>,
    /// Where classes go.
    classes: &'out mut Vec<ClassFacts>,
}

impl<'a> Visit<'a> for ClassCollector<'_, '_> {
    /// Records the class, then its nested classes.
    fn visit_class(&mut self, class: &Class<'a>) {
        let top_level = self.top_level.contains(&class.span.start);
        self.classes
            .push(class_facts(class, self.path, self.facts, top_level));
        walk::walk_class(self, class);
    }
}

/// The facts of one class. A class the checker does not name is keyed by its
/// own position; only a module-level one keeps candidates.
fn class_facts(class: &Class<'_>, path: &str, facts: &TsTypeFacts, top_level: bool) -> ClassFacts {
    let named = class
        .id
        .as_ref()
        .and_then(|id| class_key_at(facts, path, id.span.start, id.span.end));
    let top_level = top_level && named.is_some();
    let key = named.unwrap_or_else(|| (format!("{path}#anonymous"), class.span.start));
    let base = class.heritage.as_ref().map(|heritage| {
        let span = heritage.expression.span();
        class_key_at(facts, path, span.start, span.end)
    });
    let mut members = Vec::new();
    let mut candidates = Vec::new();
    for element in &class.body.body {
        match element {
            ClassElement::PropertyDefinition(property) if !property.r#static => {
                let Some(name) = property_name(&property.key) else {
                    continue;
                };
                if top_level && qualifies(property, facts, path) {
                    candidates.push((name.clone(), property.span.start));
                }
                members.push(name);
            }
            ClassElement::MethodDefinition(method) if !method.r#static => {
                if method.kind == MethodDefinitionKind::Constructor {
                    for param in &method.value.params.items {
                        if param.accessibility.is_some() || param.readonly {
                            if let Some(name) = param.pattern.get_identifier_name() {
                                members.push(name.to_string());
                            }
                        }
                    }
                } else if let Some(name) = property_name(&method.key) {
                    members.push(name);
                }
            }
            ClassElement::AccessorProperty(accessor) if !accessor.r#static => {
                if let Some(name) = property_name(&accessor.key) {
                    members.push(name);
                }
            }
            _ => {}
        }
    }
    ClassFacts {
        key,
        base_unknown: matches!(base, Some(None)),
        base: base.flatten(),
        members,
        candidates,
        path: path.to_owned(),
    }
}

/// The UTF-8 name of a non-computed key.
fn property_name(key: &PropertyKey<'_>) -> Option<String> {
    key.static_name()?.into_cow_str().map(std::borrow::Cow::into_owned)
}

/// Whether a field's own spelling allows it to lower as a method.
///
/// Besides the shape, every parameter the arrow leaves unannotated (typed by
/// the field's annotation, `header: SetHeaders = (name, value) => ..`) must
/// be a plain binding whose checker type names no type parameter: the method
/// takes that type ([`crate::lowering`]'s `contextual_parameter_type`), and a
/// contextual GENERIC signature (`json: Respond = (object) => ..` with
/// `type Respond = <T>(object: T) => ..`) has type parameters the method
/// would not declare.
fn qualifies(property: &PropertyDefinition<'_>, facts: &TsTypeFacts, path: &str) -> bool {
    let plain = property.r#type == PropertyDefinitionType::PropertyDefinition
        && !property.computed
        && !property.declare
        && !property.optional
        && !property.definite
        && property.decorators.is_empty()
        && matches!(property.key, PropertyKey::StaticIdentifier(_));
    let Some(Expression::ArrowFunctionExpression(arrow)) = &property.value else {
        return false;
    };
    if !plain {
        return false;
    }
    let params_typed = arrow.params.items.iter().all(|param| {
        param.type_annotation.is_some()
            || param.initializer.is_some()
            || contextual_type_is_closed(&param.pattern, facts, path)
    }) && arrow
        .params
        .rest
        .as_ref()
        .is_none_or(|rest| rest.type_annotation.is_some() || contextual_type_is_closed(&rest.rest.argument, facts, path));
    if !params_typed {
        return false;
    }
    let mut lexical = LexicalBindingUse::default();
    lexical.visit_arrow_function_expression(arrow);
    !lexical.found
}

/// Whether the checker types the unannotated parameter `pattern` without
/// naming a type parameter (see [`qualifies`]).
fn contextual_type_is_closed(
    pattern: &oxc::ast::ast::BindingPattern<'_>,
    facts: &TsTypeFacts,
    path: &str,
) -> bool {
    let oxc::ast::ast::BindingPattern::BindingIdentifier(binding) = pattern else {
        return false;
    };
    facts
        .type_id_at(path, binding.span.start, binding.span.end)
        .is_some_and(|id| !mentions_type_parameter(facts, id, &mut HashSet::new()))
}

/// Whether the checker type `id` names a type parameter other than `this`
/// anywhere (or is a type the facts do not spell out).
fn mentions_type_parameter(facts: &TsTypeFacts, id: TsTypeId, seen: &mut HashSet<TsTypeId>) -> bool {
    if !seen.insert(id) {
        return false;
    }
    let Some(ty) = facts.types.get(id) else {
        return true;
    };
    let signature = |signature: &smelt_ts_model::model::TsSignature, seen: &mut HashSet<TsTypeId>| {
        !signature.type_parameters.is_empty()
            || signature
                .parameters
                .iter()
                .any(|parameter| mentions_type_parameter(facts, parameter.ty, seen))
            || mentions_type_parameter(facts, signature.return_type, seen)
    };
    match &ty.kind {
        TsTypeKind::TypeParameter { is_this, .. } => !is_this,
        TsTypeKind::Deferred(_) | TsTypeKind::Truncated => true,
        TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members) => members
            .iter()
            .any(|member| mentions_type_parameter(facts, *member, seen)),
        TsTypeKind::Array { element, .. } => mentions_type_parameter(facts, *element, seen),
        TsTypeKind::Tuple { elements, .. } => elements
            .iter()
            .any(|element| mentions_type_parameter(facts, element.ty, seen)),
        TsTypeKind::Named {
            type_arguments,
            call_signatures,
            ..
        } => {
            type_arguments
                .iter()
                .any(|argument| mentions_type_parameter(facts, *argument, seen))
                || call_signatures.iter().any(|call| signature(call, seen))
        }
        TsTypeKind::Object(object) => {
            object
                .properties
                .iter()
                .any(|property| mentions_type_parameter(facts, property.ty, seen))
                || object.call_signatures.iter().any(|call| signature(call, seen))
        }
        _ => false,
    }
}

/// Finds a read of `arguments` or `new.target` that an arrow would take from
/// its enclosing constructor (it stops at nested non-arrow functions, which
/// have their own).
#[derive(Default)]
struct LexicalBindingUse {
    /// Whether one was found.
    found: bool,
}

impl<'a> Visit<'a> for LexicalBindingUse {
    /// Records a read of `arguments`.
    fn visit_identifier_reference(&mut self, identifier: &oxc::ast::ast::IdentifierReference<'a>) {
        if identifier.name == "arguments" {
            self.found = true;
        }
    }

    /// Records `new.target`.
    fn visit_new_target(&mut self, _target: &oxc::ast::ast::NewTarget) {
        self.found = true;
    }

    /// A nested `function` has its own `arguments` and `new.target`.
    fn visit_function(
        &mut self,
        _function: &oxc::ast::ast::Function<'a>,
        _flags: oxc::syntax::scope::ScopeFlags,
    ) {
    }
}

/// Collects every property write of one module.
struct WriteCollector<'facts, 'out> {
    /// The checker's types.
    facts: &'facts TsTypeFacts,
    /// The module's path in the facts.
    path: &'out str,
    /// Where writes go.
    writes: &'out mut Vec<Write>,
}

impl WriteCollector<'_, '_> {
    /// What the value of `object` may be.
    fn receiver(&self, object: &Expression<'_>) -> Receiver {
        let span = object.span();
        match self.facts.type_id_at(self.path, span.start, span.end) {
            Some(id) => receiver_of_type(self.facts, id, &mut HashSet::new()),
            None => Receiver::Open,
        }
    }

    /// The names a computed key may be: `Some(names)`, or `None` for any.
    fn key_names(&self, key: &Expression<'_>) -> Option<Vec<String>> {
        if let Expression::StringLiteral(literal) = key {
            return Some(literal.value.as_str().map(str::to_owned).into_iter().collect());
        }
        let span = key.span();
        let id = self.facts.type_id_at(self.path, span.start, span.end)?;
        literal_names(self.facts, id)
    }

    /// Records a write through a member expression target.
    fn record_member(&mut self, object: &Expression<'_>, names: Option<Vec<String>>) {
        let receiver = self.receiver(object);
        if matches!(&receiver, Receiver::Classes(keys) if keys.is_empty()) {
            return;
        }
        match names {
            Some(names) => self.writes.extend(names.into_iter().map(|name| Write {
                name: Some(name),
                receiver: receiver.clone(),
            })),
            None => self.writes.push(Write {
                name: None,
                receiver,
            }),
        }
    }

    /// Records a write through a simple assignment target, if it is a member.
    fn record_target(&mut self, target: &SimpleAssignmentTarget<'_>) {
        match target {
            SimpleAssignmentTarget::StaticMemberExpression(member) => {
                self.record_member(&member.object, Some(vec![member.property.name.as_str().to_owned()]));
            }
            SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                let names = self.key_names(&member.expression);
                self.record_member(&member.object, names);
            }
            _ => {}
        }
    }
}

/// The literal string names a key type allows, or `None` when it allows any.
fn literal_names(facts: &TsTypeFacts, id: TsTypeId) -> Option<Vec<String>> {
    let ty = facts.types.get(id)?;
    match &ty.kind {
        TsTypeKind::StringLiteral(name) => Some(vec![name.clone()]),
        // A numeric key names no identifier property.
        TsTypeKind::Number | TsTypeKind::NumberLiteral(_) => Some(Vec::new()),
        TsTypeKind::Union { members, .. } => {
            let mut names = Vec::new();
            for member in members {
                names.extend(literal_names(facts, *member)?);
            }
            Some(names)
        }
        _ => None,
    }
}

/// What a value of the checker type `id` may be (see [`Receiver`]).
fn receiver_of_type(facts: &TsTypeFacts, id: TsTypeId, seen: &mut HashSet<TsTypeId>) -> Receiver {
    if !seen.insert(id) {
        return Receiver::Classes(Vec::new());
    }
    let Some(ty) = facts.types.get(id) else {
        return Receiver::Open;
    };
    match &ty.kind {
        TsTypeKind::Void
        | TsTypeKind::Undefined
        | TsTypeKind::Null
        | TsTypeKind::Never
        | TsTypeKind::String
        | TsTypeKind::Number
        | TsTypeKind::Boolean
        | TsTypeKind::BigInt
        | TsTypeKind::Symbol
        | TsTypeKind::StringLiteral(_)
        | TsTypeKind::NumberLiteral(_)
        | TsTypeKind::BooleanLiteral(_)
        | TsTypeKind::BigIntLiteral(_)
        | TsTypeKind::UniqueSymbol
        | TsTypeKind::EnumMember { .. }
        | TsTypeKind::Array { .. }
        | TsTypeKind::Tuple { .. } => Receiver::Classes(Vec::new()),
        TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members) => {
            let mut keys = Vec::new();
            for member in members {
                match receiver_of_type(facts, *member, seen) {
                    Receiver::Open => return Receiver::Open,
                    Receiver::Classes(more) => keys.extend(more),
                }
            }
            Receiver::Classes(keys)
        }
        TsTypeKind::TypeParameter {
            is_this: true,
            constraint: Some(constraint),
            ..
        } => receiver_of_type(facts, *constraint, seen),
        // The declared type: an instance of that class when it is a class of
        // the program, and otherwise (an interface, a library type) any value
        // structurally assignable to it, which [`decide`] treats as open.
        TsTypeKind::Named { symbol, .. } => match &symbol.declaration {
            Some(declaration) => Receiver::Classes(vec![(declaration.file.clone(), declaration.start)]),
            None => Receiver::Open,
        },
        _ => Receiver::Open,
    }
}

impl<'a> Visit<'a> for WriteCollector<'_, '_> {
    /// Records the member targets of assignments, destructuring included.
    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        self.record_target(target);
        walk::walk_simple_assignment_target(self, target);
    }

    /// Records `delete x.f` and `delete x[k]`.
    fn visit_unary_expression(&mut self, unary: &oxc::ast::ast::UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete {
            match &unary.argument {
                Expression::StaticMemberExpression(member) => {
                    self.record_member(&member.object, Some(vec![member.property.name.as_str().to_owned()]));
                }
                Expression::ComputedMemberExpression(member) => {
                    let names = self.key_names(&member.expression);
                    self.record_member(&member.object, names);
                }
                _ => {}
            }
        }
        walk::walk_unary_expression(self, unary);
    }

    /// Records the targets of the reflective writers.
    fn visit_call_expression(&mut self, call: &oxc::ast::ast::CallExpression<'a>) {
        if let Expression::StaticMemberExpression(callee) = &call.callee
            && let Expression::Identifier(namespace) = &callee.object
        {
            let keyed = match (namespace.name.as_str(), callee.property.name.as_str()) {
                ("Object", "assign" | "defineProperties") => Some(false),
                ("Object", "defineProperty") | ("Reflect", "set" | "defineProperty" | "deleteProperty") => {
                    Some(true)
                }
                _ => None,
            };
            if let Some(keyed) = keyed
                && let Some(target) = call.arguments.first().and_then(|argument| argument.as_expression())
            {
                let names = if keyed {
                    call.arguments
                        .get(1)
                        .and_then(|key| key.as_expression())
                        .and_then(|key| self.key_names(key))
                } else {
                    None
                };
                self.record_member(target, names);
            }
        }
        walk::walk_call_expression(self, call);
    }

    /// A destructuring target that is a member expression (`[x.f] = xs`)
    /// reaches [`Self::visit_simple_assignment_target`]; a plain target
    /// pattern is walked as usual.
    fn visit_assignment_target(&mut self, target: &AssignmentTarget<'a>) {
        walk::walk_assignment_target(self, target);
    }
}

/// Rewrites each qualifying field of `program` (declared in `path`) into a
/// method with the arrow's signature and body; returns the names, by class
/// span start, of the fields it rewrote, so lowering can keep them own
/// properties of every instance.
pub(crate) fn rewrite_own_method_fields<'a>(
    program: &mut Program<'a>,
    allocator: &'a Allocator,
    path: &str,
    fields: &OwnMethodFields,
) {
    if !fields.has_path(path) {
        return;
    }
    let builder = AstBuilder::new(allocator);
    for statement in &mut program.body {
        let class = match statement {
            Statement::ClassDeclaration(class) => class,
            Statement::ExportDeclaration(export) => match &mut export.declaration {
                Declaration::ClassDeclaration(class) => class,
                _ => continue,
            },
            Statement::ExportDefaultDeclaration(export) => match &mut export.declaration {
                ExportDefaultDeclarationKind::ClassDeclaration(class) => class,
                _ => continue,
            },
            _ => continue,
        };
        for element in &mut class.body.body {
            let ClassElement::PropertyDefinition(property) = element else {
                continue;
            };
            if !fields.contains(path, property.span.start) {
                continue;
            }
            let Some(method) = method_from_field(property, &builder, allocator) else {
                continue;
            };
            *element = ClassElement::MethodDefinition(ArenaBox::new_in(method, &allocator));
        }
    }
}

/// The method a qualifying field becomes. Spans are kept, so the checker's
/// types at the arrow's parameters, return and body still apply; the method's
/// span is the field's, which marks it as an own property for lowering
/// (`HirCtx::own_method_spans`).
fn method_from_field<'a>(
    property: &mut PropertyDefinition<'a>,
    builder: &AstBuilder<'a>,
    allocator: &'a Allocator,
) -> Option<MethodDefinition<'a>> {
    let Some(Expression::ArrowFunctionExpression(arrow)) = property.value.take() else {
        return None;
    };
    let arrow = arrow.unbox();
    let body = match arrow.body {
        ArrowFunctionBody::FunctionBody(body) => body,
        expression => {
            let expression = expression.into_expression();
            let span = expression.span();
            let statement = Statement::new_return_statement(span, Some(expression), builder);
            let mut statements = ArenaVec::new_in(&allocator);
            statements.push(statement);
            ArenaBox::new_in(
                FunctionBody::new(span, ArenaVec::new_in(&allocator), statements, builder),
                &allocator,
            )
        }
    };
    let function = oxc::ast::ast::Function::new(
        arrow.span,
        FunctionType::FunctionExpression,
        None,
        false,
        arrow.r#async,
        false,
        arrow.type_parameters,
        None,
        arrow.params,
        arrow.return_type,
        Some(body),
        builder,
    );
    let key = std::mem::replace(
        &mut property.key,
        PropertyKey::StaticIdentifier(ArenaBox::new_in(
            oxc::ast::ast::IdentifierName::new(property.span, oxc::str::Ident::from(""), builder),
            &allocator,
        )),
    );
    Some(MethodDefinition::new(
        property.span,
        MethodDefinitionType::MethodDefinition,
        ArenaVec::new_in(&allocator),
        key,
        ArenaBox::new_in(function, &allocator),
        MethodDefinitionKind::Method,
        false,
        false,
        property.r#override,
        false,
        property.accessibility,
        builder,
    ))
}
