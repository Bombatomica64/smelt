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
//! The value is also read where such a function is handed, itself or as `() => h()`, to a
//! place that takes an answer: `items.map(h)`, `promise.then(h)`, `const f: () => unknown = h`.
//!
//! A function that is named where it is called answers what its body does, so it counts
//! only where the body hands on a value. The type of anything else says nothing of the
//! function in it, not even where it was taken from one: an array of `() => log()` and
//! `() => 3` has the type of the first.

#![expect(
    clippy::redundant_pub_crate,
    reason = "pub(crate) makes the crate-internal visibility explicit; plain pub would trip rustc's unreachable_pub instead"
)]

use std::collections::HashSet;

use tsrs_ast::{Kind, Node, SourceFile, SymbolFlags};
use tsrs_checker::{ContextFlags, Signature, SignatureKind, Type, TypeFlags};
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
                && is_void(converter, node)
                && is_read(converter, node, files)
                && call_answers(converter, node, files, &mut HashSet::new())
            || is_handed_to_a_reader(converter, node, files);
    });
    found
}

/// Whether the type of `node` is `void`.
fn is_void(converter: &mut Converter<'_>, node: P<Node>) -> bool {
    let ty = converter.checker().get_type_at_location(node);
    ty.flags().intersects(TypeFlags::Void)
}

/// Whether `node` is a function that answers `void` by its type and maybe a value when it
/// runs, in a place that takes an answer.
fn is_handed_to_a_reader(
    converter: &mut Converter<'_>,
    node: P<Node>,
    files: &HashSet<String>,
) -> bool {
    if !matches!(
        node.kind(),
        Kind::Identifier
            | Kind::PropertyAccessExpression
            | Kind::ElementAccessExpression
            | Kind::CallExpression
    ) || !hands_on(converter, node, files)
    {
        return false;
    }
    let ty = converter.checker().get_type_at_location(node);
    signatures(converter, ty).into_iter().any(|signature| {
        answers_void(converter, signature)
            && function_answers(converter, node, signature, files, &mut HashSet::new())
    })
}

/// The call signatures of `ty`, or of each member of the union it is.
fn signatures(converter: &mut Converter<'_>, ty: P<Type>) -> Vec<P<Signature>> {
    let arms = if ty.flags().intersects(TypeFlags::Union) {
        ty.types().to_vec()
    } else {
        vec![ty]
    };
    let checker = converter.checker();
    arms.into_iter()
        .flat_map(|arm| checker.get_signatures_of_type_exported(arm, SignatureKind::Call))
        .copied()
        .collect()
}

/// Whether `signature` answers `void`.
fn answers_void(converter: &mut Converter<'_>, signature: P<Signature>) -> bool {
    let checker = converter.checker();
    let answer = checker.get_return_type_of_signature_exported(signature);
    answer.flags().intersects(TypeFlags::Void)
}

/// Whether the function that `call` runs may answer a value. `seen` holds the functions
/// that are being looked at.
fn call_answers(
    converter: &mut Converter<'_>,
    call: P<Node>,
    files: &HashSet<String>,
    seen: &mut HashSet<P<Node>>,
) -> bool {
    let signature = converter.checker().get_resolved_signature_exported(call);
    call.expression()
        .is_none_or(|callee| function_answers(converter, callee, signature, files, seen))
}

/// Whether the function that `callee` holds, of this signature that answers `void`, may
/// answer a value: any but one of a library, and one whose body returns nothing.
fn function_answers(
    converter: &mut Converter<'_>,
    callee: P<Node>,
    signature: P<Signature>,
    files: &HashSet<String>,
    seen: &mut HashSet<P<Node>>,
) -> bool {
    let named = declared_at(converter, callee);
    if let Some(function) = named.and_then(written_function) {
        let Some(body) = function.body() else {
            return is_own(function, files);
        };
        return seen.insert(function)
            && returned(function, body)
                .into_iter()
                .any(|value| may_be_a_value(converter, value, files, seen));
    }
    named
        .or_else(|| signature.declaration())
        .is_none_or(|declaration| is_own(declaration, files))
}

/// Where what `node` names is declared, in the module it is imported from; `node` itself
/// where it is a function.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "no other expression names a declaration"
)]
fn declared_at(converter: &mut Converter<'_>, node: P<Node>) -> Option<P<Node>> {
    match node.kind() {
        Kind::ParenthesizedExpression => declared_at(converter, node.expression()?),
        Kind::ArrowFunction | Kind::FunctionExpression => Some(node),
        Kind::Identifier | Kind::PropertyAccessExpression => {
            let checker = converter.checker();
            let named = checker.get_symbol_at_location_exported(node)?;
            let is_alias = named.flags().intersects(SymbolFlags::Alias);
            let symbol = if is_alias {
                checker.resolve_alias_exported(Some(named)).0?
            } else {
                named
            };
            symbol.value_declaration()
        }
        _ => None,
    }
}

