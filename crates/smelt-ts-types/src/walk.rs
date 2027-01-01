//! Span-keyed type collection over the analysed source files.
//!
//! This is the walk behind TypeScript's `.types` conformance baselines
//! (`tsrs_testrunner::type_symbol_baseline`): every expression, identifier and
//! declaration name that is not itself part of a type annotation is asked for
//! `getTypeAtLocation`. The result is keyed by the node's token span, which is
//! `skip_trivia(pos)..end`: the same byte range oxc reports for the node, so
//! the frontend can look a type up with the span it already holds.
//!
//! When several nodes share one span (an identifier that is also a whole
//! expression statement's expression, a parenthesised node), the outermost
//! node wins because the walk is pre-order and keeps the first entry.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the span walk and its key types are used by the crate root"
)]

use std::collections::HashMap;

use smelt_ts_model::{FileInstantiations, FileKeys, Instantiation, OverloadCall, TsTypeKind};
use tsrs_ast::{self as ast, Kind, Node, SourceFile, Symbol};
use tsrs_checker::{
    ContextFlags, SignatureKind, Type, TypeFlags, get_property_name_from_type_exported,
};
use tsrs_core::P;

use crate::convert::Converter;
use crate::{FileTypes, SpanKey};

/// Span-keyed types of one file: value positions and type annotations.
pub(crate) struct CollectedTypes {
    /// `getTypeAtLocation` of every value-position node.
    pub(crate) values: FileTypes,
    /// `getTypeFromTypeNode` of every type annotation node.
    pub(crate) type_nodes: FileTypes,
    /// The evolved type of each evolving-array variable, keyed by its
    /// declaration name; see [`EvolvingArrays`].
    pub(crate) evolved_types: FileTypes,
    /// The consumed instantiation of each call whose value is a generic
    /// function; see [`consumed_instance`].
    pub(crate) consumed_instances: FileTypes,
}

/// The evolved types of one evolving array's reads, in source order.
type EvolvedReads = Vec<P<Type>>;

/// Variables declared `const x = []` (no annotation), whose type TypeScript
/// grows with every `x.push(..)` and `x[i] = ..` ("evolving arrays").
///
/// TypeScript reports `any[]` at the declaration and at every mutation
/// receiver. Only a later plain read (`return x`) shows the type the pushes
/// built so far (`T[]`). A Rust port declares the local once with a type that
/// holds every element any path pushes, so the facts carry, per declaration
/// name, the array of the UNION of the element types of all its reads whose
/// element is neither `any` nor `never`.
///
/// Not the last read's: flow typing grows an evolving array along each path,
/// not across branches, so in `if (c) { xs.push(1); use(xs) } xs.push("a");
/// return xs` the last read is `string[]` and misses the `number` the first
/// branch pushed.
///
/// A `let x = null` evolves likewise: TypeScript calls it `any` and gives each read what
/// was assigned on the way there, so the local holds what it starts with and what any
/// read finds.
struct EvolvingArrays<'text> {
    /// The text of the file being walked, which spans are keyed in.
    text: &'text str,
    /// Declared symbol → span of its declaration name.
    declarations: HashMap<P<Symbol>, SpanKey>,
    /// The declared names, to skip the symbol lookup for every other identifier.
    names: std::collections::HashSet<&'static str>,
    /// Every evolved read of each declaration, in source order.
    reads: HashMap<SpanKey, EvolvedReads>,
    /// The `null` or `undefined` a declaration that is no array starts with.
    absences: HashMap<SpanKey, P<Node>>,
}

impl<'text> EvolvingArrays<'text> {
    /// A tracker for the file whose text is `text`, with nothing declared.
    fn new(text: &'text str) -> Self {
        Self {
            text,
            declarations: HashMap::new(),
            names: std::collections::HashSet::new(),
            reads: HashMap::new(),
            absences: HashMap::new(),
        }
    }

    /// Records `node` when it declares an evolving variable.
    fn declare(&mut self, node: P<Node>) {
        if node.kind() != Kind::VariableDeclaration {
            return;
        }
        let declaration = node.as_variable_declaration();
        let Some(initializer) = declaration.initializer() else {
            return;
        };
        let is_absence = is_absence(initializer) && !ast::is_var_const(node);
        let is_empty_array =
            initializer.kind() == Kind::ArrayLiteralExpression && initializer.elements().is_empty();
        if declaration.type_().is_some()
            || !is_absence && !is_empty_array
            || declaration.name().kind() != Kind::Identifier
        {
            return;
        }
        let (Some(symbol), Some(key)) = (node.symbol(), span_key(self.text, declaration.name()))
        else {
            return;
        };
        if is_absence {
            self.absences.insert(key, initializer);
        }
        self.declarations.insert(symbol, key);
        self.names.insert(declaration.name().text());
    }

