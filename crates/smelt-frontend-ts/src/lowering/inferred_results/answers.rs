//! What each function without a written result type answers: the object literals in it,
//! each of which has a checker type of its own.
//!
//! An object keeps its keys in the order they were written, and a struct has one
//! order. TypeScript takes `{ a, b }` and `{ b, a }` for one type, in the order of
//! either, so the order of each literal is compared with that of the result.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate's context holds the answers; `pub` here would be an unreachable_pub"
)]

use std::collections::{HashMap, HashSet};

use oxc::ast::StaticPropertyName;
use oxc::ast::ast::{
    ArrowFunctionExpression, Class, ClassElement, Expression, Function, MethodDefinition,
    MethodDefinitionKind, ObjectPropertyKind, PropertyDefinition, PropertyKey, ReturnStatement,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::{GetSpan, Span};
use oxc::syntax::scope::ScopeFlags;
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

use super::{MAX_DEPTH, holds_record, is_of_library};
use crate::context::ModuleKey;
use crate::lowering::absent_reads::ProgramModule;
use crate::lowering::peel::{Wrappers, peel};

/// A value a function answers, or a part of one.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answer {
    /// An object literal: where it is, and what each of its keys may hold.
    Record((u32, u32), Vec<(String, Self)>),
    /// An array literal: its items.
    List(Vec<Self>),
    /// Any other value, which its checker type describes.
    Value((u32, u32)),
    /// A literal whose keys the source does not say.
    Open,
}

/// The answers of the functions of one module, each under the span of the function and
/// under that of its name.
#[derive(Debug, Default)]
struct ModuleAnswers {
    /// Under each span, what the function answers.
    functions: HashMap<(u32, u32), Vec<Answer>>,
    /// The names of the getters: the checker types one as what reading it gives.
    getters: HashSet<(u32, u32)>,
    /// Under each span of a class member, its name.
    members: HashMap<(u32, u32), String>,
}

/// A method, a getter or a function in a field, of a class.
#[derive(Debug)]
struct Member {
    /// Its module.
    module: ModuleKey,
    /// The module's path.
    path: String,
    /// Where the checker types it: its key.
    key: (u32, u32),
}

/// The answers of every function of the program without a written result type.
#[derive(Debug, Default)]
pub(crate) struct InferredAnswers {
    /// By module.
    modules: HashMap<ModuleKey, ModuleAnswers>,
    /// By name, the members of every class, where one with a base has that name. One
    /// may be called in place of another, through a type that has the other's result.
    overriding: HashMap<String, Vec<Member>>,
}

