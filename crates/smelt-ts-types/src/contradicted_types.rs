//! Which declared types of a package its own code contradicts.
//!
//! ```js
//! bodyCache.arrayBuffer ??= raw.arrayBuffer(); // `arrayBuffer: ArrayBuffer`
//! ```
//!
//! The JavaScript a package is published as keeps none of the assertions its source
//! had, and its declarations promise what its author asserted. A slot that is given a
//! value no assertion would call one of its type holds more than it declares, so the
//! declaration says nothing of it. A value that one would (a `number` at `1 | 2`) is
//! taken at the package's word.
//!
//! Such a slot is untyped: more is erased than need be where this finds one that is
//! right after all, and nothing else changes.
//!
//! A function's declared result is asked the same, and of a value that says nothing too:
//!
//! ```js
//! function width(box) { return box.width; } // `width(box: any): number`
//! ```
//!
//! A primitive or a list whose body does not show that it is one is *unproved*
//! ([`Unkept::unproved`]): each call is read at the declared type as it is needed, which
//! throws for another value. An object is the same object on both sides of the call, so a
//! property of it that holds something else is the slot that is untyped.

#![expect(
    clippy::redundant_pub_crate,
    reason = "pub(crate) makes the crate-internal visibility explicit; plain pub would trip rustc's unreachable_pub instead"
)]

use std::collections::{HashMap, HashSet};

use tsrs_ast::{Kind, Node, SourceFile, Symbol};
use tsrs_checker::{SignatureKind, Type, TypeFlags, TypeId};
use tsrs_core::P;

use crate::UntypedPlace;
use crate::convert::{Converter, location_of};
use crate::missing_members::{arms, for_each_node, is_object, type_arguments};

/// A place, a slot or a function, and a value given to it.
type Given = (P<Node>, P<Node>);

/// What the published files declare and their code does not keep.
#[derive(Default)]
pub(crate) struct Unkept {
    /// The slots that hold something else than they declare.
    pub(crate) contradicted: Vec<UntypedPlace>,
    /// The results that may be something else than they declare: a primitive one at its
    /// annotation, a list at each value returned that may be none.
    pub(crate) unproved: Vec<UntypedPlace>,
}

/// What `sources`, which are `files`, declare and do not keep, each once. `files` has the
/// name of each by its path in the program.
pub(crate) fn unkept_types(
    converter: &mut Converter<'_>,
    sources: &[P<SourceFile>],
    files: &HashMap<String, &str>,
) -> Unkept {
    let mut slots = Slots::default();
    let mut results = Vec::new();
    for file in sources {
        for_each_node(file.as_node(), &mut |node| {
            if let Some((function, value)) = returned(node) {
                results.extend(unproved_result(converter, function, value, &mut slots));
            }
            let Some((place, value)) = written(node) else {
                return;
            };
            let Some(slot) = converter.checker().get_symbol_at_location_exported(place) else {
                return;
            };
            let declared = converter.checker().get_type_of_symbol_exported(slot);
            if !says_nothing(declared)
                && (given_types(converter, value).into_iter())
                    .any(|given| !may_be(converter, given, declared))
            {
                slots.0.push(slot);
            }
        });
    }
    let mut unkept = Unkept::default();
    let declarations = slots.0.iter().flat_map(|slot| slot.declarations());
    for place in declarations.filter_map(|declaration| untyped_place(*declaration, files)) {
        if !unkept.contradicted.contains(&place) {
            unkept.contradicted.push(place);
        }
    }
    for place in results.into_iter().filter_map(|node| place_of(node, files)) {
        if !unkept.unproved.contains(&place) {
            unkept.unproved.push(place);
        }
    }
    unkept
}

/// The slots that are found to hold something else than they declare.
#[derive(Default)]
struct Slots(Vec<P<Symbol>>);

