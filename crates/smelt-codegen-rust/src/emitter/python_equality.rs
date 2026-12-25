//! Python's `==` between two containers of different types.
//!
//! Two lists are equal when they are as long as each other and their items are
//! equal, whatever the types of the items: `[True] == [1.0]`, `{1: 2} == {1.0:
//! 2.0}`. Two containers of one Rust type compare by its `PartialEq`. Here are
//! the others: their items are compared one by one, each pair by the rule of its
//! two types, so no item is erased and no number is rounded.

use smelt_hir::{BinOp, Language, Symbol, Type, TypeId};
use smelt_mir::{MirClassProtocol, Operand};

use super::{EmitError, FunctionEmitter};
use crate::rust::RustExpr;

/// What is known of `left == right` when the program is compiled.
enum Equality {
    /// No value of the one type equals one of the other.
    Never,
    /// This Rust expression says.
    Asks(String),
}

/// How a pair of numbers of two types compares.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Number {
    /// A `bool`, which is 0 or 1.
    Bool,
    /// An `int`.
    Int,
    /// A `float`.
    Float,
}

/// A value compared: a Rust expression for a reference to it, and its type.
#[derive(Clone)]
struct Side {
    /// The reference.
    text: String,
    /// The type of what it refers to.
    ty: TypeId,
}

impl Side {
    /// The value of type `ty` that the binding `name` refers to.
    fn new(name: impl Into<String>, ty: TypeId) -> Self {
        Self {
            text: name.into(),
            ty,
        }
    }
}

