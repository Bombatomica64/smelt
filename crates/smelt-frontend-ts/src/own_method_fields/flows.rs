//! The property writes of a program, and the flows that let a class instance
//! reach a value whose type does not name its class.
//!
//! TypeScript checks every implicit flow, so a value of a type that names no
//! class of a hierarchy (`Record<string, X>`, `Partial<Body>`, `any`) holds
//! an instance of it only if one reached it through a conversion: a flow into
//! a slot whose type does not yield the class (a call argument, an
//! initializer, an assignment, an annotated return, a field initializer, an
//! element of a literal of such a type, a `throw`), or a cast. Each module's
//! writes and flows are collected once; the parent module decides per
//! hierarchy.

use std::collections::{HashMap, HashSet};

use oxc::ast::ast::{
    Argument, ArrowFunctionExpression, AssignmentOperator, AssignmentTarget, BindingPattern,
    CallExpression, Expression, ForOfStatement, FormalParameter, Function, NewExpression,
    ObjectPropertyKind, PropertyDefinition, ReturnStatement, SimpleAssignmentTarget,
    TaggedTemplateExpression, ThrowStatement, TSType, VariableDeclarator, YieldExpression,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::GetSpan;
use oxc::syntax::operator::UnaryOperator;
use oxc::syntax::scope::ScopeFlags;
use smelt_ts_model::model::TsSignature;
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

use super::ClassKey;

/// The classes a value of one type may be or hold an instance (or the
/// constructor) of, at positions it can be read back from: the type itself,
/// union and intersection members, elements, type arguments, property types,
/// and what its call and construct signatures return. A parameter type is
/// not one: a function taking an instance hands out none.
#[derive(Debug, Clone, Default)]
pub(super) struct Yield {
    /// The classes, by declaration.
    pub(super) classes: HashSet<ClassKey>,
    /// Whether the type is a generic parameter, so a value of it may be any
    /// instance at all.
    pub(super) any_class: bool,
    /// Whether the facts do not spell the type out (deferred, truncated or
    /// missing), so what it holds is unknown.
    pub(super) uncertain: bool,
    /// Whether some position of the type is `void`: a value there is
    /// discarded, and only a cast of a `void` value brings it back.
    pub(super) void: bool,
}

impl Yield {
    /// Adds what `other` yields.
    fn absorb(&mut self, other: &Self) {
        self.classes.extend(other.classes.iter().cloned());
        self.any_class |= other.any_class;
        self.uncertain |= other.uncertain;
        self.void |= other.void;
    }
}

/// What the checker types of a program yield, memoized.
pub(super) struct Yields<'facts> {
    /// The checker's types.
    facts: &'facts TsTypeFacts,
    /// Computed answers.
    memo: HashMap<TsTypeId, Yield>,
}

impl<'facts> Yields<'facts> {
    /// An empty memo over `facts`.
    pub(super) fn new(facts: &'facts TsTypeFacts) -> Self {
        Self {
            facts,
            memo: HashMap::new(),
        }
    }

    /// What a value of type `id` yields (see [`Yield`]).
    pub(super) fn of(&mut self, id: TsTypeId) -> Yield {
        if let Some(known) = self.memo.get(&id) {
            return known.clone();
        }
        // A recursive type yields what its other members yield.
        self.memo.insert(id, Yield::default());
        let computed = self.compute(id);
        self.memo.insert(id, computed.clone());
        computed
    }

