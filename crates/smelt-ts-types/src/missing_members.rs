//! Which members a value can lack although its type requires them.
//!
//! An assertion takes an object literal for a type it does not fill:
//! `{ name: "p" } as Late` has no `tags`, whatever `Late` says. A Rust struct
//! has a field for each member, so such a field has to be one that can hold
//! nothing. This module finds those members over the whole program, by the
//! property signature that declares them:
//!
//! - **sources**: a member the asserted type requires and the literal does not
//!   write, where the value is used at that type. Literals inside the asserted
//!   one are looked at against the type of their place;
//! - **steps**: a value used where another type is expected brings what it lacks
//!   there: `Late` handed to a `{ tags: string[] }`.
//!
//! A required member that admits `undefined` has a field that can hold nothing
//! already, and there the question is whether the key is there. Its sources are
//! wider ([`crate::undefined_members`]) and its steps go to members that admit
//! `undefined` only, so that no other field changes its type.
//!
//! # What does not count
//!
//! - A literal the program completes before it uses it as a whole
//!   (`const o = {} as Late; o.name = "n"; o.tags = []; return o`): the members
//!   assigned by the statements that follow are there when it is used.
//! - A value only looked at (`"name" in o`, `Object.keys(o)`, `o.name`): it
//!   never takes the asserted type's representation.
//! - A type parameter (`{} as T`): it declares no member, and a rule for the
//!   types it stands for would reach every type a caller has.
//! - A literal with a spread or a computed key, which does not say what it writes.
//! - A member no input declares (`{} as Error`), and one a class declares: an
//!   instance is made by its constructor.

#![expect(
    clippy::redundant_pub_crate,
    reason = "pub(crate) makes the crate-internal visibility explicit; plain pub would trip rustc's unreachable_pub instead"
)]

use std::collections::{HashMap, HashSet, VecDeque};

use tsrs_ast::{Kind, Node, SourceFile, Symbol, SymbolFlags};
use tsrs_checker::{ContextFlags, ObjectFlags, SignatureKind, Type, TypeFlags};
use tsrs_core::P;

use crate::convert::{Converter, location_of};
use crate::undefined_members::admits_undefined;

/// A member's declaration: its file's program path, and where its name starts.
pub(crate) type Member = (String, u32);

/// A value's own type and the type it is used at.
pub(crate) type Use = (P<Type>, P<Type>);

/// A member an object literal writes, with its value when that is an expression.
type Written = (String, Option<P<Node>>);

/// A member a literal leaves out.
struct LeftOut {
    /// Its declaration.
    member: Member,
    /// Whether the outermost literal leaves it out.
    outermost: bool,
    /// Its name.
    name: String,
}

/// How deep the members of a type are followed: past the records a program writes
/// down, short of a generic type that contains ever larger instances of itself.
/// Whoever stops there answers for what it did not see.
pub(crate) const MAX_DEPTH: usize = 24;

/// The members left out so far, by the declaration of each.
#[derive(Default)]
pub(crate) struct MissingMembers {
    /// Those literals leave out, and those their values bring elsewhere.
    missing: HashSet<Member>,
    /// The members admitting `undefined` that a value can lack
    /// ([`crate::undefined_members`]).
    without_key: HashSet<Member>,
    /// The members other values are read as that admit `undefined`.
    admitting: HashSet<Member>,
    /// For each member, those it is read as where its object is used at
    /// another type.
    seen_as: HashMap<Member, HashSet<Member>>,
    /// The type pairs already compared.
    compared: HashSet<Use>,
    /// Whether two types were too deep to compare, so that some step is not known.
    unfollowed: bool,
}