    /// Records a value-position `node` of type `ty` (converted to `id`) as a
    /// read of the evolving array it names, when it reads one and TypeScript
    /// has resolved its element there ([`is_evolved_array`]).
    fn observe_value(
        &mut self,
        converter: &mut Converter<'_>,
        node: P<Node>,
        id: crate::TsTypeId,
        ty: P<Type>,
    ) {
        let is_evolved = is_evolved_array(converter, id);
        // An array still being built says nothing of its items yet.
        let says_nothing = !is_evolved
            && matches!(
                converter.kind_of_converted(id),
                Some(TsTypeKind::Array { .. })
            );
        if !says_nothing
            && let Some(declaration) = self.read_of(converter, node)
            && (is_evolved
                || self.absences.contains_key(&declaration) && !ast::is_assignment_target(node))
        {
            self.reads.entry(declaration).or_default().push(ty);
        }
    }

    /// The evolved type of each declaration with at least one evolved read,
    /// keyed by its declaration name ([`joined_evolved_array`]).
    fn into_evolved_types(self, converter: &mut Converter<'_>) -> FileTypes {
        let mut evolved = FileTypes::new();
        #[expect(
            clippy::iter_over_hash_type,
            reason = "keyed inserts, one per declaration"
        )]
        for (declaration, reads) in self.reads {
            let joined = match self.absences.get(&declaration) {
                Some(&absence) => Some(joined_evolved_value(converter, absence, &reads)),
                None => joined_evolved_array(converter, &reads),
            };
            if let Some(id) = joined {
                evolved.insert(declaration, id);
            }
        }
        evolved
    }

    /// The declaration-name span of the evolving array `node` reads, when it
    /// is a read of one (and not the declaration name itself).
    fn read_of(&self, converter: &mut Converter<'_>, node: P<Node>) -> Option<SpanKey> {
        if node.kind() != Kind::Identifier || !self.names.contains(node.text()) {
            return None;
        }
        let symbol = converter.checker().get_symbol_at_location_exported(node)?;
        let declaration = *self.declarations.get(&symbol)?;
        (span_key(self.text, node) != Some(declaration)).then_some(declaration)
    }
}

/// Whether `id` is an array type whose element TypeScript has resolved: not
/// the `any[]` of an evolving array still being built, nor the `never[]` of
/// one nothing was ever pushed to.
fn is_evolved_array(converter: &Converter<'_>, id: crate::TsTypeId) -> bool {
    let Some(TsTypeKind::Array { element, .. }) = converter.kind_of_converted(id) else {
        return false;
    };
    !matches!(
        converter.kind_of_converted(*element),
        None | Some(TsTypeKind::Any | TsTypeKind::Never)
    )
}

/// Collects the type of every value-position node and type node in `file`.
pub(crate) fn collect_file_types(
    converter: &mut Converter<'_>,
    file: P<SourceFile>,
) -> CollectedTypes {
    let mut collected = CollectedTypes {
        values: HashMap::new(),
        type_nodes: HashMap::new(),
        evolved_types: HashMap::new(),
        consumed_instances: HashMap::new(),
    };
    let text = file.text();
    let mut evolving = EvolvingArrays::new(text);
    let mut work: Vec<P<Node>> = vec![file.as_node()];
    while let Some(node) = work.pop() {
        evolving.declare(node);
        if let Some(key) = span_key(text, node) {
            // A decorator stands for its call.
            if node.kind() == Kind::Decorator {
                let signature = converter.checker().get_resolved_signature_exported(node);
                let returned = converter
                    .checker()
                    .get_return_type_of_signature_exported(signature);
                collected
                    .values
                    .insert(key, converter.convert_root(returned));
            } else if is_value_position(node)
                && !collected.values.contains_key(&key)
                && let Some(ty) = value_type(converter, node)
            {
                let id = converter.convert_root(ty);
                collected.values.insert(key, id);
                evolving.observe_value(converter, node, id, ty);
                if let Some(instance) = consumed_instance(converter, node, ty) {
                    collected.consumed_instances.insert(key, instance);
                }
            } else if is_annotation_type_node(node) && !collected.type_nodes.contains_key(&key) {
                let ty = converter.checker().get_type_from_type_node_exported(node);
                collected.type_nodes.insert(key, converter.convert_root(ty));
            }
        }
        push_children_in_order(node, &mut work);
    }
    collected.evolved_types = evolving.into_evolved_types(converter);
    collected
}

