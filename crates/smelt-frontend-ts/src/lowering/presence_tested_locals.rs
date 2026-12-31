//! Locals that hold a keyed read the program itself tests for presence.
//!
//! Without `noUncheckedIndexedAccess`, TypeScript types `record[key]` as the
//! record's value type even though a missing key reads `undefined`. Code that
//! knows better says so with a guard on the local it stored the read in:
//!
//! ```ts
//! let nextNode: Node
//! nextNode = node.children[token]
//! if (!nextNode) {
//!   nextNode = node.children[token] = new Node()
//! }
//! ```
//!
//! (Hono's reg-exp router `Node#insert`.) Lowered at its declared type, the
//! local cannot hold the absent value: the read was unwrapped on assignment
//! (a panic for a missing key) and `!nextNode` folded to `false` because a
//! class value is always truthy. A hand-written Rust port would hold an
//! `Option<Node>` there, and that is what these locals get: a binding that is
//! both ASSIGNED a keyed read and TRUTHINESS-TESTED in the same function is
//! widened to `T | undefined`, so the read keeps its absence and the guard is
//! a real presence test. Every later use at the declared type goes through the
//! ordinary optional-to-required coercion, exactly as for a source-spelled
//! `let nextNode: Node | undefined`.
//!
//! A local whose type has FALSY inhabitants (`string`, `number`, `boolean`)
//! needs the widening only when the program compares it with `undefined` or
//! `null` explicitly: a truthiness test already reads the missing read's Rust
//! default (`""`, `0`, `false`) as falsy, but `nextP === undefined` cannot be
//! answered by a default. Hono's trie-router `insert` reads
//! `const nextP = parts[++i]` and tests `nextP === undefined` to detect the
//! last path segment; lowered at `string` the test folded to `false` and a
//! suffix wildcard (`/assets*`) was never registered as a pattern. So every
//! widened binding also records which kind of test it saw
//! ([`PresenceTest`]).
//!
//! An assertion (`xs[i]!`, `xs[i] as Node`, `map.get(key)!`) changes the static
//! type and never the value, so an asserted initializer is one that may be
//! absent too, and so is the declaration `let node!: Node`. The same holds with
//! no local at all: `while (stack[top]!)` tests the read itself. The scan
//! therefore also records every expression whose own value a test looks at, and
//! those lower to the value they really have ([`PresenceTests::observed`]).
//!
//! `let node: Node` without a value is one that may be absent where the source
//! reads it as `node!`: TypeScript asks for the `!` where it finds a path that
//! assigns nothing.
//!
//! A parameter is widened only where its own function asks whether it is there
//! ([`Frame::guarded`]): it asks for the type it declares otherwise. Handing a
//! value to a widened parameter (`takes(p)` with
//! `const takes = (p: Node) => (p ? ..)`) tests it. Functions are matched by name
//! and position within the module.
//!
//! The scan is purely syntactic. A test or an assignment in a nested closure
//! counts for the function that declares the name.

use std::collections::{HashMap, HashSet};

use oxc::ast::ast::{
    AssignmentExpression, AssignmentOperator, AssignmentTarget, BinaryExpression, BindingPattern,
    ConditionalExpression, Expression, IfStatement, LogicalExpression, Program, UnaryExpression,
    UnaryOperator, VariableDeclarator, WhileStatement,
};
use oxc::ast_visit::Visit;
use oxc::span::GetSpan;

use super::peel::{Wrappers, peel};

