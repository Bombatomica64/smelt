//! Python's `==` between two containers of different types.
//!
//! Two lists are equal when they are as long as each other and their items are
//! equal, whatever the types of the items: `[True] == [1.0]`, `{1: 2} == {1.0:
//! 2.0}`. Two containers of one Rust type compare by its `PartialEq`. Here are
//! the others: their items are compared one by one, each pair by the rule of its
//! two types, so no item is erased and no number is rounded.

use std::collections::HashSet;

use smelt_hir::{BinOp, Language, PyEnumData, Symbol, Type, TypeId};
use smelt_mir::{Mir, MirClass, MirClassProtocol, Operand};

use super::operators::Side;
use super::{EmitError, FunctionEmitter};
use crate::deep_equality::Scope;
use crate::rust::RustExpr;

/// How two containers of different Python types compare, item by item.
///
/// The tree is finite: it follows both types only as deep as they differ, and
/// two types that name themselves are one Rust type or have an `__eq__` of
/// their own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ContainerEquality {
    /// No value of the one type equals one of the other.
    Never,
    /// Two values of one type, by its `PartialEq`.
    Native,
    /// Two handles of related classes, which may be one object.
    SameObject,
    /// Two values of this type inside a container, or two containers of it, with
    /// a `float` in it: Python takes one object to equal itself, `nan` too.
    Contents(TypeId),
    /// Two values of this union with a `float` arm, outside any container: a
    /// `nan` equals nothing, though the `PartialEq` that containers use says so.
    BareUnion(TypeId),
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
    /// Two tuples of one length, by the equality of the items at each place.
    Tuples(Vec<Self>),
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
}

impl Number {
    /// Whether it is a text.
    const fn is_text(self) -> bool {
        matches!(self, Self::Text | Self::TextMember(_))
    }
}

/// The classes an instance at a slot of the class `name` may be of; `None` for a
/// name that is no class of the program.
fn instances_of(mir: &Mir, name: Symbol) -> Option<Vec<&MirClass>> {
    mir.class_named(name)?;
    let classes = mir.classes.iter();
    Some(
        classes
            .filter(|class| mir.class_derives_from(class.name, name))
            .collect(),
    )
}

/// Whether an `__eq__` of `class` is written in the program, or made of its fields;
/// `None` for a class that has none.
fn writes_equality(class: &MirClass) -> Option<bool> {
    class.protocols.iter().find_map(|protocol| match protocol {
        MirClassProtocol::Eq { written, .. } => Some(written.is_some()),
        _ => None,
    })
}

/// Whether `==` of two members of a union with the arms `members` is that of their
/// types: each part of an arm is a builtin value, a function, or an instance of a
/// class of the program that writes no `__eq__` and, where another arm may hold an
/// instance of it too, is found by its handle.
pub(crate) fn members_compare_typed(
    mir: &Mir,
    handles: &HashSet<Symbol>,
    members: &[TypeId],
) -> bool {
    let mut parts = Vec::from(members);
    let mut seen = HashSet::new();
    let mut classes: Vec<(Symbol, Vec<&MirClass>)> = Vec::new();
    while let Some(ty) = parts.pop() {
        if !seen.insert(ty) {
            continue;
        }
        match mir.types.get(ty) {
            Some(Type::Class { name, .. }) => match instances_of(mir, *name) {
                Some(held) => classes.push((*name, held)),
                None => return false,
            },
            Some(Type::Function(_)) => {}
            Some(kind) if is_builtin_value(kind) || matches!(kind, Type::Union(_)) => {
                parts.extend(kind.children());
            }
            _ => return false,
        }
    }
    let is_shared = |name: Symbol, held: &[&MirClass]| {
        let mut others = classes.iter().filter(|(other, _)| *other != name);
        others.any(|(_, beside)| {
            let mut beside = beside.iter();
            beside.any(|class| held.iter().any(|own| own.name == class.name))
        })
    };
    classes.iter().all(|(name, held)| {
        let mut equalities = held.iter().map(|class| writes_equality(class));
        if is_shared(*name, held) {
            handles.contains(name) && equalities.all(|written| written.is_none())
        } else {
            equalities.all(|written| written != Some(true))
        }
    })
}

