//! How an operation moves the values it is given, as the type of a function would say.
//!
//! ```text
//! push:  (List<T>, T)                 -> nothing
//! slice: (List<T>, number, number)    -> List<T>
//! map:   (List<T>, (T, ..) => U)      -> List<U>
//! ```
//!
//! What stands at one letter is one set of values: the operation makes none itself. So
//! whatever holds for all that is put into the list `slice` reads holds for the one it
//! gives. The op table states it per operation, as the fact `moves`
//! ([`crate::for_each_op!`]). An operation without that fact may do anything with what
//! it is given and give anything: that is the safe reading of one nobody described.

/// What an operation does with one operand, or what it gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// A value of this letter.
    Is(u8),
    /// A type with these parts, in the order of [`crate::Type::children`].
    Of(&'static [Self]),
    /// [`Self::Of`] for an operation that only looks at the value: it takes one of
    /// another type too.
    SeenOf(&'static [Self]),
    /// A tuple whose every item is this.
    Each(&'static Self),
    /// A function that takes the first ones and gives the last.
    Function(&'static [Self], &'static Self),
    /// Looked at and handed to nobody. As a result: made by the operation.
    Read,
}

impl Moved {
    /// This for a list whose items are put where one operand goes: `...items`.
    #[must_use]
    pub const fn spread(self) -> Self {
        match self {
            Self::Is(0) => LIST,
            Self::Is(_)
            | Self::Of(_)
            | Self::SeenOf(_)
            | Self::Each(_)
            | Self::Function(..)
            | Self::Read => Self::Read,
        }
    }
}

/// How an operation moves values: its operands by field, in order, and its result. Every
/// operand of a field with several is moved alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moves {
    /// One for each field that holds operands.
    pub operands: &'static [Moved],
    /// The result.
    pub gives: Moved,
}

impl Moves {
    /// An operation that is given `operands` and gives `gives`.
    #[must_use]
    pub const fn new(operands: &'static [Moved], gives: Moved) -> Self {
        Self { operands, gives }
    }
}

/// The first letter: an element, or a key.
pub const T: Moved = Moved::Is(0);
/// The second letter: what a callback gives, or the value of a key.
pub const U: Moved = Moved::Is(1);
/// The third letter.
pub const V: Moved = Moved::Is(2);
/// Looked at, or made by the operation.
pub const READ: Moved = Moved::Read;
/// A list or a set.
pub const LIST: Moved = Moved::Of(&[T]);
/// [`LIST`] where a value of another type may be too, a text say, that is only read.
pub const SEEN_LIST: Moved = Moved::SeenOf(&[T]);
/// Another list, of what a callback gives.
pub const OTHER_LIST: Moved = Moved::Of(&[U]);
/// A map or a dictionary.
pub const MAP: Moved = Moved::Of(&[T, U]);
/// A map or a dictionary, or a record that is only looked at.
pub const SEEN_MAP: Moved = Moved::SeenOf(&[T, U]);
/// The keys of a map with their values.
pub const ENTRIES: Moved = Moved::Of(&[MAP]);
/// The items of a list with their positions.
pub const NUMBERED: Moved = Moved::Of(&[Moved::Of(&[READ, T])]);
/// A callback of a list method that gives something nobody keeps.
pub const TEST: Moved = Moved::Function(&[T, READ, LIST], &READ);
/// A function of one item that gives something nobody keeps.
pub const KEY: Moved = Moved::Function(&[T], &READ);

/// Expands to an entry's `moves`; by default nothing is known.
#[macro_export]
macro_rules! op_moves {
    () => { None };
    (moves ($moves:expr) $($rest:tt)*) => {{
        #[allow(clippy::wildcard_imports, unused_imports, reason = "the letters of the table")]
        use $crate::moves::*;
        $moves
    }};
    ($other:ident $value:tt $($rest:tt)*) => { $crate::op_moves!($($rest)*) };
}
