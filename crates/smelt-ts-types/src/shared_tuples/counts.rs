//! Which tuple types with optional elements something counts the elements of.
//!
//! `[1]` and `[1, undefined]` are two arrays of the type `[x: number, y?:
//! number]`, and one Rust tuple. So a value of such a type is a tuple only
//! where every use of it is known not to ask how many elements there are:
//!
//! - an element at a constant index, or a pattern without a rest: a missing
//!   element is `undefined` either way;
//! - a flow into another tuple type, which has to agree with this one, or into a
//!   type parameter: whether the generic function counts is asked of its own
//!   uses, and marks the types its calls take the parameter at;
//! - a spread over parameters that are no rest list;
//! - a test for truth, `typeof`, a comparison by identity (a mark of its own).
//!
//! Every other use counts: `args.length`, `[...args]`, `{ ...args }`, `i in
//! args`, a loop, `` `${args}` ``, and a flow into a type that says nothing
//! about the length (`unknown`, `number[]`), of the tuple or of a value that
//! holds it (`JSON.stringify({ args })`).

use std::collections::{HashSet, VecDeque};

use tsrs_ast::{Kind, Node, is_expression_node};
use tsrs_checker::{ContextFlags, SignatureKind, Type, TypeFlags};
use tsrs_core::P;

use super::{
    Held, Holder, MAX_NESTING, SharedTuples, Walk, arms, called, has_optional_elements, in_program,
    is_erased, is_fixed_tuple, is_rest_parameter, member, position, reads_arguments,
    type_arguments,
};
use crate::convert::Converter;
use crate::missing_members::is_object;

/// The array methods that read what is inside the elements of their receiver.
const FLATTENING: [&str; 4] = ["flat", "join", "toString", "toLocaleString"];

/// How a use reads the value it is given.
enum Use {
    /// It cannot tell how many elements there are.
    Blind,
    /// It asks how many elements the value has.
    Elements,
    /// It reads the value and what is inside it.
    Whole,
    /// It hands the value on, at the type its context expects.
    Flow,
}