/// Where `value`, a result of `function`, may be something else than the primitive or the
/// list the function declares: see [`Unkept::unproved`]. Of an object, `slots` gets the
/// properties that hold something else.
fn unproved_result(
    converter: &mut Converter<'_>,
    function: P<Node>,
    value: P<Node>,
    slots: &mut Slots,
) -> Option<P<Node>> {
    let annotation = function.type_node()?;
    let is_getter = function.kind() == Kind::GetAccessor;
    let result = (converter.checker()).get_type_from_type_node_exported(annotation);
    let declared = awaited(converter, result);
    if says_nothing(declared) {
        return None;
    }
    let given = given_types(converter, value)
        .into_iter()
        .map(|arm| awaited(converter, arm))
        .collect::<Vec<_>>();
    let says_any = |arm: &P<Type>| arm.flags().intersects(TypeFlags::Any | TypeFlags::Unknown);
    if is_primitive(declared) {
        let is_unproved =
            (given.into_iter()).any(|arm| says_any(&arm) || !may_be(converter, arm, declared));
        // A getter is read as a property is.
        if is_unproved && is_getter {
            slots.0.extend(function.symbol());
            return None;
        }
        return is_unproved.then_some(annotation);
    }
    if converter.checker().is_array_type_exported(declared) {
        return given.iter().any(says_any).then_some(value);
    }
    for arm in given {
        if !may_be(converter, arm, declared) {
            slots.collect(converter, arm, declared, &mut HashSet::new());
        }
    }
    None
}

impl Slots {
    /// Add the properties of `declared` that an object of type `given` holds something
    /// else in, at any depth. `seen` are the types already compared.
    fn collect(
        &mut self,
        converter: &mut Converter<'_>,
        given: P<Type>,
        declared: P<Type>,
        seen: &mut HashSet<(TypeId, TypeId)>,
    ) {
        if !is_object(given) || !seen.insert((given.id(), declared.id())) {
            return;
        }
        for slot in converter
            .checker()
            .get_properties_of_type_exported(declared)
        {
            let Some(property) =
                (converter.checker()).get_property_of_type_exported(given, slot.name())
            else {
                continue;
            };
            let held = converter.checker().get_type_of_symbol_exported(property);
            let promised = converter.checker().get_type_of_symbol_exported(*slot);
            if says_nothing(promised)
                || (arms(held).into_iter()).all(|arm| may_be_all(converter, arm, promised))
            {
                continue;
            }
            let before = self.0.len();
            self.collect(converter, held, promised, seen);
            if self.0.len() == before {
                self.0.push(*slot);
            }
        }
    }
}

/// What awaiting a `ty` gives.
fn awaited(converter: &mut Converter<'_>, ty: P<Type>) -> P<Type> {
    (converter.checker())
        .get_awaited_type_exported(ty)
        .unwrap_or(ty)
}

/// Whether one look says whether a value is a `ty`: a primitive, or one that may be absent.
fn is_primitive(ty: P<Type>) -> bool {
    let primitives = TypeFlags::StringLike
        | TypeFlags::NumberLike
        | TypeFlags::BooleanLike
        | TypeFlags::BigIntLike;
    let mut present = arms(ty)
        .into_iter()
        .filter(|arm| !is_absent(*arm))
        .peekable();
    present.peek().is_some() && present.all(|arm| arm.flags().intersects(primitives))
}

/// The slot that `node` writes and the value it is given.
fn written(node: P<Node>) -> Option<Given> {
    if matches!(
        node.kind(),
        Kind::VariableDeclaration | Kind::PropertyDeclaration
    ) {
        return Some((node.name()?, node.initializer()?));
    }
    if node.kind() != Kind::BinaryExpression {
        return None;
    }
    let assignment = node.as_binary_expression();
    let gives_its_right_side = matches!(
        assignment.operator_token().kind(),
        Kind::EqualsToken
            | Kind::BarBarEqualsToken
            | Kind::AmpersandAmpersandEqualsToken
            | Kind::QuestionQuestionEqualsToken
    );
    let place = tsrs_ast::skip_parentheses(assignment.left());
    let name = if place.kind() == Kind::PropertyAccessExpression {
        place.name()?
    } else {
        Some(place).filter(|name| name.kind() == Kind::Identifier)?
    };
    gives_its_right_side.then(|| (name, assignment.right()))
}

/// The types of the values that `value` can be, each arm of a union on its own. One that
/// says nothing, an `any`, does not hide what the other side of a `?:` is.
fn given_types(converter: &mut Converter<'_>, value: P<Node>) -> Vec<P<Type>> {
    let mut work = vec![value];
    let mut given = Vec::new();
    while let Some(node) = work.pop() {
        let kind = node.kind();
        if kind == Kind::ParenthesizedExpression {
            work.extend(node.expression());
        } else if kind == Kind::ConditionalExpression {
            let choice = node.as_conditional_expression();
            work.extend([choice.when_true(), choice.when_false()]);
        } else if kind == Kind::BinaryExpression
            && matches!(
                node.as_binary_expression().operator_token().kind(),
                Kind::BarBarToken | Kind::QuestionQuestionToken
            )
        {
            let either = node.as_binary_expression();
            work.push(either.right());
            let left = converter.checker().get_type_at_location(either.left());
            // The absent value of the left side is not the one given.
            given.extend(arms(left).into_iter().filter(|arm| !is_absent(*arm)));
        } else {
            given.extend(arms(converter.checker().get_type_at_location(node)));
        }
    }
    given
}