/// The strongest presence test a widened local is subjected to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::lowering) enum PresenceTest {
    /// Every use needs an object (`x.name`, `x()`), which throws for an absent
    /// value. The type's Rust default would go on instead.
    Object,
    /// Only truthiness tests (`!x`, `if (x)`, `x && ..`): a type whose Rust
    /// default is already falsy answers these without widening.
    Truthiness,
    /// The value is handed on (an argument, a result, a property, a list
    /// element, an assigned value) where its type may be required, which is
    /// where an absent one throws.
    HandedOver,
    /// Handed on or given an optional value, and tested by truthiness besides.
    TestedAndHandedOver,
    /// An explicit nullish comparison (`x === undefined`, `x == null`): only
    /// an optional type can answer it, whatever the declared type.
    NullishComparison,
    /// A use that tells `undefined` from any other value without comparing
    /// (`typeof x`, `x ?? y`, `x?.name`).
    Value,
}

/// What a program tests for presence.
#[derive(Debug, Default)]
pub(in crate::lowering) struct PresenceTests {
    /// Binding-identifier span starts of every local that should be widened to
    /// an optional type (see the module docs), with the strongest test it saw.
    pub(in crate::lowering) widened: HashMap<u32, PresenceTest>,
    /// The span of each expression whose value such a test looks at, directly
    /// or through a widened local, with the strongest one. Every assertion
    /// around the value has an entry, and so has the value itself.
    pub(in crate::lowering) observed: HashMap<(u32, u32), PresenceTest>,
    /// The spans in `observed` of values such a test reads directly: no local of
    /// a declared type stands between them.
    pub(in crate::lowering) in_place: HashSet<(u32, u32)>,
    /// The span of each call whose answer such a test looks at, directly or
    /// through a local, with the strongest one.
    pub(in crate::lowering) answers: HashMap<(u32, u32), PresenceTest>,
}

/// The strongest test the functions of each name put each parameter to.
type TestedParams = HashMap<(String, usize), PresenceTest>;

/// The presence tests of `program`.
pub(super) fn presence_tests(program: &Program<'_>) -> PresenceTests {
    let scan = |known| {
        let mut collector = PresenceTestedLocalCollector {
            frames: vec![Frame::default()],
            tests: PresenceTests::default(),
            function_name: None,
            visits_items: false,
            known,
            found: TestedParams::new(),
        };
        collector.visit_program(program);
        collector.pop_frame();
        collector
    };
    // A function may be called before it is declared, so its parameters are
    // found first. What they are does not depend on the calls.
    let parameters = scan(TestedParams::new()).found;
    scan(parameters).tests
}

/// Per-function facts gathered while walking one function body.
#[derive(Default)]
struct Frame {
    /// Binding span starts of each name declared in this function.
    declarations: HashMap<String, Vec<u32>>,
    /// Names given a value that may be absent although its type says it is
    /// present, with the spans of those values (see [`value_spans`]). A name
    /// declared `let name!: T` has none.
    unproven: HashMap<String, Vec<(u32, u32)>>,
    /// Names declared without a value.
    unset: HashSet<String>,
    /// Names read as `name!`.
    claimed: HashSet<String>,
    /// The calls each name is given the answer of.
    answers: HashMap<String, Vec<(u32, u32)>>,
    /// How often each name is mentioned.
    mentions: HashMap<String, usize>,
    /// How often each name is mentioned to be tested, used as an object or
    /// assigned: everywhere an absent value has a meaning of its own.
    answered: HashMap<String, usize>,
    /// How often each name is handed on ([`PresenceTest::HandedOver`]).
    handed: HashMap<String, usize>,
    /// Names given a keyed read (`a[k]`) nothing asserts present: handed on, it
    /// is the value its type gives a missing element.
    unasserted: HashSet<String>,
    /// Names given a value `!` asserts whose own type says it may be absent
    /// (`m.get(k)!`): no default stands in for it, whatever test it meets.
    optional: HashSet<String>,
    /// Names given a value only `as` asserts, with the spans of those values.
    asserted: HashMap<String, Vec<(u32, u32)>>,
    /// Names whose presence this function tests, with the strongest test.
    tested: HashMap<String, PresenceTest>,
    /// Names this function asks the presence of in its own body, with the
    /// strongest test: by truthiness, `?.`, `??`, a comparison with `null` or
    /// `undefined`, or one of `typeof x` with `"undefined"`. Any other `typeof x`
    /// and `x === y` read the value and ask nothing.
    guarded: HashMap<String, PresenceTest>,
    /// Binding span start of each simple parameter of this function, with its
    /// position.
    params: HashMap<String, (u32, usize)>,
    /// What the program calls this function, when it names it.
    function_name: Option<String>,
}