impl InferredAnswers {
    /// Those of `modules`.
    pub(in crate::lowering) fn collect(modules: &[ProgramModule<'_>]) -> Self {
        let mut found = Self::default();
        let mut overrides = HashSet::new();
        for module in modules {
            let mut collector = Collector::default();
            collector.visit_program(module.program);
            overrides.extend(collector.overrides);
            for (name, key) in collector.keys {
                found.overriding.entry(name).or_default().push(Member {
                    module: module.key.clone(),
                    path: module.path.clone(),
                    key,
                });
            }
            found.modules.insert(module.key.clone(), collector.found);
        }
        found.overriding.retain(|name, _| overrides.contains(name));
        found
    }

    /// Whether `span` is the name of a getter of the module `key`.
    pub(super) fn is_getter(&self, key: &ModuleKey, span: (u32, u32)) -> bool {
        self.modules
            .get(key)
            .is_some_and(|module| module.getters.contains(&span))
    }

    /// What the checker says `member` answers, where that is one type.
    fn answer_of(&self, facts: &TsTypeFacts, member: &Member) -> Option<TsTypeId> {
        let (start, end) = member.key;
        let id = facts.type_id_at(&member.path, start, end)?;
        if self.is_getter(&member.module, member.key) {
            return Some(id);
        }
        let TsTypeKind::Object(object) = &facts.types.get(id)?.kind else {
            return None;
        };
        let [signature] = object.call_signatures.as_slice() else {
            return None;
        };
        Some(signature.return_type)
    }

    /// Whether the member at `span` of the module `key`, if it is one, has the keys of
    /// every member that may be called in its place: a caller that knows the class of
    /// one gets the object of the other, with its own keys.
    fn members_agree(
        &self,
        facts: &TsTypeFacts,
        (key, path): (&ModuleKey, &str),
        span: (u32, u32),
        returned: TsTypeId,
    ) -> bool {
        let order = Order { facts, path };
        let name = self
            .modules
            .get(key)
            .and_then(|module| module.members.get(&span));
        name.and_then(|name| self.overriding.get(name))
            .is_none_or(|members| {
                members.iter().all(|member| {
                    self.answer_of(facts, member)
                        .is_some_and(|other| order.same(order.held(other), order.held(returned), 0))
                })
            })
    }

    /// Whether every object the function at `span` of the module `key` (at `path`)
    /// answers has its keys in the order of `returned`, the type the checker infers.
    pub(super) fn keep_order(
        &self,
        facts: &TsTypeFacts,
        (key, path): (&ModuleKey, &str),
        span: (u32, u32),
        returned: TsTypeId,
    ) -> bool {
        let order = Order { facts, path };
        self.members_agree(facts, (key, path), span, returned)
            && self
                .modules
                .get(key)
                .and_then(|module| module.functions.get(&span))
                .is_some_and(|answers| {
                    let held = order.held(returned);
                    answers.iter().all(|answer| order.holds(answer, held, 0))
                })
    }
}

/// Collects the answers of each function.
#[derive(Default)]
struct Collector {
    /// What is found.
    found: ModuleAnswers,
    /// The answers of the functions being visited, the innermost last.
    open: Vec<Vec<Answer>>,
    /// The name of each class member, and its key.
    keys: Vec<(String, (u32, u32))>,
    /// The names of the members of classes with a base.
    overrides: HashSet<String>,
}

/// The name a class member has under `key`. Those the source does not say share one.
fn member_name(key: &PropertyKey<'_>) -> String {
    key.static_name()
        .and_then(StaticPropertyName::into_cow_str)
        .map_or_else(String::new, |name| name.to_string())
}

impl Collector {
    /// Files the member named by `key`, whose function is at `function`.
    fn member(&mut self, key: &PropertyKey<'_>, function: (u32, u32)) {
        let (name, key) = (member_name(key), ends(key.span()));
        for span in [function, key] {
            self.found.members.insert(span, name.clone());
        }
        self.keys.push((name, key));
    }

    /// Files the answers `visit` finds under `spans`, unless the result type is written.
    fn function(&mut self, written: bool, spans: &[Span], visit: impl FnOnce(&mut Self)) {
        self.open.push(Vec::new());
        visit(self);
        let answers = self.open.pop().unwrap_or_default();
        if !written {
            for span in spans {
                self.found.functions.insert(ends(*span), answers.clone());
            }
        }
    }
}

impl<'a> Visit<'a> for Collector {
    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let mut spans = vec![function.span];
        spans.extend(function.id.as_ref().map(|id| id.span));
        self.function(function.return_type.is_some(), &spans, |this| {
            walk::walk_function(this, function, flags);
        });
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.function(arrow.return_type.is_some(), &[arrow.span], |this| {
            if let Some(answer) = arrow.get_expression()
                && let Some(open) = this.open.last_mut()
            {
                answers(answer, open);
            }
            walk::walk_arrow_function_expression(this, arrow);
        });
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        if let Some(answer) = &statement.argument
            && let Some(open) = self.open.last_mut()
        {
            answers(answer, open);
        }
        walk::walk_return_statement(self, statement);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        if class.heritage.is_some() {
            let keys = class
                .body
                .body
                .iter()
                .filter_map(ClassElement::property_key);
            self.overrides.extend(keys.map(member_name));
        }
        walk::walk_class(self, class);
    }