/// Whether an assertion may say that a value of type `given` is a `declared`.
fn may_be(converter: &mut Converter<'_>, given: P<Type>, declared: P<Type>) -> bool {
    if says_nothing(given) {
        return true;
    }
    let checker = converter.checker();
    if checker.is_type_assignable_to_exported(given, declared) {
        return true;
    }
    if is_absent(given) {
        return false;
    }
    // A function is called through the type it is declared with, whose overloads its own
    // code need not show.
    let is_function = is_called(converter, given);
    (arms(declared).into_iter()).any(|arm| {
        !is_absent(arm)
            && (is_function && is_called(converter, arm)
                || (converter.checker()).is_type_assignable_to_exported(arm, given))
    })
}

/// [`may_be`], of a list and of each item it holds: one that is a property of an object
/// stays the list it is, whatever the object is read as.
fn may_be_all(converter: &mut Converter<'_>, given: P<Type>, declared: P<Type>) -> bool {
    if !may_be(converter, given, declared) {
        return false;
    }
    let Some(held) = item_of(converter, given) else {
        return true;
    };
    let promised = (arms(declared).into_iter())
        .filter_map(|arm| item_of(converter, arm))
        .collect::<Vec<_>>();
    (arms(held).into_iter())
        .all(|arm| is_absent(arm) || promised.iter().any(|item| may_be(converter, arm, *item)))
}

/// The type of the items of `ty`, when it is a list.
fn item_of(converter: &mut Converter<'_>, ty: P<Type>) -> Option<P<Type>> {
    (converter.checker().is_array_type_exported(ty))
        .then(|| type_arguments(converter, ty).first().copied())
        .flatten()
}

/// Whether a value of type `ty` can be called.
fn is_called(converter: &mut Converter<'_>, ty: P<Type>) -> bool {
    !(converter.checker())
        .get_signatures_of_type_exported(ty, SignatureKind::Call)
        .is_empty()
}

/// Whether `ty` says nothing of its values.
fn says_nothing(ty: P<Type>) -> bool {
    ty.flags()
        .intersects(TypeFlags::Any | TypeFlags::Unknown | TypeFlags::Never)
}

/// Whether `ty` is `null` or `undefined`.
fn is_absent(ty: P<Type>) -> bool {
    ty.flags()
        .intersects(TypeFlags::Null | TypeFlags::Undefined | TypeFlags::Void)
}

/// Where the type of what `declaration` declares is written, or belongs, when it is in
/// one of `files`.
fn untyped_place(declaration: P<Node>, files: &HashMap<String, &str>) -> Option<UntypedPlace> {
    if !matches!(
        declaration.kind(),
        Kind::PropertySignature
            | Kind::PropertyDeclaration
            | Kind::VariableDeclaration
            | Kind::Parameter
            | Kind::GetAccessor
    ) {
        return None;
    }
    if let Some(annotation) = declaration.type_node() {
        return place_of(annotation, files);
    }
    let name = place_of(declaration.name()?, files)?;
    Some(UntypedPlace {
        start: name.end,
        ..name
    })
}

/// Where `node` is, when it is in one of `files`.
fn place_of(node: P<Node>, files: &HashMap<String, &str>) -> Option<UntypedPlace> {
    let written = location_of(node)?;
    Some(UntypedPlace {
        path: (*files.get(&written.file)?).to_owned(),
        start: written.start,
        end: written.end,
    })
}

/// The function that `node` gives the result of, and that result.
fn returned(node: P<Node>) -> Option<Given> {
    if node.kind() == Kind::ReturnStatement {
        return Some((tsrs_ast::get_containing_function(node)?, node.expression()?));
    }
    let body = (node.kind() == Kind::ArrowFunction).then(|| node.body())??;
    (body.kind() != Kind::Block).then_some((node, body))
}
