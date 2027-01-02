//! Python's `==` between two containers of different types.
//!
//! Two lists are equal when they are as long as each other and their items are
//! equal, whatever the types of the items: `[True] == [1.0]`, `{1: 2} == {1.0:
//! 2.0}`. Two containers of one Rust type compare by its `PartialEq`. Here are
//! the others: their items are compared one by one, each pair by the rule of its
//! two types, so no item is erased and no number is rounded.

use smelt_hir::{BinOp, Language, PyEnumData, Step, Symbol, Type, TypeId};
use smelt_mir::{Mir, MirClassProtocol, Operand};

use super::object_equality::{
    Held, ObjectEquality, Rivals, class_of_both, is_builtin_value, may_differ_from_itself,
    named_tuple_fields, object_equality,
};
use super::operators::{Identity, Side};
use super::{EmitError, FunctionEmitter};
use crate::deep_equality::Scope;
use crate::rust::RustExpr;

/// How two containers of different Python types compare, item by item.
///
/// The tree is finite: it follows both types only as deep as they differ, and
/// two classes that name themselves are one Rust type or have an `__eq__` of
/// their own. Two unions that are part of themselves compare as Python values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ContainerEquality {
    /// No value of the one type equals one of the other.
    Never,
    /// Two values of one type, by its `PartialEq`.
    Native,
    /// Two handles of related classes, which may be one object.
    SameObject,
    /// Two objects that `is` tells apart, each by the identity read where it says.
    Identity(Identity, Identity),
    /// Two values of which only the objects can say, by the `__eq__` each one has:
    /// an instance whose class writes one, or two values of one kind of the library.
    Objects,
    /// Two objects, read as instances of the nearest class that both derive from.
    AsBoth {
        /// The types they are held at.
        held: [TypeId; 2],
        /// The type of that class.
        shared: TypeId,
    },
    /// Two functions of these types, which may be one function: held at another
    /// type it is wrapped.
    SameFunction(TypeId, TypeId),
    /// Two values of this type inside a container, or two containers of it, with
    /// a `float` in it: Python takes one object to equal itself, `nan` too.
    Contents(TypeId),
    /// Two values of this union with a `float` arm, outside any container: a
    /// `nan` equals nothing, though the `PartialEq` that containers use says so.
    BareUnion(TypeId),
    /// A value of type `Any` inside a container beside one of another type, or the
    /// other way round: Python values of no static type compare themselves.
    Dynamic,
    /// Two numbers, or two texts, of different types.
    Numbers(Number, Number),
    /// The member that the union on this side holds, with the other value. The
    /// rules inside a part of one side have that part on the left.
    Members {
        /// The side of the union.
        side: Side,
        /// The union.
        union: TypeId,
        /// How each member compares.
        members: Vec<Self>,
    },
    /// The value the optional on this side holds, with the other value.
    Present(Side, Box<Self>),
    /// The optional on this side with `None`.
    IsNone(Side),
    /// The values two optionals hold.
    BothPresent(Box<Self>),
    /// Two lists, by the equality of their items.
    Lists(Box<Self>),
    /// Two tuples of one length: how each reads its item, and the equality of the two.
    Tuples(Vec<([String; 2], Self)>),
    /// Two sets, by the equality of their items.
    Sets(Box<Self>),
    /// Two dicts.
    Dicts {
        /// How the keys compare; `None` where both are of one type, and a key is
        /// looked up.
        keys: Option<Box<Self>>,
        /// How the values compare.
        values: Box<Self>,
        /// Whether each dict lends its entries or gives a copy of each.
        gives_copies: [bool; 2],
    },
}

/// Where two compared values are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// They are the operands themselves, or what those hold as an optional or a
    /// union.
    Bare,
    /// They are items of two containers.
    Inside,
    /// They are what `is` compares: the operands, or what those hold as an optional or
    /// a union. Two objects are told apart, and any other pair compares by contents.
    Same,
}

/// A number, or a text, beside one of another type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Number {
    /// A `bool`, which is 0 or 1.
    Bool,
    /// An `int`.
    Int,
    /// A member of an `IntEnum` that compares as its number does.
    Member(Symbol),
    /// A `float`.
    Float,
    /// A `str`.
    Text,
    /// A member of a `StrEnum` that compares as its text does.
    TextMember(Symbol),
    /// A text of a union of literals, which is a Rust enum.
    Variant,
}

impl Number {
    /// Whether it is a number of a type of its own: no object is of two of those.
    const fn is_plain_number(self) -> bool {
        matches!(self, Self::Bool | Self::Int | Self::Float)
    }

