//! What lowering an `enum` class records for the later uses of the class.

use std::collections::HashMap;

use smelt_hir::{ItemId, Literal, PyEnumData, Symbol};

/// An `Enum`, `IntEnum` or `StrEnum` class of the program.
#[derive(Debug, Clone)]
pub struct EnumClass {
    /// The class symbol.
    pub class: Symbol,
    /// The members in definition order, each with the global holding it.
    pub members: Vec<(String, ItemId)>,
    /// The other names of members (`ALSO = 1` after `ONE = 1`), each with the
    /// member's global.
    pub aliases: Vec<(String, ItemId)>,
    /// The module function answering `Class(value)`.
    pub lookup: ItemId,
    /// The module function answering `Class["NAME"]`, once the program asks it.
    pub lookup_by_name: Option<ItemId>,
    /// What the members also are: numbers (`IntEnum`), texts (`StrEnum`), or
    /// neither (`Enum`).
    pub also: Option<PyEnumData>,
    /// Whether `str` and `format` of a member are those of its value, as
    /// `IntEnum` and `StrEnum` have them, and not `Color.RED`.
    pub shows_value: bool,
    /// The value each member's global holds, where the class body says it.
    pub values: HashMap<ItemId, Literal>,
}

impl EnumClass {
    /// The global of the member called `name`, by its own name or another.
    #[must_use]
    pub fn member(&self, name: &str) -> Option<ItemId> {
        self.members
            .iter()
            .chain(&self.aliases)
            .find_map(|(spelled, global)| (spelled == name).then_some(*global))
    }
}
