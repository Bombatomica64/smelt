//! Which parameters an absent value reaches although their type has none.
//!
//! TypeScript lets `any` into every type: `part(JSON.parse(text))` calls
//! `part(p: Part)` with whatever the text holds, `null` included. JavaScript
//! runs the body, and only a use of `p` as an object throws. A Rust `Part` has
//! no way to hold the `null`, so the parameter needs a type that does. This
//! module finds the parameters that need one, over the whole program:
//!
//! - **sources**: an argument whose value was `any` (or an asserted `unknown`)
//!   and may be `null` or `undefined`. Assertions are looked through, so
//!   `null as any` is one and `{ a: 1 } as any` is not. The value's own type
//!   says which absence it may be: `null as any` is never `undefined`;
//! - **steps**: an argument that names a parameter passes on what it holds, so
//!   a parameter reached only through another function is found too;
//! - **overrides**: a call of a method may run any override of it, so the
//!   parameters of a method and of the one it overrides are reached together.
//!
//! The answer covers calls the checker resolves to a function or a class
//! method. A call through a function value or an interface names no declaration
//! with a body here.

#![expect(
    clippy::redundant_pub_crate,
    reason = "pub(crate) makes the crate-internal visibility explicit; plain pub would trip rustc's unreachable_pub instead"
)]

use std::collections::HashMap;

use smelt_ts_model::Absences;
use tsrs_ast::{Kind, ModifierFlags, Node, SourceFile};
use tsrs_checker::{Type, TypeFlags};
use tsrs_core::P;

use crate::convert::{Converter, location_of};

/// A parameter or variable: its file's program path, and where its name (or a
/// parameter's pattern) starts.
pub(crate) type Binding = (String, u32);

/// The arguments seen so far, as the values they bring to parameters.
#[derive(Default)]
pub(crate) struct UncheckedValues {
    /// For each parameter given an unchecked value, the absent ones it may be.
    sources: HashMap<Binding, Absences>,
    /// For each parameter, those it is passed on to.
    passed_to: HashMap<Binding, Vec<Binding>>,
}