    /// [`Self::of`] without the memo.
    fn compute(&mut self, id: TsTypeId) -> Yield {
        let facts = self.facts;
        let Some(ty) = facts.types.get(id) else {
            return Yield {
                uncertain: true,
                ..Yield::default()
            };
        };
        let mut out = Yield::default();
        match &ty.kind {
            TsTypeKind::Deferred(_) | TsTypeKind::Truncated => out.uncertain = true,
            TsTypeKind::Void => out.void = true,
            TsTypeKind::TypeParameter {
                constraint,
                is_this,
                ..
            } => match constraint {
                Some(constraint) => {
                    let bound = self.of(*constraint);
                    out.absorb(&bound);
                }
                None if !is_this => out.any_class = true,
                None => out.uncertain = true,
            },
            TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members) => {
                for member in members {
                    let member = self.of(*member);
                    out.absorb(&member);
                }
            }
            TsTypeKind::Array { element, .. } => {
                let element = self.of(*element);
                out.absorb(&element);
            }
            TsTypeKind::Tuple { elements, .. } => {
                for element in elements {
                    let element = self.of(element.ty);
                    out.absorb(&element);
                }
            }
            TsTypeKind::Named {
                symbol,
                type_arguments,
                call_signatures,
            } => {
                out.classes.extend(super::classes::symbol_key(symbol));
                for argument in type_arguments {
                    let argument = self.of(*argument);
                    out.absorb(&argument);
                }
                for signature in call_signatures {
                    let returned = self.of(signature.return_type);
                    out.absorb(&returned);
                }
            }
            TsTypeKind::Object(object) => {
                if let Some(symbol) = &object.symbol {
                    out.classes.extend(super::classes::symbol_key(symbol));
                }
                for property in &object.properties {
                    let property = self.of(property.ty);
                    out.absorb(&property);
                }
                for signature in object.call_signatures.iter().chain(&object.construct_signatures) {
                    let returned = self.of(signature.return_type);
                    out.absorb(&returned);
                }
                for index in &object.index_signatures {
                    let value = self.of(index.value);
                    out.absorb(&value);
                }
            }
            _ => {}
        }
        out
    }

    /// The call signatures of a value of type `id`.
    pub(super) fn signatures(&self, id: TsTypeId) -> Vec<&'facts TsSignature> {
        let mut signatures = Vec::new();
        collect_signatures(self.facts, id, false, &mut signatures, &mut HashSet::new());
        signatures
    }

    /// The checker's description of type `id`.
    pub(super) fn kind(&self, id: TsTypeId) -> Option<&'facts TsTypeKind> {
        self.facts.types.get(id).map(|ty| &ty.kind)
    }

    /// Whether a value of type `id` can be a class instance at all: anything
    /// but a primitive, a literal or a union of them.
    pub(super) fn may_be_object(&self, id: TsTypeId) -> bool {
        let Some(ty) = self.facts.types.get(id) else {
            return true;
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
            | TsTypeKind::EnumMember { .. } => false,
            TsTypeKind::Union { members, .. } => members.iter().any(|member| self.may_be_object(*member)),
            _ => true,
        }
    }
}

/// One property write: `x.name = ..`, `x[key] = ..`, `delete x.name`, or a
/// reflective writer (`Object.assign(x, ..)`).
pub(super) struct Write {
    /// The property written, or `None` for any name.
    pub(super) name: Option<String>,
    /// The checker type of the written object, `None` when it has none.
    pub(super) receiver: Option<TsTypeId>,
    /// Where it is, for diagnostics.
    pub(super) site: (String, u32),
}

/// One flow of a value into a slot of another type.
pub(super) struct Flow {
    /// The type of the value.
    pub(super) value: TsTypeId,
    /// The slot's type, `None` when it is unknown (an unresolved callee, a
    /// `throw`, a destructuring target).
    pub(super) slot: Option<TsTypeId>,
    /// How the value gets there.
    pub(super) kind: FlowKind,
    /// Where it is, for diagnostics.
    pub(super) site: (String, u32),
}

/// How a [`Flow`] converts its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FlowKind {
    /// A flow TypeScript checks against the slot's type.
    Checked,
    /// A cast (`x as T`, `<T>x`), which TypeScript does not check.
    Cast,
    /// Argument `index` of a call through a callee of a type without
    /// signatures (`Function`): it lands in whichever function reached a slot
    /// of that type.
    ErasedCall {
        /// The argument's position.
        index: usize,
        /// The callee's type.
        callee: TsTypeId,
    },
}

/// Collects the writes and flows of one module.
pub(super) struct Collector<'facts, 'out> {
    /// The checker's types.
    facts: &'facts TsTypeFacts,
    /// The module's path in the facts.
    path: &'out str,
    /// Where writes go.
    pub(super) writes: &'out mut Vec<Write>,
    /// Where flows go.
    pub(super) flows: &'out mut Vec<Flow>,
    /// The declared return type of each enclosing function (`None`: none
    /// declared, so a return infers its type from the value).
    returns: Vec<Option<TsTypeId>>,
}

impl<'facts, 'out> Collector<'facts, 'out> {
    /// A collector for the module at `path`.
    pub(super) fn new(
        facts: &'facts TsTypeFacts,
        path: &'out str,
        writes: &'out mut Vec<Write>,
        flows: &'out mut Vec<Flow>,
    ) -> Self {
        Self {
            facts,
            path,
            writes,
            flows,
            returns: Vec::new(),
        }
    }

    /// The checker type of the node at `span`.
    fn type_of(&self, span: oxc::span::Span) -> Option<TsTypeId> {
        self.facts.type_id_at(self.path, span.start, span.end)
    }