impl MissingMembers {
    /// Records the members the asserted literals of `file` leave out.
    pub(crate) fn collect(&mut self, converter: &mut Converter<'_>, file: P<SourceFile>) {
        for_each_node(file.as_node(), &mut |node| {
            if !is_assertion(node) || !used_as_typed(converter, node) {
                return;
            }
            let Some(asserted) = node.type_node() else {
                return;
            };
            let Some(value) = node.expression() else {
                return;
            };
            let target = converter
                .checker()
                .get_type_from_type_node_exported(asserted);
            let mut found = Vec::new();
            left_out(converter, value, target, &mut found);
            if found.is_empty() {
                return;
            }
            let bound = bound_name(node);
            let completed = match bound {
                Some(name) => match completed_members(converter, name) {
                    Some(completed) => completed,
                    None => return,
                },
                None => HashSet::new(),
            };
            self.missing.extend(
                found
                    .into_iter()
                    .filter(|left| !(left.outermost && completed.contains(&left.name)))
                    .map(|left| left.member),
            );
        });
    }

    /// Records `members`, which admit `undefined`, as ones a value can lack.
    pub(crate) fn add_undefined(&mut self, members: HashSet<Member>) {
        self.without_key.extend(members);
    }

    /// Whether a value can be read as a member that is not known. Each member
    /// that admits `undefined` then counts as one a value can lack.
    pub(crate) const fn has_unknown_step(&self) -> bool {
        self.unfollowed
    }

    /// Whether no value lacks anything, so nothing can be passed on.
    pub(crate) fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.without_key.is_empty()
    }

    /// Records what the values of `file` are used as.
    pub(crate) fn collect_uses(&mut self, converter: &mut Converter<'_>, file: P<SourceFile>) {
        for_each_node(file.as_node(), &mut |node| {
            if is_assertion(node)
                && let (Some(value), Some(asserted)) = (node.expression(), node.type_node())
            {
                let own = converter.checker().get_type_at_location(value);
                let target = converter
                    .checker()
                    .get_type_from_type_node_exported(asserted);
                self.relate(converter, own, target);
            }
            if !holds_a_value(node) {
                return;
            }
            let Some(expected) = converter
                .checker()
                .get_contextual_type_exported(node, ContextFlags::None)
            else {
                return;
            };
            let own = converter.checker().get_type_at_location(node);
            self.relate(converter, own, expected);
        });
    }

    /// Records that a value of type `own` is used as an `expected`.
    ///
    /// The nearest members come first, so that a pair is met at its least depth.
    fn relate(&mut self, converter: &mut Converter<'_>, own: P<Type>, expected: P<Type>) {
        let mut work = VecDeque::from([((own, expected), 0_usize)]);
        while let Some(((held, wanted), depth)) = work.pop_front() {
            if held == wanted || !self.compared.insert((held, wanted)) {
                continue;
            }
            if depth > MAX_DEPTH {
                self.unfollowed = true;
                continue;
            }
            for from in arms(held) {
                for to in arms(wanted) {
                    let inner = self.relate_arms(converter, from, to);
                    work.extend(
                        inner
                            .into_iter()
                            .map(|pair| (pair, depth.saturating_add(1))),
                    );
                }
            }
        }
    }

    /// [`Self::relate`] for two types that are no unions. Answers the uses inside
    /// them.
    fn relate_arms(
        &mut self,
        converter: &mut Converter<'_>,
        own: P<Type>,
        expected: P<Type>,
    ) -> Vec<Use> {
        let mut inner = Vec::new();
        if own == expected || !is_object(own) || !is_object(expected) {
            return inner;
        }
        // Two instances of one generic type differ in their arguments alone.
        if own.symbol().is_some() && own.symbol() == expected.symbol() {
            let (from, to) = (
                type_arguments(converter, own),
                type_arguments(converter, expected),
            );
            inner.extend(from.into_iter().zip(to));
        }
        for kind in [SignatureKind::Call, SignatureKind::Construct] {
            let from = converter
                .checker()
                .get_signatures_of_type_exported(own, kind);
            let to = converter
                .checker()
                .get_signatures_of_type_exported(expected, kind);
            if let (Some(&own_call), Some(&expected_call)) = (from.first(), to.first()) {
                let checker = converter.checker();
                let answered = checker.get_return_type_of_signature_exported(own_call);
                let wanted = checker.get_return_type_of_signature_exported(expected_call);
                inner.push((answered, wanted));
            }
        }
        for &wanted in converter
            .checker()
            .get_properties_of_type_exported(expected)
        {
            let Some(held) = converter
                .checker()
                .get_property_of_type_exported(own, wanted.name())
            else {
                continue;
            };
            if held == wanted {
                continue;
            }
            if admits_undefined(converter, wanted) {
                self.admitting.extend(declared_members(wanted));
            }
            for to in declared_members(wanted) {
                for from in declared_members(held) {
                    if from != to {
                        self.seen_as.entry(from).or_default().insert(to.clone());
                    }
                }
            }
            if declared_members(wanted).next().is_some() {
                let from = converter.checker().get_type_of_symbol_exported(held);
                let to = converter.checker().get_type_of_symbol_exported(wanted);
                inner.push((from, to));
            }
        }
        inner
    }

    /// Every member a value can lack: those left out, and those their values
    /// are read as.
    pub(crate) fn reached(self) -> HashSet<Member> {
        let mut reached = self.closure(&self.missing);
        // The value can pass through a member that does not admit `undefined`
        // on its way to one that does. The former keeps its field.
        let without_key = self.closure(&self.without_key);
        reached.extend(
            without_key.into_iter().filter(|member| {
                self.without_key.contains(member) || self.admitting.contains(member)
            }),
        );
        reached
    }

    /// `from`, and the members the values of its members are read as.
    fn closure(&self, from: &HashSet<Member>) -> HashSet<Member> {
        let mut reached = HashSet::new();
        let mut work: Vec<&Member> = from.iter().collect();
        while let Some(member) = work.pop() {
            if reached.insert(member.clone()) {
                work.extend(self.seen_as.get(member).into_iter().flatten());
            }
        }
        reached
    }
}

