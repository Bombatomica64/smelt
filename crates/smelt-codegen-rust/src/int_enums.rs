//! Python `IntEnum` classes: constants that are also the `int` they stand for.
//!
//! A member is an instance of its class with the number in its field `value`.
//! The frontend reads that field wherever an operation takes an `int`; what is
//! left here is what Rust asks of the type itself: its order, and its number
//! where it is held as a Python value of no static type.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the rustc `unreachable_pub` lint requires explicit crate visibility in private modules"
)]

use smelt_hir::{PyEnumData, Type, TypeId};
use smelt_mir::{Mir, MirClass, MirClassProtocol};

use crate::emitter::EmitContext;
use crate::runtime_demand::Need;

/// What the members of `class` also are: `int`s, `str`s, or neither.
pub(crate) fn enum_data(class: &MirClass) -> Option<PyEnumData> {
    class.protocols.iter().find_map(|protocol| {
        if let MirClassProtocol::PyEnum { also } = protocol {
            *also
        } else {
            None
        }
    })
}

/// Whether the members of some class of the program are also `int`s or `str`s.
pub(crate) fn has_data_enum(mir: &Mir) -> bool {
    mir.classes.iter().any(|class| enum_data(class).is_some())
}

/// The expression for the `int` or `str` that the member `member` also is, borrowed
/// inside it; `None` for a class whose members are neither.
pub(crate) fn value_text(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
    member: &str,
) -> Option<String> {
    enum_data(class)?;
    let field = class
        .fields
        .iter()
        .find(|field| mir.symbols.get(field.name) == Some("value"))?;
    let name = context.names().field_text(mir, field.name);
    let instance = if context.is_reference_class(class.name) {
        format!("{member}.0.borrow()")
    } else {
        member.to_owned()
    };
    Some(format!("{instance}.{name}"))
}

/// `SmeltPyTyped::from_py_key` of an `IntEnum` or a `StrEnum`: `1` finds the
/// member of the value 1 among the keys of a dictionary, as `CPython` does.
/// Nothing for any other class.
pub(crate) fn key_text(mir: &Mir, context: &EmitContext, class: &MirClass) -> String {
    let Some(value) = value_text(mir, context, class, "smelt_member") else {
        return String::new();
    };
    let members: Vec<String> = class
        .static_fields
        .iter()
        .filter(|field| matches!(mir.types.get(field.ty), Some(Type::Class { name, .. }) if *name == class.name))
        .filter_map(|field| Some(crate::globals::global_read_text(mir, field.global?)))
        .collect();
    if members.is_empty() {
        return String::new();
    }
    format!(
        "    fn from_py_key(value: &SmeltPyValue) -> Option<Self> {{\n        Self::from_py_value(value).or_else(|| [{}].into_iter().find(|smelt_member| SmeltPyTyped::into_py_value({value}.clone()) == *value))\n    }}\n",
        members.join(", ")
    )
}

/// The order of the members of an `IntEnum` or a `StrEnum`: that of their values. Nothing
/// for any other class.
pub(crate) fn order_impl_text(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
    type_name: &str,
) -> String {
    let (Some(left), Some(right)) = (
        value_text(mir, context, class, "self"),
        value_text(mir, context, class, "other"),
    ) else {
        return String::new();
    };
    format!(
        "\nimpl PartialOrd for {type_name} {{\n    fn partial_cmp(&self, other: &Self) -> Option<::std::cmp::Ordering> {{ {left}.partial_cmp(&{right}) }}\n}}\n"
    )
}

/// Whether a value of type `ty` is a number or a text, members of an `IntEnum` or a
/// `StrEnum` among them; `None` for one that is neither.
pub(crate) fn member_data(mir: &Mir, ty: TypeId) -> Option<PyEnumData> {
    let held = mir.types.get(ty)?;
    if let Type::Class { name, .. } = held {
        return enum_data(mir.class_named(*name)?);
    }
    if matches!(held, Type::PyStr) {
        return Some(PyEnumData::Str);
    }
    matches!(held, Type::Bool | Type::Int | Type::PyInt | Type::Float).then_some(PyEnumData::Int)
}

/// [`value_text`] of `member`, a value of type `ty`; `None` for one that is no
/// member of an `Enum`.
pub(crate) fn held_value_text(
    mir: &Mir,
    context: &EmitContext,
    ty: TypeId,
    member: &str,
) -> Option<String> {
    let Some(Type::Class { name, .. }) = mir.types.get(ty) else {
        return None;
    };
    value_text(mir, context, mir.class_named(*name)?, member)
}

