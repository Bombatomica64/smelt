//! One own property of a record as its erased views list it: the key, the
//! erased value, and when the object has the property at all.
//!
//! The snapshot of a record owns its keys and the live view borrows the
//! declared names, so the statement is written by whoever lists the property.

use crate::rust::RustExpr;

/// The own property `key` of a record bound as `smelt_object_value`.
#[derive(Debug, Clone)]
pub(super) struct FieldEntry {
    /// The property's source spelling.
    pub(super) key: String,
    /// Its erased value, which may read what [`Self::presence`] binds.
    value: RustExpr,
    /// When the object has the property.
    presence: EntryPresence,
}

/// When an object has a declared property.
#[derive(Debug, Clone)]
enum EntryPresence {
    /// Every value of the record has it.
    Always,
    /// Under this `if` header, which may bind what the value reads.
    When(String),
    /// An accessor read from this place into `smelt_accessor`.
    Accessor {
        /// The place the accessor is stored at.
        slot: RustExpr,
        /// Whether the stored accessor may stand for a missing key.
        may_be_absent: bool,
    },
}

impl FieldEntry {
    /// A property every value of the record has.
    pub(super) const fn always(key: String, value: RustExpr) -> Self {
        Self {
            key,
            value,
            presence: EntryPresence::Always,
        }
    }

    /// A property the object has under the `if` header `header`.
    pub(super) const fn when(key: String, header: String, value: RustExpr) -> Self {
        Self {
            key,
            value,
            presence: EntryPresence::When(header),
        }
    }

    /// The property an accessor stored at `slot` is. `value` reads it as
    /// `smelt_accessor`.
    pub(super) const fn accessor(
        key: String,
        slot: RustExpr,
        may_be_absent: bool,
        value: RustExpr,
    ) -> Self {
        Self {
            key,
            value,
            presence: EntryPresence::Accessor {
                slot,
                may_be_absent,
            },
        }
    }

    /// Whether every value of the record has the property, so its key is known
    /// without reading the value.
    pub(super) const fn is_always_present(&self) -> bool {
        matches!(self.presence, EntryPresence::Always)
    }

    /// The property with its value kept as `value`, which reads the listed one
    /// as `smelt_kept`.
    pub(super) fn kept_as(self, value: RustExpr) -> Self {
        let header = format!(
            "if let Some(smelt_kept) = {{ let mut smelt_object_entries = SmeltLiveSlot(None); {} smelt_object_entries.0 }}",
            self.borrowed()
        );
        Self::when(self.key, header, value)
    }

    /// The statement pushing the property under an owned copy of its key.
    pub(super) fn owned(&self) -> String {
        self.pushed(&format!("{:?}.to_owned()", self.key))
    }

    /// The statement pushing the property under the literal of its key: the
    /// live view's sinks take `(&'static str, SmeltUnknown)`, so a read
    /// allocates no key.
    pub(super) fn borrowed(&self) -> String {
        self.pushed(&format!("{:?}", self.key))
    }

    /// The statement pushing the property onto `smelt_object_entries` as `key`.
    fn pushed(&self, key: &str) -> String {
        let push = format!(
            "smelt_object_entries.push(({key}, {}));",
            self.value.delimited()
        );
        match &self.presence {
            EntryPresence::Always => push,
            EntryPresence::When(header) => format!("{header} {{ {push} }}"),
            EntryPresence::Accessor {
                slot,
                may_be_absent,
            } => {
                let statement = if *may_be_absent {
                    format!("if smelt_accessor.is_present() {{ {push} }}")
                } else {
                    push
                };
                format!(
                    "{{ let smelt_accessor = {}; {statement} }}",
                    slot.cloned_value().delimited()
                )
            }
        }
    }
}