/// Runs `visit` on `root` and every node under it.
pub(crate) fn for_each_node(root: P<Node>, visit: &mut impl FnMut(P<Node>)) {
    let mut work = vec![root];
    while let Some(node) = work.pop() {
        node.for_each_child(&mut |child| {
            work.push(child);
            false
        });
        visit(node);
    }
}

/// Whether `node` is `value as T` or `<T>value`.
pub(crate) fn is_assertion(node: P<Node>) -> bool {
    matches!(
        node.kind(),
        Kind::AsExpression | Kind::TypeAssertionExpression
    )
}

/// Whether `node` is an expression whose value was made elsewhere. A literal is
/// checked against its place where it is written, and a wrapper is its operand.
pub(crate) fn holds_a_value(node: P<Node>) -> bool {
    matches!(
        node.kind(),
        Kind::Identifier
            | Kind::ThisKeyword
            | Kind::PropertyAccessExpression
            | Kind::ElementAccessExpression
            | Kind::CallExpression
            | Kind::NewExpression
            | Kind::AwaitExpression
            | Kind::ArrowFunction
            | Kind::FunctionExpression
            | Kind::AsExpression
            | Kind::TypeAssertionExpression
    ) && node.parent().is_some_and(is_value_place)
}

/// Whether the children of `parent` can be values used at a type it expects.
fn is_value_place(parent: P<Node>) -> bool {
    !matches!(
        parent.kind(),
        Kind::PropertyAccessExpression | Kind::QualifiedName | Kind::TypeReference
    )
}

/// The arms of `ty`, or `ty` itself when it is no union.
pub(crate) fn arms(ty: P<Type>) -> Vec<P<Type>> {
    if ty.flags().intersects(TypeFlags::Union) {
        ty.types().to_vec()
    } else {
        vec![ty]
    }
}