/// Whether `==` of a value of `kind` with one of another kind is decided by the two
/// kinds, as Python's own types do.
const fn is_builtin_value(kind: &Type) -> bool {
    matches!(
        kind,
        Type::PyInt
            | Type::Float
            | Type::Bool
            | Type::PyStr
            | Type::None(_)
            | Type::Optional(..)
            | Type::List(_)
            | Type::Tuple(_)
            | Type::Set(_)
            | Type::Dict(..)
    )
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
    /// How `lhs == rhs`, or `!=`, compares two Python containers of different
    /// types, a union of numbers, texts and containers with one of them, or two values of
    /// one type that holds a union. `None` for any other
    /// pair, and for one whose items have an equality of their own that only the
    /// class knows.
    pub(super) fn python_container_rule(
        &self,
        op: BinOp,
        left: TypeId,
        right: TypeId,
    ) -> Option<ContainerEquality> {
        if !matches!(op, BinOp::Eq | BinOp::NotEq) || self.function.language != Language::Python {
            return None;
        }
        if left == right {
            return self
                .compares_unions_by_member(left)
                .then(|| self.same_type_equality(left, Place::Bare));
        }
        let are_containers = self.may_be_container(left) && self.may_be_container(right);
        let is_union_of_builtins = (type_holds_union(self.mir, left)
            || type_holds_union(self.mir, right))
            && self.is_scalar_or_container(left)
            && self.is_scalar_or_container(right);
        if !are_containers && !is_union_of_builtins {
            return None;
        }
        self.python_equality(left, right, Place::Bare)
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
    fn is_compared_typed(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            None | Some(Type::Unknown | Type::TypeParam { .. }) => false,
            Some(Type::Union(_)) => self
                .concrete_union_members(ty)
                .is_some_and(|members| members.iter().all(|item| self.is_compared_typed(*item))),
            // A callable and a class carry their own storage.
            Some(Type::Function(_) | Type::Class { .. }) => true,
            Some(kind) => kind.children().all(|child| self.is_compared_typed(child)),
        }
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
        for (left, one) in members.iter().enumerate() {
            for (right, other) in members.iter().enumerate() {
                let (held, beside) = ("smelt_left", "smelt_right");
                let equal = match self.member_pair_equality(*one, *other) {
                    Some(ContainerEquality::Never) => continue,
                    Some(rule) => self.write_container_equality(&rule, held, beside, 0)?,
                    None if one == other && self.is_callable(*one) => {
                        format!("::std::rc::Rc::ptr_eq({held}, {beside})")
                    }
                    // Two functions of different types are two functions.
                    None if self.is_callable(*one) || self.is_callable(*other) => continue,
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
        let has_own = one != other
            || self.is_compared_typed(one)
                && crate::derive_impls::type_supports_partial_eq(
                    self.mir,
                    self.context,
                    one,
                    &mut Vec::new(),
                );
        has_own
            .then(|| self.python_equality(one, other, Place::Inside))
            .flatten()
    }

    /// Whether `ty` is that of a function.
    fn is_callable(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Function(_)))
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

    /// Whether a value of type `ty` is a number, a text, `None` or a container,
    /// whichever of them an optional or a union says.
    fn is_scalar_or_container(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(
                Type::None(_) | Type::List(_) | Type::Dict(..) | Type::Set(_) | Type::Tuple(_),
            ) => true,
            Some(Type::Optional(held, _)) => self.is_scalar_or_container(*held),
            Some(Type::Union(_)) => self.concrete_union_members(ty).is_some_and(|members| {
                members
                    .iter()
                    .all(|member| self.is_scalar_or_container(*member))
            }),
            _ => self.number_of(ty).is_some(),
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
        if left == right {
            return (!self.holds_lifted_type_param(left))
                .then(|| self.same_type_equality(left, place));
        }
        if let (Some(one), Some(other)) = (self.number_of(left), self.number_of(right)) {
            return Some(if one.is_text() == other.is_text() {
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
            (Type::Tuple(ones), Type::Tuple(others)) => self.tuple_equality(ones, others),
            (Type::Set(one), Type::Set(other)) => {
                let items = self.python_equality(*one, *other, Place::Inside)?;
                Some(ContainerEquality::Sets(Box::new(items)))
            }
            (Type::Dict(left_key, left_value), Type::Dict(right_key, right_value)) => {
                self.dict_equality((*left_key, *left_value), (*right_key, *right_value))
            }
            (left_kind, right_kind) => {
                let is_plain = |kind: &Type| self.has_builtin_equality(kind);
                if is_plain(left_kind) && is_plain(right_kind) {
                    Some(ContainerEquality::Never)
                } else {
                    self.object_equality(left_kind, right_kind)
                }
            }
        }
    }

    /// How an instance of a class compares with a value of another type, when the
    /// class does not say: `==` then asks whether the two are one object, and they
    /// can only be where some class is below both.
    ///
    /// The `__eq__` of a dataclass accepts an instance of its own class alone, so
    /// only the instances of classes that share one below them ask it.
    fn object_equality(&self, one: &Type, other: &Type) -> Option<ContainerEquality> {
        let held = |kind: &Type| match kind {
            Type::Class { name, .. } => instances_of(self.mir, *name),
            _ => self.has_builtin_equality(kind).then(Vec::new),
        };
        let (ones, others) = (held(one)?, held(other)?);
        let mut both = ones.iter().chain(&others);
        if both
            .clone()
            .any(|class| writes_equality(class) == Some(true))
        {
            return None;
        }
        if ones
            .iter()
            .all(|class| others.iter().all(|beside| beside.name != class.name))
        {
            return Some(ContainerEquality::Never);
        }
        let is_handle = |kind: &Type| matches!(kind, Type::Class { name, .. } if self.context.is_reference_class(*name));
        let by_object = both.all(|class| writes_equality(class).is_none());
        (by_object && is_handle(one) && is_handle(other)).then_some(ContainerEquality::SameObject)
    }

    /// Whether a value of `kind` equals none of another kind: it is of a builtin
    /// type, or of a class that writes no `__eq__`.
    fn has_builtin_equality(&self, kind: &Type) -> bool {
        let is_builtin = is_builtin_value(kind) && !matches!(kind, Type::Optional(..));
        is_builtin || matches!(kind, Type::Class { name, .. } if self.is_data_enum(*name))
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
        let members = self
            .concrete_union_members(union)?
            .iter()
            .map(|member| self.python_equality(*member, other, place))
            .collect::<Option<Vec<_>>>()?;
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

    /// How two tuples with items of these types compare.
    fn tuple_equality(&self, ones: &[TypeId], others: &[TypeId]) -> Option<ContainerEquality> {
        let items = ones
            .iter()
            .zip(others)
            .map(|(one, other)| self.python_equality(*one, *other, Place::Inside))
            .collect::<Option<Vec<_>>>()?;
        let is_never = ones.len() != others.len() || items.contains(&ContainerEquality::Never);
        Some(if is_never {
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
            ContainerEquality::SameObject => format!(
                "::std::ptr::addr_eq(::std::rc::Rc::as_ptr(&{left}.0), ::std::rc::Rc::as_ptr(&{right}.0))"
            ),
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
                .enumerate()
                .map(|(index, item)| {
                    let (own, opposite) =
                        (format!("(&{left}.{index})"), format!("(&{right}.{index})"));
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
        // A member of an `Enum` is read as its value.
        let read = |(number, text): (Number, &str)| {
            let (name, kind) = match number {
                Number::Member(name) => (name, Number::Int),
                Number::TextMember(name) => (name, Number::Text),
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

/// The test that two containers are empty.
fn both_empty(left: &str, right: &str) -> String {
    format!("{left}.len() == 0 && {right}.len() == 0")
}