impl SharedTuples {
    /// Marks the types of what `node` counts the elements of.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is an expression or counts nothing"
    )]
    pub(super) fn collect_count(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        match node.kind() {
            // `const [x, ...others] = args`, `const { length } = args`.
            Kind::ArrayBindingPattern => {
                let has_rest = node.elements().last().is_some_and(|element| {
                    element.as_binding_element().dot_dot_dot_token().is_some()
                });
                if has_rest {
                    self.count_elements(converter, node);
                }
            }
            Kind::ObjectBindingPattern => self.count_elements(converter, node),
            // `[x, ...others] = args`.
            Kind::ArrayLiteralExpression if tsrs_ast::is_assignment_target(node) => {
                if node
                    .elements()
                    .iter()
                    .any(|element| element.kind() == Kind::SpreadElement)
                {
                    self.count_elements(converter, node);
                }
            }
            Kind::ObjectLiteralExpression if tsrs_ast::is_assignment_target(node) => {
                self.count_elements(converter, node);
            }
            _ if is_expression_node(node) => {
                if node.kind() == Kind::CallExpression {
                    self.collect_flattened(converter, node);
                }
                match self.use_of(converter, node) {
                    Use::Blind => {}
                    Use::Elements => self.count_elements(converter, node),
                    Use::Whole => {
                        let ty = converter.checker().get_type_at_location(node);
                        self.count_within(converter, ty);
                    }
                    Use::Flow => self.collect_counted_flow(converter, node),
                }
            }
            _ => {}
        }
    }

    /// How what surrounds the expression `node` uses it.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a use that is not listed may count"
    )]
    fn use_of(&mut self, converter: &mut Converter<'_>, node: P<Node>) -> Use {
        // What a spread does with its elements is asked of what it spreads.
        if node.kind() == Kind::SpreadElement {
            return Use::Blind;
        }
        let Some(parent) = node.parent().filter(|parent| !cannot_count(parent.kind())) else {
            return Use::Blind;
        };
        match parent.kind() {
            Kind::PrefixUnaryExpression => {
                if parent.as_prefix_unary_expression().operator() == Kind::ExclamationToken {
                    Use::Blind
                } else {
                    Use::Whole
                }
            }
            Kind::BinaryExpression => use_in_operation(parent, node),
            Kind::ElementAccessExpression => {
                let index = parent.as_element_access_expression().argument_expression();
                if parent.expression() != Some(node) {
                    Use::Whole
                } else if position(index).is_some() {
                    Use::Blind
                } else {
                    Use::Elements
                }
            }
            Kind::PropertyAccessExpression | Kind::SpreadAssignment => Use::Elements,
            Kind::ForOfStatement | Kind::ForInStatement => {
                if parent.expression() == Some(node) {
                    Use::Elements
                } else {
                    Use::Blind
                }
            }
            Kind::SpreadElement => {
                let ty = converter.checker().get_type_at_location(node);
                if arms(ty).into_iter().any(is_countable)
                    && self.spread_is_counted(converter, parent, ty)
                {
                    Use::Elements
                } else {
                    Use::Blind
                }
            }
            Kind::CallExpression | Kind::NewExpression => {
                if parent.expression() == Some(node) {
                    Use::Blind
                } else {
                    self.collect_opaque_argument(converter, parent, node);
                    Use::Flow
                }
            }
            Kind::VariableDeclaration
            | Kind::Parameter
            | Kind::PropertyDeclaration
            | Kind::BindingElement
            | Kind::PropertyAssignment
            | Kind::ShorthandPropertyAssignment
            | Kind::ArrayLiteralExpression
            | Kind::ReturnStatement
            | Kind::ArrowFunction
            | Kind::YieldExpression => Use::Flow,
            _ => Use::Whole,
        }
    }

    /// Marks what the context of `node` takes at a type that says nothing about
    /// how many elements there are.
    fn collect_counted_flow(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        let checker = converter.checker();
        if let Some(expected) = checker.get_contextual_type_exported(node, ContextFlags::None) {
            let own = checker.get_type_at_location(node);
            self.count_flow(converter, own, expected);
        }
    }

    /// Marks the arms of `own` that a value of type `expected` can be counted
    /// through.
    pub(super) fn count_flow(
        &mut self,
        converter: &mut Converter<'_>,
        own: P<Type>,
        expected: P<Type>,
    ) {
        if own == expected {
            return;
        }
        let (given, taken) = (arms(own), arms(expected));
        if taken.iter().copied().any(is_erased) {
            self.count_within(converter, own);
            return;
        }
        // The arms a test left of a value.
        if taken.iter().all(|arm| given.contains(arm)) {
            return;
        }
        if taken
            .into_iter()
            .any(|arm| is_fixed_tuple(arm) || is_type_parameter(arm))
        {
            return;
        }
        for arm in given {
            self.count(arm);
        }
    }

    /// Marks the type of `value` where its elements are counted.
    fn count_elements(&mut self, converter: &mut Converter<'_>, value: P<Node>) {
        let ty = converter.checker().get_type_at_location(value);
        for arm in arms(ty) {
            self.count(arm);
        }
    }

    /// Marks `ty` when it is a tuple with optional elements or stands for one.
    fn count(&mut self, ty: P<Type>) {
        if is_type_parameter(ty) {
            self.counted.insert(ty);
        } else if has_optional_elements(ty) {
            self.marked.insert(Holder::Tuple(ty));
        }
    }

    /// Marks the tuple types with optional elements in `ty`, with those of the
    /// values inside a value of it.
    pub(super) fn count_within(&mut self, converter: &mut Converter<'_>, ty: P<Type>) {
        let mut work = VecDeque::from([(ty, 0_usize)]);
        while let Some((next, depth)) = work.pop_front() {
            if !self.counted_within.insert(next) {
                continue;
            }
            if depth > MAX_NESTING {
                self.lost_count = true;
                return;
            }
            self.count(next);
            let mut inside: Vec<P<Type>> =
                arms(next).into_iter().filter(|arm| *arm != next).collect();
            inside.extend(type_arguments(converter, next));
            if is_object(next) {
                let checker = converter.checker();
                for &signature in checker.get_signatures_of_type_exported(next, SignatureKind::Call)
                {
                    if signature.declaration().is_some_and(in_program) {
                        // As declared: the instances of a method that answers
                        // a longer type each time (`builder.add(x)`) never end,
                        // and what fills its parameters is inside too.
                        let declared = signature.target().unwrap_or(signature);
                        inside.push(checker.get_return_type_of_signature_exported(declared));
                    }
                }
                for &property in checker.get_properties_of_type_exported(next) {
                    if property.declarations().iter().copied().any(in_program) {
                        inside.push(checker.get_type_of_symbol_exported(property));
                    }
                }
                for index in checker.get_index_infos_of_type_exported(next) {
                    inside.push(index.value_type());
                }
            }
            let deeper = depth.saturating_add(1);
            work.extend(inside.into_iter().map(|held| (held, deeper)));
        }
    }

    /// Marks what is inside the receiver of `call`, a method that reads the
    /// elements of its receiver's elements (`rows.flat()`).
    fn collect_flattened(&mut self, converter: &mut Converter<'_>, call: P<Node>) {
        let receiver = call
            .expression()
            .filter(|callee| {
                callee.kind() == Kind::PropertyAccessExpression
                    && callee
                        .name()
                        .is_some_and(|name| FLATTENING.contains(&name.text()))
            })
            .and_then(|callee| callee.expression());
        if let Some(flattened) = receiver {
            let ty = converter.checker().get_type_at_location(flattened);
            self.count_within(converter, ty);
        }
    }

    /// Marks the argument `value` that `call` hands to a generic function whose
    /// body no file of the program has (`expect(args)`): it takes the value
    /// whole. A callback of the caller's own `A` is no such function: what it is
    /// given at each call has its own uses.
    fn collect_opaque_argument(
        &mut self,
        converter: &mut Converter<'_>,
        call: P<Node>,
        value: P<Node>,
    ) {
        if called(converter, call).is_some() {
            return;
        }
        let signature = converter.checker().get_resolved_signature_exported(call);
        let declared = signature.target().unwrap_or(signature);
        let parameter = call
            .arguments()
            .iter()
            .position(|argument| *argument == value)
            .and_then(|at| declared.parameters().get(at).copied());
        let is_opaque = parameter
            .map(|taken| member(converter, taken).ty)
            .is_some_and(|ty| declared.type_parameters().contains(&ty));
        if is_opaque {
            let ty = converter.checker().get_type_at_location(value);
            self.count_within(converter, ty);
        }
    }

    /// Records the type each type parameter of the generic function `call` calls
    /// is taken at. One taken at the parameters of a function that reads its
    /// `arguments` is counted there, whatever the generic function does.
    pub(super) fn collect_instance(&mut self, converter: &mut Converter<'_>, call: P<Node>) {
        let signature = converter.checker().get_resolved_signature_exported(call);
        let types = converter
            .checker()
            .get_type_arguments_for_resolved_signature(signature);
        let declared = signature.target().unwrap_or(signature).type_parameters();
        if types.is_empty() || types.len() != declared.len() {
            return;
        }
        let hands_counting = call
            .arguments()
            .iter()
            .any(|argument| counts_its_arguments(converter, *argument));
        for (&parameter, ty) in declared.iter().zip(types) {
            self.taken_at.entry(parameter).or_default().insert(ty);
            if hands_counting {
                for arm in arms(ty) {
                    self.count(arm);
                }
            }
        }
    }

    /// Marks the tuple types with optional elements in what a counted type
    /// parameter stands for at some call, through the type parameters of the
    /// callers too.
    pub(super) fn mark_counted_instances(&mut self, converter: &mut Converter<'_>) {
        let mut seen = HashSet::new();
        loop {
            let next: Vec<P<Type>> = self.counted.difference(&seen).copied().collect();
            if next.is_empty() {
                return;
            }
            for parameter in next {
                seen.insert(parameter);
                for ty in self.taken_at.get(&parameter).cloned().unwrap_or_default() {
                    self.count_within(converter, ty);
                }
            }
        }
    }

    /// Whether what takes the elements that `spread` hands out, of a tuple of
    /// type `ty`, knows how many there are. The elements handed to a rest
    /// parameter that is a tuple too are related to it instead.
    fn spread_is_counted(
        &mut self,
        converter: &mut Converter<'_>,
        spread: P<Node>,
        ty: P<Type>,
    ) -> bool {
        let Some(call) = spread
            .parent()
            .filter(|parent| matches!(parent.kind(), Kind::CallExpression | Kind::NewExpression))
        else {
            return true;
        };
        let signature = converter.checker().get_resolved_signature_exported(call);
        if signature.declaration().is_some_and(reads_arguments) {
            return true;
        }
        let Some(rest) = signature
            .parameters()
            .last()
            .copied()
            .filter(|parameter| is_rest_parameter(*parameter))
        else {
            return false;
        };
        let taken = member(converter, rest);
        let starts_it = call
            .arguments()
            .iter()
            .position(|argument| *argument == spread)
            == signature.parameters().len().checked_sub(1);
        // `f(...args)` for an `f` that takes the same `...args: A`: whether `f`
        // counts them is asked where `A` is taken ([`Self::collect_instance`]).
        if starts_it && taken.ty.flags().intersects(TypeFlags::TypeParameter) {
            return false;
        }
        if starts_it && is_fixed_tuple(taken.ty) {
            let own = Held::of(ty);
            self.relate(converter, own, Held::of(taken.ty), Walk::from(true));
            return false;
        }
        true
    }
}

