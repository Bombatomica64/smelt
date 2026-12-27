//! What lowering an `enum` class records for the later uses of the class.

use std::collections::HashMap;

use smelt_hir::{ItemId, Symbol};

/// An `Enum` or `IntEnum` class of the program.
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
    /// For an `IntEnum`, the `int` each member's global holds; `None` for an
    /// `Enum`, whose members are no numbers.
    pub numbers: Option<HashMap<ItemId, i64>>,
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
