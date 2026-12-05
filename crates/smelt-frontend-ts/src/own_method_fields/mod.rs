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
//! * its shape: an instance field of a module-level class declaration, named
//!   by an identifier, with no `?`, `!`, `declare`, decorator or `accessor`,
//!   whose initializer is an arrow function that reads neither `arguments`
//!   nor `new.target` (an arrow takes both from the constructor, a method from
//!   its own call), each of whose unannotated parameters the checker types
//!   without a type parameter ([`classes`]);
//! * no other class of its hierarchy (its ancestors, its descendants, and any
//!   class extending a value the checker cannot name, such as a mixin's
//!   `class extends Base`) declares an instance member of that name, so the
//!   method neither overrides nor is overridden where the field would shadow;
//! * nothing writes or deletes a property of that name on a value that may be
//!   an instance of the hierarchy: an assignment target (`x.json = …`,
//!   `x["json"] += …`, a destructuring or `for (x.json of …)` target), a
//!   `delete`, or `Object.assign` / `Object.defineProperty` /
//!   `Object.defineProperties` / `Reflect.set` / `Reflect.defineProperty` /
//!   `Reflect.deleteProperty` on it. A computed key whose type is not a set
//!   of string literals writes every name.
//!
//! "May be an instance of the hierarchy" follows the checker's types
//! ([`flows`]). A receiver whose type yields a class of the hierarchy (the
//! class, `this`, a type parameter bounded by it, a union with it) may be
//! one. Any other receiver (`any`, `Record<string, X>`, an interface, a
//! library type) may be one only if an instance ESCAPED: reached a slot whose
//! type yields no class of the hierarchy, through a call argument, an
//! initializer, an assignment, an annotated return, a field initializer, an
//! element of a literal, a cast or a `throw`. TypeScript checks every other
//! flow, so without an escape no value of such a type holds an instance. A
//! receiver or slot whose type the facts do not spell out counts as one that
//! may.
//!
//! The analysis needs checker facts for every TypeScript source of the crate
//! that parses; without them nothing qualifies, and every field keeps today's
//! spelling. The rewrite itself ([`rewrite_own_method_fields`]) turns each
//! qualifying `PropertyDefinition` into a `MethodDefinition` before the module
//! is lowered, so the method takes the whole method pipeline (generic
//! parameters, `this` as the receiver, checker types at the arrow's own spans).

mod classes;
mod flows;

use std::collections::{HashMap, HashSet};

use oxc::allocator::{Allocator, Box as ArenaBox, Vec as ArenaVec};
use oxc::ast::ast::{
    ArrowFunctionBody, ClassElement, Declaration, ExportDefaultDeclarationKind, Expression,
    FunctionBody, FunctionType, MethodDefinition, MethodDefinitionKind, MethodDefinitionType,
    Program, PropertyDefinition, PropertyKey, Statement,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::Visit;
use oxc::parser::{ParseOptions, Parser};
use oxc::span::{GetSpan, SourceType};
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

use classes::ClassFacts;
use flows::{Flow, FlowKind, Write, Yields};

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
pub(crate) type ClassKey = (String, u32);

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
    let mut flows = Vec::new();
    for (path, text) in sources {
        if is_declaration_path(path) {
            continue;
        }
        // A module the analysis cannot see could write anything.
        if !facts.has_file(path) {
            return OwnMethodFields::default();
        }
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, text, SourceType::default().with_typescript(true))
            .with_options(ParseOptions::default())
            .parse();
        if !parsed.diagnostics.is_empty() {
            return OwnMethodFields::default();
        }
        classes::collect_classes(&parsed.program, path, facts, &mut classes);
        flows::Collector::new(facts, path, &mut writes, &mut flows).visit_program(&parsed.program);
    }
    decide(&classes, &writes, &flows, &mut Yields::new(facts))
}

/// Whether `path` is a declaration file (no classes to rewrite, no writes).
fn is_declaration_path(path: &str) -> bool {
    path.ends_with(".d.ts") || path.ends_with(".d.mts") || path.ends_with(".d.cts")
}

