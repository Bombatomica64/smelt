//! Which tuple types a program shares, so that a tuple of theirs has to be the
//! JavaScript array it is and not a value.
//!
//! A Rust tuple is copied where a JavaScript one is handed on. Nobody can tell
//! as long as a tuple is only read, and most are. A program can tell once it
//! writes to a tuple, compares it by identity, or reads it at an index only the
//! run knows. This module finds those types over the whole program, by
//! following values between the types they are used at:
//!
//! - **marks**: a tuple type or a place whose value is written through
//!   (`p[0] = x`, `p.push(x)`, `Object.assign(p, ..)`), compared by identity
//!   (`p === q`, `switch (p)`, a `Map` key, `includes(p)`), or indexed by a
//!   computed number;
//! - **flows**: a value used where another type is expected. A mark goes back
//!   along them to every tuple type whose values arrive there, so
//!   `const xs: number[] = pair; xs[0] = 9` marks the type of `pair`. Two tuple
//!   types with a flow between them have to agree, so there it goes both ways.
//!
//! A tuple type stands for all its values: it has one representation. An array,
//! an erased value and a value of a type parameter are followed by the
//! variable, parameter, property or function result that holds them instead, so
//! one write to some `number[]` says nothing about the others.
//!
//! # What does not count
//!
//! - A value made on the spot (`entries().sort()`): nothing else holds it.
//! - An erased use of a value no name holds, for the same reason.
//! - A tuple type with a rest element: it is a list already.
//! - A tuple of different element types one of which is erased or mentions a type
//!   parameter, with every tuple type that has to agree with it: it stays a value
//!   ([`has_one_element_type`]).
//! - A tuple type a module exports to Python, with the same ones: a Python tuple
//!   never changes and equals by value ([`SharedTuples::keep_exported`]).

#![expect(
    clippy::redundant_pub_crate,
    reason = "pub(crate) makes the crate-internal visibility explicit; plain pub would trip rustc's unreachable_pub instead"
)]

use std::collections::{HashMap, HashSet};

use tsrs_ast::{Kind, ModifierFlags, Node, SourceFile, Symbol, SymbolFlags};
use tsrs_checker::{ContextFlags, ElementFlags, SignatureKind, Type, TypeFlags};
use tsrs_core::P;

use smelt_ts_model::TupleRead;

use crate::{
    convert::{Converter, location_of},
    missing_members::{
        arms, declared_members, for_each_node, holds_a_value, is_object, type_arguments,
    },
};

/// How deep two related types are compared and places are followed.
const MAX_DEPTH: usize = 4;

/// The array methods that change their receiver.
const MUTATORS: [&str; 9] = [
    "push",
    "pop",
    "shift",
    "unshift",
    "splice",
    "sort",
    "reverse",
    "fill",
    "copyWithin",
];

/// The array methods that look for their argument by identity.
const SEARCHES: [&str; 3] = ["includes", "indexOf", "lastIndexOf"];

/// The array methods that put their arguments into their receiver, and those of
/// the keyed collections.
const INSERTS: [&str; 7] = ["push", "unshift", "splice", "fill", "concat", "add", "set"];

/// The methods that hand out one element of their receiver.
const ELEMENTS: [&str; 7] = ["at", "find", "findLast", "pop", "shift", "get", "next"];

/// The array methods that answer their receiver.
const ITSELF: [&str; 4] = ["sort", "reverse", "fill", "copyWithin"];

/// The methods of the keyed collections, which find their first argument by
/// identity.
const KEYED: [&str; 5] = ["set", "add", "get", "has", "delete"];

/// One step from a value to a value inside it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Step {
    /// The element of a tuple at this position.
    At(usize),
    /// Some element or member.
    Any,
}

impl Step {
    /// Whether both can lead to one value.
    fn meets(self, other: Self) -> bool {
        self == other || self == Self::Any || other == Self::Any
    }
}

/// A value inside another one: the steps to it. Followed no further than
/// [`MAX_DEPTH`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
struct Path([Option<Step>; MAX_DEPTH]);

impl Path {
    /// The steps, from the outside in.
    fn steps(self) -> impl Iterator<Item = Step> {
        self.0.into_iter().flatten()
    }

    /// `step` further; `None` when that is too far.
    fn then(mut self, step: Step) -> Option<Self> {
        *self.0.iter_mut().find(|slot| slot.is_none())? = Some(step);
        Some(self)
    }

    /// What is left of this path after the steps of `start`, when it goes
    /// through them.
    fn after(self, start: Self) -> Option<impl Iterator<Item = Step>> {
        let through = start.steps().count();
        (self.steps().count() >= through
            && self
                .steps()
                .zip(start.steps())
                .all(|(one, other)| one.meets(other)))
        .then(|| self.steps().skip(through))
    }
}

/// What is at `path` inside the value of the variable, parameter or property
/// declared at `declaration`, or that a function declared there returns.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Place {
    /// The declaration.
    declaration: P<Node>,
    /// The steps inside.
    path: Path,
}

impl Place {
    /// The value of what `declaration` declares.
    fn of(declaration: P<Node>) -> Self {
        Self {
            declaration,
            path: Path::default(),
        }
    }

    /// What is `step` inside this place.
    fn inner(self, step: Step) -> Option<Self> {
        Some(Self {
            path: self.path.then(step)?,
            ..self
        })
    }
}

/// What holds the values the uses are about.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Holder {
    /// A tuple type, for all its values.
    Tuple(P<Type>),
    /// A place whose type does not say that it holds a tuple: an array, an
    /// erased value or a type parameter.
    Place(Place),
}

/// A value of a type, and the place it is in when one is known.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Held {
    /// The type.
    ty: P<Type>,
    /// The place.
    place: Option<Place>,
}

