//! Names made of how a type is spelled.
//!
//! An object type without a name of its own gets a struct named by a hash of its
//! structure (`lowering/decls/anonymous_record.rs`), so that one shape is one struct and
//! no edit elsewhere renames it. Two shapes can have one hash, and two names that
//! the program tells apart can have one text. So what was hashed is kept, and a shape
//! that is another than the one a name was given to gets another name.

use std::collections::HashMap;
use std::collections::hash_map::{DefaultHasher, Entry};
use std::fmt::{Debug, Write as _};
use std::hash::{Hash, Hasher as _};

use smelt_hir::{Symbol, SynthesizedName};

/// The structure of a type, part by part.
#[derive(Debug, Default)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]
pub(crate) struct Spelling {
    /// The hash of the parts, with a name as its text.
    hasher: DefaultHasher,
    /// The parts, with a name as its text and its symbol.
    parts: String,
}

impl Spelling {
    /// Add `part`.
    pub(crate) fn add(&mut self, part: &(impl Hash + Debug + ?Sized)) {
        part.hash(&mut self.hasher);
        self.keep(part);
    }

    /// Add the name `symbol`, which is written `text`.
    pub(crate) fn add_name(&mut self, symbol: Symbol, text: Option<&str>) {
        text.hash(&mut self.hasher);
        self.keep(&(symbol, text));
    }

    /// Keep `part` among the parts.
    #[expect(
        clippy::use_debug,
        reason = "two parts that differ are written differently, and nobody reads them"
    )]
    fn keep(&mut self, part: &(impl Debug + ?Sized)) {
        let written = write!(self.parts, "{part:?};");
        debug_assert!(written.is_ok(), "a `String` takes any text");
    }
}

/// The names given so far, each with the structure it is of.
#[derive(Debug, Default)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]
pub(crate) struct SpelledNames(HashMap<String, String>);

impl SpelledNames {
    /// The name of the structure `spelling`: `prefix` and its hash, or another hash
    /// where that is the name of another structure.
    pub(crate) fn name_of(&mut self, prefix: &str, spelling: Spelling) -> SynthesizedName {
        let Spelling { mut hasher, parts } = spelling;
        loop {
            let name = format!("{prefix}{:016x}", hasher.finish());
            match self.0.entry(name.clone()) {
                Entry::Occupied(taken) if *taken.get() != parts => "another".hash(&mut hasher),
                Entry::Occupied(_) => return SynthesizedName::new(name),
                Entry::Vacant(free) => {
                    free.insert(parts);
                    return SynthesizedName::new(name);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use smelt_hir::Symbol;

    use super::{SpelledNames, Spelling};

    /// The structure of one name, `T`, that is the symbol `number`.
    fn named(number: u32) -> Spelling {
        let mut spelling = Spelling::default();
        spelling.add_name(Symbol(number), Some("T"));
        spelling
    }

    #[test]
    fn structures_with_one_hash_get_two_names() {
        let mut names = SpelledNames::default();
        let first = names.name_of("SmeltRecord", named(1)).as_str().to_owned();
        let second = names.name_of("SmeltRecord", named(2)).as_str().to_owned();
        assert_ne!(first, second);
        assert_eq!(names.name_of("SmeltRecord", named(1)).as_str(), first);
        assert_eq!(names.name_of("SmeltRecord", named(2)).as_str(), second);
    }
}