    fn visit_property_definition(&mut self, field: &PropertyDefinition<'a>) {
        walk::walk_property_definition(self, field);
        let value = field
            .value
            .as_ref()
            .map(|value| peel(value, Wrappers::Parens));
        if let Some(Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)) =
            value
        {
            self.member(&field.key, value.map_or((0, 0), |value| ends(value.span())));
        } else {
            self.keys
                .push((member_name(&field.key), ends(field.key.span())));
        }
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        walk::walk_method_definition(self, method);
        // The checker types a method at its key.
        let key = ends(method.key.span());
        if let Some(answers) = self.found.functions.get(&ends(method.value.span)).cloned() {
            self.found.functions.insert(key, answers);
        }
        if method.kind == MethodDefinitionKind::Get {
            self.found.getters.insert(key);
        }
        if method.kind != MethodDefinitionKind::Set {
            self.member(&method.key, ends(method.value.span));
        }
    }
}

/// Adds every value `expression` may be to `out`.
fn answers(expression: &Expression<'_>, out: &mut Vec<Answer>) {
    match peel(expression, Wrappers::Parens) {
        Expression::ConditionalExpression(conditional) => {
            answers(&conditional.consequent, out);
            answers(&conditional.alternate, out);
        }
        Expression::LogicalExpression(logical) => {
            answers(&logical.left, out);
            answers(&logical.right, out);
        }
        Expression::AwaitExpression(awaited) => answers(&awaited.argument, out),
        Expression::ObjectExpression(object) => {
            let mut keys = Vec::new();
            for part in &object.properties {
                // Its type says what a spread adds.
                let ObjectPropertyKind::ObjectProperty(property) = part else {
                    continue;
                };
                let Some(name) = property
                    .key
                    .static_name()
                    .and_then(StaticPropertyName::into_cow_str)
                else {
                    out.push(Answer::Open);
                    return;
                };
                let mut values = Vec::new();
                answers(&property.value, &mut values);
                keys.extend(values.into_iter().map(|value| (name.to_string(), value)));
            }
            out.push(Answer::Record(ends(object.span), keys));
        }
        Expression::ArrayExpression(list) => {
            let mut items = Vec::new();
            for element in &list.elements {
                // An item of a spread has the type of the list it comes from.
                if let Some(item) = element.as_expression() {
                    answers(item, &mut items);
                }
            }
            out.push(Answer::List(items));
        }
        other => out.push(Answer::Value(ends(other.span()))),
    }
}

/// The start and the end of `span`.
const fn ends(span: Span) -> (u32, u32) {
    (span.start, span.end)
}

/// The comparison of answers with a type, over the facts of one module.
struct Order<'facts> {
    /// The checker's types.
    facts: &'facts TsTypeFacts,
    /// The module's path.
    path: &'facts str,
}