/// The type of the value at `node`: for the pattern of an assignment, of the
/// value it takes apart, as the checker answers for the pattern of a
/// declaration.
///
/// `[n = 3] = [null]` spells an array literal, and `getTypeAtLocation` types it
/// as one, `[number]`, which says nothing of the `null` it takes apart. `None`
/// where the checker has no type for the value.
fn value_type(converter: &mut Converter<'_>, node: P<Node>) -> Option<P<Type>> {
    match assigned_value(node) {
        None => Some(converter.checker().get_type_at_location(node)),
        Some(AssignedValue::Of(pattern)) => converter
            .checker()
            .get_type_of_assignment_pattern_exported(pattern),
        Some(AssignedValue::OrDefault(element, written)) => {
            let present = converter
                .checker()
                .get_type_of_assignment_pattern_exported(element)?;
            let default = converter.checker().get_type_at_location(written);
            let checker = converter.checker();
            Some(
                if checker.is_type_assignable_to_exported(default, present) {
                    present
                } else {
                    checker.get_union_type_exported(&[present, default])
                },
            )
        }
        Some(AssignedValue::Unknown) => None,
    }
}

/// Where the checker finds the type of the value an assignment pattern takes
/// apart.
enum AssignedValue {
    /// It answers for this pattern, or for the rest element that is one.
    Of(P<Node>),
    /// The value of this element, or its default where it is missing.
    OrDefault(P<Node>, P<Node>),
    /// It has none: an outer pattern has a default or is a rest element.
    Unknown,
}

/// The value the pattern `node` of an assignment or a loop takes apart, `None`
/// when `node` is no such pattern.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other kind of parent is answered alike"
)]
fn assigned_value(node: P<Node>) -> Option<AssignedValue> {
    if !ast::is_assignment_pattern(node) || !ast::is_assignment_target(node) {
        return None;
    }
    let parent = node.parent()?;
    // A default (`[[a] = [1]] = rows`) is spelled as an assignment is.
    let element = match parent.kind() {
        Kind::BinaryExpression if ast::is_assignment_target(parent) => Some(parent),
        Kind::SpreadElement => Some(parent),
        _ => None,
    };
    Some(match element {
        None if pattern_is_reached(node) => AssignedValue::Of(node),
        Some(rest) if rest.kind() == Kind::SpreadElement && element_is_reached(rest) => {
            AssignedValue::Of(rest)
        }
        Some(default)
            if default.kind() == Kind::BinaryExpression && element_is_reached(default) =>
        {
            AssignedValue::OrDefault(default, default.as_binary_expression().right.get())
        }
        _ => AssignedValue::Unknown,
    })
}

/// Whether the element or property value `element` belongs to a pattern the
/// checker reaches from its assignment.
fn element_is_reached(element: P<Node>) -> bool {
    element.parent().is_some_and(|parent| {
        let holder = if ast::is_property_assignment(parent) {
            parent.parent()
        } else {
            Some(parent)
        };
        holder.is_some_and(|pattern| {
            ast::is_assignment_pattern(pattern) && pattern_is_reached(pattern)
        })
    })
}

/// Whether the checker reaches `pattern` from the assignment or loop it belongs
/// to through elements and properties alone.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other kind of parent is answered alike"
)]
fn pattern_is_reached(pattern: P<Node>) -> bool {
    ast::is_array_literal_or_object_literal_destructuring_pattern(Some(pattern))
        && pattern.parent().is_some_and(|parent| match parent.kind() {
            Kind::BinaryExpression => !ast::is_assignment_target(parent),
            Kind::ForOfStatement => true,
            _ => element_is_reached(pattern),
        })
}