impl Held {
    /// A value of type `ty` somewhere.
    const fn of(ty: P<Type>) -> Self {
        Self { ty, place: None }
    }

    /// The value of type `ty` that is `step` inside this one.
    fn inner(self, ty: P<Type>, step: Step) -> Self {
        Self {
            ty,
            place: self.place.and_then(|place| place.inner(step)),
        }
    }

    /// What holds this value.
    fn holder(self) -> Option<Holder> {
        if is_fixed_tuple(self.ty) {
            Some(Holder::Tuple(self.ty))
        } else {
            self.place.map(Holder::Place)
        }
    }
}

/// The uses found so far.
#[derive(Default)]
pub(crate) struct SharedTuples {
    /// The holders a value of which is written, compared or indexed.
    marked: HashSet<Holder>,
    /// For each tuple type, the holders whose values arrive there.
    sources: HashMap<P<Type>, HashSet<Holder>>,
    /// For each declaration, the holders whose values arrive at a path inside
    /// it.
    arrivals: HashMap<P<Node>, HashSet<(Path, Holder)>>,
    /// For each tuple type, those that have to be represented as it is.
    agreeing: HashMap<P<Type>, HashSet<P<Type>>>,
    /// The tuple types that stay values whatever is done to them.
    kept: HashSet<P<Type>>,
    /// The pairs already related, with whether a name holds the value.
    compared: HashSet<(Held, Held, bool)>,
}

impl SharedTuples {
    /// Records the uses and flows of `file`.
    pub(crate) fn collect(&mut self, converter: &mut Converter<'_>, file: P<SourceFile>) {
        for_each_node(file.as_node(), &mut |node| {
            self.collect_use(converter, node);
            self.collect_flow(converter, node);
        });
    }

    /// Keeps every tuple type in what `file` exports a value: Python code
    /// imports it.
    pub(crate) fn keep_exported(&mut self, converter: &mut Converter<'_>, file: P<SourceFile>) {
        let Some(module) = file.as_node().symbol() else {
            return;
        };
        let checker = converter.checker();
        let mut work = Vec::new();
        for exported in checker.get_exports_of_module_exported(module) {
            work.push(checker.get_type_of_symbol_exported(exported));
            work.push(checker.get_declared_type_of_symbol_exported(exported));
        }
        let mut seen = HashSet::new();
        while let Some(ty) = work.pop() {
            if !seen.insert(ty) {
                continue;
            }
            if is_fixed_tuple(ty) {
                self.kept.insert(ty);
            }
            work.extend(arms(ty).into_iter().filter(|arm| *arm != ty));
            work.extend(type_arguments(converter, ty));
            if !is_object(ty) {
                continue;
            }
            let checker = converter.checker();
            for kind in [SignatureKind::Call, SignatureKind::Construct] {
                for &signature in checker.get_signatures_of_type_exported(ty, kind) {
                    work.push(checker.get_return_type_of_signature_exported(signature));
                    for &parameter in signature.parameters() {
                        work.push(checker.get_type_of_symbol_exported(parameter));
                    }
                }
            }
            for &property in checker.get_properties_of_type_exported(ty) {
                if property.declarations().iter().copied().any(in_program) {
                    work.push(checker.get_type_of_symbol_exported(property));
                }
            }
        }
    }

    /// The tuple types with a shared value that can be lists
    /// ([`has_one_element_type`]).
    pub(crate) fn reached(self, converter: &mut Converter<'_>) -> HashSet<P<Type>> {
        let mut reached = HashSet::new();
        let mut work: Vec<Holder> = self.marked.into_iter().collect();
        while let Some(holder) = work.pop() {
            if !reached.insert(holder) {
                continue;
            }
            match holder {
                Holder::Tuple(ty) => {
                    work.extend(self.sources.get(&ty).into_iter().flatten().copied());
                }
                Holder::Place(place) => {
                    for &(path, source) in
                        self.arrivals.get(&place.declaration).into_iter().flatten()
                    {
                        let Some(mut rest) = place.path.after(path) else {
                            continue;
                        };
                        match source {
                            Holder::Tuple(_) if rest.next().is_none() => work.push(source),
                            Holder::Tuple(_) => {}
                            Holder::Place(from) => {
                                work.extend(rest.try_fold(from, Place::inner).map(Holder::Place))
                            }
                        }
                    }
                }
            }
        }
        let mut reached: HashSet<P<Type>> = reached
            .into_iter()
            .filter_map(|holder| match holder {
                Holder::Tuple(ty) => Some(ty),
                Holder::Place(_) => None,
            })
            .collect();
        let mut kept: Vec<P<Type>> = reached
            .iter()
            .copied()
            .filter(|ty| self.kept.contains(ty) || !has_one_element_type(converter, *ty))
            .collect();
        while let Some(ty) = kept.pop() {
            if reached.remove(&ty) {
                kept.extend(self.agreeing.get(&ty).into_iter().flatten());
            }
        }
        reached
    }