impl FunctionEmitter<'_> {
    /// `lhs == rhs`, or `!=`, of two Python containers of different types.
    /// `None` for any other pair, and for one whose items have an equality of
    /// their own that only the class knows.
    pub(super) fn python_container_equality(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let is_equality = matches!(op, BinOp::Eq | BinOp::NotEq);
        let (left_ty, right_ty) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        if !is_equality
            || self.function.language != Language::Python
            || left_ty == right_ty
            || !self.may_be_container(left_ty)
            || !self.may_be_container(right_ty)
        {
            return Ok(None);
        }
        let sides = (
            Side::new("smelt_left", left_ty),
            Side::new("smelt_right", right_ty),
        );
        let negated = op == BinOp::NotEq;
        Ok(match self.python_equality(&sides.0, &sides.1, 0) {
            None => None,
            Some(Equality::Never) => Some(RustExpr::path(if negated { "true" } else { "false" })),
            Some(Equality::Asks(equal)) => {
                let answer = if negated {
                    format!("!({equal})")
                } else {
                    equal
                };
                Some(RustExpr::atom(format!(
                    "{{ let smelt_left = &{left}; let smelt_right = &{right}; {answer} }}",
                    left = self.operand_borrow_expr(lhs)?.tight(),
                    right = self.operand_borrow_expr(rhs)?.tight(),
                )))
            }
        })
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

    /// `left == right` of two values, `depth` bindings deep; `None` where only a
    /// class knows.
    fn python_equality(&self, left: &Side, right: &Side, depth: usize) -> Option<Equality> {
        if left.ty == right.ty {
            let same = format!("{} == {}", left.text, right.text);
            return (!self.holds_lifted_type_param(left.ty)).then_some(Equality::Asks(same));
        }
        if let Some(equal) = self.number_equality(left, right) {
            return Some(equal);
        }
        match (self.mir.types.get(left.ty)?, self.mir.types.get(right.ty)?) {
            (Type::Union(_), _) => self.member_equality(left, right, depth),
            (_, Type::Union(_)) => self.member_equality(right, left, depth),
            (Type::Optional(..), _) => self.unwrapped_equality(left, right, depth),
            (_, Type::Optional(..)) => self.unwrapped_equality(right, left, depth),
            (Type::List(left_item), Type::List(right_item)) => {
                self.list_equality((left, *left_item), (right, *right_item), depth)
            }
            (Type::Tuple(left_items), Type::Tuple(right_items)) => {
                self.tuple_equality((left, left_items), (right, right_items), depth)
            }
            (Type::Set(left_item), Type::Set(right_item)) => {
                self.set_equality((left, *left_item), (right, *right_item), depth)
            }
            (Type::Dict(left_key, left_value), Type::Dict(right_key, right_value)) => self
                .dict_equality(
                    (left, *left_key, *left_value),
                    (right, *right_key, *right_value),
                    depth,
                ),
            (left_kind, right_kind) => {
                let is_plain = |kind: &Type| self.has_builtin_equality(kind);
                (is_plain(left_kind) && is_plain(right_kind)).then_some(Equality::Never)
            }
        }
    }

    /// Whether a value of `kind` equals none of another kind: it is of a builtin
    /// type, or of a class that writes no `__eq__`.
    fn has_builtin_equality(&self, kind: &Type) -> bool {
        let is_builtin = matches!(
            kind,
            Type::PyInt
                | Type::Float
                | Type::Bool
                | Type::PyStr
                | Type::None(_)
                | Type::List(_)
                | Type::Tuple(_)
                | Type::Set(_)
                | Type::Dict(..)
        );
        is_builtin || matches!(kind, Type::Class { name, .. } if self.is_int_enum(*name))
    }

    /// Whether `class` is an `IntEnum` that compares as its numbers do.
    fn is_int_enum(&self, class: Symbol) -> bool {
        self.mir.class_named(class).is_some_and(|found| {
            crate::int_enums::is_int_enum(found)
                && !found
                    .protocols
                    .iter()
                    .any(|protocol| matches!(protocol, MirClassProtocol::Eq { .. }))
        })
    }

    /// The number a value of type `ty` is, with the reference to it.
    fn number_of(&self, side: &Side) -> Option<(Number, String)> {
        let kind = self.mir.types.get(side.ty)?;
        if let Type::Class { name, .. } = kind {
            let class = self
                .mir
                .class_named(*name)
                .filter(|_| self.is_int_enum(*name))?;
            let number = crate::int_enums::number_text(self.mir, self.context, class, &side.text)?;
            return Some((Number::Int, format!("(&{number})")));
        }
        let number = [
            (Type::Bool, Number::Bool),
            (Type::PyInt, Number::Int),
            (Type::Float, Number::Float),
        ]
        .into_iter()
        .find_map(|(ty, number)| (ty == *kind).then_some(number))?;
        Some((number, side.text.clone()))
    }

    /// The equality of two numbers of different types, exact as Python's is.
    fn number_equality(&self, left: &Side, right: &Side) -> Option<Equality> {
        let (one, other) = (self.number_of(left)?, self.number_of(right)?);
        let ((low, low_text), (high, high_text)) = if one.0 <= other.0 {
            (one, other)
        } else {
            (other, one)
        };
        Some(Equality::Asks(match (low, high) {
            (Number::Bool, Number::Int) => {
                format!("*{high_text} == SmeltPyInt::from(*{low_text})")
            }
            (Number::Bool, Number::Float) => {
                format!("*{high_text} == f64::from(u8::from(*{low_text}))")
            }
            (Number::Int, Number::Float) => format!("{low_text}.eq_f64(*{high_text})"),
            _ => format!("{low_text} == {high_text}"),
        }))
    }

    /// The equality of `optional`, a `T | None`, and `other`.
    fn unwrapped_equality(&self, optional: &Side, other: &Side, depth: usize) -> Option<Equality> {
        let Some(&Type::Optional(inner, _)) = self.mir.types.get(optional.ty) else {
            return None;
        };
        let held = Side::new(format!("smelt_held_{depth}"), inner);
        let next = depth.saturating_add(1);
        if let Some(&Type::Optional(other_inner, _)) = self.mir.types.get(other.ty) {
            let present = Side::new(format!("smelt_present_{depth}"), other_inner);
            return Some(Equality::Asks(
                match self.python_equality(&held, &present, next)? {
                    Equality::Never => {
                        format!("{}.is_none() && {}.is_none()", optional.text, other.text)
                    }
                    Equality::Asks(equal) => format!(
                        "match ({}, {}) {{ (Some({}), Some({})) => {equal}, (None, None) => true, _ => false }}",
                        optional.text, other.text, held.text, present.text
                    ),
                },
            ));
        }
        if self
            .mir
            .types
            .get(other.ty)
            .is_some_and(Type::is_bare_absent)
        {
            return Some(Equality::Asks(format!("{}.is_none()", optional.text)));
        }
        Some(match self.python_equality(&held, other, next)? {
            Equality::Never => Equality::Never,
            Equality::Asks(equal) => Equality::Asks(format!(
                "{}.as_ref().is_some_and(|{}| {equal})",
                optional.text, held.text
            )),
        })
    }

    /// The equality of the member `union` holds and `other`.
    fn member_equality(&self, union: &Side, other: &Side, depth: usize) -> Option<Equality> {
        let members = self.concrete_union_members(union.ty)?;
        let name = self.union_name(union.ty);
        let binding = format!("smelt_member_{depth}");
        let mut arms = String::new();
        for (index, member) in members.iter().enumerate() {
            let held = Side::new(binding.clone(), *member);
            let equal = self.python_equality(&held, other, depth.saturating_add(1))?;
            if let Equality::Asks(asked) = equal {
                arms.push_str(&format!("{name}::M{index}({binding}) => {asked}, "));
            }
        }
        if arms.is_empty() {
            return Some(Equality::Never);
        }
        Some(Equality::Asks(format!(
            "match {} {{ {arms}#[allow(unreachable_patterns)] _ => false }}",
            union.text
        )))
    }

    /// The equality of two lists, given with the types of their items.
    fn list_equality(
        &self,
        (left, left_item): (&Side, TypeId),
        (right, right_item): (&Side, TypeId),
        depth: usize,
    ) -> Option<Equality> {
        let items = (
            Side::new(format!("smelt_one_{depth}"), left_item),
            Side::new(format!("smelt_other_{depth}"), right_item),
        );
        let equal = self.python_equality(&items.0, &items.1, depth.saturating_add(1))?;
        Some(Self::sized_equality(left, right, equal, |asked| {
            format!(
                "{}.borrow().iter().zip({}.borrow().iter()).all(|({}, {})| {asked})",
                left.text, right.text, items.0.text, items.1.text
            )
        }))
    }

    /// The equality of two containers: as many items, and `each` of them equal
    /// by the given expression. Where no two items are, only empty ones are.
    fn sized_equality(
        left: &Side,
        right: &Side,
        items: Equality,
        each: impl FnOnce(String) -> String,
    ) -> Equality {
        Equality::Asks(match items {
            Equality::Never => format!("{}.len() == 0 && {}.len() == 0", left.text, right.text),
            Equality::Asks(asked) => {
                format!(
                    "{}.len() == {}.len() && {}",
                    left.text,
                    right.text,
                    each(asked)
                )
            }
        })
    }

    /// The equality of two tuples, given with the types of their items.
    fn tuple_equality(
        &self,
        (left, left_items): (&Side, &[TypeId]),
        (right, right_items): (&Side, &[TypeId]),
        depth: usize,
    ) -> Option<Equality> {
        let mut asked = Vec::new();
        let mut never = left_items.len() != right_items.len();
        for (index, (left_item, right_item)) in left_items.iter().zip(right_items).enumerate() {
            let items = (
                Side::new(format!("(&{}.{index})", left.text), *left_item),
                Side::new(format!("(&{}.{index})", right.text), *right_item),
            );
            match self.python_equality(&items.0, &items.1, depth.saturating_add(1))? {
                Equality::Never => never = true,
                Equality::Asks(equal) => asked.push(format!("({equal})")),
            }
        }
        Some(if never {
            Equality::Never
        } else {
            Equality::Asks(asked.join(" && "))
        })
    }

    /// The equality of two sets, given with the types of their items.
    fn set_equality(
        &self,
        (left, left_item): (&Side, TypeId),
        (right, right_item): (&Side, TypeId),
        depth: usize,
    ) -> Option<Equality> {
        let names = (format!("smelt_one_{depth}"), format!("smelt_other_{depth}"));
        let items = (
            Side::new(format!("(&{})", names.0), left_item),
            Side::new(format!("(&{})", names.1), right_item),
        );
        let equal = self.python_equality(&items.0, &items.1, depth.saturating_add(1))?;
        Some(Self::sized_equality(left, right, equal, |asked| {
            format!(
                "{}.iter().all(|{}| {}.iter().any(|{}| {asked}))",
                left.text, names.0, right.text, names.1
            )
        }))
    }

    /// The equality of two dicts, given with the types of their keys and values.
    fn dict_equality(
        &self,
        (left, left_key, left_value): (&Side, TypeId, TypeId),
        (right, right_key, right_value): (&Side, TypeId, TypeId),
        depth: usize,
    ) -> Option<Equality> {
        // An `IndexMap` lends its entries; the other maps give a copy of each.
        let entry = |key: TypeId, name: String| {
            if self.dict_uses_js_key_map(key) || self.dict_uses_smelt_record(key) {
                format!("(&{name})")
            } else {
                name
            }
        };
        let [one_key, one_value, other_key, other_value] =
            ["one_key", "one_value", "other_key", "other_value"]
                .map(|part| format!("smelt_{part}_{depth}"));
        let next = depth.saturating_add(1);
        let key = Side::new(entry(left_key, one_key.clone()), left_key);
        let values = self.python_equality(
            &Side::new(entry(left_key, one_value.clone()), left_value),
            &Side::new(entry(right_key, other_value.clone()), right_value),
            next,
        )?;
        if left_key == right_key {
            return Some(Self::sized_equality(left, right, values, |asked| {
                format!(
                    "{}.iter().all(|({one_key}, {one_value})| {}.get({}).is_some_and(|{other_value}| {asked}))",
                    left.text, right.text, key.text
                )
            }));
        }
        let other = Side::new(entry(right_key, other_key.clone()), right_key);
        let keys = self.python_equality(&key, &other, next)?;
        let entries = match (keys, values) {
            (Equality::Asks(same_key), Equality::Asks(same_value)) => {
                Equality::Asks(format!("({same_key}) && ({same_value})"))
            }
            _ => Equality::Never,
        };
        Some(Self::sized_equality(left, right, entries, |asked| {
            format!(
                "{}.iter().all(|({one_key}, {one_value})| {}.iter().any(|({other_key}, {other_value})| {asked}))",
                left.text, right.text
            )
        }))
    }
}