    /// The checker type of a type annotation node.
    fn annotation_type(&self, annotation: &TSType<'_>) -> Option<TsTypeId> {
        let span = annotation.span();
        self.facts
            .type_node_id_at(self.path, span.start, span.end)
            .or_else(|| self.type_of(span))
    }

    /// The location of `span`, for diagnostics.
    fn site(&self, span: oxc::span::Span) -> (String, u32) {
        (self.path.to_owned(), span.start)
    }

    /// Records the checked flow of `value` into a slot typed `slot`.
    fn flow(&mut self, value: &Expression<'_>, slot: Option<TsTypeId>) {
        self.flow_as(value, slot, FlowKind::Checked);
    }

    /// Records the flow of `value` into a slot typed `slot`.
    fn flow_as(&mut self, value: &Expression<'_>, slot: Option<TsTypeId>, kind: FlowKind) {
        let span = value.span();
        let Some(value) = self.type_of(span) else {
            return;
        };
        let site = self.site(span);
        self.flows.push(Flow {
            value,
            slot,
            kind,
            site,
        });
    }

    /// Records a write of `names` (`None`: any name) on `object`.
    fn write(&mut self, object: &Expression<'_>, names: Option<Vec<String>>) {
        let span = object.span();
        let receiver = self.type_of(span);
        let site = self.site(span);
        match names {
            Some(names) => self.writes.extend(names.into_iter().map(|name| Write {
                name: Some(name),
                receiver,
                site: site.clone(),
            })),
            None => self.writes.push(Write {
                name: None,
                receiver,
                site,
            }),
        }
    }

    /// The names a computed key may be: `Some(names)`, or `None` for any.
    fn key_names(&self, key: &Expression<'_>) -> Option<Vec<String>> {
        if let Expression::StringLiteral(literal) = key {
            return Some(literal.value.as_str().map(str::to_owned).into_iter().collect());
        }
        literal_names(self.facts, self.type_of(key.span())?)
    }

    /// Records a write through a simple assignment target that is a member.
    fn write_target(&mut self, target: &SimpleAssignmentTarget<'_>) {
        match target {
            SimpleAssignmentTarget::StaticMemberExpression(member) => {
                let name = member.property.name.as_str().to_owned();
                self.write(&member.object, Some(vec![name]));
            }
            SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                let names = self.key_names(&member.expression);
                self.write(&member.object, names);
            }
            SimpleAssignmentTarget::PrivateFieldExpression(_) => {}
            _ => {}
        }
    }

    /// The parameter types a call's argument `index` may land in, one per
    /// signature of the callee (`None` when the callee's signatures are
    /// unknown).
    fn parameter_slots(&self, callee: &Expression<'_>, index: usize, construct: bool) -> Option<Vec<Option<TsTypeId>>> {
        let callee = self.type_of(callee.span())?;
        let mut signatures = Vec::new();
        collect_signatures(self.facts, callee, construct, &mut signatures, &mut HashSet::new());
        if signatures.is_empty() {
            // `any` (or a type the facts do not spell) could be anything;
            // a signature-less object type (`Function`) is an erased call.
            let erased = self.facts.types.get(callee).is_some_and(|ty| {
                !matches!(
                    ty.kind,
                    TsTypeKind::Any | TsTypeKind::Deferred(_) | TsTypeKind::Truncated
                )
            });
            return erased.then(Vec::new);
        }
        Some(
            signatures
                .iter()
                .map(|signature| {
                    let last = signature.parameters.len().checked_sub(1);
                    match signature.parameters.get(index) {
                        Some(parameter) => Some(parameter.ty),
                        // Past the last parameter: the rest parameter's list,
                        // which yields what its elements do.
                        None if signature.has_rest => {
                            last.and_then(|last| signature.parameters.get(last)).map(|rest| rest.ty)
                        }
                        // An extra argument JavaScript ignores.
                        None => None,
                    }
                })
                .collect(),
        )
    }

    /// Records the flows of a call's arguments into its parameters.
    fn arguments(&mut self, callee: &Expression<'_>, arguments: &[Argument<'_>], construct: bool) {
        for (index, argument) in arguments.iter().enumerate() {
            let value = match argument {
                Argument::SpreadElement(spread) => &spread.argument,
                other => match other.as_expression() {
                    Some(value) => value,
                    None => continue,
                },
            };
            match self.parameter_slots(callee, index, construct) {
                // A callee typed without signatures (`Function`) calls
                // whichever function reached such a slot.
                Some(slots) if slots.is_empty() => {
                    if let Some(callee) = self.type_of(callee.span()) {
                        self.flow_as(value, None, FlowKind::ErasedCall { index, callee });
                    }
                }
                Some(slots) => {
                    for slot in slots {
                        // An argument past every parameter is dropped.
                        if let Some(slot) = slot {
                            self.flow(value, Some(slot));
                        } else if matches!(argument, Argument::SpreadElement(_)) {
                            self.flow(value, None);
                        }
                    }
                }
                None => self.flow(value, None),
            }
        }
    }
}