impl Frame {
    /// Whether `value` reads a member of an object only `as` asserts to have it
    /// (`(x as Named).name`, or `y.name` of a `const y = x as Named`).
    fn reads_asserted_member(&self, value: &Expression<'_>) -> bool {
        let Expression::StaticMemberExpression(member) = value.without_parentheses() else {
            return false;
        };
        !member.optional
            && match member.object.without_parentheses() {
                Expression::TSAsExpression(_) | Expression::TSTypeAssertion(_) => true,
                Expression::Identifier(object) => self.asserted.contains_key(object.name.as_str()),
                _ => self.reads_asserted_member(&member.object),
            }
    }

    /// The strongest test of `name`, a local whose value may be absent: `None`
    /// where some mention passes the value on to a slot of its declared type,
    /// and no mention tests it.
    fn test_of(&self, name: &str) -> Option<PresenceTest> {
        let tested = self.tested.get(name).copied();
        let count = |counts: &HashMap<String, usize>| counts.get(name).copied().unwrap_or(0);
        let handed = if self.unasserted.contains(name) {
            0
        } else {
            count(&self.handed)
        };
        let settled = count(&self.answered).saturating_add(handed) == count(&self.mentions);
        let optional = tested.is_some() && self.optional.contains(name);
        if optional || handed > 0 && (settled || tested.is_some()) {
            return Some(tested.map_or(PresenceTest::HandedOver, |test| {
                test.max(PresenceTest::TestedAndHandedOver)
            }));
        }
        tested.or_else(|| settled.then_some(PresenceTest::Object))
    }
}

/// AST visitor collecting [`presence_tests`].
struct PresenceTestedLocalCollector {
    /// Innermost function last; the program body is the bottom frame.
    frames: Vec<Frame>,
    /// Accumulated result.
    tests: PresenceTests,
    /// The name of the function expression visited next.
    function_name: Option<String>,
    /// Whether the declaration visited next is the head of a `for (.. of ..)`,
    /// which gives its variable a value.
    visits_items: bool,
    /// The tested parameters the last scan found.
    known: TestedParams,
    /// Those this scan finds.
    found: TestedParams,
}