    /// Marks the types of the values `node` writes, compares or indexes.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only the listed nodes write, compare or index"
    )]
    fn collect_use(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        match node.kind() {
            Kind::BinaryExpression => {
                let binary = node.as_binary_expression();
                let sides = [binary.left(), binary.right()];
                if matches!(
                    binary.operator_token().kind(),
                    Kind::EqualsEqualsToken
                        | Kind::EqualsEqualsEqualsToken
                        | Kind::ExclamationEqualsToken
                        | Kind::ExclamationEqualsEqualsToken
                ) && sides.iter().all(|side| has_identity(converter, *side))
                {
                    for side in sides {
                        self.mark(converter, side);
                    }
                }
            }
            Kind::SwitchStatement => {
                if let Some(value) = node.expression()
                    && has_identity(converter, value)
                {
                    self.mark(converter, value);
                }
            }
            Kind::ElementAccessExpression => {
                if let Some(receiver) = node.expression()
                    && (is_written(node) || reads_computed(converter, node))
                {
                    self.mark(converter, receiver);
                }
            }
            // `p.length = 0`.
            Kind::PropertyAccessExpression if is_written(node) => {
                if let Some(receiver) = node.expression()
                    && node.name().is_some_and(|name| name.text() == "length")
                {
                    self.mark(converter, receiver);
                }
            }
            Kind::CallExpression => self.collect_call(converter, node),
            Kind::NewExpression => {
                // A key of a `Map` and an element of a `Set` are found by
                // identity.
                let made = converter.checker().get_type_at_location(node);
                if made.symbol().is_some_and(|symbol| {
                    ["Map", "Set", "WeakMap", "WeakSet"].contains(&symbol.name())
                }) && let Some(&key) = type_arguments(converter, made).first()
                {
                    self.marked.extend(
                        arms(key)
                            .into_iter()
                            .filter(|arm| is_fixed_tuple(*arm))
                            .map(Holder::Tuple),
                    );
                }
            }
            _ => {}
        }
    }

    /// Marks what the built-in method `call` runs changes, or looks for by
    /// identity.
    fn collect_call(&mut self, converter: &mut Converter<'_>, call: P<Node>) {
        let Some(callee) = call
            .expression()
            .filter(|callee| callee.kind() == Kind::PropertyAccessExpression)
        else {
            return;
        };
        let (Some(receiver), Some(method)) = (callee.expression(), callee.name()) else {
            return;
        };
        let method = method.text();
        let arguments = call.arguments();
        if MUTATORS.contains(&method) {
            if is_place(receiver) {
                self.mark(converter, receiver);
            }
        } else if SEARCHES.contains(&method)
            || (KEYED.contains(&method) && called(converter, call).is_none())
        {
            if let Some(&wanted) = arguments.first()
                && has_identity(converter, wanted)
            {
                self.mark(converter, wanted);
            }
        } else if receiver.kind() == Kind::Identifier && receiver.text() == "Object" {
            match method {
                "is" => {
                    for &side in arguments {
                        self.mark(converter, side);
                    }
                }
                "assign" => {
                    if let Some(&target) = arguments.first() {
                        self.mark(converter, target);
                    }
                }
                _ => {}
            }
        } else if method == "toBe"
            && receiver.kind() == Kind::CallExpression
            && let Some(&actual) = receiver.arguments().first()
            && let Some(&expected) = arguments.first()
            && has_identity(converter, expected)
        {
            self.mark(converter, actual);
            self.mark(converter, expected);
        }
    }

    /// Marks what holds `value`, at each type an assertion gives it: a write into
    /// `(p as number[])` changes the tuple `p`.
    fn mark(&mut self, converter: &mut Converter<'_>, value: P<Node>) {
        let place = place_of(converter, value);
        let mut named = Some(value);
        while let Some(layer) = named {
            let ty = converter.checker().get_type_at_location(layer);
            for ty in arms(ty) {
                if is_tracked(converter, ty) {
                    self.marked.extend(Held { ty, place }.holder());
                }
            }
            named = same_value(layer);
        }
    }

    /// Records what the value of `node` is used as.
    fn collect_flow(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        match node.kind() {
            Kind::AsExpression | Kind::TypeAssertionExpression => {
                if let (Some(value), Some(asserted)) = (node.expression(), node.type_node()) {
                    let own = held_at(converter, value);
                    let ty = converter
                        .checker()
                        .get_type_from_type_node_exported(asserted);
                    let place = target_of(converter, node);
                    self.relate(converter, own, Held { ty, place }, 0, is_place(value));
                }
            }
            Kind::BindingElement => {
                if let Some(place) = pattern_source(converter, node) {
                    self.link(place, Place::of(node));
                }
            }
            Kind::ForOfStatement => {
                let over = node.as_for_in_or_of_statement();
                if let Some(place) =
                    place_of(converter, over.expression()).and_then(|place| place.inner(Step::Any))
                    && over.initializer().kind() == Kind::VariableDeclarationList
                {
                    for &declaration in over
                        .initializer()
                        .as_variable_declaration_list()
                        .declarations()
                        .nodes()
                    {
                        self.link(place, Place::of(declaration));
                    }
                }
            }
            Kind::CallExpression => {
                self.collect_callbacks(converter, node);
                self.relate_result(converter, node);
            }
            Kind::PropertyAccessExpression => self.relate_member(converter, node),
            Kind::TypeReference => self.relate_alias(converter, node),
            _ => {}
        }
        if !holds_a_value(node)
            || node
                .parent()
                .is_some_and(|parent| parent.name() == Some(node))
        {
            return;
        }
        let own = held_at(converter, node);
        let place = target_of(converter, node);
        // A built-in method that makes a list of its receiver's elements
        // (`rows.slice()`) hands them on: only the list is new.
        if node.kind() == Kind::CallExpression
            && own.place.is_none()
            && let (Some(from), Some(to)) = (copied_from(converter, node), place)
            && let (Some(from), Some(to)) = (from.inner(Step::Any), to.inner(Step::Any))
        {
            self.link(from, to);
        }
        let ty = if typed_by_a_pattern(node) {
            own.ty
        } else {
            converter
                .checker()
                .get_contextual_type_exported(node, ContextFlags::None)
                .unwrap_or(own.ty)
        };
        self.relate(converter, own, Held { ty, place }, 0, is_place(node));
        if let Some(place) = place.filter(|place| place.path == Path::default()) {
            self.relate_declared(converter, place.declaration, ty);
        }
    }

    /// Relates the type `declaration` writes to `used`, what it is at one use: a
    /// tuple type that mentions a type parameter (`[T, number]`) has one
    /// representation, whatever fills the parameter.
    fn relate_declared(
        &mut self,
        converter: &mut Converter<'_>,
        declaration: P<Node>,
        used: P<Type>,
    ) {
        let Some(written) = declaration.type_node() else {
            return;
        };
        let written = converter
            .checker()
            .get_type_from_type_node_exported(written);
        self.relate(converter, Held::of(written), Held::of(used), 0, true);
    }

    /// [`Self::relate_declared`] for what the function `call` calls answers.
    fn relate_result(&mut self, converter: &mut Converter<'_>, call: P<Node>) {
        if let Some(function) = called(converter, call) {
            let answered = converter.checker().get_type_at_location(call);
            self.relate_declared(converter, function, answered);
        }
    }

    /// [`Self::relate_declared`] for the member `access` reads.
    fn relate_member(&mut self, converter: &mut Converter<'_>, access: P<Node>) {
        let member = converter.checker().get_symbol_at_location_exported(access);
        if let Some(declaration) = member.and_then(declared_in_program) {
            let read = converter.checker().get_type_at_location(access);
            self.relate_declared(converter, declaration, read);
        }
    }

    /// [`Self::relate_declared`] for the type alias `reference` names, at its
    /// type arguments.
    fn relate_alias(&mut self, converter: &mut Converter<'_>, reference: P<Node>) {
        if reference.type_arguments().is_empty() {
            return;
        }
        let instance = converter
            .checker()
            .get_type_from_type_node_exported(reference);
        let alias = instance
            .alias()
            .and_then(|alias| alias.symbol())
            .and_then(declared_in_program);
        if let Some(alias) = alias {
            self.relate_declared(converter, alias, instance);
        }
    }

    /// Records that the functions given to a built-in method take the elements
    /// of its receiver (`rows.forEach((row) => ..)`).
    fn collect_callbacks(&mut self, converter: &mut Converter<'_>, call: P<Node>) {
        let Some(callee) = call
            .expression()
            .filter(|callee| callee.kind() == Kind::PropertyAccessExpression)
        else {
            return;
        };
        if called(converter, call).is_some() {
            return;
        }
        let Some(receiver) = callee
            .expression()
            .and_then(|receiver| place_of(converter, receiver))
        else {
            return;
        };
        for argument in call.arguments() {
            if matches!(
                argument.kind(),
                Kind::ArrowFunction | Kind::FunctionExpression
            ) {
                for &parameter in argument.parameters() {
                    if let Some(element) = receiver.inner(Step::Any) {
                        self.link(element, Place::of(parameter));
                    }
                    self.link(receiver, Place::of(parameter));
                }
            }
        }
    }

    /// Records that the value at `from`, with what is inside it, arrives at `to`.
    fn link(&mut self, from: Place, to: Place) {
        if from != to {
            self.flows(Holder::Place(from), Holder::Place(to));
        }
    }

    /// Records that a value of `from` arrives at `to`.
    fn flows(&mut self, from: Holder, to: Holder) {
        match to {
            Holder::Tuple(ty) => {
                self.sources.entry(ty).or_default().insert(from);
            }
            Holder::Place(place) => {
                self.arrivals
                    .entry(place.declaration)
                    .or_default()
                    .insert((place.path, from));
            }
        }
    }

    /// Records that the value `own` is used as `expected`; `named` when a
    /// variable or a property holds it too.
    fn relate(
        &mut self,
        converter: &mut Converter<'_>,
        own: Held,
        expected: Held,
        depth: usize,
        named: bool,
    ) {
        if depth == 0
            && let (Some(from), Some(to)) = (own.place, expected.place)
        {
            self.link(from, to);
        }
        if own == expected
            || (own.ty == expected.ty && expected.place.is_none())
            || depth > MAX_DEPTH
            || !self.compared.insert((own, expected, named))
        {
            return;
        }
        for from in arms(own.ty) {
            for to in arms(expected.ty) {
                let from = Held { ty: from, ..own };
                let to = Held { ty: to, ..expected };
                self.relate_arms(converter, from, to, depth, named);
            }
        }
    }

    /// [`Self::relate`] for two types that are no unions.
    fn relate_arms(
        &mut self,
        converter: &mut Converter<'_>,
        own: Held,
        expected: Held,
        depth: usize,
        named: bool,
    ) {
        if is_tracked(converter, own.ty) && is_tracked(converter, expected.ty) {
            self.relate_tuples(own, expected, named);
        }
        let from = elements(converter, own.ty);
        let to = elements(converter, expected.ty);
        match (from, to) {
            (Some(from), Some(to)) => {
                let positions = is_fixed_tuple(own.ty) && is_fixed_tuple(expected.ty);
                for (at, &from) in from.iter().enumerate() {
                    for (position, &to) in to.iter().enumerate() {
                        if !positions || at == position {
                            let from = own.inner(from, step(own.ty, at));
                            let to = expected.inner(to, step(expected.ty, position));
                            self.relate(converter, from, to, depth + 1, named);
                        }
                    }
                }
                return;
            }
            // What an erased value or a type parameter takes is only told apart
            // by its place.
            (Some(from), None) if !is_object(expected.ty) => {
                for (at, from) in from.into_iter().enumerate() {
                    let step = step(own.ty, at);
                    let (from, to) = (own.inner(from, step), expected.inner(expected.ty, step));
                    self.relate(converter, from, to, depth + 1, named);
                }
                return;
            }
            (None, Some(to)) if !is_object(own.ty) => {
                for (at, to) in to.into_iter().enumerate() {
                    let step = step(expected.ty, at);
                    let (from, to) = (own.inner(own.ty, step), expected.inner(to, step));
                    self.relate(converter, from, to, depth + 1, named);
                }
                return;
            }
            _ => {}
        }
        if own.ty == expected.ty || !is_object(own.ty) {
            return;
        }
        if !is_object(expected.ty) {
            if expected.place.is_some() {
                self.relate_members(converter, own, expected, depth, named);
            }
            return;
        }
        if own.ty.symbol().is_some() && own.ty.symbol() == expected.ty.symbol() {
            let from = type_arguments(converter, own.ty);
            let to = type_arguments(converter, expected.ty);
            if !from.is_empty() && from.len() == to.len() {
                for (from, to) in from.into_iter().zip(to) {
                    let (from, to) = (own.inner(from, Step::Any), expected.inner(to, Step::Any));
                    self.relate(converter, from, to, depth + 1, named);
                }
                return;
            }
        }
        self.relate_signatures(converter, own.ty, expected.ty, depth, named);
        for &wanted in converter
            .checker()
            .get_properties_of_type_exported(expected.ty)
        {
            if declared_members(wanted).next().is_none() {
                continue;
            }
            let Some(held) = converter
                .checker()
                .get_property_of_type_exported(own.ty, wanted.name())
                .filter(|held| *held != wanted)
            else {
                continue;
            };
            let (from, to) = (member(converter, held), member(converter, wanted));
            self.relate(converter, from, to, depth + 1, named);
        }
    }

    /// Records that `own` is used as `expected` when one of them is a tuple.
    fn relate_tuples(&mut self, own: Held, expected: Held, named: bool) {
        let tuples = [own, expected].map(|held| is_fixed_tuple(held.ty));
        if tuples == [false, false] || !(named || !is_erased(expected.ty)) {
            return;
        }
        // A tuple is also held by its place, whose type at another use can say
        // less (`rows: any = pairs`, a type parameter this call fills).
        let to = [expected.holder(), expected.place.map(Holder::Place)];
        for to in to.into_iter().flatten() {
            for from in own.holder() {
                self.flows(from, to);
            }
        }
        // Two representations of one value have to agree.
        if tuples[1]
            && let (Some(from), Some(to)) = (own.holder(), expected.holder())
        {
            self.flows(to, from);
            if tuples[0] {
                self.agree(own.ty, expected.ty);
                self.agree(expected.ty, own.ty);
            }
        }
    }

    /// Records that `one` has the representation `other` has.
    fn agree(&mut self, one: P<Type>, other: P<Type>) {
        self.agreeing.entry(one).or_default().insert(other);
    }

    /// Relates the members of the record `own` to the erased place that takes
    /// it.
    fn relate_members(
        &mut self,
        converter: &mut Converter<'_>,
        own: Held,
        expected: Held,
        depth: usize,
        named: bool,
    ) {
        for &held in converter.checker().get_properties_of_type_exported(own.ty) {
            if held.declarations().iter().copied().any(in_program) {
                let from = member(converter, held);
                self.relate(
                    converter,
                    from,
                    expected.inner(expected.ty, Step::Any),
                    depth + 1,
                    named,
                );
            }
        }
    }

    /// Relates what a function of type `own` answers and takes to what one of
    /// type `expected` does: its caller's arguments become its parameters.
    fn relate_signatures(
        &mut self,
        converter: &mut Converter<'_>,
        own: P<Type>,
        expected: P<Type>,
        depth: usize,
        named: bool,
    ) {
        let mut signature = |ty| {
            converter
                .checker()
                .get_signatures_of_type_exported(ty, SignatureKind::Call)
                .first()
                .copied()
        };
        let (Some(from), Some(to)) = (signature(own), signature(expected)) else {
            return;
        };
        let [answered, wanted] = [from, to].map(|signature| Held {
            ty: converter
                .checker()
                .get_return_type_of_signature_exported(signature),
            place: signature
                .declaration()
                .filter(|declaration| in_program(*declaration))
                .map(Place::of),
        });
        self.relate(converter, answered, wanted, depth + 1, named);
        for (&given, &taken) in to.parameters().iter().zip(from.parameters()) {
            let (given, taken) = (member(converter, given), member(converter, taken));
            self.relate(converter, given, taken, depth + 1, named);
        }
    }
}