/// The call (or construct) signatures of the callee type `id`, through
/// unions and intersections.
pub(super) fn collect_signatures<'facts>(
    facts: &'facts TsTypeFacts,
    id: TsTypeId,
    construct: bool,
    out: &mut Vec<&'facts TsSignature>,
    seen: &mut HashSet<TsTypeId>,
) {
    if !seen.insert(id) {
        return;
    }
    let Some(ty) = facts.types.get(id) else {
        return;
    };
    match &ty.kind {
        TsTypeKind::Named { call_signatures, .. } if !construct => out.extend(call_signatures),
        TsTypeKind::Object(object) => out.extend(if construct {
            &object.construct_signatures
        } else {
            &object.call_signatures
        }),
        TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members) => {
            for member in members {
                collect_signatures(facts, *member, construct, out, seen);
            }
        }
        TsTypeKind::TypeParameter {
            constraint: Some(constraint),
            ..
        } => collect_signatures(facts, *constraint, construct, out, seen),
        _ => {}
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

impl<'a> Visit<'a> for Collector<'_, '_> {
    /// Member targets of assignments are writes; the assigned value flows
    /// into the target.
    fn visit_assignment_expression(&mut self, assignment: &oxc::ast::ast::AssignmentExpression<'a>) {
        let carries_value = matches!(
            assignment.operator,
            AssignmentOperator::Assign
                | AssignmentOperator::LogicalAnd
                | AssignmentOperator::LogicalOr
                | AssignmentOperator::LogicalNullish
        );
        if carries_value {
            let slot = match &assignment.left {
                AssignmentTarget::AssignmentTargetIdentifier(identifier) => self.type_of(identifier.span),
                AssignmentTarget::StaticMemberExpression(member) => self.type_of(member.span),
                AssignmentTarget::ComputedMemberExpression(member) => self.type_of(member.span),
                AssignmentTarget::PrivateFieldExpression(member) => self.type_of(member.span),
                // A destructuring target takes the value apart.
                _ => None,
            };
            self.flow(&assignment.right, slot);
        }
        walk::walk_assignment_expression(self, assignment);
    }

    /// Records the member targets of assignments, updates and destructuring.
    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        self.write_target(target);
        walk::walk_simple_assignment_target(self, target);
    }

    /// Records `delete x.f` and `delete x[k]`.
    fn visit_unary_expression(&mut self, unary: &oxc::ast::ast::UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete {
            match &unary.argument {
                Expression::StaticMemberExpression(member) => {
                    let name = member.property.name.as_str().to_owned();
                    self.write(&member.object, Some(vec![name]));
                }
                Expression::ComputedMemberExpression(member) => {
                    let names = self.key_names(&member.expression);
                    self.write(&member.object, names);
                }
                _ => {}
            }
        }
        walk::walk_unary_expression(self, unary);
    }

    /// Arguments flow into parameters; the reflective writers write their
    /// target.
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.arguments(&call.callee, &call.arguments, false);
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
                && let Some(target) = call.arguments.first().and_then(Argument::as_expression)
            {
                let names = if keyed {
                    call.arguments
                        .get(1)
                        .and_then(Argument::as_expression)
                        .and_then(|key| self.key_names(key))
                } else {
                    None
                };
                self.write(target, names);
            }
        }
        walk::walk_call_expression(self, call);
    }

    /// Arguments flow into the constructor's parameters.
    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        self.arguments(&new.callee, &new.arguments, true);
        walk::walk_new_expression(self, new);
    }

    /// A tagged template's substitutions reach the tag untyped here.
    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        for expression in &tagged.quasi.expressions {
            self.flow(expression, None);
        }
        walk::walk_tagged_template_expression(self, tagged);
    }

    /// An initializer flows into its binding's declared type.
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let Some(init) = &declarator.init {
            let slot = match &declarator.id {
                BindingPattern::BindingIdentifier(binding) => self.type_of(binding.span),
                // A destructuring pattern reads the value's parts.
                _ => self.type_of(init.span()),
            };
            self.flow(init, slot);
        }
        walk::walk_variable_declarator(self, declarator);
    }

    /// A parameter default flows into the parameter's type.
    fn visit_formal_parameter(&mut self, param: &FormalParameter<'a>) {
        if let Some(init) = &param.initializer {
            let slot = match &param.pattern {
                BindingPattern::BindingIdentifier(binding) => self.type_of(binding.span),
                _ => self.type_of(init.span()),
            };
            self.flow(init, slot);
        }
        walk::walk_formal_parameter(self, param);
    }

    /// A field initializer flows into the field's type.
    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        if let Some(value) = &property.value {
            let slot = property
                .type_annotation
                .as_ref()
                .and_then(|annotation| self.annotation_type(&annotation.type_annotation))
                .or_else(|| self.type_of(property.key.span()));
            self.flow(value, slot);
        }
        walk::walk_property_definition(self, property);
    }

    /// The elements of an object literal flow into the literal's type.
    fn visit_object_expression(&mut self, object: &oxc::ast::ast::ObjectExpression<'a>) {
        let slot = self.type_of(object.span);
        for property in &object.properties {
            match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    // A method or accessor body is no value stored here.
                    if !property.method && property.kind == oxc::ast::ast::PropertyKind::Init {
                        self.flow(&property.value, slot);
                    }
                }
                ObjectPropertyKind::SpreadProperty(spread) => self.flow(&spread.argument, slot),
            }
        }
        walk::walk_object_expression(self, object);
    }

    /// The elements of an array literal flow into the literal's type.
    fn visit_array_expression(&mut self, array: &oxc::ast::ast::ArrayExpression<'a>) {
        let slot = self.type_of(array.span);
        for element in &array.elements {
            match element {
                oxc::ast::ast::ArrayExpressionElement::SpreadElement(spread) => {
                    self.flow(&spread.argument, slot);
                }
                other => {
                    if let Some(value) = other.as_expression() {
                        self.flow(value, slot);
                    }
                }
            }
        }
        walk::walk_array_expression(self, array);
    }

    /// A cast converts its operand to the asserted type.
    fn visit_ts_as_expression(&mut self, cast: &oxc::ast::ast::TSAsExpression<'a>) {
        let slot = self.type_of(cast.span);
        self.flow_as(&cast.expression, slot, FlowKind::Cast);
        walk::walk_ts_as_expression(self, cast);
    }

    /// A cast converts its operand to the asserted type.
    fn visit_ts_type_assertion(&mut self, cast: &oxc::ast::ast::TSTypeAssertion<'a>) {
        let slot = self.type_of(cast.span);
        self.flow_as(&cast.expression, slot, FlowKind::Cast);
        walk::walk_ts_type_assertion(self, cast);
    }

    /// A thrown value reaches a `catch` binding typed `unknown`.
    fn visit_throw_statement(&mut self, statement: &ThrowStatement<'a>) {
        self.flow(&statement.argument, None);
        walk::walk_throw_statement(self, statement);
    }

    /// A yielded value reaches the caller untyped here.
    fn visit_yield_expression(&mut self, expression: &YieldExpression<'a>) {
        if let Some(argument) = &expression.argument {
            self.flow(argument, None);
        }
        walk::walk_yield_expression(self, expression);
    }

    /// A `for (x.f of ..)` target is written with each element.
    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        if !matches!(statement.left, oxc::ast::ast::ForStatementLeft::VariableDeclaration(_)) {
            self.flow(&statement.right, None);
        }
        walk::walk_for_of_statement(self, statement);
    }

    /// A returned value flows into the declared return type.
    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        if let Some(argument) = &statement.argument
            && let Some(Some(slot)) = self.returns.last()
        {
            let slot = *slot;
            self.flow(argument, Some(slot));
        }
        walk::walk_return_statement(self, statement);
    }

    /// Tracks the declared return type of the function being walked.
    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let declared = function
            .return_type
            .as_ref()
            .and_then(|annotation| self.annotation_type(&annotation.type_annotation));
        self.returns.push(declared);
        walk::walk_function(self, function, flags);
        self.returns.pop();
    }

    /// Tracks the declared return type of the arrow being walked; an
    /// expression body is its return.
    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let declared = arrow
            .return_type
            .as_ref()
            .and_then(|annotation| self.annotation_type(&annotation.type_annotation));
        if let Some(declared) = declared
            && let Some(body) = arrow.get_expression()
        {
            self.flow(body, Some(declared));
        }
        self.returns.push(declared);
        walk::walk_arrow_function_expression(self, arrow);
        self.returns.pop();
    }
}