impl PresenceTestedLocalCollector {
    /// Close the innermost function and record its widened bindings.
    fn pop_frame(&mut self) {
        let Some(mut frame) = self.frames.pop() else {
            return;
        };
        for name in frame.claimed.intersection(&frame.unset) {
            frame.unproven.entry(name.clone()).or_default();
        }
        #[expect(clippy::iter_over_hash_type, reason = "`max` per span commutes")]
        for (name, calls) in &frame.answers {
            if let Some(test) = frame.tested.get(name) {
                for call in calls {
                    strengthen(&mut self.tests.answers, *call, *test);
                }
            }
        }
        #[expect(clippy::iter_over_hash_type, reason = "`max` per span commutes")]
        for (name, (span, position)) in &frame.params {
            // A parameter the body tests for presence accepts an absent value
            // whatever its annotation says: `options?.times` on `options: Options`
            // is valid for `null as any`, and only `Option` can hold it.
            if let Some(test) = frame.guarded.get(name).copied() {
                strengthen(&mut self.tests.widened, *span, test);
                if let Some(function) = &frame.function_name {
                    strengthen(&mut self.found, (function.clone(), *position), test);
                }
            }
        }
        #[expect(clippy::iter_over_hash_type, reason = "`max` per span commutes")]
        for (name, values) in &frame.unproven {
            let (Some(test), Some(spans)) = (frame.test_of(name), frame.declarations.get(name))
            else {
                continue;
            };
            for span in spans {
                strengthen(&mut self.tests.widened, *span, test);
            }
            for value in values {
                strengthen(&mut self.tests.observed, *value, test);
            }
        }
        #[expect(clippy::iter_over_hash_type, reason = "`max` per span commutes")]
        for (name, values) in &frame.asserted {
            // An object use needs no other type here: the value's own says it.
            if let Some(test) = frame
                .test_of(name)
                .filter(|test| *test != PresenceTest::Object)
            {
                for value in values {
                    strengthen(&mut self.tests.observed, *value, test);
                }
            }
        }
        // What this function does with a name it captures counts where the name
        // is declared.
        let Some(outer) = self.frames.last_mut() else {
            return;
        };
        let captured = |name: &String| {
            !frame.declarations.contains_key(name) && !frame.params.contains_key(name)
        };
        #[expect(clippy::iter_over_hash_type, reason = "`max` per name commutes")]
        for (name, test) in &frame.tested {
            if captured(name) {
                strengthen(&mut outer.tested, name.clone(), *test);
            }
        }
        #[expect(clippy::iter_over_hash_type, reason = "each name has its own entry")]
        for (name, count) in &frame.mentions {
            if captured(name) {
                *outer.mentions.entry(name.clone()).or_default() += count;
            }
        }
        #[expect(clippy::iter_over_hash_type, reason = "each name has its own entry")]
        for (name, count) in &frame.answered {
            if captured(name) {
                *outer.answered.entry(name.clone()).or_default() += count;
            }
        }
        #[expect(clippy::iter_over_hash_type, reason = "each name has its own entry")]
        for (name, count) in &frame.handed {
            if captured(name) {
                *outer.handed.entry(name.clone()).or_default() += count;
            }
        }
        outer
            .claimed
            .extend(frame.claimed.iter().filter(|name| captured(name)).cloned());
        outer.unasserted.extend(
            frame
                .unasserted
                .iter()
                .filter(|name| captured(name))
                .cloned(),
        );
        #[expect(clippy::iter_over_hash_type, reason = "each name has its own entry")]
        for (name, values) in &frame.unproven {
            if captured(name) {
                outer
                    .unproven
                    .entry(name.clone())
                    .or_default()
                    .extend_from_slice(values);
            }
        }
    }

