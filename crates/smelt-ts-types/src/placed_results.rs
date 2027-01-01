//! The result type a function is given by where it is used, when it writes none.
//!
//! `const f = () => b; return { x: f };` says nowhere what `f` answers, and where it
//! goes says `() => Box`. So does `return xs.map((x) => ({ value: x }));` in a function
//! that answers a `Box[]`. The checker types the literal by itself, so its answer for
//! each of the two functions is `{ value: string }`, the same properties without the
//! name.
//!
//! What the place of a value expects is found from the value outwards
//! ([`Places::expected`]): its contextual type; for the receiver of a method that
//! answers a value of the receiver's own type (`rows.sort(..)`), what is expected of
//! that answer; for the value of a constant without a type, what is expected where the
//! constant is used. A function given to a generic call answers the type parameter that
//! the call's own answer holds, so the type expected of the call says what that is.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate root runs the pass; `pub` here would be an unreachable_pub"
)]

use std::collections::{HashMap, HashSet};

use tsrs_ast::{self as ast, Kind, Node, NodeFlags, SourceFile, SymbolFlags};
use tsrs_checker::{ContextFlags, ObjectFlags, Signature, SignatureKind, Type, TypeFlags};
use tsrs_core::P;

use crate::FileTypes;
use crate::convert::Converter;
use crate::walk::{push_children_in_order, span_key};

/// How deep types are compared, and how far a value is followed.
const MAX_DEPTH: usize = 8;

/// An input file of the program.
pub(crate) struct ProgramFile<'run> {
    /// Its input path.
    pub(crate) path: &'run str,
    /// Its source.
    pub(crate) source: P<SourceFile>,
}

/// Where each constant without a type, and each function, is used by name.
type Uses = HashMap<P<Node>, Vec<P<Node>>>;

/// By path, then by the span of a function or of its name: the result type of the place.
pub(crate) type PlacedResults = HashMap<String, FileTypes>;