/// The name of a declaration whose calls carry their resolved signature: an
/// overload signature (a function declaration without a body), or a generic
/// function with one, which the frontend may instantiate per call where its
/// Rust definition cannot carry a type parameter (one no argument binds). A
/// generic arrow or function expression is named by the `const` it
/// initializes, as the frontend declares it.
fn instantiable_name(declaration: P<Node>) -> Option<P<Node>> {
    let generic = !declaration.type_parameters().is_empty();
    let kind = declaration.kind();
    if kind == Kind::FunctionDeclaration {
        return (generic || declaration.body().is_none())
            .then(|| declaration.name())
            .flatten();
    }
    if !generic || !matches!(kind, Kind::ArrowFunction | Kind::FunctionExpression) {
        return None;
    }
    let binding = declaration.parent()?;
    (binding.kind() == Kind::VariableDeclaration)
        .then(|| binding.as_variable_declaration().name())
        .filter(|name| name.kind() == Kind::Identifier)
}

/// The calls in `file` of a function one of `inputs` (program path to input
/// path) declares and [`instantiable_name`] names, with the signature the
/// checker resolved each to.
pub(crate) fn collect_overload_calls(
    converter: &mut Converter<'_>,
    file: P<SourceFile>,
    inputs: &HashMap<String, &str>,
) -> HashMap<SpanKey, OverloadCall> {
    let mut calls = HashMap::new();
    let mut work: Vec<P<Node>> = vec![file.as_node()];
    while let Some(node) = work.pop() {
        push_children_in_order(node, &mut work);
        if !matches!(node.kind(), Kind::CallExpression | Kind::Decorator) {
            continue;
        }
        let Some(key) = span_key(file.text(), node) else {
            continue;
        };
        let signature = converter.checker().get_resolved_signature_exported(node);
        let declared_at = signature
            .declaration()
            .and_then(instantiable_name)
            .and_then(crate::convert::location_of)
            .and_then(|name| Some(((*inputs.get(&name.file)?).to_owned(), name.start)));
        if let Some(overload) = declared_at {
            // What a decorator is handed is written nowhere.
            let passed = (node.kind() == Kind::CallExpression)
                .then(|| node.arguments())
                .filter(|passed| {
                    !passed
                        .iter()
                        .any(|argument| argument.kind() == Kind::SpreadElement)
                });
            let arguments = passed.map(|given| {
                given
                    .iter()
                    .map(|&argument| {
                        let ty = converter.checker().get_type_at_location(argument);
                        converter.convert_root(ty)
                    })
                    .collect()
            });
            calls.insert(
                key,
                OverloadCall {
                    overload,
                    signature: converter.signature_root(signature),
                    arguments,
                },
            );
        }
    }
    calls
}

/// The type arguments of every generic call and `new` in `file`, as the checker
/// resolved them, and the slot of every generic function used as a value.
pub(crate) fn collect_instantiations(
    converter: &mut Converter<'_>,
    file: P<SourceFile>,
) -> (FileInstantiations, FileTypes) {
    let mut found = FileInstantiations::new();
    let mut slots = FileTypes::new();
    let mut work: Vec<P<Node>> = vec![file.as_node()];
    while let Some(node) = work.pop() {
        push_children_in_order(node, &mut work);
        if matches!(
            node.kind(),
            Kind::Identifier | Kind::PropertyAccessExpression
        ) && is_value_position(node)
            && let Some(key) = span_key(file.text(), node)
            && let Some(slot) = generic_value_slot(converter, node)
        {
            slots.insert(key, slot);
        }
        if !matches!(
            node.kind(),
            Kind::CallExpression | Kind::NewExpression | Kind::Decorator
        ) {
            continue;
        }
        let Some(key) = span_key(file.text(), node) else {
            continue;
        };
        let signature = converter.checker().get_resolved_signature_exported(node);
        let types = converter
            .checker()
            .get_type_arguments_for_resolved_signature(signature);
        let declared = signature.target().unwrap_or(signature).type_parameters();
        if types.is_empty() || types.len() != declared.len() {
            continue;
        }
        let arguments = declared
            .iter()
            .zip(types)
            .map(|(&parameter, ty)| {
                let name = converter.checker().type_to_string_exported(parameter);
                (name, converter.convert_root(ty))
            })
            .collect();
        found.insert(
            key,
            Instantiation {
                arguments,
                overload: signature.declaration().is_some_and(is_overload),
                answers_nothing: signature.declaration().is_some_and(answers_nothing),
            },
        );
    }
    (found, slots)
}