/// Whether `ty` has members: an object type or an intersection of some.
pub(crate) fn is_object(ty: P<Type>) -> bool {
    ty.flags()
        .intersects(TypeFlags::Object | TypeFlags::Intersection)
}

/// The type arguments of `ty`, when it is an instance of a generic type.
pub(crate) fn type_arguments(converter: &mut Converter<'_>, ty: P<Type>) -> Vec<P<Type>> {
    if ty.flags().intersects(TypeFlags::Object)
        && ty.object_flags().intersects(ObjectFlags::Reference)
    {
        converter.checker().get_type_arguments_exported(ty).to_vec()
    } else {
        Vec::new()
    }
}

/// The property signatures that declare `property`, in an interface or an
/// object type.
pub(crate) fn declared_members(property: P<Symbol>) -> impl Iterator<Item = Member> {
    property
        .declarations()
        .iter()
        .filter(|declaration| declaration.kind() == Kind::PropertySignature)
        .filter_map(|declaration| {
            let name = declaration.name()?;
            // `["tags"]` is found by what the brackets hold, as the frontend
            // reads a key.
            let key = if name.kind() == Kind::ComputedPropertyName {
                name.expression()?
            } else {
                name
            };
            let location = location_of(key)?;
            Some((location.file, location.start))
        })
}

/// The members `target` requires that the literals of `value` do not write.
fn left_out(
    converter: &mut Converter<'_>,
    value: P<Node>,
    target: P<Type>,
    found: &mut Vec<LeftOut>,
) {
    let mut work = vec![(value, target, true)];
    while let Some((node, place, outermost)) = work.pop() {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "only the listed nodes hold a literal"
        )]
        match node.kind() {
            Kind::ParenthesizedExpression
            | Kind::AsExpression
            | Kind::TypeAssertionExpression
            | Kind::SatisfiesExpression
            | Kind::NonNullExpression => {
                work.extend(node.expression().map(|inner| (inner, place, outermost)));
            }
            Kind::ConditionalExpression => {
                let choice = node.as_conditional_expression();
                let ways = [choice.when_true(), choice.when_false()];
                work.extend(ways.map(|way| (way, place, outermost)));
            }
            Kind::ArrayLiteralExpression => {
                for arm in arms(place) {
                    if !converter.checker().is_array_type_exported(arm) {
                        continue;
                    }
                    if let Some(&item) = type_arguments(converter, arm).first() {
                        let written = node.elements().iter();
                        work.extend(written.map(|&item_node| (item_node, item, false)));
                    }
                }
            }
            Kind::ObjectLiteralExpression => {
                let Some(written) = written_members(node) else {
                    continue;
                };
                let Some(arm) = nearest_arm(converter, place, &written) else {
                    continue;
                };
                for &property in converter.checker().get_properties_of_type_exported(arm) {
                    if let Some((_, item)) =
                        written.iter().find(|(name, _)| name == property.name())
                    {
                        if let Some(written_value) = item {
                            let expected =
                                converter.checker().get_type_of_symbol_exported(property);
                            work.push((*written_value, expected, false));
                        }
                    } else if !property.flags().intersects(SymbolFlags::Optional) {
                        found.extend(declared_members(property).map(|member| LeftOut {
                            member,
                            outermost,
                            name: property.name().to_owned(),
                        }));
                    }
                }
            }
            _ => {}
        }
    }
}

/// The names an object literal writes, each with its value when that is an
/// expression. `None` when a spread or a computed key hides some.
fn written_members(literal: P<Node>) -> Option<Vec<Written>> {
    literal
        .properties()
        .iter()
        .map(|member| {
            if member.kind() == Kind::SpreadAssignment {
                return None;
            }
            let name = member.name()?;
            if name.kind() == Kind::ComputedPropertyName {
                return None;
            }
            let value = (member.kind() == Kind::PropertyAssignment)
                .then(|| member.initializer())
                .flatten();
            Some((tsrs_ast::get_text_of_property_name(name), value))
        })
        .collect()
}

