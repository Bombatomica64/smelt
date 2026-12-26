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
//!   computed number. A tuple type with optional elements is marked too where
//!   something asks how many there are (`args.length`, `1 in args`, `[...args]`):
//!   `[1]` and `[1, undefined]` are two arrays, and one Rust tuple. Where a
//!   generic function asks it of its `...args: A`, the tuple types its calls
//!   take `A` at are marked;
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
//! The rule of the marks and flows is proved: `proofs/src/Tuples.antt`, where a
//! tuple that `reached` leaves out is never one some write went through. That the
//! uses and flows are all found is not.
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

/// How many steps into a declaration's value a place names one by one
/// ([`Path`]).
const NAMED_STEPS: usize = 4;

/// How deep two related types are compared. Each pair is compared once, so only
/// a generic type that grows with every step (`interface Nest<T> { inner:
/// Nest<T[]> }`) is deeper, and it has no end: every tuple is then shared
/// ([`SharedTuples::gave_up`]).
const MAX_NESTING: usize = 64;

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

/// The values inside another one that the steps lead to. A path that would have
/// more than [`NAMED_STEPS`] stands for everything from there on.
///
/// `covers` in `proofs/src/Tuples.antt` says which values those are, and
/// `after_covers` and `append_covers` that the two operations lose none.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
struct Path {
    /// The steps, from the outside in.
    steps: [Option<Step>; NAMED_STEPS],
    /// Whether it stands for what is further inside too, at any depth.
    beyond: bool,
}

impl Path {
    /// The steps, from the outside in.
    fn steps(self) -> impl Iterator<Item = Step> {
        self.steps.into_iter().flatten()
    }

    /// `step` further.
    fn then(mut self, step: Step) -> Self {
        if !self.beyond {
            match self.steps.iter_mut().find(|slot| slot.is_none()) {
                Some(slot) => *slot = Some(step),
                None => self.beyond = true,
            }
        }
        self
    }

    /// The steps of `rest` further.
    fn append(self, rest: Self) -> Self {
        let mut whole = rest.steps().fold(self, Self::then);
        whole.beyond |= rest.beyond;
        whole
    }

    /// Where the values of this path are inside one that is at `start`: `None`
    /// when no value of this path is inside a value of `start`.
    fn after(self, start: Self) -> Option<Self> {
        let everything = Self {
            beyond: true,
            ..Self::default()
        };
        let mut own = self.steps();
        for step in start.steps() {
            match own.next() {
                Some(taken) if taken.meets(step) => {}
                None if self.beyond => return Some(everything),
                Some(_) | None => return None,
            }
        }
        if start.beyond {
            return Some(everything);
        }
        let rest = own.fold(Self::default(), Self::then);
        Some(Self {
            beyond: self.beyond,
            ..rest
        })
    }