impl UncheckedValues {
    /// Records the arguments of every call and `new` in `file`, and what its
    /// classes override.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only the listed nodes give a binding a value"
    )]
    pub(crate) fn collect(&mut self, converter: &mut Converter<'_>, file: P<SourceFile>) {
        let mut work: Vec<P<Node>> = vec![file.as_node()];
        while let Some(node) = work.pop() {
            node.for_each_child(&mut |child| {
                work.push(child);
                false
            });
            if matches!(node.kind(), Kind::CallExpression | Kind::NewExpression) {
                self.collect_call(converter, node);
            }
            match node.kind() {
                Kind::ClassDeclaration | Kind::ClassExpression => {
                    self.collect_overrides(converter, node);
                }
                Kind::VariableDeclaration => {
                    let declaration = node.as_variable_declaration();
                    if let (Some(local), Some(value)) =
                        (named_binding(declaration.name()), declaration.initializer())
                    {
                        self.collect_value(converter, value, &local);
                    }
                }
                Kind::BinaryExpression => {
                    let assignment = node.as_binary_expression();
                    if assignment.operator_token().kind() == Kind::EqualsToken
                        && let Some(binding) = binding_read(converter, assignment.left())
                    {
                        self.collect_value(converter, assignment.right(), &binding);
                    }
                }
                _ => {}
            }
        }
    }

    /// Records that each method of `class` and the one it overrides run for the
    /// same calls.
    fn collect_overrides(&mut self, converter: &mut Converter<'_>, class: P<Node>) {
        let Some(symbol) = class.symbol() else {
            return;
        };
        let instance = converter
            .checker()
            .get_declared_type_of_symbol_exported(symbol);
        let bases = converter.checker().get_base_types_exported(instance);
        for &base in bases {
            for &method in class.members() {
                let Some(name) = method.name() else {
                    continue;
                };
                if method.kind() != Kind::MethodDeclaration
                    || method.body().is_none()
                    || method.modifier_flags().intersects(ModifierFlags::Static)
                    || name.kind() != Kind::Identifier
                {
                    continue;
                }
                let Some(overridden) = converter
                    .checker()
                    .get_property_of_type_exported(base, name.text())
                    .and_then(|property| property.value_declaration())
                    .and_then(callee_declaration)
                else {
                    continue;
                };
                for (parameter, base_parameter) in
                    arguments_order(method).zip(arguments_order(overridden))
                {
                    if let (Some(own), Some(inherited)) =
                        (named_parameter(parameter), named_parameter(base_parameter))
                    {
                        self.pass(own.clone(), inherited.clone());
                        self.pass(inherited, own);
                    }
                }
            }
        }
    }

    /// Records that what the parameter `from` holds also reaches `to`.
    fn pass(&mut self, from: Binding, to: Binding) {
        self.passed_to.entry(from).or_default().push(to);
    }

    /// Records the arguments of one call, up to the first spread.
    fn collect_call(&mut self, converter: &mut Converter<'_>, call: P<Node>) {
        if call.arguments().is_empty() {
            return;
        }
        let Some(declaration) = converter
            .checker()
            .get_resolved_signature_exported(call)
            .declaration()
            .and_then(callee_declaration)
        else {
            return;
        };
        for (&argument, parameter) in call.arguments().iter().zip(arguments_order(declaration)) {
            if argument.kind() == Kind::SpreadElement
                || parameter
                    .as_parameter_declaration()
                    .dot_dot_dot_token()
                    .is_some()
            {
                return;
            }
            if let Some(binding) = named_parameter(parameter) {
                self.collect_value(converter, argument, &binding);
            }
        }
    }

    /// Records what `value` brings to `parameter`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is a value of its own"
    )]
    fn collect_value(
        &mut self,
        converter: &mut Converter<'_>,
        value: P<Node>,
        parameter: &Binding,
    ) {
        // Each expression whose value may be the argument's, with whether an
        // assertion around it already let anything through.
        let mut work = vec![(value, false)];
        while let Some((node, asserted)) = work.pop() {
            let ty = converter.checker().get_type_at_location(node);
            let unchecked = asserted || ty.flags().intersects(TypeFlags::Any | TypeFlags::Unknown);
            match node.kind() {
                Kind::ParenthesizedExpression
                | Kind::AsExpression
                | Kind::TypeAssertionExpression
                | Kind::SatisfiesExpression
                | Kind::NonNullExpression => {
                    work.extend(node.expression().map(|inner| (inner, unchecked)));
                }
                Kind::ConditionalExpression => {
                    let choice = node.as_conditional_expression();
                    work.push((choice.when_true(), unchecked));
                    work.push((choice.when_false(), unchecked));
                }
                Kind::BinaryExpression => {
                    let binary = node.as_binary_expression();
                    match binary.operator_token().kind() {
                        // The left side is the value only when it is present.
                        Kind::QuestionQuestionToken
                        | Kind::BarBarToken
                        | Kind::CommaToken
                        | Kind::EqualsToken => work.push((binary.right(), unchecked)),
                        Kind::AmpersandAmpersandToken => {
                            work.push((binary.left(), unchecked));
                            work.push((binary.right(), unchecked));
                        }
                        _ => {}
                    }
                }
                _ => {
                    let absences = absences_of(ty);
                    if unchecked && !absences.is_empty() && !builds_an_object(node) {
                        let held = self.sources.entry(parameter.clone()).or_default();
                        *held = held.union(absences);
                    } else if let Some(holder) = binding_read(converter, node) {
                        self.pass(holder, parameter.clone());
                    }
                }
            }
        }
    }

    /// Every parameter such a value reaches, directly or passed on, with the
    /// absent values it may be.
    pub(crate) fn reached(self) -> HashMap<Binding, Absences> {
        let mut work: Vec<(Binding, Absences)> = self.sources.into_iter().collect();
        let mut reached: HashMap<Binding, Absences> = HashMap::new();
        while let Some((parameter, absences)) = work.pop() {
            let known = reached.get(&parameter).copied().unwrap_or_default();
            let held = known.union(absences);
            if held == known {
                continue;
            }
            if let Some(next) = self.passed_to.get(&parameter) {
                work.extend(next.iter().map(|to| (to.clone(), held)));
            }
            reached.insert(parameter, held);
        }
        reached
    }
}