/// The arm of `place` a literal writing `written` is nearest to: the one that
/// lacks the fewest of its members, then the one that misses the fewest.
/// `None` when no arm is an object type with members of its own.
fn nearest_arm(
    converter: &mut Converter<'_>,
    place: P<Type>,
    written: &[Written],
) -> Option<P<Type>> {
    arms(place)
        .into_iter()
        .filter(|arm| is_object(*arm))
        .min_by_key(|arm| {
            let properties = converter.checker().get_properties_of_type_exported(*arm);
            let unknown = written
                .iter()
                .filter(|(name, _)| !properties.iter().any(|property| property.name() == name))
                .count();
            let missing = properties
                .iter()
                .filter(|property| {
                    !property.flags().intersects(SymbolFlags::Optional)
                        && !written.iter().any(|(name, _)| name == property.name())
                })
                .count();
            (unknown, missing)
        })
}

/// `node` without the parentheses and assertions around it.
fn outermost(node: P<Node>) -> P<Node> {
    let mut whole = node;
    while let Some(parent) = whole.parent()
        && matches!(
            parent.kind(),
            Kind::ParenthesizedExpression | Kind::SatisfiesExpression | Kind::NonNullExpression
        )
    {
        whole = parent;
    }
    whole
}

/// The name a `const` gives the value of `node`.
fn bound_name(node: P<Node>) -> Option<P<Node>> {
    let whole = outermost(node);
    let parent = whole.parent()?;
    if parent.kind() != Kind::VariableDeclaration {
        return None;
    }
    let declaration = parent.as_variable_declaration();
    (declaration.type_().is_none()
        && declaration.name().kind() == Kind::Identifier
        && tsrs_ast::is_var_const(parent))
    .then(|| declaration.name())
}

/// Whether the value of `node` is used at the type it has, and not only looked
/// at (see the module docs).
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every place not listed takes the value as it is"
)]
fn used_as_typed(converter: &mut Converter<'_>, node: P<Node>) -> bool {
    let whole = outermost(node);
    let Some(parent) = whole.parent() else {
        return false;
    };
    match parent.kind() {
        Kind::PropertyAccessExpression | Kind::ElementAccessExpression => {
            // `o.run()` runs `run` on the object as a whole.
            parent.expression() == Some(whole) && is_called(parent)
                || parent.kind() == Kind::ElementAccessExpression
                    && parent.expression() != Some(whole)
        }
        Kind::TypeOfExpression
        | Kind::ExpressionStatement
        | Kind::PrefixUnaryExpression
        | Kind::VoidExpression
        | Kind::TypeQuery
        | Kind::IfStatement
        | Kind::WhileStatement
        | Kind::DoStatement => false,
        Kind::BinaryExpression => {
            let operator = parent.as_binary_expression().operator_token().kind();
            matches!(
                operator,
                Kind::EqualsToken
                    | Kind::BarBarToken
                    | Kind::AmpersandAmpersandToken
                    | Kind::QuestionQuestionToken
                    | Kind::BarBarEqualsToken
                    | Kind::AmpersandAmpersandEqualsToken
                    | Kind::QuestionQuestionEqualsToken
                    | Kind::CommaToken
            )
        }
        _ => converter
            .checker()
            .get_contextual_type_exported(whole, ContextFlags::None)
            .is_none_or(|expected| expects_members(converter, expected)),
    }
}

/// Whether `access` is the function of a call.
fn is_called(access: P<Node>) -> bool {
    access.parent().is_some_and(|call| {
        call.kind() == Kind::CallExpression && call.expression() == Some(access)
    })
}