/// How the operation `parent` uses its operand `node`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other operator reads the value"
)]
fn use_in_operation(parent: P<Node>, node: P<Node>) -> Use {
    let binary = parent.as_binary_expression();
    match binary.operator_token().kind() {
        Kind::EqualsToken if binary.right() == node => Use::Flow,
        Kind::EqualsToken
        | Kind::BarBarToken
        | Kind::AmpersandAmpersandToken
        | Kind::QuestionQuestionToken
        | Kind::BarBarEqualsToken
        | Kind::AmpersandAmpersandEqualsToken
        | Kind::QuestionQuestionEqualsToken
        | Kind::CommaToken
        | Kind::EqualsEqualsToken
        | Kind::EqualsEqualsEqualsToken
        | Kind::ExclamationEqualsToken
        | Kind::ExclamationEqualsEqualsToken
        | Kind::InstanceOfKeyword => Use::Blind,
        Kind::InKeyword => Use::Elements,
        _ => Use::Whole,
    }
}

/// Whether `ty` is a type parameter.
fn is_type_parameter(ty: P<Type>) -> bool {
    ty.flags().intersects(TypeFlags::TypeParameter)
}

/// Whether values of `ty` can differ in how many elements they have.
fn is_countable(ty: P<Type>) -> bool {
    is_type_parameter(ty) || has_optional_elements(ty)
}