/// The declaration whose parameters a call of `declaration` fills: itself, or
/// the implementation behind an overload. An abstract method has no body, and
/// stands for its overrides.
fn callee_declaration(declaration: P<Node>) -> Option<P<Node>> {
    if declaration.body().is_some() {
        return Some(declaration);
    }
    let implementation = declaration
        .symbol()?
        .declarations()
        .iter()
        .copied()
        .find(|other| other.kind() == declaration.kind() && other.body().is_some());
    implementation
        .or_else(|| (declaration.kind() == Kind::MethodDeclaration).then_some(declaration))
}

/// The parameters of `declaration` that take arguments, in order: a `this`
/// parameter takes none.
fn arguments_order(declaration: P<Node>) -> impl Iterator<Item = P<Node>> {
    declaration
        .parameters()
        .iter()
        .copied()
        .filter(|parameter| {
            let name = parameter.as_parameter_declaration().name();
            name.kind() != Kind::Identifier || name.text() != "this"
        })
}

/// `parameter`, when it declares one name or the members of an object.
fn named_parameter(parameter: P<Node>) -> Option<Binding> {
    let name = parameter.as_parameter_declaration().name();
    if name.kind() == Kind::ObjectBindingPattern {
        let location = location_of(name)?;
        return Some((location.file, location.start));
    }
    named_binding(name)
}

/// The binding `name` declares, when it is one name.
fn named_binding(name: P<Node>) -> Option<Binding> {
    if name.kind() != Kind::Identifier {
        return None;
    }
    let location = location_of(name)?;
    Some((location.file, location.start))
}

/// The parameter or variable whose value `node` reads.
fn binding_read(converter: &mut Converter<'_>, node: P<Node>) -> Option<Binding> {
    if node.kind() != Kind::Identifier {
        return None;
    }
    let declaration = converter
        .checker()
        .get_symbol_at_location_exported(node)?
        .value_declaration()?;
    if declaration.kind() == Kind::Parameter {
        named_parameter(declaration)
    } else if declaration.kind() == Kind::VariableDeclaration {
        named_binding(declaration.as_variable_declaration().name())
    } else {
        None
    }
}

/// Whether `node` calls one of the `Object` functions that TypeScript types
/// `any` although each returns an object.
fn builds_an_object(node: P<Node>) -> bool {
    if node.kind() != Kind::CallExpression {
        return false;
    }
    node.expression().is_some_and(|callee| {
        callee.kind() == Kind::PropertyAccessExpression
            && callee
                .expression()
                .is_some_and(|host| host.kind() == Kind::Identifier && host.text() == "Object")
            && callee
                .name()
                .is_some_and(|name| matches!(name.text(), "assign" | "create" | "fromEntries"))
    })
}

/// The absent values a value of type `ty` can be.
fn absences_of(ty: P<Type>) -> Absences {
    let flags = ty.flags();
    if flags.intersects(TypeFlags::Union) {
        return ty
            .types()
            .iter()
            .fold(Absences::default(), |all, &arm| all.union(absences_of(arm)));
    }
    let anything = flags.intersects(TypeFlags::Any | TypeFlags::Unknown);
    Absences {
        null: anything || flags.intersects(TypeFlags::Null),
        undefined: anything || flags.intersects(TypeFlags::Undefined | TypeFlags::Void),
    }
}
