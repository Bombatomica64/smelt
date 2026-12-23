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
//!   `null as any` is one and `{ a: 1 } as any` is not;
//! - **steps**: an argument that names a parameter passes on what it holds, so
//!   a parameter reached only through another function is found too.
//!
//! The answer covers calls the checker resolves to one declaration with a
//! body. A call through a function value names no declaration here.

use std::collections::{HashMap, HashSet};

use tsrs_ast::{Kind, Node, SourceFile};
use tsrs_checker::{Type, TypeFlags};
use tsrs_core::P;

use crate::convert::{Converter, location_of};

/// A parameter: its file's program path, and where its name starts.
type Parameter = (String, u32);

/// The arguments seen so far, as the values they bring to parameters.
#[derive(Default)]
pub(crate) struct UncheckedValues {
    /// Parameters given an unchecked value that may be absent.
    sources: HashSet<Parameter>,
    /// For each parameter, those it is passed on to.
    passed_to: HashMap<Parameter, Vec<Parameter>>,
}

impl UncheckedValues {
    /// Records the arguments of every call and `new` in `file`.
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
        }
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
            .and_then(implementation)
        else {
            return;
        };
        let parameters = declaration.parameters().iter().filter(|parameter| {
            // A `this` parameter takes no argument.
            let name = parameter.as_parameter_declaration().name();
            name.kind() != Kind::Identifier || name.text() != "this"
        });
        for (&argument, &parameter) in call.arguments().iter().zip(parameters) {
            if argument.kind() == Kind::SpreadElement
                || parameter
                    .as_parameter_declaration()
                    .dot_dot_dot_token()
                    .is_some()
            {
                return;
            }
            if let Some(parameter) = named_parameter(parameter) {
                self.collect_value(converter, argument, &parameter);
            }
        }
    }

    /// Records what `value` brings to `parameter`.
    fn collect_value(
        &mut self,
        converter: &mut Converter<'_>,
        value: P<Node>,
        parameter: &Parameter,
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
                    if unchecked && may_be_absent(ty) {
                        self.sources.insert(parameter.clone());
                    } else if let Some(holder) = parameter_read(converter, node) {
                        self.passed_to
                            .entry(holder)
                            .or_default()
                            .push(parameter.clone());
                    }
                }
            }
        }
    }

    /// Every parameter such a value reaches, directly or passed on.
    pub(crate) fn reached(self) -> HashSet<Parameter> {
        let mut work: Vec<Parameter> = self.sources.into_iter().collect();
        let mut reached = HashSet::new();
        while let Some(parameter) = work.pop() {
            if let Some(next) = self.passed_to.get(&parameter) {
                work.extend(next.iter().filter(|to| !reached.contains(*to)).cloned());
            }
            reached.insert(parameter);
        }
        reached
    }
}

/// The declaration whose body a call of `declaration` runs: itself, or the
/// implementation behind an overload.
fn implementation(declaration: P<Node>) -> Option<P<Node>> {
    if declaration.body().is_some() {
        return Some(declaration);
    }
    declaration
        .symbol()?
        .declarations()
        .iter()
        .copied()
        .find(|other| other.kind() == declaration.kind() && other.body().is_some())
}

/// `parameter`, when it declares one name.
fn named_parameter(parameter: P<Node>) -> Option<Parameter> {
    let name = parameter.as_parameter_declaration().name();
    if name.kind() != Kind::Identifier {
        return None;
    }
    let location = location_of(name)?;
    Some((location.file, location.start))
}

/// The parameter whose value `node` reads.
fn parameter_read(converter: &mut Converter<'_>, node: P<Node>) -> Option<Parameter> {
    if node.kind() != Kind::Identifier {
        return None;
    }
    let declaration = converter
        .checker()
        .get_symbol_at_location_exported(node)?
        .value_declaration()?;
    (declaration.kind() == Kind::Parameter)
        .then(|| named_parameter(declaration))
        .flatten()
}

/// Whether a value of type `ty` can be `null` or `undefined`.
fn may_be_absent(ty: P<Type>) -> bool {
    let absent = TypeFlags::Any
        | TypeFlags::Unknown
        | TypeFlags::Null
        | TypeFlags::Undefined
        | TypeFlags::Void;
    ty.flags().intersects(absent)
        || (ty.flags().intersects(TypeFlags::Union)
            && ty.types().iter().any(|arm| arm.flags().intersects(absent)))
}