    /// Remember the simple parameters of the function just entered.
    fn record_params(&mut self, params: &oxc::ast::ast::FormalParameters<'_>) {
        if let Some(frame) = self.frame() {
            for (position, param) in params.items.iter().enumerate() {
                if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                    frame
                        .params
                        .insert(binding.name.to_string(), (binding.span.start, position));
                }
            }
        }
    }

    /// The innermost function's facts (the program frame is always present
    /// while walking; a missing one records nothing).
    fn frame(&mut self) -> Option<&mut Frame> {
        self.frames.last_mut()
    }

    /// Record that the source asks whether `expression` is there.
    fn record_guard(&mut self, expression: &Expression<'_>, test: PresenceTest) {
        if let Expression::Identifier(identifier) = peel(expression, Wrappers::Transparent)
            && let Some(frame) = self.frame()
        {
            strengthen(&mut frame.guarded, identifier.name.to_string(), test);
        }
        self.record_test(expression, test);
    }

    /// Record a presence test of kind `test` of `expression`: of the name it
    /// reads, or of its own value. The strongest kind seen is kept.
    fn record_test(&mut self, expression: &Expression<'_>, test: PresenceTest) {
        if let Expression::Identifier(identifier) = peel(expression, Wrappers::Transparent) {
            if let Some(frame) = self.frame() {
                strengthen(&mut frame.tested, identifier.name.to_string(), test);
                *frame
                    .answered
                    .entry(identifier.name.to_string())
                    .or_default() += 1;
            }
        } else {
            for span in value_spans(expression) {
                strengthen(&mut self.tests.observed, span, test);
                self.tests.in_place.insert(span);
            }
            if let Some(call) = answering_call(expression) {
                strengthen(&mut self.tests.answers, call, test);
            }
        }
    }

    /// Record that the source uses `expression` as an object, when it is a name.
    fn record_object_use(&mut self, expression: &Expression<'_>) {
        if let Expression::Identifier(identifier) = peel(expression, Wrappers::Transparent) {
            self.record_answered(&identifier.name);
        }
    }

    /// Record one mention of `name` where an absent value has its own meaning.
    fn record_answered(&mut self, name: &str) {
        if let Some(frame) = self.frame() {
            *frame.answered.entry(name.to_owned()).or_default() += 1;
        }
    }

    /// Record that the source hands `expression` on, when it is a name.
    fn record_handed(&mut self, expression: &Expression<'_>) {
        if let Expression::Identifier(identifier) = peel(expression, Wrappers::Transparent)
            && let Some(frame) = self.frame()
        {
            *frame.handed.entry(identifier.name.to_string()).or_default() += 1;
        }
    }

    /// Record that `name` is given `value`, when it may be absent although its
    /// type says it is present.
    fn record_value(&mut self, name: &str, value: &Expression<'_>) {
        let Some(frame) = self.frame() else {
            return;
        };
        if let Some(call) = answering_call(value) {
            frame.answers.entry(name.to_owned()).or_default().push(call);
        }
        if asserts_type_only(value) {
            // Whether this one may be absent is for the value's type to say.
            frame
                .asserted
                .entry(name.to_owned())
                .or_default()
                .extend(value_spans(value));
        } else if frame.reads_asserted_member(value) {
            frame
                .unproven
                .entry(name.to_owned())
                .or_default()
                .extend(value_spans(value));
        } else if is_unproven(value) {
            if matches!(
                value.without_parentheses(),
                Expression::ComputedMemberExpression(_)
            ) {
                frame.unasserted.insert(name.to_owned());
            } else if !matches!(
                peel(value, Wrappers::Transparent),
                Expression::ComputedMemberExpression(_)
            ) {
                frame.optional.insert(name.to_owned());
            }
            frame
                .unproven
                .entry(name.to_owned())
                .or_default()
                .extend(value_spans(value));
        }
    }
}

/// Keep the stronger of `test` and what `tests` has for `key`.
fn strengthen<K: Eq + std::hash::Hash>(
    tests: &mut HashMap<K, PresenceTest>,
    key: K,
    test: PresenceTest,
) {
    let entry = tests.entry(key).or_insert(test);
    *entry = (*entry).max(test);
}

/// The spans of `expression` and of every value inside its parentheses and
/// assertions.
fn value_spans(expression: &Expression<'_>) -> Vec<(u32, u32)> {
    let mut spans = Vec::new();
    let mut value = expression;
    loop {
        let span = value.span();
        spans.push((span.start, span.end));
        value = match value {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            _ => return spans,
        };
    }
}

/// The span of the call that `expression` is the answer of, awaited or not, whatever
/// asserts it.
fn answering_call(expression: &Expression<'_>) -> Option<(u32, u32)> {
    match peel(expression, Wrappers::Transparent) {
        Expression::CallExpression(call) => Some((call.span.start, call.span.end)),
        Expression::AwaitExpression(awaited) => answering_call(&awaited.argument),
        _ => None,
    }
}

/// Return whether `expression` spells `null` or `undefined`.
fn is_nullish_literal(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::NullLiteral(_) => true,
        Expression::Identifier(identifier) => identifier.name == "undefined",
        _ => false,
    }
}