/// The declared property each bracket access in `file` names
/// (`TsTypeFacts::declared_key`).
pub(crate) fn collect_declared_keys(
    converter: &mut Converter<'_>,
    file: P<SourceFile>,
) -> FileKeys {
    let mut found = FileKeys::new();
    let mut work: Vec<P<Node>> = vec![file.as_node()];
    while let Some(node) = work.pop() {
        push_children_in_order(node, &mut work);
        if let Some(access) = KeyAccess::of(node)
            && let Some(span) = span_key(file.text(), access.at)
            && let Some(name) = declared_key(converter, access.object, access.key)
        {
            found.insert(span, name);
        }
    }
    found
}

/// The `function` expressions and object-literal methods of `file` with a
/// `this` parameter (`TsTypeFacts::declares_receiver`).
pub(crate) fn collect_receiver_functions(
    converter: &mut Converter<'_>,
    file: P<SourceFile>,
) -> std::collections::HashSet<SpanKey> {
    let mut found = std::collections::HashSet::new();
    let mut work: Vec<P<Node>> = vec![file.as_node()];
    while let Some(node) = work.pop() {
        push_children_in_order(node, &mut work);
        if (node.kind() == Kind::FunctionExpression || ast::is_object_literal_method(node))
            && declares_receiver(converter, node)
        {
            found.extend(span_key(file.text(), node));
        }
    }
    found
}

/// Whether the function `node`, or the function type its place expects, has a
/// `this` parameter.
fn declares_receiver(converter: &mut Converter<'_>, node: P<Node>) -> bool {
    let checker = converter.checker();
    let own = checker.get_type_at_location(node);
    let expected = checker
        .get_apparent_type_of_contextual_type(node, ContextFlags::None)
        .map(|expected| checker.get_non_nullable_type(expected));
    [Some(own), expected].into_iter().flatten().any(|ty| {
        checker
            .get_signatures_of_type_exported(ty, SignatureKind::Call)
            .iter()
            .any(|signature| signature.this_parameter().is_some())
    })
}

/// A key in brackets, and what it is a key of.
struct KeyAccess {
    /// The node whose span names the access.
    at: P<Node>,
    /// The object read, or the pattern that destructures it.
    object: P<Node>,
    /// The key expression.
    key: P<Node>,
}

impl KeyAccess {
    /// The access `node` is: `object[key]`, or the `[key]` of a destructured
    /// property (`{ [key]: local }`).
    fn of(node: P<Node>) -> Option<Self> {
        if node.kind() == Kind::ElementAccessExpression {
            let access = node.as_element_access_expression();
            return Some(Self {
                at: node,
                object: access.expression(),
                key: access.argument_expression(),
            });
        }
        if node.kind() != Kind::ComputedPropertyName {
            return None;
        }
        let element = node.parent()?;
        if element.kind() != Kind::BindingElement {
            return None;
        }
        let key = node.expression()?;
        Some(Self {
            at: key,
            object: element.parent()?,
            key,
        })
    }
}

/// The property `key` names on the value of `object`, when it is a constant
/// string that value's type declares.
fn declared_key(
    converter: &mut Converter<'_>,
    object: P<Node>,
    spelled: P<Node>,
) -> Option<String> {
    let mut key = spelled;
    while key.kind() == Kind::ParenthesizedExpression {
        key = key.expression()?;
    }
    let ty = converter.checker().get_type_at_location(key);
    // A binding or a literal reads without an effect, and so does an enum's
    // member; any other member may be an accessor.
    let effect_free = matches!(
        key.kind(),
        Kind::Identifier | Kind::StringLiteral | Kind::NoSubstitutionTemplateLiteral
    ) || (key.kind() == Kind::PropertyAccessExpression
        && ty.flags().intersects(TypeFlags::EnumLiteral));
    if !effect_free || !ty.flags().intersects(TypeFlags::StringLiteral) {
        return None;
    }
    let name = get_property_name_from_type_exported(ty);
    let object_ty = converter.checker().get_type_at_location(object);
    let present = converter.checker().get_non_nullable_type(object_ty);
    // A lookup by name also answers with what every object inherits
    // (`cookies["constructor"]` of a `Record<string, string>`).
    converter
        .checker()
        .get_properties_of_type_exported(present)
        .iter()
        .any(|member| member.name() == name)
        .then(|| name.into_owned())
}