/// The body of `eq` of the Python union of `arms` where a member of one is a number
/// or a text beside another that is: `Level.LOW == 1`. `None` for any other union.
pub(crate) fn union_equality_text(
    mir: &Mir,
    context: &EmitContext,
    arms: &[TypeId],
) -> Option<String> {
    let is_enum = |arm: &TypeId| held_value_text(mir, context, *arm, "left").is_some();
    if !arms.iter().any(is_enum) {
        return None;
    }
    let value = |arm: TypeId, name: &str| {
        held_value_text(mir, context, arm, name)
            .map_or_else(|| name.to_owned(), |text| format!("(&{text})"))
    };
    let mut text = "        match (self, other) {\n".to_owned();
    for (left, arm) in arms.iter().enumerate() {
        text.push_str(&format!(
            "            (Self::M{left}(left), Self::M{left}(right)) => left == right,\n"
        ));
        let Some(kind) = member_data(mir, *arm) else {
            continue;
        };
        for (right, other) in arms.iter().enumerate() {
            if left == right || member_data(mir, *other) != Some(kind) {
                continue;
            }
            let read = match kind {
                PyEnumData::Int => ".number_key()",
                PyEnumData::Str => ".as_str()",
            };
            text.push_str(&format!(
                "            (Self::M{left}(left), Self::M{right}(right)) => {}{read} == {}{read},\n",
                value(*arm, "left"),
                value(*other, "right")
            ));
        }
    }
    text.push_str(
        "            #[allow(unreachable_patterns)]\n            _ => false,\n        }\n",
    );
    Some(text)
}

/// The arms of the `match` that hashes a value of the Python union of `arms` by the
/// number or text it is, as two that are equal have to be. `None` for a union of
/// anything else.
pub(crate) fn union_hash_text(mir: &Mir, context: &EmitContext, arms: &[TypeId]) -> Option<String> {
    let mut text = String::new();
    for (index, arm) in arms.iter().enumerate() {
        let read = held_value_text(mir, context, *arm, "value")
            .map_or_else(|| "value".to_owned(), |held| format!("(&{held})"));
        let key = match member_data(mir, *arm)? {
            PyEnumData::Int => format!("{read}.number_key()"),
            PyEnumData::Str => read,
        };
        text.push_str(&format!(
            "            Self::M{index}(value) => ::std::hash::Hash::hash(&{key}, state),\n"
        ));
    }
    Some(text)
}

/// The arms of the `match` that orders two values of the Python union of `arms`, by
/// the number or text each is: `int | float`, `int | Level`, `str | Color`. `None`
/// for a union of anything else, which Python orders only by asking the values.
pub(crate) fn union_order_text(
    mir: &Mir,
    context: &EmitContext,
    arms: &[TypeId],
) -> Option<String> {
    /// What an arm is compared as.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Compared {
        /// An `int`.
        Int,
        /// A `float`.
        Float,
        /// A `str`.
        Str,
    }
    let compared = arms
        .iter()
        .map(|arm| {
            let held = mir.types.get(*arm)?;
            if let Type::Class { name, .. } = held {
                let class = mir.class_named(*name)?;
                let data = match enum_data(class)? {
                    PyEnumData::Int => Compared::Int,
                    PyEnumData::Str => Compared::Str,
                };
                return Some((data, Some(class)));
            }
            let plain = [
                (Type::PyInt, Compared::Int),
                (Type::Float, Compared::Float),
                (Type::PyStr, Compared::Str),
            ];
            let (_, data) = plain.into_iter().find(|(ty, _)| ty == held)?;
            Some((data, None))
        })
        .collect::<Option<Vec<_>>>()?;
    let texts = compared
        .iter()
        .filter(|(data, _)| *data == Compared::Str)
        .count();
    if texts != 0 && texts != compared.len() {
        return None;
    }
    let value = |class: Option<&MirClass>, name: &str| match class {
        Some(member) => value_text(mir, context, member, name).map(|text| format!("&{text}")),
        None => Some(name.to_owned()),
    };
    let mut text = String::new();
    for (left_index, (left, left_class)) in compared.iter().enumerate() {
        for (right_index, (right, right_class)) in compared.iter().enumerate() {
            let one = value(*left_class, "left")?;
            let other = value(*right_class, "right")?;
            let answer = match (left, right) {
                (Compared::Int, Compared::Float) => format!("({one}).cmp_f64(*{other})"),
                (Compared::Float, Compared::Int) => {
                    format!("({other}).cmp_f64(*{one}).map(::std::cmp::Ordering::reverse)")
                }
                _ => format!("({one}).partial_cmp({other})"),
            };
            text.push_str(&format!(
                "            (Self::M{left_index}(left), Self::M{right_index}(right)) => {answer},\n"
            ));
        }
    }
    Some(text)
}

/// How `json.dumps` writes a member of an `IntEnum` or a `StrEnum`, and one that
/// is a key: as its value. Nothing for any other class.
pub(crate) fn json_impl_text(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
    type_name: &str,
) -> String {
    let Some(value) =
        value_text(mir, context, class, "self").filter(|_| context.demand().has(Need::PyJsonDumps))
    else {
        return String::new();
    };
    format!(
        "\nimpl SmeltPyJson for {type_name} {{\n    fn py_json(&self, out: &mut String) {{ {value}.py_json(out); }}\n}}\nimpl SmeltPyJsonKey for {type_name} {{\n    fn py_json_key(&self, out: &mut String) {{ {value}.py_json_key(out); }}\n}}\n"
    )
}