/// Whether `value` is a function that reads its own `arguments`.
fn counts_its_arguments(converter: &mut Converter<'_>, value: P<Node>) -> bool {
    let checker = converter.checker();
    let ty = checker.get_type_at_location(value);
    checker
        .get_signatures_of_type_exported(ty, SignatureKind::Call)
        .iter()
        .filter_map(|signature| signature.declaration())
        .any(|function| in_program(function) && reads_arguments(function))
}

/// Whether what a node of kind `kind` does with the value inside it cannot tell
/// how many elements it has: the value goes on, or only its truth or its kind
/// is asked. An asserted value is related at the asserted type
/// ([`SharedTuples::count_flow`]).
const fn cannot_count(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::ParenthesizedExpression
            | Kind::NonNullExpression
            | Kind::ConditionalExpression
            | Kind::AwaitExpression
            | Kind::TypeOfExpression
            | Kind::VoidExpression
            | Kind::DeleteExpression
            | Kind::ExpressionStatement
            | Kind::IfStatement
            | Kind::WhileStatement
            | Kind::DoStatement
            | Kind::ForStatement
            | Kind::SwitchStatement
            | Kind::CaseClause
            | Kind::ExportAssignment
            | Kind::ExportSpecifier
            | Kind::TypeQuery
            | Kind::QualifiedName
            | Kind::ExpressionWithTypeArguments
            | Kind::AsExpression
            | Kind::TypeAssertionExpression
            | Kind::SatisfiesExpression
    )
}