/// The function type of the slot taking the generic function `node` names
/// (`TsTypeFacts::generic_value_slot`): the type its context asks for, when
/// that is a function with one signature of its own types. A callee has no
/// context, and a slot that is itself generic instantiates nothing.
fn generic_value_slot(converter: &mut Converter<'_>, node: P<Node>) -> Option<crate::TsTypeId> {
    if !ast::is_expression_node(node) {
        return None;
    }
    let ty = converter.checker().get_type_at_location(node);
    let [declared] = converter
        .checker()
        .get_signatures_of_type_exported(ty, SignatureKind::Call)
    else {
        return None;
    };
    if declared.type_parameters().is_empty() {
        return None;
    }
    // `identity<number>` says it in place; otherwise the context does.
    let spelled = node
        .parent()
        .filter(|parent| parent.kind() == Kind::ExpressionWithTypeArguments);
    let expected = match spelled {
        Some(parent) => converter.checker().get_type_at_location(parent),
        None => converter
            .checker()
            .get_contextual_type_exported(node, ContextFlags::None)?,
    };
    let slot = converter.checker().get_non_nullable_type(expected);
    match converter
        .checker()
        .get_signatures_of_type_exported(slot, SignatureKind::Call)
    {
        [only] if only.type_parameters().is_empty() => Some(converter.convert_root(slot)),
        _ => None,
    }
}

/// Whether every value the function `declaration` returns is a new empty array; not
/// where its body is not there to read, or returns nothing.
fn answers_nothing(declaration: P<Node>) -> bool {
    let is_empty = |value: P<Node>| {
        let bare = ast::skip_parentheses(value);
        bare.kind() == Kind::ArrayLiteralExpression && bare.elements().is_empty()
    };
    let Some(body) = declaration.body() else {
        return false;
    };
    if body.kind() != Kind::Block {
        return is_empty(body);
    }
    let mut returned = false;
    let holds_any = ast::for_each_return_statement(body, |statement| {
        returned = true;
        !statement.expression().is_some_and(is_empty)
    });
    returned && !holds_any
}

/// Whether `declaration` is one overload signature of several declarations.
fn is_overload(declaration: P<Node>) -> bool {
    matches!(
        declaration.kind(),
        Kind::FunctionDeclaration | Kind::MethodDeclaration | Kind::Constructor
    ) && declaration.body().is_none()
        && declaration
            .symbol()
            .is_some_and(|symbol| symbol.declarations().len() > 1)
}

/// The instantiation the generic function value of `call` takes where it is
/// consumed (`TsTypeFacts::consumed_instance_type_id_at`), or `None`.
///
/// Only a call whose own type has a generic call signature asks. Its consumer
/// is the call it is the callee or an argument of (through parentheses):
///
/// - as the callee, the signature that call resolved to IS the instance (the
///   checker instantiated the generic value at the arguments); a signature
///   still generic there is not one;
/// - as an argument, the parameter type the consuming call resolved at that
///   position (`getTypeAtPosition`, which reads through a rest parameter),
///   when it is a function type with exactly one non-generic call
///   signature: the checker instantiated the value in the context of the
///   consumer's inference (`pipe(xs, take(2))` resolves `funcA` to
///   `(input: number[]) => number[]`). A slot that is not a function type, or
///   still generic, says nothing about the value's instance.
fn consumed_instance(
    converter: &mut Converter<'_>,
    call: P<Node>,
    ty: P<Type>,
) -> Option<crate::TsTypeId> {
    if call.kind() != Kind::CallExpression {
        return None;
    }
    let generic = converter
        .checker()
        .get_signatures_of_type_exported(ty, SignatureKind::Call)
        .iter()
        .any(|signature| !signature.type_parameters().is_empty());
    if !generic {
        return None;
    }
    let mut child = call;
    let mut parent = call.parent()?;
    while parent.kind() == Kind::ParenthesizedExpression {
        child = parent;
        parent = parent.parent()?;
    }
    if parent.kind() != Kind::CallExpression {
        return None;
    }
    let resolved = converter.checker().get_resolved_signature_exported(parent);
    if parent.expression() == Some(child) {
        return resolved
            .type_parameters()
            .is_empty()
            .then(|| converter.function_of(resolved));
    }
    let index = parent
        .arguments()
        .iter()
        .position(|argument| *argument == child)?;
    let slot = converter
        .checker()
        .get_type_at_position_exported(resolved, index);
    let signatures = converter
        .checker()
        .get_signatures_of_type_exported(slot, SignatureKind::Call);
    match signatures {
        [only] if only.type_parameters().is_empty() => Some(converter.convert_root(slot)),
        _ => None,
    }
}