/// Whether a value used as an `expected` takes the representation of a type
/// with members: not `unknown`, `any`, `object` or `{}`.
fn expects_members(converter: &mut Converter<'_>, expected: P<Type>) -> bool {
    arms(expected).into_iter().any(|arm| {
        if arm.flags().intersects(TypeFlags::Instantiable) {
            return true;
        }
        is_object(arm)
            && (!converter
                .checker()
                .get_properties_of_type_exported(arm)
                .is_empty()
                || !converter
                    .checker()
                    .get_index_infos_of_type_exported(arm)
                    .is_empty())
    })
}

/// The members the statements after the declaration of `name` assign before
/// anything uses its object as a whole. `None` when nothing ever does.
fn completed_members(converter: &mut Converter<'_>, name: P<Node>) -> Option<HashSet<String>> {
    let symbol = converter.checker().get_symbol_at_location_exported(name)?;
    let list = name.parent()?.parent()?;
    let statement = list.parent()?;
    let block = statement.parent()?;
    let mut completed = HashSet::new();
    let uses = |checked: &mut Converter<'_>, root: P<Node>| {
        let mut used = false;
        for_each_node(root, &mut |node| {
            used |= node.kind() == Kind::Identifier
                && node != name
                && node.text() == name.text()
                && names(checked, node, symbol)
                && used_as_typed(checked, node);
        });
        used
    };
    let exported = statement.kind() == Kind::VariableStatement
        && statement
            .modifier_flags()
            .intersects(tsrs_ast::ModifierFlags::Export);
    if !exported && !uses(converter, block) {
        return None;
    }
    if !matches!(
        block.kind(),
        Kind::Block | Kind::SourceFile | Kind::ModuleBlock
    ) {
        return Some(completed);
    }
    let statements = block.statements();
    // A function declared anywhere in the block can use the object, and a call
    // can run it.
    let hoisted = statements
        .iter()
        .any(|&other| other.kind() == Kind::FunctionDeclaration && uses(converter, other));
    let following = statements
        .iter()
        .skip_while(|&&other| other != statement)
        .skip(1);
    for &next in following {
        if next.kind() == Kind::FunctionDeclaration {
            continue;
        }
        if uses(converter, next) || hoisted && calls(next) {
            break;
        }
        if let Some(member) = assigned_member(converter, next, symbol) {
            completed.insert(member);
        }
    }
    Some(completed)
}

/// Whether `node` names `symbol`, in a shorthand property too.
fn names(converter: &mut Converter<'_>, node: P<Node>, symbol: P<Symbol>) -> bool {
    if let Some(parent) = node.parent()
        && parent.kind() == Kind::ShorthandPropertyAssignment
    {
        return converter
            .checker()
            .get_shorthand_assignment_value_symbol(Some(parent))
            == Some(symbol);
    }
    converter.checker().get_symbol_at_location_exported(node) == Some(symbol)
}

/// The member the statement `next` assigns of the object `symbol` names:
/// `name` of `o.name = value`.
fn assigned_member(
    converter: &mut Converter<'_>,
    next: P<Node>,
    symbol: P<Symbol>,
) -> Option<String> {
    if next.kind() != Kind::ExpressionStatement {
        return None;
    }
    let written = tsrs_ast::skip_parentheses(next.expression()?);
    if written.kind() != Kind::BinaryExpression {
        return None;
    }
    let assignment = written.as_binary_expression();
    let target = assignment.left();
    if assignment.operator_token().kind() != Kind::EqualsToken
        || target.kind() != Kind::PropertyAccessExpression
    {
        return None;
    }
    let object = target.expression()?;
    (object.kind() == Kind::Identifier
        && converter.checker().get_symbol_at_location_exported(object) == Some(symbol))
    .then(|| target.name().map(|member| member.text().to_owned()))
    .flatten()
}

/// Whether running `statement` can run a function.
fn calls(statement: P<Node>) -> bool {
    let mut found = false;
    for_each_node(statement, &mut |node| {
        found |= matches!(
            node.kind(),
            Kind::CallExpression | Kind::NewExpression | Kind::TaggedTemplateExpression
        );
    });
    found
}