/// Whether a list can hold the elements of the tuple type `ty` as what they are:
/// they are of one type, or of types a union tells apart. No union of a type
/// parameter or an erased type does, so there the list would erase the others.
fn has_one_element_type(converter: &mut Converter<'_>, ty: P<Type>) -> bool {
    let elements = type_arguments(converter, ty);
    let [first, rest @ ..] = elements.as_slice() else {
        return true;
    };
    rest.iter().all(|element| element == first)
        || !elements
            .iter()
            .any(|element| is_open(converter, *element, 0))
}

/// Whether `ty` is erased or mentions a type parameter.
fn is_open(converter: &mut Converter<'_>, ty: P<Type>, depth: usize) -> bool {
    depth <= MAX_DEPTH
        && arms(ty).into_iter().any(|arm| {
            arm.flags()
                .intersects(TypeFlags::Any | TypeFlags::Unknown | TypeFlags::Instantiable)
                || type_arguments(converter, arm)
                    .into_iter()
                    .any(|argument| is_open(converter, argument, depth + 1))
        })
}

/// The type of `value` and the place it is read from.
fn held_at(converter: &mut Converter<'_>, value: P<Node>) -> Held {
    Held {
        ty: converter.checker().get_type_at_location(value),
        place: place_of(converter, value),
    }
}