/// The result types of the functions in `files` without a written one, where every place that expects a type of a function's answer expects the
/// same and it declares the properties of that answer, in the same order.
pub(crate) fn placed_results(
    converter: &mut Converter<'_>,
    files: &[ProgramFile<'_>],
) -> PlacedResults {
    let mut functions = Vec::new();
    let mut constants = HashSet::new();
    let mut names = HashSet::new();
    for file in files {
        each_node(file.source, |node| {
            if is_unwritten_function(node) {
                let keys: Vec<_> = [Some(node), node.name()]
                    .into_iter()
                    .flatten()
                    .filter_map(|at| span_key(file.source.text(), at))
                    .collect();
                functions.push((node, file.path, keys));
            }
            if let Some(name) = unwritten_name(node) {
                constants.insert(node);
                names.insert(name.text());
            }
        });
    }
    let mut uses = Uses::new();
    for file in files {
        each_node(file.source, |node| {
            if node.kind() == Kind::Identifier
                && names.contains(node.text())
                && ast::is_expression_node(node)
                && let Some(declared) = declaration(converter, node)
                && constants.contains(&declared)
            {
                uses.entry(declared).or_default().push(node);
            }
        });
    }
    let mut places = Places { converter, uses };
    let mut found = PlacedResults::new();
    for (function, path, keys) in functions {
        if let Some(result) = places.result_of(function) {
            let id = places.converter.convert_root(result);
            let of_file = found.entry(path.to_owned()).or_default();
            of_file.extend(keys.into_iter().map(|key| (key, id)));
        }
    }
    found
}

/// Calls `visit` with every node of `file`, in source order.
fn each_node(file: P<SourceFile>, mut visit: impl FnMut(P<Node>)) {
    let mut work = vec![file.as_node()];
    while let Some(node) = work.pop() {
        visit(node);
        push_children_in_order(node, &mut work);
    }
}

/// Whether `node` is a function with a body that writes no type for what it answers and
/// is not generic.
fn is_unwritten_function(node: P<Node>) -> bool {
    matches!(
        node.kind(),
        Kind::FunctionDeclaration | Kind::ArrowFunction | Kind::FunctionExpression
    ) && node.body().is_some()
        && node.type_node().is_none()
        && node.type_parameters().is_empty()
}

/// The name `node` declares for a function or for a constant without a type.
fn unwritten_name(node: P<Node>) -> Option<P<Node>> {
    if node.kind() == Kind::FunctionDeclaration {
        return node.name();
    }
    if node.kind() != Kind::VariableDeclaration {
        return None;
    }
    let declaration = node.as_variable_declaration();
    let value = ast::skip_parentheses(declaration.initializer()?);
    let constant = node
        .parent()
        .is_some_and(|list| list.flags().intersects(NodeFlags::Const));
    let is_followed = matches!(
        value.kind(),
        Kind::ArrowFunction | Kind::FunctionExpression | Kind::CallExpression | Kind::Identifier
    );
    (constant
        && is_followed
        && declaration.type_().is_none()
        && declaration.name().kind() == Kind::Identifier)
        .then(|| declaration.name())
}

/// The declaration of the value `name` names, through an import.
fn declaration(converter: &mut Converter<'_>, name: P<Node>) -> Option<P<Node>> {
    let checker = converter.checker();
    let named = checker.get_symbol_at_location_exported(name)?;
    let symbol = if named.flags().intersects(SymbolFlags::Alias) {
        checker.resolve_alias_exported(Some(named)).0?
    } else {
        named
    };
    symbol.value_declaration()
}

/// The places of the values of a program.
struct Places<'run, 'checker> {
    /// The checker.
    converter: &'run mut Converter<'checker>,
    /// The uses of its constants and functions.
    uses: Uses,
}

/// The type parameter that a function given to a generic call answers.
#[derive(Clone, Copy)]
struct ResultParameter {
    /// The call.
    call: P<Node>,
    /// Its signature as declared.
    signature: P<Signature>,
    /// The type parameter.
    parameter: P<Type>,
}

impl Places<'_, '_> {
    /// What the places of `function` expect it to answer, where that has the properties
    /// of what it does answer.
    fn result_of(&mut self, function: P<Node>) -> Option<P<Type>> {
        let own = self.converter.checker().get_type_at_location(function);
        let given = self.answer(own)?;
        let generic = self.result_parameter(function);
        let place = generic.map_or(function, |answered| answered.call);
        let mut named = None;
        for expected in self.expected(place, 0) {
            let wanted = if let Some(answered) = generic {
                let checker = self.converter.checker();
                let answer = checker.get_return_type_of_signature_exported(answered.signature);
                self.argument_of(answered.parameter, answer, expected, 0)
            } else {
                self.answer(expected)
            };
            // A place that takes any value, or a part of this one, names no type for it.
            if let Some(result) = wanted
                && result != given
                && has_properties(self.converter, given, result, 0)
                && *named.get_or_insert(result) != result
            {
                return None;
            }
        }
        named
    }

    /// What the one signature of the function type `ty` answers.
    fn answer(&mut self, ty: P<Type>) -> Option<P<Type>> {
        let checker = self.converter.checker();
        match *checker.get_signatures_of_type_exported(ty, SignatureKind::Call) {
            [only] if only.type_parameters().is_empty() => {
                Some(checker.get_return_type_of_signature_exported(only))
            }
            _ => None,
        }
    }

    /// The type parameter `function` answers, where it is an argument of a generic call.
    fn result_parameter(&mut self, function: P<Node>) -> Option<ResultParameter> {
        let call = function.parent()?;
        if call.kind() != Kind::CallExpression {
            return None;
        }
        let index = call
            .arguments()
            .iter()
            .position(|argument| *argument == function)?;
        let checker = self.converter.checker();
        let resolved = checker.get_resolved_signature_exported(call);
        let signature = resolved.target().unwrap_or(resolved);
        let declared = checker.get_type_of_symbol_exported(*signature.parameters().get(index)?);
        let slot = checker.get_non_nullable_type(declared);
        let parameter = arms(self.answer(slot)?)
            .into_iter()
            .find(|arm| signature.type_parameters().contains(arm))?;
        Some(ResultParameter {
            call,
            signature,
            parameter,
        })
    }

    /// The type `parameter` stands for in `declared` where a value of that type is
    /// expected to be an `expected`.
    fn argument_of(
        &mut self,
        parameter: P<Type>,
        declared: P<Type>,
        expected: P<Type>,
        depth: usize,
    ) -> Option<P<Type>> {
        if arms(declared).contains(&parameter) {
            return Some(expected);
        }
        if depth > MAX_DEPTH {
            return None;
        }
        let inner = type_arguments(self.converter, declared)?;
        let outer = type_arguments(self.converter, expected)?;
        inner.into_iter().zip(outer).find_map(|(part, place)| {
            self.argument_of(parameter, part, place, depth.saturating_add(1))
        })
    }

    /// The types the places of `value` expect it to have.
    fn expected(&mut self, value: P<Node>, depth: usize) -> Vec<P<Type>> {
        let Some(parent) = value.parent().filter(|_| depth <= MAX_DEPTH) else {
            return Vec::new();
        };
        if parent.kind() == Kind::ParenthesizedExpression {
            return self.expected(parent, depth.saturating_add(1));
        }
        // `function f() {}` is used by its name, as a constant is.
        for declared in [value, parent] {
            if let Some(names) = self.uses.get(&declared).cloned() {
                return names
                    .into_iter()
                    .flat_map(|name| self.expected(name, depth.saturating_add(1)))
                    .collect();
            }
        }
        let checker = self.converter.checker();
        if parent.kind() == Kind::PropertyAccessExpression && parent.expression() == Some(value) {
            let receiver = checker.get_type_at_location(value);
            return match parent.parent() {
                Some(call)
                    if call.kind() == Kind::CallExpression
                        && checker.get_type_at_location(call) == receiver =>
                {
                    self.expected(call, depth.saturating_add(1))
                }
                _ => Vec::new(),
            };
        }
        if !ast::is_expression_node(value) {
            return Vec::new();
        }
        checker
            .get_contextual_type_exported(value, ContextFlags::None)
            .map(|place| checker.get_non_nullable_type(place))
            .filter(|place| place.flags().intersects(TypeFlags::Object))
            .into_iter()
            .collect()
    }
}

/// The types `ty` is a union of, or `ty`.
fn arms(ty: P<Type>) -> Vec<P<Type>> {
    if ty.flags().intersects(TypeFlags::Union) {
        ty.types().to_vec()
    } else {
        vec![ty]
    }
}

/// The type arguments of `ty`, a list, a promise or another generic type.
fn type_arguments(converter: &mut Converter<'_>, ty: P<Type>) -> Option<Vec<P<Type>>> {
    (ty.flags().intersects(TypeFlags::Object)
        && ty.object_flags().intersects(ObjectFlags::Reference))
    .then(|| converter.checker().get_type_arguments_exported(ty).to_vec())
}

/// Whether `expected` is `given` with names for its object types: the same properties
/// in the same order, and optional ones besides.
fn has_properties(
    converter: &mut Converter<'_>,
    given: P<Type>,
    expected: P<Type>,
    depth: usize,
) -> bool {
    if given == expected {
        return true;
    }
    let both_objects = [given, expected]
        .iter()
        .all(|ty| ty.flags().intersects(TypeFlags::Object));
    if !both_objects || depth > MAX_DEPTH {
        return false;
    }
    if given.target() == expected.target()
        && let Some(held) = type_arguments(converter, given)
        && let Some(wanted) = type_arguments(converter, expected)
    {
        // A promise or a list of it.
        return held.len() == wanted.len()
            && held.into_iter().zip(wanted).all(|(part, place)| {
                has_properties(converter, part, place, depth.saturating_add(1))
            });
    }
    let checker = converter.checker();
    let written = checker.get_properties_of_type_exported(given).to_vec();
    let mut declared = checker
        .get_properties_of_type_exported(expected)
        .to_vec()
        .into_iter();
    !written.is_empty()
        && written.iter().all(|property| {
            declared
                .by_ref()
                .find(|wanted| {
                    wanted.name() == property.name()
                        || !wanted.flags().intersects(SymbolFlags::Optional)
                })
                .is_some_and(|wanted| wanted.name() == property.name())
        })
        && declared.all(|wanted| wanted.flags().intersects(SymbolFlags::Optional))
}