    /// Whether this names the value itself, and not only something inside it.
    fn is_whole(self) -> bool {
        self.steps().next().is_none()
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
    fn inner(self, step: Step) -> Self {
        Self {
            path: self.path.then(step),
            ..self
        }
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
            place: self.place.map(|place| place.inner(step)),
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

/// How a value is related to its use.
#[derive(Clone, Copy)]
struct Walk {
    /// How deep inside the first value.
    depth: usize,
    /// Whether a variable or a property holds the value too.
    named: bool,
}

impl Walk {
    /// The start at a value a name holds, or not.
    const fn from(named: bool) -> Self {
        Self { depth: 0, named }
    }

    /// One step inside.
    const fn deeper(self) -> Self {
        Self {
            depth: self.depth.saturating_add(1),
            ..self
        }
    }
}

/// Some holders.
type Holders = HashSet<Holder>;

/// Some types.
type Types = HashSet<P<Type>>;

/// The holders whose values arrive at a path inside a declaration.
type Arrivals = HashSet<(Path, Holder)>;

/// A value used as another, and whether a name holds it.
type Related = (Held, Held, bool);

/// The uses found so far.
#[derive(Default)]
pub(crate) struct SharedTuples {
    /// The holders a value of which is written, compared or indexed.
    marked: Holders,
    /// For each tuple type, the holders whose values arrive there.
    sources: HashMap<P<Type>, Holders>,
    /// For each declaration, the holders whose values arrive at a path inside
    /// it.
    arrivals: HashMap<P<Node>, Arrivals>,
    /// For each tuple type, those that have to be represented as it is.
    agreeing: HashMap<P<Type>, Types>,
    /// The tuple types that stay values whatever is done to them.
    kept: HashSet<P<Type>>,
    /// The type parameters whose values something counts the elements of.
    counted: Types,
    /// For each type parameter, the types its calls take it at.
    taken_at: HashMap<P<Type>, Types>,
    /// The pairs already related, with whether a name holds the value.
    compared: HashSet<Related>,
    /// Whether two types were too deep to compare whole ([`MAX_NESTING`]), so
    /// that some flow is not known.
    gave_up: bool,
}

impl SharedTuples {
    /// Records the uses and flows of `file`.
    pub(crate) fn collect(&mut self, converter: &mut Converter<'_>, file: P<SourceFile>) {
        for_each_node(file.as_node(), &mut |node| {
            self.collect_use(converter, node);
            self.collect_count(converter, node);
            if matches!(node.kind(), Kind::CallExpression | Kind::NewExpression) {
                self.collect_instance(converter, node);
            }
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
            let members = converter.checker();
            for kind in [SignatureKind::Call, SignatureKind::Construct] {
                for &signature in members.get_signatures_of_type_exported(ty, kind) {
                    work.push(members.get_return_type_of_signature_exported(signature));
                    for &parameter in signature.parameters() {
                        work.push(members.get_type_of_symbol_exported(parameter));
                    }
                }
            }
            for &property in members.get_properties_of_type_exported(ty) {
                if property.declarations().iter().copied().any(in_program) {
                    work.push(members.get_type_of_symbol_exported(property));
                }
            }
        }
    }

    /// The tuple types with a shared value that can be lists
    /// ([`has_one_element_type`]).
    pub(crate) fn reached(
        mut self,
        converter: &mut Converter<'_>,
        files: &[P<SourceFile>],
    ) -> HashSet<P<Type>> {
        self.mark_counted_instances();
        if self.gave_up {
            let written = files
                .iter()
                .flat_map(|file| written_tuples(converter, *file));
            let all: Vec<P<Type>> = written.map(|(_, ty)| ty).collect();
            let made = converter.converted_types().filter(|ty| is_fixed_tuple(*ty));
            self.marked
                .extend(all.into_iter().chain(made).map(Holder::Tuple));
        }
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
                        let Some(rest) = place.path.after(path) else {
                            continue;
                        };
                        match source {
                            Holder::Tuple(_) if rest.is_whole() => work.push(source),
                            // What is inside a tuple has a flow of its own.
                            Holder::Tuple(_) => {}
                            Holder::Place(from) => work.push(Holder::Place(Place {
                                path: from.path.append(rest),
                                ..from
                            })),
                        }
                    }
                }
            }
        }
        let mut lists: Types = reached
            .into_iter()
            .filter_map(|holder| match holder {
                Holder::Tuple(ty) => Some(ty),
                Holder::Place(_) => None,
            })
            .collect();
        let mut kept: Vec<P<Type>> = lists
            .iter()
            .copied()
            .filter(|ty| self.kept.contains(ty) || !has_one_element_type(converter, *ty))
            .collect();
        while let Some(ty) = kept.pop() {
            if lists.remove(&ty) {
                kept.extend(self.agreeing.get(&ty).into_iter().flatten());
            }
        }
        lists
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

    /// Marks the type of `node` when it has optional elements and what surrounds
    /// `node` can tell how many are there. Reading one at a constant index or by
    /// a pattern cannot: a missing element is `undefined` either way.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only the listed uses count the elements"
    )]
    fn collect_count(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        if !is_place(node) && node.kind() != Kind::CallExpression {
            return;
        }
        let Some(parent) = node.parent() else {
            return;
        };
        let is_counting = match parent.kind() {
            Kind::PropertyAccessExpression | Kind::ForOfStatement => {
                parent.expression() == Some(node)
            }
            Kind::BinaryExpression => {
                let binary = parent.as_binary_expression();
                binary.operator_token().kind() == Kind::InKeyword && binary.right() == node
            }
            Kind::SpreadElement => true,
            Kind::CallExpression => parent.arguments().contains(&node),
            _ => false,
        };
        if !is_counting {
            return;
        }
        let ty = converter.checker().get_type_at_location(node);
        let parameters: Vec<P<Type>> = arms(ty)
            .into_iter()
            .filter(|arm| arm.flags().intersects(TypeFlags::TypeParameter))
            .collect();
        let is_tuple = arms(ty).into_iter().any(has_optional_elements);
        if !is_tuple && parameters.is_empty() {
            return;
        }
        let counted = match parent.kind() {
            Kind::SpreadElement => self.spread_is_counted(converter, parent, ty),
            Kind::CallExpression => converter
                .checker()
                .get_contextual_type_exported(node, ContextFlags::None)
                .is_some_and(is_erased),
            _ => true,
        };
        if counted {
            self.counted.extend(parameters);
            if is_tuple {
                self.mark(converter, node);
            }
        }
    }

    /// Records the type each type parameter of the generic function `call` calls
    /// is taken at. One taken at the parameters of a function that reads its
    /// `arguments` is counted there, whatever the generic function does.
    fn collect_instance(&mut self, converter: &mut Converter<'_>, call: P<Node>) {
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
                self.mark_optional(ty);
            }
        }
    }

    /// Marks the tuple types with optional elements among the arms of `ty`.
    fn mark_optional(&mut self, ty: P<Type>) {
        self.marked.extend(
            arms(ty)
                .into_iter()
                .filter(|arm| has_optional_elements(*arm))
                .map(Holder::Tuple),
        );
    }

    /// Marks the tuple types with optional elements that a counted type
    /// parameter stands for at some call, through the type parameters of the
    /// callers too.
    fn mark_counted_instances(&mut self) {
        let mut seen = Types::new();
        let mut work: Vec<P<Type>> = self.counted.iter().copied().collect();
        while let Some(parameter) = work.pop() {
            if !seen.insert(parameter) {
                continue;
            }
            for ty in self.taken_at.get(&parameter).cloned().unwrap_or_default() {
                self.mark_optional(ty);
                work.extend(
                    arms(ty)
                        .into_iter()
                        .filter(|arm| arm.flags().intersects(TypeFlags::TypeParameter)),
                );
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
        if signature
            .declaration()
            .is_some_and(|function| reads_arguments(function))
        {
            return true;
        }
        let Some(rest) = signature.parameters().last().copied().filter(|parameter| {
            parameter
                .declarations()
                .iter()
                .any(|declaration| declaration.kind() == Kind::Parameter && is_rest(*declaration))
        }) else {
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
        let called_method = method.text();
        let arguments = call.arguments();
        if MUTATORS.contains(&called_method) {
            if is_place(receiver) {
                self.mark(converter, receiver);
            }
        } else if SEARCHES.contains(&called_method)
            || (KEYED.contains(&called_method) && called(converter, call).is_none())
        {
            if let Some(&wanted) = arguments.first()
                && has_identity(converter, wanted)
            {
                self.mark(converter, wanted);
            }
        } else if receiver.kind() == Kind::Identifier && receiver.text() == "Object" {
            match called_method {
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
        } else if called_method == "toBe"
            && let Some(asserted) = asserting_call(receiver)
            && let Some(&actual) = asserted.arguments().first()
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
            for arm in arms(ty) {
                if is_tracked(converter, arm) {
                    self.marked.extend(Held { ty: arm, place }.holder());
                }
            }
            named = same_value(layer);
        }
    }

    /// Records what the value of `node` is used as.
    fn collect_flow(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        self.collect_binding(converter, node);
        if holds_a_value(node)
            && node
                .parent()
                .is_none_or(|parent| parent.name() != Some(node))
        {
            self.collect_value(converter, node);
        }
    }

    /// Records what `node` binds, asserts or calls beside its own value.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only the listed nodes relate two types beside their own value"
    )]
    fn collect_binding(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        match node.kind() {
            Kind::AsExpression | Kind::TypeAssertionExpression => {
                if let (Some(value), Some(asserted)) = (node.expression(), node.type_node()) {
                    let own = held_at(converter, value);
                    let ty = converter
                        .checker()
                        .get_type_from_type_node_exported(asserted);
                    let place = target_of(converter, node);
                    let walk = Walk::from(is_place(value));
                    self.relate(converter, own, Held { ty, place }, walk);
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
                    place_of(converter, over.expression()).map(|place| place.inner(Step::Any))
                    && over.initializer().kind() == Kind::VariableDeclarationList
                {
                    let names = over.initializer().as_variable_declaration_list();
                    for &declaration in names.declarations().nodes() {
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
    }

    /// Records what the expression `node` is used as.
    fn collect_value(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        let own = held_at(converter, node);
        let place = target_of(converter, node);
        // A built-in method that makes a list of its receiver's elements
        // (`rows.slice()`) hands them on: only the list is new.
        if node.kind() == Kind::CallExpression
            && own.place.is_none()
            && let (Some(from), Some(to)) = (copied_from(converter, node), place)
        {
            self.link(from.inner(Step::Any), to.inner(Step::Any));
        }
        let ty = if typed_by_a_pattern(node) {
            own.ty
        } else {
            converter
                .checker()
                .get_contextual_type_exported(node, ContextFlags::None)
                .unwrap_or(own.ty)
        };
        let walk = Walk::from(is_place(node));
        self.relate(converter, own, Held { ty, place }, walk);
        if let Some(target) = place.filter(|target| target.path == Path::default()) {
            self.relate_declared(converter, target.declaration, ty);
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
        let Some(node) = declaration.type_node() else {
            return;
        };
        let written = converter.checker().get_type_from_type_node_exported(node);
        self.relate(
            converter,
            Held::of(written),
            Held::of(used),
            Walk::from(true),
        );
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
        let declaration = instance
            .alias()
            .and_then(|alias| alias.symbol())
            .and_then(declared_in_program);
        if let Some(written) = declaration {
            self.relate_declared(converter, written, instance);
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
                    self.link(receiver.inner(Step::Any), Place::of(parameter));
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

    /// Records that the value `own` is used as `expected`.
    fn relate(&mut self, converter: &mut Converter<'_>, own: Held, expected: Held, walk: Walk) {
        if walk.depth == 0
            && let (Some(from), Some(to)) = (own.place, expected.place)
        {
            self.link(from, to);
        }
        if own == expected
            || (own.ty == expected.ty && expected.place.is_none())
            || !self.compared.insert((own, expected, walk.named))
        {
            return;
        }
        if walk.depth > MAX_NESTING {
            self.gave_up = true;
            return;
        }
        for from in arms(own.ty) {
            for to in arms(expected.ty) {
                let arm = Held { ty: from, ..own };
                let used = Held { ty: to, ..expected };
                self.relate_arms(converter, arm, used, walk);
            }
        }
    }

    /// [`Self::relate`] for two types that are no unions.
    fn relate_arms(
        &mut self,
        converter: &mut Converter<'_>,
        own: Held,
        expected: Held,
        walk: Walk,
    ) {
        if is_tracked(converter, own.ty) && is_tracked(converter, expected.ty) {
            self.relate_tuples(own, expected, walk.named);
        }
        if self.relate_elements(converter, own, expected, walk)
            || own.ty == expected.ty
            || !is_object(own.ty)
        {
            return;
        }
        if !is_object(expected.ty) {
            if expected.place.is_some() {
                self.relate_members(converter, own, expected, walk);
            }
            return;
        }
        if self.relate_arguments(converter, own, expected, walk) {
            return;
        }
        self.relate_signatures(converter, own.ty, expected.ty, walk);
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
            self.relate(converter, from, to, walk.deeper());
        }
    }

    /// [`Self::relate`] for the elements of an array or a tuple; whether one of the
    /// two is one, and the other is one too or a type that can take it.
    fn relate_elements(
        &mut self,
        converter: &mut Converter<'_>,
        own: Held,
        expected: Held,
        walk: Walk,
    ) -> bool {
        let inside = walk.deeper();
        match (
            elements(converter, own.ty),
            elements(converter, expected.ty),
        ) {
            (Some(given), Some(taken)) => {
                let positions = is_fixed_tuple(own.ty) && is_fixed_tuple(expected.ty);
                for (at, &from) in given.iter().enumerate() {
                    for (position, &to) in taken.iter().enumerate() {
                        if !positions || at == position {
                            let element = own.inner(from, step(own.ty, at));
                            let used = expected.inner(to, step(expected.ty, position));
                            self.relate(converter, element, used, inside);
                        }
                    }
                }
                true
            }
            // What an erased value or a type parameter takes is only told apart
            // by its place.
            (Some(given), None) if !is_object(expected.ty) => {
                for (at, from) in given.into_iter().enumerate() {
                    let step = step(own.ty, at);
                    let used = expected.inner(expected.ty, step);
                    self.relate(converter, own.inner(from, step), used, inside);
                }
                true
            }
            (None, Some(taken)) if !is_object(own.ty) => {
                for (at, to) in taken.into_iter().enumerate() {
                    let step = step(expected.ty, at);
                    let element = own.inner(own.ty, step);
                    self.relate(converter, element, expected.inner(to, step), inside);
                }
                true
            }
            _ => false,
        }
    }

    /// [`Self::relate`] for the type arguments of two instances of one generic
    /// type; whether they are.
    fn relate_arguments(
        &mut self,
        converter: &mut Converter<'_>,
        own: Held,
        expected: Held,
        walk: Walk,
    ) -> bool {
        if own.ty.symbol().is_none() || own.ty.symbol() != expected.ty.symbol() {
            return false;
        }
        let given = type_arguments(converter, own.ty);
        let taken = type_arguments(converter, expected.ty);
        if given.is_empty() || given.len() != taken.len() {
            return false;
        }
        for (from, to) in given.into_iter().zip(taken) {
            let argument = own.inner(from, Step::Any);
            let used = expected.inner(to, Step::Any);
            self.relate(converter, argument, used, walk.deeper());
        }
        true
    }

    /// Records that `own` is used as `expected` when one of them is a tuple.
    fn relate_tuples(&mut self, own: Held, expected: Held, named: bool) {
        let (from_tuple, to_tuple) = (is_fixed_tuple(own.ty), is_fixed_tuple(expected.ty));
        if !(from_tuple || to_tuple) || (is_erased(expected.ty) && !named) {
            return;
        }
        let Some(from) = own.holder() else {
            return;
        };
        // A tuple is also held by its place, whose type at another use can say
        // less (`rows: any = pairs`, a type parameter this call fills).
        let targets = [expected.holder(), expected.place.map(Holder::Place)];
        for to in targets.into_iter().flatten() {
            self.flows(from, to);
        }
        // Two representations of one value have to agree.
        if to_tuple && let Some(to) = expected.holder() {
            self.flows(to, from);
            if from_tuple {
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
        walk: Walk,
    ) {
        for &held in converter.checker().get_properties_of_type_exported(own.ty) {
            if held.declarations().iter().copied().any(in_program) {
                let from = member(converter, held);
                let used = expected.inner(expected.ty, Step::Any);
                self.relate(converter, from, used, walk.deeper());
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
        walk: Walk,
    ) {
        let mut first_signature = |ty| {
            converter
                .checker()
                .get_signatures_of_type_exported(ty, SignatureKind::Call)
                .first()
                .copied()
        };
        let (Some(from), Some(to)) = (first_signature(own), first_signature(expected)) else {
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
        self.relate(converter, answered, wanted, walk.deeper());
        for (&given, &taken) in to.parameters().iter().zip(from.parameters()) {
            let (argument, used) = (member(converter, given), member(converter, taken));
            self.relate(converter, argument, used, walk.deeper());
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
        || !elements.iter().any(|element| is_open(converter, *element))
}

/// Whether `ty` is erased or mentions a type parameter.
fn is_open(converter: &mut Converter<'_>, ty: P<Type>) -> bool {
    let mut seen = HashSet::new();
    let mut work = vec![(ty, 0_usize)];
    while let Some((next, depth)) = work.pop() {
        if !seen.insert(next) {
            continue;
        }
        if depth > MAX_NESTING {
            return true;
        }
        for arm in arms(next) {
            if arm
                .flags()
                .intersects(TypeFlags::Any | TypeFlags::Unknown | TypeFlags::Instantiable)
            {
                return true;
            }
            let arguments = type_arguments(converter, arm);
            work.extend(
                arguments
                    .into_iter()
                    .map(|argument| (argument, depth.saturating_add(1))),
            );
        }
    }
    false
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
                None => Some(place_of(converter, value.expression()?)?.inner(Step::Any)),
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
            Some(place_of(converter, receiver)?.inner(step))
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
                method if ELEMENTS.contains(&method) => Some(receiver.inner(Step::Any)),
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
            property_target(converter, parent)
        }
        Kind::ArrayLiteralExpression => {
            let ty = converter
                .checker()
                .get_contextual_type_exported(parent, ContextFlags::None);
            let at = parent
                .elements()
                .iter()
                .position(|element| *element == node)?;
            let step = ty.map_or(Step::Any, |literal| step(literal, at));
            Some(target_of(converter, parent)?.inner(step))
        }
        Kind::ReturnStatement => tsrs_ast::get_containing_function(parent).map(Place::of),
        Kind::ArrowFunction => Some(Place::of(parent)),
        Kind::CallExpression | Kind::NewExpression => argument_target(converter, parent, node),
        _ => None,
    }
}

/// The place the assignment `property` of an object literal writes to.
fn property_target(converter: &mut Converter<'_>, property: P<Node>) -> Option<Place> {
    let literal = property.parent()?;
    let written = property
        .name()
        .filter(|name| name.kind() != Kind::ComputedPropertyName);
    let record = converter
        .checker()
        .get_contextual_type_exported(literal, ContextFlags::None);
    let declared = record.zip(written).and_then(|(ty, name)| {
        converter
            .checker()
            .get_property_of_type_exported(ty, name.text())
    });
    match declared.and_then(declared_in_program) {
        Some(declaration) => Some(Place::of(declaration)),
        None => Some(target_of(converter, literal)?.inner(Step::Any)),
    }
}

/// The place the argument `value` of `call` goes to.
fn argument_target(converter: &mut Converter<'_>, call: P<Node>, value: P<Node>) -> Option<Place> {
    let position = call
        .arguments()
        .iter()
        .position(|argument| *argument == value)?;
    let Some(function) = called(converter, call) else {
        return inserted_into(converter, call);
    };
    let parameters = function.parameters();
    let last = parameters.last().copied();
    match parameters.get(position).copied().or(last)? {
        rest if last == Some(rest) && is_rest(rest) => Some(Place::of(rest).inner(Step::Any)),
        parameter => Some(Place::of(parameter)),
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
    Some(place_of(converter, callee.expression()?)?.inner(Step::Any))
}

/// The call `expect(value)` a matcher is asked of: `receiver` itself, or what
/// its modifiers (`expect(value).not`) are read from.
fn asserting_call(receiver: P<Node>) -> Option<P<Node>> {
    let mut asserted = receiver;
    while asserted.kind() == Kind::PropertyAccessExpression {
        asserted = asserted.expression()?;
    }
    (asserted.kind() == Kind::CallExpression).then_some(asserted)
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
    Some(source.inner(step(ty, at)))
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
    written_tuples(converter, file)
        .into_iter()
        .filter(|(_, ty)| shared.contains(ty))
        .filter_map(|(node, _)| location_of(node).map(|location| location.start))
        .collect()
}

/// A tuple type and the node that writes it.
type Written = (P<Node>, P<Type>);

/// The tuple types `file` writes, each with its node.
fn written_tuples(converter: &mut Converter<'_>, file: P<SourceFile>) -> Vec<Written> {
    let mut found = Vec::new();
    for_each_node(file.as_node(), &mut |node| {
        if node.kind() == Kind::TupleType {
            let ty = converter.checker().get_type_from_type_node_exported(node);
            found.push((node, ty));
        }
    });
    found
}

/// Where `file` reads an element of a tuple of one of the types `shared` for a
/// use that takes any value (`String(p[0])`, `typeof p[0]`, `p[0] === q`), or
/// names one by a pattern (`const [a] = p`) for such uses only, and where it
/// reads a member of one (`p[0].length`), by the end of the read or the name.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only the listed nodes read or name an element"
)]
pub(crate) fn element_reads(
    converter: &mut Converter<'_>,
    file: P<SourceFile>,
    shared: &HashSet<P<Type>>,
) -> Vec<(u32, TupleRead)> {
    let mut found = Vec::new();
    let mut names = PatternNames::default();
    for_each_node(file.as_node(), &mut |node| match node.kind() {
        Kind::ElementAccessExpression => {
            if let Some(receiver) = node.expression()
                && holds_one_of(converter, receiver, shared)
            {
                let kind = if takes_anything(converter, node) {
                    Some(TupleRead::Anything)
                } else {
                    has_a_member_read(node).then_some(TupleRead::Member)
                };
                found.extend(
                    kind.zip(location_of(node))
                        .map(|(read, location)| (location.end, read)),
                );
            }
        }
        Kind::ArrayBindingPattern if holds_one_of(converter, node, shared) => {
            names.add(converter, node);
        }
        _ => {}
    });
    if !names.0.is_empty() {
        for_each_node(file.as_node(), &mut |node| names.settle(converter, node));
    }
    let bound = names.0.into_values().flatten();
    found.extend(bound.filter_map(|(_, name)| Some((location_of(name)?.end, TupleRead::Anything))));
    found
}

/// The symbol of a name, and the name where a pattern binds it.
type Binding = (P<Symbol>, P<Node>);

/// By their text, the names some pattern binds.
#[derive(Default)]
struct PatternNames<'a>(HashMap<&'a str, Vec<Binding>>);

impl PatternNames<'_> {
    /// Adds the names `pattern` binds that only this file uses.
    fn add(&mut self, converter: &mut Converter<'_>, pattern: P<Node>) {
        for element in pattern.elements().iter().copied() {
            if let Some(name) = element.name()
                && name.kind() == Kind::Identifier
                && element.initializer().is_none()
                && !is_exported(element)
                && let Some(symbol) = converter.checker().get_symbol_at_location_exported(name)
            {
                self.0.entry(name.text()).or_default().push((symbol, name));
            }
        }
    }

    /// Drops the name `node` uses where only some values fit.
    fn settle(&mut self, converter: &mut Converter<'_>, node: P<Node>) {
        if node.kind() != Kind::Identifier {
            return;
        }
        let Some(bound) = self.0.get_mut(node.text()) else {
            return;
        };
        if bound.iter().any(|(_, name)| *name == node) {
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
            bound.clear();
            return;
        }
        let symbol = converter.checker().get_symbol_at_location_exported(node);
        if bound.iter().any(|(own, _)| Some(*own) == symbol) && !takes_anything(converter, node) {
            bound.retain(|(own, _)| Some(*own) != symbol);
        }
    }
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
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other parent has no pattern"
)]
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
                    .all(|element| !element.intersects(ElementFlags::Variable))
        })
}

/// Whether `ty` is a tuple type some elements of which may be missing.
fn has_optional_elements(ty: P<Type>) -> bool {
    is_fixed_tuple(ty)
        && ty.target().is_some_and(|target| {
            target
                .as_tuple_type()
                .element_flags()
                .iter()
                .any(|element| element.intersects(ElementFlags::Optional))
        })
}

/// Whether the function `declaration` reads its own `arguments`.
fn reads_arguments(declaration: P<Node>) -> bool {
    let mut found = false;
    for_each_node(declaration, &mut |node| {
        found |= node.kind() == Kind::Identifier
            && node.text() == "arguments"
            && tsrs_ast::get_containing_function(node).is_some_and(|function| {
                let mut owner = function;
                while owner.kind() == Kind::ArrowFunction {
                    match tsrs_ast::get_containing_function(owner) {
                        Some(outer) => owner = outer,
                        None => return false,
                    }
                }
                owner == declaration
            });
    });
    found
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
    let argument = access.as_element_access_expression().argument_expression();
    let held = converter.checker().get_type_at_location(receiver);
    if !arms(held).into_iter().any(is_fixed_tuple) {
        return false;
    }
    let index = converter.checker().get_type_at_location(argument);
    arms(index).into_iter().any(|arm| {
        arm.flags().intersects(TypeFlags::NumberLike)
            && !arm.flags().intersects(TypeFlags::NumberLiteral)
    })
}
