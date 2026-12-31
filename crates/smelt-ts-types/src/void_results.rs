//! Whether a program reads what a call of a `() => void` answers.
//!
//! ```ts
//! const h: () => void = () => 2;
//! console.log(h());                    // 2
//! items.forEach(() => list.push(1));   // nothing reads it
//! ```
//!
//! A function type that answers `void` takes any function: its answer says nothing of the
//! value. Where no call reads one, the value is dropped and such a function is a plain Rust
//! `Fn()`. Where some call does, the program needs the value, whatever it is, so every such
//! function type answers one of no static type. It is asked of the whole program, since a
//! function goes from one such type to any other.
//!
//! A call of a function or a method that is declared with its body answers what the body
//! does, so it counts only where the body hands on a value the declaration does not name.

#![expect(
    clippy::redundant_pub_crate,
    reason = "pub(crate) makes the crate-internal visibility explicit; plain pub would trip rustc's unreachable_pub instead"
)]

use std::collections::HashSet;

use tsrs_ast::{Kind, Node, SourceFile};
use tsrs_checker::{ContextFlags, SignatureKind, TypeFlags};
use tsrs_core::P;

use crate::convert::{Converter, location_of};
use crate::missing_members::for_each_node;

/// Whether `file` reads the answer of a call whose type is `void`, of a function that
/// one of `files`, the program's own, declares.
pub(crate) fn reads_void_results(
    converter: &mut Converter<'_>,
    file: P<SourceFile>,
    files: &HashSet<String>,
) -> bool {
    let mut found = false;
    for_each_node(file.as_node(), &mut |node| {
        found = found
            || node.kind() == Kind::CallExpression
                && converter
                    .checker()
                    .get_type_at_location(node)
                    .flags()
                    .intersects(TypeFlags::Void)
                && is_read(converter, node)
                && may_answer(converter, node, files);
    });
    found
}

/// Whether the function that `call` runs may answer a value.
fn may_answer(converter: &mut Converter<'_>, call: P<Node>, files: &HashSet<String>) -> bool {
    let signature = converter.checker().get_resolved_signature_exported(call);
    let Some(declaration) = signature.declaration() else {
        return false;
    };
    let is_own = location_of(declaration).is_some_and(|location| files.contains(&location.file));
    let has_body = matches!(
        declaration.kind(),
        Kind::FunctionDeclaration | Kind::MethodDeclaration
    );
    is_own && (!has_body || returns_a_value(declaration))
}

/// Whether the body of `function` has a `return` of its own with a value.
fn returns_a_value(function: P<Node>) -> bool {
    let mut found = false;
    for_each_node(function, &mut |node| {
        found = found
            || node.kind() == Kind::ReturnStatement
                && node.expression().is_some()
                && tsrs_ast::get_containing_function(node) == Some(function);
    });
    found
}

/// Whether the value of `node`, of type `void`, is read where it stands.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other place reads the value"
)]
fn is_read(converter: &mut Converter<'_>, node: P<Node>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        Kind::ExpressionStatement | Kind::VoidExpression => false,
        Kind::ParenthesizedExpression
        | Kind::AsExpression
        | Kind::TypeAssertionExpression
        | Kind::SatisfiesExpression
        | Kind::NonNullExpression => is_read(converter, parent),
        Kind::ConditionalExpression => {
            parent.as_conditional_expression().condition() == node || is_read(converter, parent)
        }
        Kind::BinaryExpression => {
            let binary = parent.as_binary_expression();
            let is_left = binary.left() == node;
            match binary.operator_token().kind() {
                Kind::CommaToken => !is_left && is_read(converter, parent),
                Kind::BarBarToken | Kind::QuestionQuestionToken | Kind::AmpersandAmpersandToken => {
                    is_left || is_read(converter, parent)
                }
                _ => true,
            }
        }
        // A `for` runs its first and its last part for what they do.
        Kind::ForStatement => parent.as_for_statement().condition() == Some(node),
        // The caller reads it, or nobody does.
        Kind::ReturnStatement => tsrs_ast::get_containing_function(parent)
            .is_some_and(|function| hands_on(converter, function)),
        Kind::ArrowFunction => hands_on(converter, parent),
        _ => true,
    }
}

/// Whether `function`, which answers a `void` value, is given to a place that takes an
/// answer: `xs.map(() => h())`, whose `U` is `void` only since `h` answers it. A call of
/// the function itself is looked at where it is.
fn hands_on(converter: &mut Converter<'_>, function: P<Node>) -> bool {
    if !matches!(
        function.kind(),
        Kind::ArrowFunction | Kind::FunctionExpression
    ) {
        return false;
    }
    let Some(expected) = converter
        .checker()
        .get_contextual_type_exported(function, ContextFlags::None)
    else {
        return false;
    };
    let signature = converter
        .checker()
        .get_signatures_of_type_exported(expected, SignatureKind::Call)
        .first()
        .copied();
    signature.is_some_and(|expects| {
        let written = expects.target().unwrap_or(expects);
        !converter
            .checker()
            .get_return_type_of_signature_exported(written)
            .flags()
            .intersects(TypeFlags::Void)
    })
}