/// `x`, where `left` is `typeof x` and `right` is `"undefined"`: the comparison
/// asks whether `x` is there.
fn typeof_undefined_operand<'e, 'a>(
    left: &'e Expression<'a>,
    right: &Expression<'_>,
) -> Option<&'e Expression<'a>> {
    match (left.without_parentheses(), right.without_parentheses()) {
        (Expression::UnaryExpression(unary), Expression::StringLiteral(text))
            if unary.operator == UnaryOperator::Typeof && text.value == "undefined" =>
        {
            Some(&unary.argument)
        }
        _ => None,
    }
}

/// Whether the value of `expression` may be absent although its type says it is
/// present: a read by computed key (`a[k]`), whatever asserts its type, or one
/// `!` says is present.
fn is_unproven(expression: &Expression<'_>) -> bool {
    matches!(
        peel(expression, Wrappers::Casts),
        Expression::ComputedMemberExpression(_) | Expression::TSNonNullExpression(_)
    )
}

/// Whether `expression` is a value of any other form under an `as`.
fn asserts_type_only(expression: &Expression<'_>) -> bool {
    !is_unproven(expression)
        && matches!(
            expression.without_parentheses(),
            Expression::TSAsExpression(_) | Expression::TSTypeAssertion(_)
        )
}

impl<'a> Visit<'a> for PresenceTestedLocalCollector {
    /// Counts the mentions of each name.
    fn visit_identifier_reference(&mut self, identifier: &oxc::ast::ast::IdentifierReference<'a>) {
        if let Some(frame) = self.frame() {
            *frame
                .mentions
                .entry(identifier.name.to_string())
                .or_default() += 1;
        }
    }

    /// Visits a call, which needs its callee.
    fn visit_call_expression(&mut self, call: &oxc::ast::ast::CallExpression<'a>) {
        if call.optional {
            self.record_guard(&call.callee, PresenceTest::Value);
        } else {
            self.record_object_use(&call.callee);
        }
        let mut callee = match &call.callee {
            Expression::Identifier(callee) => Some(callee.name.to_string()),
            _ => None,
        };
        for (position, argument) in call.arguments.iter().enumerate() {
            let Some(argument) = argument.as_expression() else {
                // The positions after a spread are not known.
                callee = None;
                continue;
            };
            let test = callee
                .clone()
                .and_then(|name| self.known.get(&(name, position)).copied());
            match test {
                Some(test) => self.record_test(argument, test),
                None => self.record_handed(argument),
            }
        }
        oxc::ast_visit::walk::walk_call_expression(self, call);
    }

    /// Visits `new`, which hands its arguments over.
    fn visit_new_expression(&mut self, created: &oxc::ast::ast::NewExpression<'a>) {
        for argument in &created.arguments {
            if let Some(argument) = argument.as_expression() {
                self.record_handed(argument);
            }
        }
        oxc::ast_visit::walk::walk_new_expression(self, created);
    }

    /// Visits a `return`, which hands its value over.
    fn visit_return_statement(&mut self, statement: &oxc::ast::ast::ReturnStatement<'a>) {
        if let Some(value) = &statement.argument {
            self.record_handed(value);
        }
        oxc::ast_visit::walk::walk_return_statement(self, statement);
    }

    /// Visits a property of an object literal, which holds the value.
    fn visit_object_property(&mut self, property: &oxc::ast::ast::ObjectProperty<'a>) {
        self.record_handed(&property.value);
        oxc::ast_visit::walk::walk_object_property(self, property);
    }

    /// Visits an array literal, which holds its elements.
    fn visit_array_expression(&mut self, array: &oxc::ast::ast::ArrayExpression<'a>) {
        for element in &array.elements {
            if let Some(element) = element.as_expression() {
                self.record_handed(element);
            }
        }
        oxc::ast_visit::walk::walk_array_expression(self, array);
    }

    /// Visits a function to collect presence-tested locals.
    fn visit_function(
        &mut self,
        function: &oxc::ast::ast::Function<'a>,
        flags: oxc::syntax::scope::ScopeFlags,
    ) {
        let given = self.function_name.take();
        let function_name = function.id.as_ref().map(|id| id.name.to_string()).or(given);
        self.frames.push(Frame {
            function_name,
            ..Frame::default()
        });
        self.record_params(&function.params);
        oxc::ast_visit::walk::walk_function(self, function, flags);
        self.pop_frame();
    }