/// The array type holding every element type of `reads`, the evolved types of
/// one evolving array's reads: one read's type as it is, or an array of the
/// union of their element types.
fn joined_evolved_array(
    converter: &mut Converter<'_>,
    reads: &[P<Type>],
) -> Option<crate::TsTypeId> {
    let (&first, rest) = reads.split_first()?;
    if rest.iter().all(|&read| read == first) {
        return Some(converter.convert_root(first));
    }
    let mut elements: Vec<P<Type>> = Vec::new();
    for &read in reads {
        let element = *converter
            .checker()
            .get_type_arguments_exported(read)
            .first()?;
        if !elements.contains(&element) {
            elements.push(element);
        }
    }
    let union = converter.checker().get_union_type_exported(&elements);
    let element = converter.convert_root(union);
    Some(converter.array_of(element))
}

/// The type of a variable that starts as `absence` and that `reads` read.
fn joined_evolved_value(
    converter: &mut Converter<'_>,
    absence: P<Node>,
    reads: &[P<Type>],
) -> crate::TsTypeId {
    let mut members = vec![converter.checker().get_type_at_location(absence)];
    members.extend(reads);
    let union = converter.checker().get_union_type_exported(&members);
    converter.convert_root(union)
}

/// Whether `value` is spelled `null` or `undefined`.
fn is_absence(value: P<Node>) -> bool {
    value.kind() == Kind::NullKeyword
        || value.kind() == Kind::VoidExpression
        || value.kind() == Kind::Identifier && value.text() == "undefined"
}

/// Whether `node` is a type annotation whose evaluated type is meaningful on its own.
///
/// Heritage clauses (`extends Base<T>`) are expressions with type arguments,
/// `infer X` only binds inside a conditional, and a type predicate
/// (`x is T`) is a boolean-returning signature form; none is a standalone type.
fn is_annotation_type_node(node: P<Node>) -> bool {
    ast::is_type_node(node)
        && !matches!(node.kind(), Kind::ExpressionWithTypeArguments)
        && !ast::is_infer_type_node(node)
        && !ast::is_type_predicate_node(node)
}

/// Whether `node` denotes a value whose type the frontend may ask about.
///
/// Two syntactic positions the `.types` baseline prints are left out because
/// the checker answers a different question there than "the type of this
/// value": a spread (`...xs` in a call or array, `...o` in an object literal)
/// reports the *iterated element* type, and the key of a non-shorthand
/// object-literal property (`{ ada: 10 }`) reports the *property's* type.
/// Shorthand properties (`{ id }`) stay: their name is also the value read.
/// A destructuring pattern denotes the value it takes apart, which for a
/// parameter or a nested pattern has no other expression.
fn is_value_position(node: P<Node>) -> bool {
    (ast::is_expression_node(node)
        || node.kind() == Kind::Identifier
        || ast::is_declaration_name(node)
        || ast::is_binding_pattern(node))
        && !ast::is_part_of_type_node(node)
        && !ast::is_omitted_expression(node)
        && !matches!(node.kind(), Kind::SpreadElement | Kind::SpreadAssignment)
        && !is_object_literal_key(node)
}

/// Whether `node` is the key of a non-shorthand object-literal property.
fn is_object_literal_key(node: P<Node>) -> bool {
    node.parent()
        .is_some_and(|parent| ast::is_property_assignment(parent) && parent.name() == Some(node))
}

/// The node's token span, or `None` for synthesized nodes without source positions.
pub(crate) fn span_key(text: &str, node: P<Node>) -> Option<SpanKey> {
    let pos = node.pos().source_offset()?;
    let end = node.end().source_offset()?;
    Some((tsrs_scanner::skip_trivia(text, pos), end))
}

/// Pushes the children of `node` so they pop in source order (keeping the walk pre-order).
fn push_children_in_order(node: P<Node>, work: &mut Vec<P<Node>>) {
    let mut children = Vec::new();
    node.for_each_child(&mut |child| {
        children.push(child);
        false
    });
    children.reverse();
    work.append(&mut children);
}