/// The classes some flow lets escape (see the module documentation).
///
/// A checked or cast flow loses the classes its value yields and its slot
/// does not. Three refinements keep that honest without giving up on every
/// program that ever drops a value:
///
/// * a slot that is a function type hands its own parameters to the value
///   function: an instance the slot's parameter carries and the value's
///   parameter does not (`(c: any) => ..` passed where `(c: Context) => ..`
///   is expected) escapes too;
/// * a value lost into a `void` position (`() => Promise<Context>` passed as
///   `() => Promise<void>`) is discarded, and escapes only if the program
///   casts some `void` value back;
/// * a call through a callee typed without signatures (`handler(c)` with
///   `handler: Function`) passes its arguments to the functions that reached
///   such a slot, and escapes what their parameters do not carry.
fn escapes(flows: &[Flow], yields: &mut Yields<'_>) -> HashSet<ClassKey> {
    let debug = std::env::var_os("SMELT_DEBUG_OWN").is_some();
    let mut escaped = HashSet::new();
    let mut voided = HashSet::new();
    let mut void_cast = false;
    let mut pool = Vec::new();
    let mut erased_calls = Vec::new();
    // The types an untyped value (`any`, `unknown`, `object`) is converted
    // to: a function that reached an untyped slot can come back as one.
    let mut laundered = HashSet::new();
    for flow in flows {
        if let Some(slot) = flow.slot
            && matches!(
                yields.kind(flow.value),
                Some(TsTypeKind::Any | TsTypeKind::Unknown | TsTypeKind::NonPrimitive)
            )
        {
            laundered.insert(slot);
        }
    }
    for flow in flows {
        let value = yields.of(flow.value);
        match flow.kind {
            FlowKind::ErasedCall { index, callee } => {
                erased_calls.push((index, callee, flow));
                continue;
            }
            FlowKind::Cast if value.void => void_cast = true,
            _ => {}
        }
        let Some(slot_id) = flow.slot else {
            if debug && !value.classes.is_empty() {
                eprintln!("ESCAPE {:?} into an untyped slot at {:?}", value.classes, flow.site);
            }
            escaped.extend(value.classes.iter().cloned());
            continue;
        };
        let value_signatures = yields.signatures(flow.value);
        let slot_signatures = yields.signatures(slot_id);
        pool_functions(flow.value, slot_id, yields, &mut pool, &flow.site, &mut HashSet::new());
        for slot_signature in &slot_signatures {
            for (index, given) in slot_signature.parameters.iter().enumerate() {
                let given = yields.of(given.ty);
                for value_signature in &value_signatures {
                    if let Some(taken) = parameter_at(value_signature, index) {
                        lose(&given.classes, taken, yields, &mut escaped, &mut voided);
                    }
                }
            }
        }
        let lost = lose(&value.classes, slot_id, yields, &mut escaped, &mut voided);
        if debug && lost {
            let held = yields.of(slot_id);
            eprintln!("ESCAPE {:?} into {slot_id:?}={:?} at {:?}", value.classes, held, flow.site);
        }
    }
    for (index, callee, flow) in erased_calls {
        let value = yields.of(flow.value);
        if value.classes.is_empty() {
            continue;
        }
        // The functions that reached a slot of the callee's type, or one a
        // cast could turn into it.
        let reachable: Vec<(TsTypeId, (String, u32))> = pool
            .iter()
            .filter(|(_, slot, _)| {
                *slot == callee
                    || (laundered.contains(&callee)
                        && matches!(
                            yields.kind(*slot),
                            Some(TsTypeKind::Any | TsTypeKind::Unknown | TsTypeKind::NonPrimitive) | None
                        ))
            })
            .map(|(function, slot, site)| (*function, (format!("{}:{:?}", site.0, yields.kind(*slot).map(|kind| format!("{kind:?}").chars().take(200).collect::<String>())), site.1)))
            .collect();
        for (function, pooled_at) in &reachable {
            for signature in yields.signatures(*function) {
                if let Some(taken) = parameter_at(signature, index)
                    && lose(&value.classes, taken, yields, &mut escaped, &mut voided)
                    && debug
                {
                    let held = yields.of(taken);
                    eprintln!("ESCAPE {:?} through an erased call at {:?} into a function pooled at {pooled_at:?} param {taken:?}={held:?}", value.classes, flow.site);
                }
            }
        }
    }
    if void_cast {
        escaped.extend(voided);
    }
    escaped
}