/// The type of the member or parameter `symbol` and its place.
fn member(converter: &mut Converter<'_>, symbol: P<Symbol>) -> Held {
    Held {
        ty: converter.checker().get_type_of_symbol_exported(symbol),
        place: declared_in_program(symbol).map(Place::of),
    }
}

/// Where the program declares `symbol`.
fn declared_in_program(symbol: P<Symbol>) -> Option<P<Node>> {
    symbol
        .declarations()
        .first()
        .copied()
        .filter(|declaration| in_program(*declaration))
}

/// Whether `declaration` is in a file with bodies, whose uses are read here.
fn in_program(declaration: P<Node>) -> bool {
    tsrs_ast::get_source_file_of_node(declaration).is_some_and(|file| !file.is_declaration_file())
}

/// The function of the program `call` calls.
fn called(converter: &mut Converter<'_>, call: P<Node>) -> Option<P<Node>> {
    converter
        .checker()
        .get_resolved_signature_exported(call)
        .declaration()
        .filter(|declaration| in_program(*declaration))
}

/// What `node` only gives a type or parentheses.
fn same_value(node: P<Node>) -> Option<P<Node>> {
    matches!(
        node.kind(),
        Kind::ParenthesizedExpression
            | Kind::AsExpression
            | Kind::TypeAssertionExpression
            | Kind::SatisfiesExpression
            | Kind::NonNullExpression
    )
    .then(|| node.expression())
    .flatten()
}