    /// Whether it is a text.
    const fn is_text(self) -> bool {
        matches!(self, Self::Text | Self::TextMember(_) | Self::Variant)
    }
}

/// Whether `ty` is a union or a container of one.
fn type_holds_union(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Union(_)) => true,
        None | Some(Type::Function(_) | Type::Class { .. }) => false,
        Some(kind) => kind.children().any(|child| type_holds_union(mir, child)),
    }
}

impl FunctionEmitter<'_> {
    /// How `lhs == rhs`, or `!=`, compares two Python values: containers or named
    /// tuples of different types, a union with anything, two values of one type that
    /// holds a union, and two that are never equal or only when they are one object.
    /// `None` for any other pair, and for one whose equality only a class knows.
    pub(super) fn python_container_rule(
        &self,
        op: BinOp,
        left: TypeId,
        right: TypeId,
    ) -> Option<ContainerEquality> {
        if self.function.language != Language::Python {
            return None;
        }
        if matches!(op, BinOp::JsStrictEq | BinOp::JsStrictNotEq) {
            return (self.holds_member(left) || self.holds_member(right))
                .then(|| self.python_equality(left, right, Place::Same))
                .flatten();
        }
        if !matches!(op, BinOp::Eq | BinOp::NotEq) {
            return None;
        }
        if left == right {
            return self
                .compares_unions_by_member(left)
                .then(|| self.same_type_equality(left, Place::Bare));
        }
        let has_rule_here = self.may_be_container(left) && self.may_be_container(right)
            || type_holds_union(self.mir, left)
            || type_holds_union(self.mir, right);
        self.python_equality(left, right, Place::Bare)
            .filter(|rule| {
                has_rule_here
                    || matches!(
                        rule,
                        ContainerEquality::Never
                            | ContainerEquality::SameObject
                            | ContainerEquality::Tuples(_)
                    )
            })
    }

    /// Whether `ty` is a union, or an optional of one.
    fn holds_member(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::Union(_)) => true,
            Some(Type::Optional(held, _)) => self.holds_member(*held),
            _ => false,
        }
    }

    /// How `is` compares a value of type `left` with one of type `right` where both are
    /// objects with an identity; `None` for any other pair.
    fn identity_rule(&self, left: TypeId, right: TypeId) -> Option<ContainerEquality> {
        self.identity_beside(left, right)
            .zip(self.identity_beside(right, left))
            .map(|(one, other)| ContainerEquality::Identity(one, other))
    }

    /// How two values of the one type `ty` compare.
    fn same_type_equality(&self, ty: TypeId, place: Place) -> ContainerEquality {
        let is_float = |item: TypeId| matches!(self.mir.types.get(item), Some(Type::Float));
        match self.mir.types.get(ty) {
            Some(Type::Union(_))
                if place == Place::Bare
                    && self
                        .concrete_union_members(ty)
                        .is_some_and(|members| members.iter().any(|member| is_float(*member))) =>
            {
                ContainerEquality::BareUnion(ty)
            }
            Some(Type::Optional(held, _)) if place == Place::Bare => {
                ContainerEquality::BothPresent(Box::new(self.same_type_equality(*held, place)))
            }
            _ if self.has_js_equality_leaf(ty) || place == Place::Inside && is_float(ty) => {
                ContainerEquality::Contents(ty)
            }
            _ => ContainerEquality::Native,
        }
    }

    /// Whether `ty` holds a union and `==` of two values of it is that of the
    /// type: a Python union compares the members it holds
    /// ([`Self::python_union_equality`]).
    fn compares_unions_by_member(&self, ty: TypeId) -> bool {
        crate::stdlib::is_python(self.mir)
            && type_holds_union(self.mir, ty)
            && self.is_compared_typed(ty)
    }

    /// Whether every part of `ty` that `==` reads has a type of its own.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn is_compared_typed(&self, ty: TypeId) -> bool {
        !self.mir.types.search(ty, |part, kind| match kind {
            Type::Unknown | Type::TypeParam { .. } => Step::Found,
            Type::Union(_) => self
                .concrete_union_members(part)
                .map_or(Step::Found, Step::each),
            Type::Function(_) | Type::Class { .. } => Step::Past,
            _ => Step::Into,
        })
    }

    /// The body of `eq` of the enum of a Python union of `members`: the two held
    /// are equal by the rule of their types. A pair whose equality only a class
    /// knows is compared erased.
    ///
    /// `None` for the union of another language, whose `==` is not Python's.
    pub(super) fn python_union_equality(
        &self,
        members: &[TypeId],
    ) -> Result<Option<String>, EmitError> {
        let is_enum = |member: &TypeId| matches!(self.mir.types.get(*member), Some(Type::Class { name, .. }) if self.is_data_enum(*name));
        if !crate::stdlib::is_python(self.mir) && !members.iter().any(is_enum) {
            return Ok(None);
        }
        let mut arms = String::new();
        let rivals = self.rivals_of(members);
        for (left, one) in members.iter().enumerate() {
            for right in rivals.like(self.held_class(*one).as_ref()) {
                let Some(other) = members.get(right) else {
                    continue;
                };
                let (held, beside) = ("smelt_left", "smelt_right");
                let equal = match self.member_pair_equality(*one, *other) {
                    Some(ContainerEquality::Never) => continue,
                    Some(rule) => self.write_container_equality(&rule, held, beside, 0)?,
                    None => {
                        arms.push_str(&format!(
                            "            (Self::M{left}(_), Self::M{right}(_)) => self.clone().into_smelt_unknown() == other.clone().into_smelt_unknown(),\n"
                        ));
                        continue;
                    }
                };
                arms.push_str(&format!(
                    "            (Self::M{left}({held}), Self::M{right}({beside})) => {equal},\n"
                ));
            }
        }
        Ok(Some(format!(
            "        match (self, other) {{\n{arms}            #[allow(unreachable_patterns)]\n            _ => false,\n        }}\n"
        )))
    }

    /// How two members of one union, of the types `one` and `other`, compare.
    fn member_pair_equality(&self, one: TypeId, other: TypeId) -> Option<ContainerEquality> {
        (one != other || self.is_compared_typed(one))
            .then(|| self.python_equality(one, other, Place::Inside))
            .flatten()
    }

    /// Whether Rust compares two values of type `ty`.
    fn has_partial_eq(&self, ty: TypeId) -> bool {
        crate::derive_impls::type_supports_partial_eq(self.mir, self.context, ty, &mut Vec::new())
    }

    /// Whether a value of type `ty` is, or may be, a container.
    fn may_be_container(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::List(_) | Type::Dict(..) | Type::Set(_) | Type::Tuple(_)) => true,
            Some(Type::Optional(inner, _)) => self.may_be_container(*inner),
            Some(Type::Union(_)) => self
                .concrete_union_members(ty)
                .is_some_and(|members| members.iter().any(|item| self.may_be_container(*item))),
            _ => false,
        }
    }

    /// How a value of type `left` compares with one of type `right`; `None` where
    /// only a class knows.
    fn python_equality(
        &self,
        left: TypeId,
        right: TypeId,
        place: Place,
    ) -> Option<ContainerEquality> {
        let is_function = |ty| matches!(self.mir.types.get(ty), Some(Type::Function(_)));
        if is_function(left) && is_function(right) {
            return Some(ContainerEquality::SameFunction(left, right));
        }
        let is_wrapped = |ty| {
            matches!(
                self.mir.types.get(ty),
                Some(Type::Union(_) | Type::Optional(..))
            )
        };
        let asks_member = place == Place::Same && (is_wrapped(left) || is_wrapped(right));
        if place == Place::Same
            && !asks_member
            && let Some(rule) = self.identity_rule(left, right)
        {
            return Some(rule);
        }
        if left == right && !asks_member {
            if self.holds_lifted_type_param(left) {
                return None;
            }
            // A container of functions has no `PartialEq`: its items are compared.
            if self.has_partial_eq(left) {
                return Some(self.same_type_equality(left, place));
            }
        }
        let is_any = |ty| self.mir.types.get(ty) == Some(&Type::PyValue);
        let holds_function = |ty| {
            self.find_component(ty, |found| matches!(found, Type::Function(_)).then_some(()))
                .is_some()
        };
        let is_recursive = |ty| self.mir.types.is_part_of_itself(ty);
        if place == Place::Inside && (is_any(left) || is_any(right))
            || is_recursive(left) && is_recursive(right)
        {
            let is_comparable = !holds_function(left) && !holds_function(right);
            return is_comparable.then_some(ContainerEquality::Dynamic);
        }
        if let (Some(one), Some(other)) = (self.number_of(left), self.number_of(right)) {
            let is_one_kind = one.is_text() == other.is_text()
                && !(place == Place::Same && one.is_plain_number() && other.is_plain_number());
            return Some(if is_one_kind {
                ContainerEquality::Numbers(one, other)
            } else {
                ContainerEquality::Never
            });
        }
        match (self.mir.types.get(left)?, self.mir.types.get(right)?) {
            (Type::Union(_), _) => self.union_member_equality((Side::Left, left), right, place),
            (_, Type::Union(_)) => self.union_member_equality((Side::Right, right), left, place),
            (Type::Optional(one, _), Type::Optional(other, _)) => {
                let present = self.python_equality(*one, *other, place)?;
                Some(ContainerEquality::BothPresent(Box::new(present)))
            }
            (Type::Optional(held, _), _) => {
                self.present_equality_of((Side::Left, *held), right, place)
            }
            (_, Type::Optional(held, _)) => {
                self.present_equality_of((Side::Right, *held), left, place)
            }
            (Type::List(one), Type::List(other)) => {
                let items = self.python_equality(*one, *other, Place::Inside)?;
                Some(ContainerEquality::Lists(Box::new(items)))
            }
            (Type::Set(one), Type::Set(other)) => {
                let items = self.python_equality(*one, *other, Place::Inside)?;
                Some(ContainerEquality::Sets(Box::new(items)))
            }
            (Type::Dict(left_key, left_value), Type::Dict(right_key, right_value)) => {
                self.dict_equality((*left_key, *left_value), (*right_key, *right_value))
            }
            (left_kind, right_kind) => {
                if let (Some(ones), Some(others)) =
                    (self.tuple_items(left_kind), self.tuple_items(right_kind))
                {
                    return self.tuple_equality(ones, others);
                }
                let is_plain = |kind: &Type| self.has_builtin_equality(kind);
                if is_plain(left_kind) && is_plain(right_kind) {
                    Some(ContainerEquality::Never)
                } else {
                    let is_handle = |name| self.context.is_reference_class(name);
                    match object_equality(self.mir, is_handle, left_kind, right_kind) {
                        ObjectEquality::Never => Some(ContainerEquality::Never),
                        // The runtime's one type for exceptions compares them as objects.
                        ObjectEquality::SameObject if self.is_py_exception_type(left) => {
                            Some(ContainerEquality::Native)
                        }
                        ObjectEquality::SameObject => Some(ContainerEquality::SameObject),
                        ObjectEquality::Asks => {
                            // The `==` of a class takes an object for equal to itself, as
                            // a container does.
                            let as_both = || {
                                let polymorphic = self.context.polymorphic_classes();
                                class_of_both(self.mir, polymorphic, left_kind, right_kind)
                            };
                            let differs = || may_differ_from_itself(self.mir, is_handle, left_kind);
                            if (place == Place::Inside || !differs())
                                && let Some(shared) = as_both()
                            {
                                return Some(ContainerEquality::AsBoth {
                                    held: [left, right],
                                    shared,
                                });
                            }
                            // What a type parameter stands for need not be a Python value.
                            (!self.holds_type_param(left) && !self.holds_type_param(right))
                                .then_some(ContainerEquality::Objects)
                        }
                    }
                }
            }
        }
    }

    /// Whether a value of `kind` equals none of another kind: it is of a builtin
    /// type, or of a class that writes no `__eq__`.
    fn has_builtin_equality(&self, kind: &Type) -> bool {
        is_builtin_value(kind)
            || matches!(kind, Type::Class { name, .. } if self.is_data_enum(*name))
    }

    /// Whether `class` is an `IntEnum` or a `StrEnum` that compares as its values do.
    fn is_data_enum(&self, class: Symbol) -> bool {
        self.mir.class_named(class).is_some_and(|found| {
            crate::int_enums::enum_data(found).is_some()
                && !found
                    .protocols
                    .iter()
                    .any(|protocol| matches!(protocol, MirClassProtocol::Eq { .. }))
        })
    }

    /// The number or the text a value of type `ty` is.
    fn number_of(&self, ty: TypeId) -> Option<Number> {
        let kind = self.mir.types.get(ty)?;
        if matches!(kind, Type::Variants(_)) {
            return Some(Number::Variant);
        }
        if let Type::Class { name, .. } = kind {
            let class = self
                .mir
                .class_named(*name)
                .filter(|_| self.is_data_enum(*name))?;
            return crate::int_enums::enum_data(class).map(|data| match data {
                PyEnumData::Int => Number::Member(*name),
                PyEnumData::Str => Number::TextMember(*name),
            });
        }
        [
            (Type::Bool, Number::Bool),
            (Type::PyInt, Number::Int),
            (Type::Float, Number::Float),
            (Type::PyStr, Number::Text),
        ]
        .into_iter()
        .find_map(|(number_ty, number)| (number_ty == *kind).then_some(number))
    }

    /// How the value of type `held` in the optional on `side` compares with one
    /// of type `other`, which may not be absent unless it is `None` itself.
    fn present_equality_of(
        &self,
        (side, held): (Side, TypeId),
        other: TypeId,
        place: Place,
    ) -> Option<ContainerEquality> {
        if self.is_bare_absent(other) {
            return Some(ContainerEquality::IsNone(side));
        }
        let present = self.python_equality(held, other, place)?;
        Some(if matches!(present, ContainerEquality::Never) {
            present
        } else {
            ContainerEquality::Present(side, Box::new(present))
        })
    }

    /// How the member that the union on `side` holds compares with a value of
    /// type `other`.
    fn union_member_equality(
        &self,
        (side, union): (Side, TypeId),
        other: TypeId,
        place: Place,
    ) -> Option<ContainerEquality> {
        let arms = self.concrete_union_members(union)?;
        let mut members = vec![ContainerEquality::Never; arms.len()];
        for at in self.arms_like((union, arms), other, place) {
            if let (Some(member), Some(arm)) = (members.get_mut(at), arms.get(at)) {
                *member = self.python_equality(*arm, other, place)?;
            }
        }
        let is_never = members
            .iter()
            .all(|equality| *equality == ContainerEquality::Never);
        Some(if is_never {
            ContainerEquality::Never
        } else {
            ContainerEquality::Members {
                side,
                union,
                members,
            }
        })
    }

    /// The positions of those of `arms`, the arms of `union`, that may equal a value of
    /// type `other`: [`Self::python_equality`] says `Never` of each of the rest.
    fn arms_like(
        &self,
        (union, arms): (TypeId, &[TypeId]),
        other: TypeId,
        place: Place,
    ) -> Vec<usize> {
        // `is` tells two objects apart by what they are, not by their `__eq__`.
        if place == Place::Same {
            return (0..arms.len()).collect();
        }
        let known = &self.context.union_rivals;
        known
            .get(&union)
            .unwrap_or_else(|| known.insert(union, Box::new(self.rivals_of(arms))))
            .like(self.held_class(other).as_ref())
    }

    /// The [`Rivals`] of slots of the types `members`.
    fn rivals_of(&self, members: &[TypeId]) -> Rivals {
        let held: Vec<_> = members.iter().map(|ty| self.held_class(*ty)).collect();
        Rivals::of(held.iter().map(Option::as_ref))
    }

    /// What a slot of type `ty` holds, if that is a class of the program.
    fn held_class(&self, ty: TypeId) -> Option<Held> {
        Held::of_class(self.mir, self.mir.types.get(ty)?)
    }

    /// The items of a tuple, or of a named tuple: how each is read and its type.
    fn tuple_items(&self, kind: &Type) -> Option<Vec<(String, TypeId)>> {
        if let Type::Tuple(items) = kind {
            let places = items.iter().enumerate();
            return Some(places.map(|(at, ty)| (at.to_string(), *ty)).collect());
        }
        let Type::Class { name, .. } = kind else {
            return None;
        };
        let read = |field| {
            if self.context.is_reference_class(*name) {
                crate::record_cell::read_place(self.mir, self.context, *name, "0", field)
            } else {
                self.context.names().field_text(self.mir, field)
            }
        };
        Some(
            named_tuple_fields(self.mir, kind)?
                .into_iter()
                .map(|field| (read(field.name), field.ty))
                .collect(),
        )
    }

    /// How two tuples with these items compare.
    fn tuple_equality(
        &self,
        ones: Vec<(String, TypeId)>,
        others: Vec<(String, TypeId)>,
    ) -> Option<ContainerEquality> {
        let is_shorter = ones.len() != others.len();
        let items = ones
            .into_iter()
            .zip(others)
            .map(|((one, held), (other, beside))| {
                Some((
                    [one, other],
                    self.python_equality(held, beside, Place::Inside)?,
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        let is_never = |(_, item): &(_, ContainerEquality)| *item == ContainerEquality::Never;
        Some(if is_shorter || items.iter().any(is_never) {
            ContainerEquality::Never
        } else {
            ContainerEquality::Tuples(items)
        })
    }

    /// How two dicts, each with keys and values of these types, compare.
    fn dict_equality(
        &self,
        (left_key, left_value): (TypeId, TypeId),
        (right_key, right_value): (TypeId, TypeId),
    ) -> Option<ContainerEquality> {
        let gives_copies = |key| self.dict_uses_js_key_map(key) || self.dict_uses_smelt_record(key);
        let values = self.python_equality(left_value, right_value, Place::Inside)?;
        let keys = if left_key == right_key {
            None
        } else {
            Some(Box::new(self.python_equality(
                left_key,
                right_key,
                Place::Inside,
            )?))
        };
        Some(ContainerEquality::Dicts {
            keys,
            values: Box::new(values),
            gives_copies: [gives_copies(left_key), gives_copies(right_key)],
        })
    }

    /// Writes the equality `rule` decides of `lhs` and `rhs`, or its negation.
    pub(super) fn write_python_containers(
        &self,
        rule: &ContainerEquality,
        lhs: &Operand,
        rhs: &Operand,
        negated: bool,
    ) -> Result<RustExpr, EmitError> {
        if *rule == ContainerEquality::Never {
            return Ok(RustExpr::path(negated.to_string()));
        }
        let equal = self.write_container_equality(rule, "smelt_left", "smelt_right", 0)?;
        let answer = if negated {
            format!("!({equal})")
        } else {
            equal
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_left = {}; let smelt_right = {}; {answer} }}",
            self.operand_borrow_expr(lhs)?.looked_at().delimited(),
            self.operand_borrow_expr(rhs)?.looked_at().delimited(),
        )))
    }

    /// Python's `item in tuple`, where the items of the tuple are not all of the type of
    /// `item`: the two values of each pair compare as items of containers do. `None` for
    /// any other tuple, and where only a class knows.
    pub(super) fn python_tuple_contains(
        &self,
        (tuple, items): (&Operand, &[TypeId]),
        item: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let sought = self.operand_ty(item)?;
        let is_uniform = !items.is_empty() && items.iter().all(|held| *held == sought);
        if self.function.language != Language::Python || is_uniform {
            return Ok(None);
        }
        let Some(rules) = items
            .iter()
            .map(|held| self.python_equality(*held, sought, Place::Inside))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(None);
        };
        let pairs = rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| **rule != ContainerEquality::Never)
            .map(|(at, rule)| {
                let held = format!("(&smelt_tuple.{at})");
                let equal = self.write_container_equality(rule, &held, "smelt_sought", 0)?;
                Ok(format!("({equal})"))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        if pairs.is_empty() {
            return Ok(Some(RustExpr::path("false")));
        }
        Ok(Some(RustExpr::atom(format!(
            "{{ let smelt_tuple = {}; let smelt_sought = {}; {} }}",
            self.operand_borrow_expr(tuple)?.looked_at().delimited(),
            self.operand_borrow_expr(item)?.looked_at().delimited(),
            pairs.join(" || "),
        ))))
    }

    /// `left == right` of the values two references are to, `depth` bindings deep.
    fn write_container_equality(
        &self,
        rule: &ContainerEquality,
        left: &str,
        right: &str,
        depth: usize,
    ) -> Result<String, EmitError> {
        let next = depth.saturating_add(1);
        let held = format!("smelt_held_{depth}");
        let (one, other) = (format!("smelt_one_{depth}"), format!("smelt_other_{depth}"));
        Ok(match rule {
            ContainerEquality::Never => "false".to_owned(),
            ContainerEquality::Native => format!("{left} == {right}"),
            ContainerEquality::Dynamic => format!(
                "SmeltPyTyped::into_py_value({left}.clone()) == SmeltPyTyped::into_py_value({right}.clone())"
            ),
            ContainerEquality::SameObject => same_object_text(left, right),
            ContainerEquality::Identity(one_identity, other_identity) => self
                .write_same_identity(
                    (&RustExpr::path(left), one_identity),
                    (&RustExpr::path(right), other_identity),
                )?
                .as_binary_operand(),
            ContainerEquality::Objects => format!(
                "SmeltPyTyped::into_py_value({left}.clone()).py_eq(&SmeltPyTyped::into_py_value({right}.clone()))"
            ),
            ContainerEquality::AsBoth {
                held: [one_ty, other_ty],
                shared,
            } => {
                let view = |text: &str, ty| {
                    if ty == *shared {
                        return Ok(format!("*{text}"));
                    }
                    self.write_upcast(&RustExpr::path(text), ty, *shared)
                        .map(RustExpr::into_string)
                };
                format!("{} == {}", view(left, *one_ty)?, view(right, *other_ty)?)
            }
            ContainerEquality::SameFunction(one_ty, other_ty) => {
                let one_key = self.function_reference_key(&RustExpr::path(left), *one_ty)?;
                let other_key = self.function_reference_key(&RustExpr::path(right), *other_ty)?;
                self.same_function_key(&one_key, &other_key)
                    .delimited()
                    .to_owned()
            }
            ContainerEquality::Contents(ty) => self
                .structural_leaf_equality_in(
                    &RustExpr::path(left),
                    &RustExpr::path(right),
                    *ty,
                    Scope::Body,
                )?
                .as_binary_operand(),
            ContainerEquality::BareUnion(union) => {
                let name = self.union_name(*union);
                let is_nan = self
                    .concrete_union_members(*union)
                    .unwrap_or_default()
                    .iter()
                    .position(|member| matches!(self.mir.types.get(*member), Some(Type::Float)))
                    .map(|index| {
                        format!("matches!({left}, {name}::M{index}({held}) if {held}.is_nan())")
                    })
                    .ok_or_else(|| EmitError::new("a union compared for `nan` has no float"))?;
                format!("({left} == {right} && !{is_nan})")
            }
            ContainerEquality::Numbers(one_number, other_number) => {
                self.write_number_equality((*one_number, left), (*other_number, right))?
            }
            ContainerEquality::Members {
                side,
                union,
                members,
            } => self.write_member_equality((*side, *union), members, (left, right), depth)?,
            ContainerEquality::IsNone(side) => {
                format!("{}.is_none()", side.pair(left, right).0)
            }
            ContainerEquality::Present(side, present) => {
                let (optional, beside) = side.pair(left, right);
                let equal = self.write_container_equality(present, &held, beside, next)?;
                format!("{optional}.as_ref().is_some_and(|{held}| {equal})")
            }
            ContainerEquality::BothPresent(present) => {
                if **present == ContainerEquality::Never {
                    return Ok(format!("{left}.is_none() && {right}.is_none()"));
                }
                let beside = format!("smelt_present_{depth}");
                let equal = self.write_container_equality(present, &held, &beside, next)?;
                format!(
                    "match ({left}, {right}) {{ (Some({held}), Some({beside})) => {equal}, (None, None) => true, _ => false }}"
                )
            }
            ContainerEquality::Lists(items) => {
                let Some(each) = sized(items, left, right) else {
                    return Ok(both_empty(left, right));
                };
                let equal = self.write_container_equality(items, &one, &other, next)?;
                format!(
                    "{each}{left}.borrow().iter().zip({right}.borrow().iter()).all(|({one}, {other})| {equal})"
                )
            }
            ContainerEquality::Tuples(items) => items
                .iter()
                .map(|([one_item, other_item], item)| {
                    let (own, opposite) = (
                        format!("(&{left}.{one_item})"),
                        format!("(&{right}.{other_item})"),
                    );
                    let equal = self.write_container_equality(item, &own, &opposite, next)?;
                    Ok(format!("({equal})"))
                })
                .collect::<Result<Vec<_>, EmitError>>()?
                .join(" && "),
            ContainerEquality::Sets(items) => {
                let Some(each) = sized(items, left, right) else {
                    return Ok(both_empty(left, right));
                };
                let (own, opposite) = (format!("(&{one})"), format!("(&{other})"));
                let equal = self.write_container_equality(items, &own, &opposite, next)?;
                format!("{each}{left}.iter().all(|{one}| {right}.iter().any(|{other}| {equal}))")
            }
            ContainerEquality::Dicts {
                keys,
                values,
                gives_copies,
            } => self.write_dict_equality(
                (keys.as_deref(), values),
                *gives_copies,
                (left, right),
                depth,
            )?,
        })
    }

    /// The equality of two dicts, by the rules of their keys and values.
    fn write_dict_equality(
        &self,
        (keys, values): (Option<&ContainerEquality>, &ContainerEquality),
        [left_copies, right_copies]: [bool; 2],
        (left, right): (&str, &str),
        depth: usize,
    ) -> Result<String, EmitError> {
        let next = depth.saturating_add(1);
        let (one_key, one_value) = (
            format!("smelt_one_key_{depth}"),
            format!("smelt_one_value_{depth}"),
        );
        let (other_key, other_value) = (
            format!("smelt_other_key_{depth}"),
            format!("smelt_other_value_{depth}"),
        );
        // An `IndexMap` lends its entries; the other maps give a copy of each.
        let entry = |copies: bool, name: &str| {
            if copies {
                format!("(&{name})")
            } else {
                name.to_owned()
            }
        };
        let is_never = |rule: &ContainerEquality| *rule == ContainerEquality::Never;
        if is_never(values) || keys.is_some_and(is_never) {
            return Ok(both_empty(left, right));
        }
        let each = format!("{left}.len() == {right}.len() && ");
        let same_value = self.write_container_equality(
            values,
            &entry(left_copies, &one_value),
            &entry(right_copies, &other_value),
            next,
        )?;
        let key = entry(left_copies, &one_key);
        let Some(keys) = keys else {
            return Ok(format!(
                "{each}{left}.iter().all(|({one_key}, {one_value})| {right}.get({key}).is_some_and(|{other_value}| {same_value}))"
            ));
        };
        let same_key =
            self.write_container_equality(keys, &key, &entry(right_copies, &other_key), next)?;
        Ok(format!(
            "{each}{left}.iter().all(|({one_key}, {one_value})| {right}.iter().any(|({other_key}, {other_value})| ({same_key}) && ({same_value})))"
        ))
    }

    /// The equality of the member a union holds and the value on the other side.
    fn write_member_equality(
        &self,
        (side, union): (Side, TypeId),
        members: &[ContainerEquality],
        (left, right): (&str, &str),
        depth: usize,
    ) -> Result<String, EmitError> {
        let (held, beside) = side.pair(left, right);
        let name = self.union_name(union);
        let binding = format!("smelt_member_{depth}");
        let mut arms = String::new();
        for (index, member) in members.iter().enumerate() {
            if *member == ContainerEquality::Never {
                continue;
            }
            let equal =
                self.write_container_equality(member, &binding, beside, depth.saturating_add(1))?;
            arms.push_str(&format!("{name}::M{index}({binding}) => {equal}, "));
        }
        Ok(format!(
            "match {held} {{ {arms}#[allow(unreachable_patterns)] _ => false }}"
        ))
    }

    /// The equality of two numbers of different types, exact as Python's is.
    fn write_number_equality(
        &self,
        left: (Number, &str),
        right: (Number, &str),
    ) -> Result<String, EmitError> {
        // A member of an `Enum` is read as its value, and a literal as its text.
        let read = |(number, text): (Number, &str)| {
            let (name, kind) = match number {
                Number::Member(name) => (name, Number::Int),
                Number::TextMember(name) => (name, Number::Text),
                Number::Variant => return Ok((Number::Text, format!("(&{text}.as_str())"))),
                Number::Bool | Number::Int | Number::Float | Number::Text => {
                    return Ok((number, text.to_owned()));
                }
            };
            self.mir
                .class_named(name)
                .and_then(|class| crate::int_enums::value_text(self.mir, self.context, class, text))
                .map(|value| (kind, format!("(&{value})")))
                .ok_or_else(|| EmitError::new("an enum member without a value"))
        };
        let (one, other) = (read(left)?, read(right)?);
        let is_in_order = one.0 == Number::Bool || other.0 == Number::Float;
        let ((low, low_text), (high, high_text)) = if is_in_order {
            (one, other)
        } else {
            (other, one)
        };
        Ok(match (low, high) {
            (Number::Bool, Number::Int) => {
                format!("*{high_text} == SmeltPyInt::from(*{low_text})")
            }
            (Number::Bool, Number::Float) => {
                format!("*{high_text} == f64::from(u8::from(*{low_text}))")
            }
            (Number::Int, Number::Float) => format!("{low_text}.eq_f64(*{high_text})"),
            _ => format!("{low_text} == {high_text}"),
        })
    }
}

/// The test that two containers have as many items, before the one of each
/// item; `None` where no two items are equal, so that only empty ones are.
fn sized(items: &ContainerEquality, left: &str, right: &str) -> Option<String> {
    (*items != ContainerEquality::Never).then(|| format!("{left}.len() == {right}.len() && "))
}

/// The test that two handles are of one object.
pub(super) fn same_object_text(left: &str, right: &str) -> String {
    format!(
        "::std::ptr::addr_eq(::std::rc::Rc::as_ptr(&{left}.0), ::std::rc::Rc::as_ptr(&{right}.0))"
    )
}

/// The test that two containers are empty.
fn both_empty(left: &str, right: &str) -> String {
    format!("{left}.len() == 0 && {right}.len() == 0")
}