/// Records each function a value of type `value` holds that a slot of type
/// `slot` keeps without its signatures (`Function`, `unknown`, `object`),
/// with the type of that position, pairing the two types structurally
/// (members, elements, type arguments, properties).
fn pool_functions(
    value: TsTypeId,
    slot: TsTypeId,
    yields: &Yields<'_>,
    pool: &mut Vec<(TsTypeId, TsTypeId, (String, u32))>,
    site: &(String, u32),
    seen: &mut HashSet<(TsTypeId, TsTypeId)>,
) {
    if !seen.insert((value, slot)) {
        return;
    }
    if !yields.signatures(value).is_empty() {
        if yields.signatures(slot).is_empty() {
            pool.push((value, slot, site.clone()));
        }
        return;
    }
    let (Some(value_kind), Some(slot_kind)) = (yields.kind(value), yields.kind(slot)) else {
        return;
    };
    match (value_kind, slot_kind) {
        (TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members), _) => {
            for member in members {
                pool_functions(*member, slot, yields, pool, site, seen);
            }
        }
        (_, TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members)) => {
            for member in members {
                pool_functions(value, *member, yields, pool, site, seen);
            }
        }
        (TsTypeKind::Array { element, .. }, TsTypeKind::Array { element: into, .. }) => {
            pool_functions(*element, *into, yields, pool, site, seen);
        }
        (TsTypeKind::Tuple { elements, .. }, TsTypeKind::Array { element: into, .. }) => {
            for element in elements {
                pool_functions(element.ty, *into, yields, pool, site, seen);
            }
        }
        (TsTypeKind::Array { element, .. }, TsTypeKind::Tuple { elements: into, .. }) => {
            for slot_element in into {
                pool_functions(*element, slot_element.ty, yields, pool, site, seen);
            }
        }
        (TsTypeKind::Tuple { elements, .. }, TsTypeKind::Tuple { elements: into, .. }) => {
            for (element, slot_element) in elements.iter().zip(into) {
                pool_functions(element.ty, slot_element.ty, yields, pool, site, seen);
            }
        }
        (
            TsTypeKind::Named {
                type_arguments, ..
            },
            TsTypeKind::Named {
                type_arguments: into,
                ..
            },
        ) => {
            for (argument, slot_argument) in type_arguments.iter().zip(into) {
                pool_functions(*argument, *slot_argument, yields, pool, site, seen);
            }
        }
        (TsTypeKind::Object(object), TsTypeKind::Object(into)) => {
            for property in &object.properties {
                if let Some(slot_property) = into.properties.iter().find(|slot_property| slot_property.name == property.name) {
                    pool_functions(property.ty, slot_property.ty, yields, pool, site, seen);
                }
            }
        }
        // A container reaching a slot that keeps nothing it holds typed
        // (`unknown`, `object`, `Function`): every function inside it.
        (_, TsTypeKind::Any | TsTypeKind::Unknown | TsTypeKind::NonPrimitive) => {
            pool_nested(value, slot, yields, pool, site, &mut HashSet::new());
        }
        _ => {}
    }
}