/// The place `value` is read from.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other expression makes its value"
)]
fn place_of(converter: &mut Converter<'_>, value: P<Node>) -> Option<Place> {
    if let Some(inner) = same_value(value) {
        return place_of(converter, inner);
    }
    match value.kind() {
        Kind::AwaitExpression => place_of(converter, value.expression()?),
        Kind::Identifier => {
            let mut symbol = converter.checker().get_resolved_symbol_exported(value);
            if symbol.flags().intersects(SymbolFlags::Alias) {
                symbol = converter.checker().resolve_alias_exported(Some(symbol)).0?;
            }
            declared_in_program(symbol).map(Place::of)
        }
        Kind::PropertyAccessExpression => {
            let property = converter.checker().get_symbol_at_location_exported(value);
            match property.and_then(declared_in_program) {
                Some(declaration) => Some(Place::of(declaration)),
                None => place_of(converter, value.expression()?)?.inner(Step::Any),
            }
        }
        Kind::ElementAccessExpression => {
            let receiver = value.expression()?;
            let index = value.as_element_access_expression().argument_expression();
            let ty = converter.checker().get_type_at_location(receiver);
            let step = match position(index) {
                Some(at) if is_fixed_tuple(ty) => Step::At(at),
                _ => Step::Any,
            };
            place_of(converter, receiver)?.inner(step)
        }
        Kind::CallExpression => {
            if let Some(function) = called(converter, value) {
                return Some(Place::of(function));
            }
            let callee = value
                .expression()
                .filter(|callee| callee.kind() == Kind::PropertyAccessExpression)?;
            let receiver = place_of(converter, callee.expression()?)?;
            match callee.name()?.text() {
                method if ELEMENTS.contains(&method) => receiver.inner(Step::Any),
                method if ITSELF.contains(&method) => Some(receiver),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The receiver of the built-in method `call` runs.
fn copied_from(converter: &mut Converter<'_>, call: P<Node>) -> Option<Place> {
    let callee = call
        .expression()
        .filter(|callee| callee.kind() == Kind::PropertyAccessExpression)?;
    if called(converter, call).is_some() {
        return None;
    }
    place_of(converter, callee.expression()?)
}

/// The place the value of `node` goes to.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other parent reads the value"
)]
fn target_of(converter: &mut Converter<'_>, node: P<Node>) -> Option<Place> {
    let parent = node.parent()?;
    match parent.kind() {
        Kind::ParenthesizedExpression
        | Kind::AsExpression
        | Kind::TypeAssertionExpression
        | Kind::SatisfiesExpression
        | Kind::NonNullExpression
        | Kind::AwaitExpression
        | Kind::ConditionalExpression => target_of(converter, parent),
        Kind::BinaryExpression => {
            let binary = parent.as_binary_expression();
            match binary.operator_token().kind() {
                Kind::EqualsToken if binary.right() == node => place_of(converter, binary.left()),
                Kind::BarBarToken | Kind::QuestionQuestionToken | Kind::AmpersandAmpersandToken => {
                    target_of(converter, parent)
                }
                _ => None,
            }
        }
        Kind::VariableDeclaration | Kind::Parameter | Kind::PropertyDeclaration => {
            Some(Place::of(parent))
        }
        Kind::PropertyAssignment | Kind::ShorthandPropertyAssignment => {
            let literal = parent.parent()?;
            let name = parent
                .name()
                .filter(|name| name.kind() != Kind::ComputedPropertyName);
            let record = converter
                .checker()
                .get_contextual_type_exported(literal, ContextFlags::None);
            let property = record.zip(name).and_then(|(record, name)| {
                converter
                    .checker()
                    .get_property_of_type_exported(record, name.text())
            });
            match property.and_then(declared_in_program) {
                Some(declaration) => Some(Place::of(declaration)),
                None => target_of(converter, literal)?.inner(Step::Any),
            }
        }
        Kind::ArrayLiteralExpression => {
            let ty = converter
                .checker()
                .get_contextual_type_exported(parent, ContextFlags::None);
            let at = parent
                .elements()
                .iter()
                .position(|element| *element == node)?;
            let step = ty.map_or(Step::Any, |ty| step(ty, at));
            target_of(converter, parent)?.inner(step)
        }
        Kind::ReturnStatement => tsrs_ast::get_containing_function(parent).map(Place::of),
        Kind::ArrowFunction => Some(Place::of(parent)),
        Kind::CallExpression | Kind::NewExpression => {
            let position = parent
                .arguments()
                .iter()
                .position(|argument| *argument == node)?;
            let Some(function) = called(converter, parent) else {
                return inserted_into(converter, parent);
            };
            let parameters = function.parameters();
            let last = parameters.last().copied();
            match parameters.get(position).copied().or(last)? {
                rest if last == Some(rest) && is_rest(rest) => Place::of(rest).inner(Step::Any),
                parameter => Some(Place::of(parameter)),
            }
        }
        _ => None,
    }
}

/// The elements of the collection the built-in method `call` runs puts its
/// arguments into.
fn inserted_into(converter: &mut Converter<'_>, call: P<Node>) -> Option<Place> {
    let callee = call
        .expression()
        .filter(|callee| callee.kind() == Kind::PropertyAccessExpression)?;
    if !INSERTS.contains(&callee.name()?.text()) {
        return None;
    }
    place_of(converter, callee.expression()?)?.inner(Step::Any)
}

/// Whether `parameter` is `...name`.
fn is_rest(parameter: P<Node>) -> bool {
    parameter
        .as_parameter_declaration()
        .dot_dot_dot_token()
        .is_some()
}

/// The place the name `binding` of a pattern is read from.
fn pattern_source(converter: &mut Converter<'_>, binding: P<Node>) -> Option<Place> {
    let pattern = binding.parent()?;
    let declaration = pattern.parent()?;
    let source = if declaration.kind() == Kind::BindingElement {
        pattern_source(converter, declaration)?
    } else if let Some(value) = declaration
        .initializer()
        .filter(|_| declaration.kind() == Kind::VariableDeclaration)
    {
        place_of(converter, value)?
    } else {
        Place::of(declaration)
    };
    let ty = converter.checker().get_type_at_location(pattern);
    let at = pattern
        .elements()
        .iter()
        .position(|element| *element == binding)?;
    source.inner(step(ty, at))
}

/// The step to the element at `at` of a value of type `ty`: the elements of an
/// array move.
fn step(ty: P<Type>, at: usize) -> Step {
    if is_fixed_tuple(ty) {
        Step::At(at)
    } else {
        Step::Any
    }
}

/// The position `index` names, when it is a number literal.
fn position(index: P<Node>) -> Option<usize> {
    (index.kind() == Kind::NumericLiteral)
        .then(|| index.text().parse().ok())
        .flatten()
}

/// The types of the elements of the array or tuple type `ty`.
fn elements(converter: &mut Converter<'_>, ty: P<Type>) -> Option<Vec<P<Type>>> {
    is_array(converter, ty).then(|| type_arguments(converter, ty))
}

/// Where the tuple types of `file` that are one of `shared` are written.
pub(crate) fn written_at(
    converter: &mut Converter<'_>,
    file: P<SourceFile>,
    shared: &HashSet<P<Type>>,
) -> Vec<u32> {
    let mut found = Vec::new();
    for_each_node(file.as_node(), &mut |node| {
        if node.kind() == Kind::TupleType
            && shared.contains(&converter.checker().get_type_from_type_node_exported(node))
        {
            found.extend(location_of(node).map(|location| location.start));
        }
    });
    found
}

/// Where `file` reads an element of a tuple of one of the types `shared` for a
/// use that takes any value (`String(p[0])`, `typeof p[0]`, `p[0] === q`), or
/// names one by a pattern (`const [a] = p`) for such uses only, and where it
/// reads a member of one (`p[0].length`), by the end of the read or the name.
pub(crate) fn element_reads(
    converter: &mut Converter<'_>,
    file: P<SourceFile>,
    shared: &HashSet<P<Type>>,
) -> Vec<(u32, TupleRead)> {
    let mut found = Vec::new();
    // By its text, a name and its symbol.
    let mut named: HashMap<&str, Vec<(P<Symbol>, P<Node>)>> = HashMap::new();
    for_each_node(file.as_node(), &mut |node| match node.kind() {
        Kind::ElementAccessExpression => {
            if let Some(receiver) = node.expression()
                && holds_one_of(converter, receiver, shared)
            {
                let read = if takes_anything(converter, node) {
                    Some(TupleRead::Anything)
                } else {
                    has_a_member_read(node).then_some(TupleRead::Member)
                };
                found.extend(
                    read.zip(location_of(node))
                        .map(|(read, location)| (location.end, read)),
                );
            }
        }
        Kind::ArrayBindingPattern if holds_one_of(converter, node, shared) => {
            for element in node.elements().iter().copied() {
                if let Some(name) = element.name()
                    && name.kind() == Kind::Identifier
                    && element.initializer().is_none()
                    && !is_exported(element)
                    && let Some(symbol) = converter.checker().get_symbol_at_location_exported(name)
                {
                    named.entry(name.text()).or_default().push((symbol, name));
                }
            }
        }
        _ => {}
    });
    if !named.is_empty() {
        for_each_node(file.as_node(), &mut |node| {
            if node.kind() != Kind::Identifier {
                return;
            }
            let Some(names) = named.get_mut(node.text()) else {
                return;
            };
            if names.iter().any(|(_, name)| *name == node) {
                return;
            }
            // `{ a }` and `export { a }` name a property or an export too, and
            // the checker answers with that one.
            if node.parent().is_some_and(|parent| {
                matches!(
                    parent.kind(),
                    Kind::ShorthandPropertyAssignment | Kind::ExportSpecifier
                )
            }) {
                names.clear();
                return;
            }
            let symbol = converter.checker().get_symbol_at_location_exported(node);
            if names.iter().any(|(own, _)| Some(*own) == symbol) && !takes_anything(converter, node)
            {
                names.retain(|(own, _)| Some(*own) != symbol);
            }
        });
    }
    found.extend(
        named
            .into_values()
            .flatten()
            .filter_map(|(_, name)| Some((location_of(name)?.end, TupleRead::Anything))),
    );
    found
}

/// Whether `read` is what a member is read from.
fn has_a_member_read(read: P<Node>) -> bool {
    read.parent().is_some_and(|parent| {
        matches!(
            parent.kind(),
            Kind::PropertyAccessExpression | Kind::ElementAccessExpression
        ) && parent.expression() == Some(read)
    })
}

/// Whether other files can use the names `element` of a pattern binds.
fn is_exported(element: P<Node>) -> bool {
    let mut outer = Some(element);
    while let Some(node) = outer {
        if node.kind() == Kind::VariableStatement {
            return node.modifier_flags().intersects(ModifierFlags::Export);
        }
        outer = node.parent().filter(|parent| {
            matches!(
                parent.kind(),
                Kind::BindingElement
                    | Kind::ArrayBindingPattern
                    | Kind::ObjectBindingPattern
                    | Kind::VariableDeclaration
                    | Kind::VariableDeclarationList
                    | Kind::VariableStatement
            )
        });
    }
    false
}

/// Whether the type of `value` is one of `shared`, or a union with one of them.
fn holds_one_of(converter: &mut Converter<'_>, value: P<Node>, shared: &HashSet<P<Type>>) -> bool {
    let held = converter.checker().get_type_at_location(value);
    arms(held).into_iter().any(|arm| shared.contains(&arm))
}

/// Whether the context of `value` is an array or object pattern without a type
/// (`const [k, v] = pair`), whose own type says `any` for each name it binds.
fn typed_by_a_pattern(value: P<Node>) -> bool {
    let mut inner = value;
    while let Some(parent) = inner.parent() {
        match parent.kind() {
            Kind::ParenthesizedExpression
            | Kind::ArrayLiteralExpression
            | Kind::ObjectLiteralExpression
            | Kind::PropertyAssignment
            | Kind::ConditionalExpression => inner = parent,
            Kind::VariableDeclaration | Kind::Parameter | Kind::BindingElement => {
                return parent.type_node().is_none()
                    && parent.initializer() == Some(inner)
                    && parent.name().is_some_and(tsrs_ast::is_binding_pattern);
            }
            _ => return false,
        }
    }
    false
}

/// Whether what surrounds `read` takes a value of any type.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other parent takes what its contextual type says"
)]
fn takes_anything(converter: &mut Converter<'_>, read: P<Node>) -> bool {
    match read.parent().map(|parent| (parent, parent.kind())) {
        Some((_, Kind::TypeOfExpression | Kind::TemplateSpan | Kind::VoidExpression)) => true,
        // Any other operator (`p[1] ?? {}`) has a type of its own operands.
        Some((parent, Kind::BinaryExpression)) => matches!(
            parent.as_binary_expression().operator_token().kind(),
            Kind::EqualsEqualsEqualsToken | Kind::ExclamationEqualsEqualsToken
        ),
        Some((_, Kind::ConditionalExpression)) => false,
        _ => converter
            .checker()
            .get_contextual_type_exported(read, ContextFlags::None)
            .is_some_and(is_erased),
    }
}