    /// Visits a arrow function to collect presence-tested locals.
    fn visit_arrow_function_expression(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'a>,
    ) {
        let function_name = self.function_name.take();
        self.frames.push(Frame {
            function_name,
            ..Frame::default()
        });
        self.record_params(&arrow.params);
        if let Some(value) = arrow.get_expression() {
            self.record_handed(value);
        }
        oxc::ast_visit::walk::walk_arrow_function_expression(self, arrow);
        self.pop_frame();
    }

    /// Visits what a `for (.. of ..)` or `for (.. in ..)` gives each item to.
    fn visit_for_statement_left(&mut self, left: &oxc::ast::ast::ForStatementLeft<'a>) {
        self.visits_items = true;
        oxc::ast_visit::walk::walk_for_statement_left(self, left);
        self.visits_items = false;
    }

    /// Visits `value!`, which says that `value` is there.
    fn visit_ts_non_null_expression(&mut self, asserted: &oxc::ast::ast::TSNonNullExpression<'a>) {
        if let Expression::Identifier(identifier) = asserted.expression.without_parentheses()
            && let Some(frame) = self.frame()
        {
            frame.claimed.insert(identifier.name.to_string());
        }
        oxc::ast_visit::walk::walk_ts_non_null_expression(self, asserted);
    }

