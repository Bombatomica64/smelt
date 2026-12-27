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

use smelt_mir::{Mir, MirClass, MirClassProtocol};

use crate::emitter::EmitContext;
use crate::runtime_demand::Need;

/// Whether the members of `class` are also `int`s.
pub(crate) fn is_int_enum(class: &MirClass) -> bool {
    class
        .protocols
        .iter()
        .any(|protocol| matches!(protocol, MirClassProtocol::PyEnum { is_int: true }))
}

/// Whether some class of the program is an `IntEnum`.
pub(crate) fn has_int_enum(mir: &Mir) -> bool {
    mir.classes.iter().any(is_int_enum)
}

/// The expression for the number of the member `member`, borrowed inside it;
/// `None` for a class that is no `IntEnum`.
pub(crate) fn number_text(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
    member: &str,
) -> Option<String> {
    if !is_int_enum(class) {
        return None;
    }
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

/// The order of the members of an `IntEnum`: that of their numbers. Nothing
/// for any other class.
pub(crate) fn order_impl_text(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
    type_name: &str,
) -> String {
    let (Some(left), Some(right)) = (
        number_text(mir, context, class, "self"),
        number_text(mir, context, class, "other"),
    ) else {
        return String::new();
    };
    format!(
        "\nimpl PartialOrd for {type_name} {{\n    fn partial_cmp(&self, other: &Self) -> Option<::std::cmp::Ordering> {{ {left}.partial_cmp(&{right}) }}\n}}\n"
    )
}

/// How `json.dumps` writes a member of an `IntEnum`, and one that is a key: as
/// its number. Nothing for any other class.
pub(crate) fn json_impl_text(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
    type_name: &str,
) -> String {
    let Some(number) = number_text(mir, context, class, "self")
        .filter(|_| context.demand().has(Need::PyJsonDumps))
    else {
        return String::new();
    };
    format!(
        "\nimpl SmeltPyJson for {type_name} {{\n    fn py_json(&self, out: &mut String) {{ {number}.py_json(out); }}\n}}\nimpl SmeltPyJsonKey for {type_name} {{\n    fn py_json_key(&self, out: &mut String) {{ {number}.py_json_key(out); }}\n}}\n"
    )
}