/// Every function a value of type `value` holds, pooled at `slot`.
fn pool_nested(
    value: TsTypeId,
    slot: TsTypeId,
    yields: &Yields<'_>,
    pool: &mut Vec<(TsTypeId, TsTypeId, (String, u32))>,
    site: &(String, u32),
    seen: &mut HashSet<TsTypeId>,
) {
    if !seen.insert(value) {
        return;
    }
    if !yields.signatures(value).is_empty() {
        pool.push((value, slot, site.clone()));
        return;
    }
    let children: Vec<TsTypeId> = match yields.kind(value) {
        Some(TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members)) => members.clone(),
        Some(TsTypeKind::Array { element, .. }) => vec![*element],
        Some(TsTypeKind::Tuple { elements, .. }) => elements.iter().map(|element| element.ty).collect(),
        Some(TsTypeKind::Named { type_arguments, .. }) => type_arguments.clone(),
        Some(TsTypeKind::Object(object)) => object.properties.iter().map(|property| property.ty).collect(),
        _ => Vec::new(),
    };
    for child in children {
        pool_nested(child, slot, yields, pool, site, seen);
    }
}

/// The type of parameter `index` of `signature`: a rest parameter's list
/// takes every later argument.
fn parameter_at(signature: &smelt_ts_model::model::TsSignature, index: usize) -> Option<smelt_ts_model::TsTypeId> {
    match signature.parameters.get(index) {
        Some(parameter) => Some(parameter.ty),
        None if signature.has_rest => signature.parameters.last().map(|rest| rest.ty),
        None => None,
    }
}

/// Records the classes among `given` that a slot of type `slot` does not
/// yield: escaped, or voided when the slot discards them. Answers whether it
/// lost any.
fn lose(
    given: &HashSet<ClassKey>,
    slot: smelt_ts_model::TsTypeId,
    yields: &mut Yields<'_>,
    escaped: &mut HashSet<ClassKey>,
    voided: &mut HashSet<ClassKey>,
) -> bool {
    if given.is_empty() || !yields.may_be_object(slot) {
        return false;
    }
    let held = yields.of(slot);
    let lost: Vec<ClassKey> = if held.uncertain || held.any_class {
        given.iter().cloned().collect()
    } else {
        given.difference(&held.classes).cloned().collect()
    };
    if lost.is_empty() {
        return false;
    }
    if held.void && !held.uncertain && !held.any_class {
        voided.extend(lost);
    } else {
        escaped.extend(lost);
    }
    true
}

/// The qualifying fields among `classes`, given every write and flow of the
/// program.
fn decide(classes: &[ClassFacts], writes: &[Write], flows: &[Flow], yields: &mut Yields<'_>) -> OwnMethodFields {
    let by_key: HashMap<&ClassKey, &ClassFacts> = classes.iter().map(|class| (&class.key, class)).collect();
    let escaped = escapes(flows, yields);
    let mut result = OwnMethodFields::default();
    for class in classes {
        if class.candidates.is_empty() {
            continue;
        }
        let hierarchy = hierarchy_of(class, classes, &by_key);
        let hierarchy_escaped = hierarchy.iter().any(|key| escaped.contains(key));
        for (name, start) in &class.candidates {
            let declared_elsewhere = classes
                .iter()
                .filter(|other| other.key != class.key)
                .filter(|other| other.base_unknown || hierarchy.contains(&other.key))
                .any(|other| other.members.iter().any(|member| member == name));
            let declared_twice = class.members.iter().filter(|member| *member == name).count() > 1;
            let written = writes.iter().find(|write| {
                write.name.as_ref().is_none_or(|written| written == name)
                    && write.receiver.is_none_or(|receiver| {
                        let held = yields.of(receiver);
                        held.uncertain
                            || held.classes.iter().any(|key| hierarchy.contains(key))
                            || (hierarchy_escaped && yields.may_be_object(receiver))
                    })
            });
            if std::env::var_os("SMELT_DEBUG_OWN").is_some() {
                eprintln!(
                    "OWN {} {name}: elsewhere={declared_elsewhere} twice={declared_twice} escaped={hierarchy_escaped} write={:?}",
                    class.path,
                    written.map(|write| &write.site)
                );
            }
            if !declared_elsewhere && !declared_twice && written.is_none() {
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