/// The function that `declaration` declares for good: a function, a method of a class, or
/// a constant that holds one and has no type of its own.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "any other declaration may hold another function"
)]
fn written_function(declaration: P<Node>) -> Option<P<Node>> {
    match declaration.kind() {
        Kind::ArrowFunction | Kind::FunctionExpression | Kind::FunctionDeclaration => {
            Some(declaration)
        }
        Kind::MethodDeclaration => declaration
            .parent()
            .is_some_and(tsrs_ast::is_class_like)
            .then_some(declaration),
        Kind::VariableDeclaration if tsrs_ast::is_var_const(declaration) => {
            let variable = declaration.as_variable_declaration();
            let value = variable
                .initializer()
                .filter(|_| variable.type_().is_none())?;
            matches!(value.kind(), Kind::ArrowFunction | Kind::FunctionExpression).then_some(value)
        }
        _ => None,
    }
}

/// Whether one of `files` holds `node`.
fn is_own(node: P<Node>, files: &HashSet<String>) -> bool {
    location_of(node).is_some_and(|location| files.contains(&location.file))
}

/// The expressions that `function`, with this body, returns.
fn returned(function: P<Node>, body: P<Node>) -> Vec<P<Node>> {
    if body.kind() != Kind::Block {
        return vec![body];
    }
    let mut found = Vec::new();
    for_each_node(body, &mut |node| {
        if node.kind() == Kind::ReturnStatement
            && tsrs_ast::get_containing_function(node) == Some(function)
        {
            found.extend(node.expression());
        }
    });
    found
}

/// Whether `node`, which a function that answers `void` returns, may be another value
/// than `undefined`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other expression is told by its type"
)]
fn may_be_a_value(
    converter: &mut Converter<'_>,
    node: P<Node>,
    files: &HashSet<String>,
    seen: &mut HashSet<P<Node>>,
) -> bool {
    match node.kind() {
        Kind::ParenthesizedExpression => node
            .expression()
            .is_none_or(|inner| may_be_a_value(converter, inner, files, seen)),
        Kind::CallExpression if is_void(converter, node) => {
            call_answers(converter, node, files, seen)
        }
        _ => {
            let ty = converter.checker().get_type_at_location(node);
            !ty.flags().intersects(TypeFlags::Undefined)
        }
    }
}

/// Whether the value of `node`, of type `void`, is read where it stands.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other place reads the value"
)]
fn is_read(converter: &mut Converter<'_>, node: P<Node>, files: &HashSet<String>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        Kind::ExpressionStatement | Kind::VoidExpression => false,
        Kind::ParenthesizedExpression
        | Kind::AsExpression
        | Kind::TypeAssertionExpression
        | Kind::SatisfiesExpression
        | Kind::NonNullExpression
        | Kind::AwaitExpression => is_read(converter, parent, files),
        Kind::ConditionalExpression => {
            parent.as_conditional_expression().condition() == node
                || is_read(converter, parent, files)
        }
        Kind::BinaryExpression => {
            let binary = parent.as_binary_expression();
            let is_left = binary.left() == node;
            match binary.operator_token().kind() {
                Kind::CommaToken => !is_left && is_read(converter, parent, files),
                Kind::BarBarToken | Kind::QuestionQuestionToken | Kind::AmpersandAmpersandToken => {
                    is_left || is_read(converter, parent, files)
                }
                _ => true,
            }
        }
        // A `for` runs its first and its last part for what they do.
        Kind::ForStatement => parent.as_for_statement().condition() == Some(node),
        // The caller reads it, or nobody does.
        Kind::ReturnStatement => tsrs_ast::get_containing_function(parent)
            .is_some_and(|function| hands_on(converter, function, files)),
        Kind::ArrowFunction => hands_on(converter, parent, files),
        _ => true,
    }
}

/// Whether `function`, which answers `void`, stands in a place that takes an answer:
/// `xs.map(() => h())`, whose `U` is `void` only since `h` answers it, or one of no type.
/// Not where what a library function makes of the answers is dropped, as a `promise.then(h)`
/// alone in a statement does.
fn hands_on(converter: &mut Converter<'_>, function: P<Node>, files: &HashSet<String>) -> bool {
    let checker = converter.checker();
    let Some(expected) = checker.get_contextual_type_exported(function, ContextFlags::None) else {
        return false;
    };
    let takes_an_answer = expected.flags().intersects(TypeFlags::AnyOrUnknown)
        || signatures(converter, expected)
            .into_iter()
            .any(|expects| !answers_void(converter, expects.target().unwrap_or(expects)));
    takes_an_answer
        && !function.parent().is_some_and(|call| {
            call.kind() == Kind::CallExpression
                && !is_read(converter, call, files)
                && !converter
                    .checker()
                    .get_resolved_signature_exported(call)
                    .declaration()
                    .is_some_and(|declaration| is_own(declaration, files))
        })
}