/// Whether `access` is assigned, updated, bound by a pattern or a loop, or
/// deleted.
fn is_written(access: P<Node>) -> bool {
    tsrs_ast::is_assignment_target(access)
        || access
            .parent()
            .is_some_and(|parent| parent.kind() == Kind::DeleteExpression)
}

/// Whether `value` is held by a variable or a property, so that a use of it is
/// not the only one.
fn is_place(value: P<Node>) -> bool {
    if let Some(inner) = same_value(value) {
        return is_place(inner);
    }
    matches!(
        value.kind(),
        Kind::Identifier
            | Kind::ThisKeyword
            | Kind::PropertyAccessExpression
            | Kind::ElementAccessExpression
    )
}

/// Whether some value of the type of `value` is equal only to itself.
fn has_identity(converter: &mut Converter<'_>, value: P<Node>) -> bool {
    let ty = converter.checker().get_type_at_location(value);
    arms(ty).into_iter().any(|arm| {
        !arm.flags().intersects(
            TypeFlags::StringLike
                | TypeFlags::NumberLike
                | TypeFlags::BooleanLike
                | TypeFlags::BigIntLike
                | TypeFlags::ESSymbolLike
                | TypeFlags::Null
                | TypeFlags::Undefined,
        )
    })
}

/// Whether `ty` is a tuple type of a length its type states, other than `[]`,
/// which holds nothing to share.
fn is_fixed_tuple(ty: P<Type>) -> bool {
    tsrs_checker::is_tuple_type_exported(ty)
        && ty.target().is_some_and(|target| {
            let flags = target.as_tuple_type().element_flags();
            !flags.is_empty()
                && flags
                    .iter()
                    .all(|flags| !flags.intersects(ElementFlags::Variable))
        })
}