    /// Visits a variable declarator to collect presence-tested locals.
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        let visits_items = std::mem::take(&mut self.visits_items);
        if let BindingPattern::BindingIdentifier(binding) = &declarator.id {
            let name = binding.name.to_string();
            if let Some(frame) = self.frame() {
                frame
                    .declarations
                    .entry(name.clone())
                    .or_default()
                    .push(binding.span.start);
                if declarator.definite {
                    frame.unproven.entry(name).or_default();
                } else if declarator.init.is_none() && !visits_items {
                    frame.unset.insert(name);
                }
            }
            if let Some(value) = &declarator.init {
                self.record_value(&binding.name, value);
                if matches!(
                    value.without_parentheses(),
                    Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                ) {
                    self.function_name = Some(binding.name.to_string());
                }
            }
        }
        oxc::ast_visit::walk::walk_variable_declarator(self, declarator);
    }

    /// Visits a assignment expression to collect presence-tested locals.
    fn visit_assignment_expression(&mut self, assign: &AssignmentExpression<'a>) {
        if assign.operator.is_assign() {
            self.record_handed(&assign.right);
        }
        if let AssignmentTarget::AssignmentTargetIdentifier(identifier) = &assign.left {
            // `x ??= y`, `x ||= y` and `x &&= y` test `x` first.
            let test = match assign.operator {
                AssignmentOperator::LogicalNullish => Some(PresenceTest::Value),
                AssignmentOperator::LogicalOr | AssignmentOperator::LogicalAnd => {
                    Some(PresenceTest::Truthiness)
                }
                _ => None,
            };
            if let (Some(test), Some(frame)) = (test, self.frame()) {
                strengthen(&mut frame.guarded, identifier.name.to_string(), test);
                strengthen(&mut frame.tested, identifier.name.to_string(), test);
            }
            self.record_value(&identifier.name, &assign.right);
            if assign.operator.is_assign() {
                self.record_answered(&identifier.name);
            }
        }
        oxc::ast_visit::walk::walk_assignment_expression(self, assign);
    }

    /// Visits a unary expression to collect presence-tested locals.
    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::LogicalNot {
            self.record_guard(&unary.argument, PresenceTest::Truthiness);
        } else if unary.operator == UnaryOperator::Typeof {
            self.record_test(&unary.argument, PresenceTest::Value);
        }
        oxc::ast_visit::walk::walk_unary_expression(self, unary);
    }

    /// Visits a if statement to collect presence-tested locals.
    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.record_guard(&statement.test, PresenceTest::Truthiness);
        oxc::ast_visit::walk::walk_if_statement(self, statement);
    }

    /// Visits `switch (typeof x)`, which asks whether `x` is there where a case
    /// is `"undefined"`.
    fn visit_switch_statement(&mut self, switch: &oxc::ast::ast::SwitchStatement<'a>) {
        let value = switch
            .cases
            .iter()
            .filter_map(|case| case.test.as_ref())
            .find_map(|test| typeof_undefined_operand(&switch.discriminant, test));
        if let Some(value) = value {
            self.record_guard(value, PresenceTest::Value);
        }
        for test in switch.cases.iter().filter_map(|case| case.test.as_ref()) {
            if is_nullish_literal(test) {
                self.record_guard(&switch.discriminant, PresenceTest::NullishComparison);
            }
        }
        oxc::ast_visit::walk::walk_switch_statement(self, switch);
    }

    /// Visits a while statement to collect presence-tested locals.
    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.record_guard(&statement.test, PresenceTest::Truthiness);
        oxc::ast_visit::walk::walk_while_statement(self, statement);
    }

    /// Visits a conditional expression to collect presence-tested locals.
    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        self.record_guard(&conditional.test, PresenceTest::Truthiness);
        oxc::ast_visit::walk::walk_conditional_expression(self, conditional);
    }

    /// Visits a logical expression to collect presence-tested locals.
    fn visit_logical_expression(&mut self, logical: &LogicalExpression<'a>) {
        if !logical.operator.is_coalesce() {
            self.record_guard(&logical.left, PresenceTest::Truthiness);
        } else if !matches!(
            logical.left.without_parentheses(),
            Expression::ComputedMemberExpression(_)
        ) {
            // `a[k] ?? b` reads the element or `b` in one step already.
            self.record_guard(&logical.left, PresenceTest::Value);
        }
        oxc::ast_visit::walk::walk_logical_expression(self, logical);
    }

    /// Visits `value?.member`, whose receiver the program tests for presence.
    fn visit_static_member_expression(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'a>,
    ) {
        if member.optional {
            self.record_guard(&member.object, PresenceTest::Value);
        } else {
            self.record_object_use(&member.object);
        }
        oxc::ast_visit::walk::walk_static_member_expression(self, member);
    }

    /// Visits `value?.[key]`, whose receiver the program tests for presence.
    fn visit_computed_member_expression(
        &mut self,
        member: &oxc::ast::ast::ComputedMemberExpression<'a>,
    ) {
        if member.optional {
            self.record_guard(&member.object, PresenceTest::Value);
        } else {
            self.record_object_use(&member.object);
        }
        oxc::ast_visit::walk::walk_computed_member_expression(self, member);
    }

    /// Visits a binary expression to collect presence-tested locals.
    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        // `x === undefined`, `x == null`, and their negations test presence
        // just as `!x` does.
        if binary.operator.is_equality() {
            if let Some(value) = typeof_undefined_operand(&binary.left, &binary.right)
                .or_else(|| typeof_undefined_operand(&binary.right, &binary.left))
            {
                self.record_guard(value, PresenceTest::Value);
            } else if is_nullish_literal(&binary.right) {
                self.record_guard(&binary.left, PresenceTest::NullishComparison);
            } else if is_nullish_literal(&binary.left) {
                self.record_guard(&binary.right, PresenceTest::NullishComparison);
            } else {
                // `x === y` is an answer for an absent operand as well, and a
                // falsy default compares as one where it matters.
                self.record_test(&binary.left, PresenceTest::Truthiness);
                self.record_test(&binary.right, PresenceTest::Truthiness);
            }
        }
        oxc::ast_visit::walk::walk_binary_expression(self, binary);
    }
}
