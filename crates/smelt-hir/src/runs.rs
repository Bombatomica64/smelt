//! Which program code an operation may run, by what it is given.
//!
//! The op table states it per operation, as the fact `runs`
//! ([`crate::for_each_op!`]), for HIR and MIR alike: the lowering asks before it lets
//! a read wait for a later operand, and an analysis asks before it keeps a fact past
//! an operation. Whether a value of the type at hand does bring such code is for
//! `smelt_mir`'s `code_rules` to say.
//!
//! What an operation writes itself is the fact `mutates`, `updates_state` or `stores`.

use crate::{BinOp, Symbol, TypeId, UnaryOp};

/// Program code an operation on values of `V` (HIR's `ExprId`, MIR's `Operand`) may run.
#[derive(Debug)]
pub enum Runs<'v, V> {
    /// This function, with these arguments when they are listed.
    Invokes(&'v V, Option<&'v [V]>),
    /// Those of these values that are functions, with arguments of its own.
    Calls(Vec<&'v V>),
    /// The getters that one of these objects stores as a property of its own.
    OwnGetters(Vec<&'v V>),
    /// The same for one value, which is taken as this type: where the type has
    /// properties, they are read, and for a collection the value is iterated.
    Extracts(&'v V, TypeId),
    /// The iterators of these values.
    Iterates(Vec<&'v V>),
    /// [`Self::OwnGetters`], only where a literal that spreads these objects reads them.
    Spreads(&'v [V]),
    /// Any getter or setter that one of these objects has.
    Accessors(Vec<&'v V>),
    /// A getter of this member of the value.
    Member(&'v V, Symbol),
    /// A getter that the second value names.
    Element(&'v V, &'v V),
    /// A getter of the `length` or the `size` of the value.
    Length(&'v V),
    /// What one of these values, or one it holds, makes itself a primitive with
    /// (`String(x)`, `xs.join()`, `JSON.stringify(x)`, `a + b`, `f"{x}"`).
    Converts(Conversion, Vec<&'v V>),
    /// The `__eq__`, `__hash__` or `__lt__` of one of these values, or of one it holds
    /// (`item in items`, `d[k]`, `sorted(items)`).
    Compares(Vec<&'v V>),
    /// What the second value makes itself a property key of the first with.
    Names(&'v V, &'v V),
    /// What one of these values makes itself a key of a new object with.
    Keys(Vec<&'v V>),
    /// Code that cannot be named here.
    Anything,
}

/// What a value is converted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conversion {
    /// A truth value, for which JavaScript asks nothing of an object.
    Truth,
    /// A text, a number or a primitive of either kind.
    Primitive,
    /// JSON, for which JavaScript calls `toJSON`.
    Json,
}

impl<'v, V> Runs<'v, V> {
    /// [`Self::Calls`] of `values`.
    pub fn calls(values: impl IntoIterator<Item = &'v V>) -> Self {
        Self::Calls(values.into_iter().collect())
    }

    /// [`Self::OwnGetters`] of `values`.
    pub fn own_getters(values: impl IntoIterator<Item = &'v V>) -> Self {
        Self::OwnGetters(values.into_iter().collect())
    }

    /// [`Self::Accessors`] of `values`.
    pub fn accessors(values: impl IntoIterator<Item = &'v V>) -> Self {
        Self::Accessors(values.into_iter().collect())
    }

    /// [`Self::Converts`] of `values` to a text or a number.
    pub fn converts(values: impl IntoIterator<Item = &'v V>) -> Self {
        Self::Converts(Conversion::Primitive, values.into_iter().collect())
    }

    /// [`Self::Compares`] of `values`.
    pub fn compares(values: impl IntoIterator<Item = &'v V>) -> Self {
        Self::Compares(values.into_iter().collect())
    }

    /// What an object or a `dict` literal with these entries runs.
    pub fn entries(entries: &'v [(V, V)]) -> Vec<Self> {
        let keys = || entries.iter().map(|(key, _)| key);
        vec![Self::compares(keys()), Self::Keys(keys().collect())]
    }

    /// What `lhs op rhs` runs.
    pub fn binary(op: BinOp, lhs: &'v V, rhs: &'v V) -> Vec<Self> {
        let is_strict = op.is_equality() && !matches!(op, BinOp::JsLooseEq | BinOp::JsLooseNotEq);
        if matches!(op, BinOp::And | BinOp::Or) {
            Vec::new()
        } else if is_strict {
            vec![Self::compares([lhs, rhs])]
        } else {
            vec![Self::compares([lhs, rhs]), Self::converts([lhs, rhs])]
        }
    }

    /// What `op operand` runs.
    pub fn unary(op: UnaryOp, operand: &'v V) -> Vec<Self> {
        let to = match op {
            UnaryOp::Not => Conversion::Truth,
            UnaryOp::Neg => Conversion::Primitive,
        };
        vec![Self::Converts(to, vec![operand])]
    }
}