/// Whether `ty` is an array or a tuple type.
fn is_array(converter: &mut Converter<'_>, ty: P<Type>) -> bool {
    tsrs_checker::is_tuple_type_exported(ty) || converter.checker().is_array_type_exported(ty)
}

/// Whether a value of type `ty` can be anything.
fn is_erased(ty: P<Type>) -> bool {
    ty.flags().intersects(TypeFlags::Any | TypeFlags::Unknown)
}

/// Whether a value of type `ty` can be a tuple.
fn is_tracked(converter: &mut Converter<'_>, ty: P<Type>) -> bool {
    is_erased(ty) || ty.flags().intersects(TypeFlags::TypeParameter) || is_array(converter, ty)
}

/// Whether `access` reads a tuple at an index only the run knows.
fn reads_computed(converter: &mut Converter<'_>, access: P<Node>) -> bool {
    let Some(receiver) = access.expression() else {
        return false;
    };
    let index = access.as_element_access_expression().argument_expression();
    let held = converter.checker().get_type_at_location(receiver);
    if !arms(held).into_iter().any(is_fixed_tuple) {
        return false;
    }
    let index = converter.checker().get_type_at_location(index);
    arms(index).into_iter().any(|arm| {
        arm.flags().intersects(TypeFlags::NumberLike)
            && !arm.flags().intersects(TypeFlags::NumberLiteral)
    })
}
