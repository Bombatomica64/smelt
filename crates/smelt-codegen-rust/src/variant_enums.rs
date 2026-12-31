//! The enums of the program's unions of string literals.
//!
//! ```rust,ignore
//! #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
//! pub enum Mode {
//!     Fast,
//!     Slow,
//! }
//! smelt_variants!(Mode { Fast = "fast", Slow = "slow" });
//! ```
//!
//! Which unions are enums is decided on the MIR ([`smelt_mir::literal_variants`]). Here
//! each gets its Rust names and its declaration; what an enum can do is the runtime's
//! `smelt_variants`.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the emitter and the prelude both spell these enums"
)]

use smelt_hir::literal_texts::TextUnion;
use smelt_mir::Mir;

use crate::EmitError;
use crate::emitter::EmitContext;
use crate::enum_writer::{EnumArm, EnumDecl};
use crate::error::compact_index;
use crate::names::{NameScope, NameSpace, RustName, Spelling};

/// How many texts name a union that has no alias.
const NAMING_TEXTS: usize = 3;

/// The Rust names of one union.
#[derive(Debug, Clone)]
pub(crate) struct VariantNames {
    /// The enum's.
    pub(crate) name: RustName,
    /// Each text with its arm's, in the order of the texts.
    arms: Vec<(String, RustName)>,
}

impl VariantNames {
    /// Those of `union`, claimed in the crate's type namespace `types`.
    pub(crate) fn claim(union: &TextUnion, types: &mut NameScope) -> Self {
        let made;
        let name = if let Some(alias) = &union.name {
            alias
        } else {
            made = joined_name(union.texts());
            &made
        };
        let mut arms = NameScope::new(NameSpace::Types);
        Self {
            name: types.claim(Spelling::Source(name)),
            arms: union
                .texts()
                .iter()
                .map(|text| (text.clone(), arms.claim(Spelling::Source(&pascal(text)))))
                .collect(),
        }
    }

    /// The path of the arm of `text`.
    pub(crate) fn arm(&self, text: &str) -> Option<String> {
        let (_, arm) = self.arms.iter().find(|(own, _)| own == text)?;
        Some(format!("{}::{arm}", self.name))
    }

    /// The arms of a `match` from this enum to the arm of `other` with the same text.
    /// A value of a text `other` lacks never gets there.
    pub(crate) fn as_other(&self, other: &Self) -> String {
        let shared = self.arms.iter().filter_map(|(text, _)| {
            let (own, theirs) = (self.arm(text)?, other.arm(text)?);
            Some(format!("{own} => {theirs}"))
        });
        let mut arms: Vec<_> = shared.collect();
        if arms.len() < self.arms.len() {
            arms.push("_ => unreachable!(\"a text outside the union\")".to_owned());
        }
        arms.join(", ")
    }
}

/// `text` with every word capitalized and nothing between them.
fn pascal(text: &str) -> String {
    let mut out = String::new();
    let mut starts = true;
    for letter in text.chars() {
        if !letter.is_ascii_alphanumeric() {
            starts = true;
        } else if std::mem::take(&mut starts) {
            out.push(letter.to_ascii_uppercase());
        } else {
            out.push(letter);
        }
    }
    if out.is_empty() {
        // Nothing of it can be in a name: `"<="`, or no text at all.
        out.push_str(if text.is_empty() { "Empty" } else { "Sign" });
    }
    out
}

/// The name of a union without an alias, after its texts: `FastOrSlow`.
fn joined_name(texts: &[String]) -> String {
    let mut parts: Vec<_> = texts
        .iter()
        .take(NAMING_TEXTS)
        .map(|text| pascal(text))
        .collect();
    if texts.len() > NAMING_TEXTS {
        parts.push("More".to_owned());
    }
    parts.join("Or")
}

/// The declaration of every literal union of `mir`.
pub(crate) fn emit_variant_enums(mir: &Mir, context: &EmitContext) -> Result<String, EmitError> {
    let mut output = String::new();
    for union in 0..mir.variants.len() {
        let names = context
            .names()
            .variants(compact_index(union, "literal union")?)?;
        let name = names.name.as_str();
        // In the order of the texts, which JavaScript compares by UTF-16 code unit: the
        // arms compare as they do.
        let mut ordered: Vec<_> = names.arms.iter().collect();
        if !crate::stdlib::has_python(mir) {
            ordered.sort_by(|(left, _), (right, _)| left.encode_utf16().cmp(right.encode_utf16()));
        }
        let arms: Vec<_> = ordered
            .iter()
            .map(|(_, arm)| EnumArm {
                name: arm.as_str().to_owned(),
                value: None,
            })
            .collect();
        let decl = EnumDecl {
            name,
            params: &[],
            derives: &[
                "Clone",
                "Copy",
                "Debug",
                "PartialEq",
                "Eq",
                "PartialOrd",
                "Ord",
                "Hash",
            ],
            arms: &arms,
        };
        let texts: Vec<_> = ordered
            .iter()
            .map(|(text, arm)| format!("{arm} = {text:?}"))
            .collect();
        output.push_str(&decl.text());
        output.push_str(&format!(
            "smelt_variants!({name} {{ {} }});\n",
            texts.join(", ")
        ));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{NameScope, NameSpace, TextUnion, VariantNames};

    /// The names of the union `name` of `texts`.
    fn names(name: Option<&str>, texts: &[&str]) -> Option<VariantNames> {
        let owned = texts.iter().map(|text| (*text).to_owned()).collect();
        let union = TextUnion::new(name.map(str::to_owned), owned)?;
        Some(VariantNames::claim(
            &union,
            &mut NameScope::new(NameSpace::Types),
        ))
    }

    /// Texts that are no Rust names, or that are spelled alike as one.
    #[test]
    fn every_text_has_an_arm_of_its_own() {
        let named = names(
            Some("Unit"),
            &["very-slow", "very slow", "", "<=", "<", "2d", "Self"],
        );
        let arms: Vec<_> = named.iter().flat_map(|union| &union.arms).collect();
        let distinct: std::collections::HashSet<_> = arms.iter().map(|(_, arm)| arm).collect();
        assert_eq!((arms.len(), distinct.len()), (7, 7), "{arms:?}");
        let arm = |text| named.as_ref().and_then(|union| union.arm(text));
        assert_eq!(arm("very slow").as_deref(), Some("Unit::VerySlow"));
        assert_eq!(arm("other"), None);
    }

    /// A union without an alias.
    #[test]
    fn a_union_is_named_after_its_texts() {
        let spelled =
            |texts: &[&str]| names(None, texts).map(|union| union.name.as_str().to_owned());
        assert_eq!(spelled(&["slow", "fast"]).as_deref(), Some("FastOrSlow"));
        assert_eq!(
            spelled(&["a", "b", "c", "d"]).as_deref(),
            Some("AOrBOrCOrMore")
        );
    }
}