impl Order<'_> {
    /// What kind of type `id` is.
    fn kind(&self, id: TsTypeId) -> Option<&TsTypeKind> {
        self.facts.types.get(id).map(|ty| &ty.kind)
    }

    /// What the library type `id` holds where it is of one type, as a promise is, or `id`.
    fn held(&self, id: TsTypeId) -> TsTypeId {
        match self.kind(id) {
            Some(TsTypeKind::Named {
                symbol,
                type_arguments,
                ..
            }) if is_of_library(symbol) => match type_arguments.as_slice() {
                [held] => *held,
                _ => id,
            },
            _ => id,
        }
    }

    /// The keys of `id` in the order of its values, with the type of each, where it is
    /// an object type no declaration names, or a union with one. None if they vary.
    fn keys(&self, id: TsTypeId) -> Option<Vec<(&str, TsTypeId)>> {
        let ty = self.facts.types.get(id)?;
        match &ty.kind {
            TsTypeKind::Object(object) if ty.alias.is_none() && !object.keys_vary => Some(
                object
                    .properties
                    .iter()
                    .map(|key| (key.name.as_str(), key.ty))
                    .collect(),
            ),
            TsTypeKind::Union { members, .. } => {
                members.iter().find_map(|member| self.keys(*member))
            }
            _ => None,
        }
    }

    /// The item of the list `id`, or of the list in the union `id`.
    fn item(&self, id: TsTypeId) -> Option<TsTypeId> {
        match self.kind(id)? {
            TsTypeKind::Array { element, .. } => Some(*element),
            TsTypeKind::Union { members, .. } => {
                members.iter().find_map(|member| self.item(*member))
            }
            _ => None,
        }
    }

    /// Whether the objects in `answer` have their keys in the order of `ty`.
    fn holds(&self, answer: &Answer, ty: TsTypeId, depth: usize) -> bool {
        match answer {
            Answer::Open => self.takes_any(ty),
            Answer::List(items) => self.item(ty).map_or_else(
                || !holds_record(self.facts, ty, 0),
                |item| items.iter().all(|value| self.holds(value, item, depth + 1)),
            ),
            Answer::Value((start, end)) => self
                .facts
                .type_id_at(self.path, *start, *end)
                .is_some_and(|given| self.same(self.held(given), ty, depth)),
            Answer::Record((start, end), values) => {
                // A literal beside a value of a declared type has that type for the
                // checker, and the order of its own keys.
                let Some(keys) = self.keys(ty) else {
                    return self.takes_any(ty);
                };
                let written = self
                    .facts
                    .type_id_at(self.path, *start, *end)
                    .and_then(|own| self.keys(own));
                written.is_some_and(|own| {
                    own.iter()
                        .map(|(name, _)| name)
                        .eq(keys.iter().map(|(name, _)| name))
                }) && values.iter().all(|(name, value)| {
                    keys.iter()
                        .find(|(key, _)| key == name)
                        .is_some_and(|(_, held)| self.holds(value, *held, depth + 1))
                })
            }
        }
    }

    /// Whether the type `id` says nothing of its values, which keep their own.
    fn takes_any(&self, id: TsTypeId) -> bool {
        matches!(self.kind(id), Some(TsTypeKind::Any | TsTypeKind::Unknown))
    }

    /// Whether the objects of the type `given` have their keys in the order of `ty`, and
    /// are the same objects there: one of a declared type is no value of a record.
    fn same(&self, given: TsTypeId, ty: TsTypeId, depth: usize) -> bool {
        if given == ty {
            return true;
        }
        if depth > MAX_DEPTH {
            return false;
        }
        if let (Some(written), Some(keys)) = (self.keys(given), self.keys(ty)) {
            return written.len() == keys.len()
                && written
                    .iter()
                    .zip(&keys)
                    .all(|((name, held), (key, wanted))| {
                        name == key && self.same(*held, *wanted, depth + 1)
                    });
        }
        if let (Some(held), Some(item)) = (self.item(given), self.item(ty)) {
            return self.same(held, item, depth + 1);
        }
        let hold_records = holds_record(self.facts, given, 0) || holds_record(self.facts, ty, 0);
        !hold_records || self.is_no_object(given)
    }

    /// Whether no value of the type `id` is an object.
    fn is_no_object(&self, id: TsTypeId) -> bool {
        match self.kind(id) {
            Some(TsTypeKind::Union { members, .. }) => {
                members.iter().all(|member| self.is_no_object(*member))
            }
            Some(kind) => matches!(
                kind,
                TsTypeKind::Undefined
                    | TsTypeKind::Null
                    | TsTypeKind::Void
                    | TsTypeKind::Never
                    | TsTypeKind::String
                    | TsTypeKind::Number
                    | TsTypeKind::Boolean
                    | TsTypeKind::BigInt
                    | TsTypeKind::StringLiteral(_)
                    | TsTypeKind::NumberLiteral(_)
                    | TsTypeKind::BooleanLiteral(_)
                    | TsTypeKind::BigIntLiteral(_)
                    | TsTypeKind::EnumMember { .. }
            ),
            None => false,
        }
    }
}
