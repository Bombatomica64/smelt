//! Symbol interning and original-source-name bookkeeping for HIR.
//!
//! A `Symbol` has two distinct strings attached to it, and conflating them is a
//! correctness bug rather than a cosmetic one:
//!
//! * the **source key** — the exact spelling the symbol came from. It is what
//!   identity is decided on, because JavaScript names and object keys are
//!   case-sensitive: `Foo` and `foo` are two different things.
//! * the **rendered name** — the Rust-facing spelling (`camel_to_snake`d for
//!   value names, verbatim for type names). Several source keys may legitimately
//!   render to the same Rust identifier (`Foo` and `foo` both render `foo`), so
//!   the rendered name can never be the dedup key.

use serde::{Deserialize, Serialize};

use crate::ids::{Symbol, id_index};

/// A symbol's identity: `(origin, source key, rendering)`.
type SymbolIdentity = (SymbolOrigin, String, String);

/// Who wrote a symbol's name: the program, or the compiler.
///
/// The generated crate reserves the prefixes `smelt_`, `Smelt`, `__smelt` and
/// `SMELT_` for itself (runtime helpers, emitter temporaries, the names the
/// lowerings mint). A name the PROGRAM spells may use them too (`class
/// SmeltList`, `function smelt_typeof`), and the code generator must move such a
/// name out of the reserved namespace; a name the COMPILER mints
/// (`smelt_global_init__x__0`, `__smelt_spread`) must keep its spelling. The
/// spelling cannot tell the two apart, so the origin is part of the symbol:
/// a synthesized name is interned only through [`SynthesizedName`], and a
/// source name and a synthesized name of the same text are two symbols.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SymbolOrigin {
    /// Spelled by the source program (an identifier, a property key).
    #[default]
    Source,
    /// Minted by a lowering for its own bookkeeping.
    Synthesized,
}

/// A name the compiler mints, as opposed to one the program spells.
///
/// The only way to intern a [`SymbolOrigin::Synthesized`] symbol. Construct
/// one only in lowering code, for a name the lowering itself invents; never
/// wrap a source identifier in it, which would let program text claim the
/// generated crate's reserved namespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SynthesizedName(String);

impl SynthesizedName {
    /// A compiler-minted name spelled `name`.
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// The name's text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Interns strings into compact `Symbol` identifiers.
///
/// A symbol's identity is the **pair** (rendered name, source spelling), so a
/// case fold applied on the way to a Rust identifier can never make two
/// different source names one symbol. When the two halves are equal — every
/// verbatim [`SymbolInterner::intern`] and every already-`snake_case` source
/// name — the pair degenerates to the single string.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct SymbolInterner {
    /// Rust-facing renderings in insertion order.
    symbols: Vec<String>,
    /// Source spellings in insertion order, empty when equal to the rendering.
    ///
    /// Defaulted for backwards compatibility with previously serialized
    /// interners, where a missing entry means "source spelling == rendering".
    #[serde(default)]
    sources: Vec<String>,
    /// `(source key, rendering)` -> symbol: the identity pair, inverted so
    /// interning is a hash lookup rather than a scan.
    ///
    /// A derived cache, never serialized; [`SymbolInterner::intern_rendered`]
    /// rebuilds it when it is out of step with `symbols` (a deserialized
    /// interner). The linear scan it replaces made every intern O(symbols),
    /// quadratic over a program -- measured by `tests/compile_scaling.rs` in
    /// `smelt-codegen-rust`, where a long intersection spent most of its
    /// frontend time here. `intern_rendered` is the only writer of `symbols`,
    /// so the index answers exactly the slot the scan found (the first match).
    #[serde(skip)]
    index: std::collections::HashMap<SymbolIdentity, Symbol>,
    /// Each symbol's origin in insertion order; a missing entry (an interner
    /// serialized before origins existed) is [`SymbolOrigin::Source`].
    #[serde(default)]
    origins: Vec<SymbolOrigin>,
    /// Source key -> the symbol [`SymbolInterner::intern_shared`] first
    /// returned for it: the one symbol every frontend shares for that name.
    #[serde(default)]
    shared: std::collections::HashMap<String, Symbol>,
}

/// What a type parameter that a signature lists is called ([`crate::own_params`]): no code
/// names one, so it is read in messages alone.
const OWN_PARAM_NAME: &str = "T";

impl SymbolInterner {
    /// Returns whether slot `idx` was interned from `rendered`/`key`.
    fn slot_matches(&self, idx: usize, key: &str, rendered: &str) -> bool {
        if self.symbols.get(idx).map(String::as_str) != Some(rendered) {
            return false;
        }
        let stored = self.sources.get(idx).map_or("", String::as_str);
        // An empty (or absent) stored spelling means it equals the rendering.
        if stored.is_empty() {
            key == rendered
        } else {
            stored == key
        }
    }

    /// Returns the `Symbol` for `value`, inserting it if needed.
    ///
    /// Both the identity key and the rendering are `value`; use
    /// [`SymbolInterner::intern_rendered`] when the two differ.
    pub fn intern(&mut self, value: &str) -> Symbol {
        self.intern_rendered(value, value)
    }

    /// Returns the `Symbol` for source spelling `key` rendered as `rendered` in
    /// generated Rust, inserting it if needed.
    ///
    /// Two source spellings that only differ by case never share a `Symbol`
    /// even though they render identically — otherwise a declaration named
    /// `Foo` and a property named `foo` alias, and whichever is lowered last
    /// silently owns the key string both are read with
    /// (`OriginalNameTable::record` is last-writer-wins).
    pub fn intern_rendered(&mut self, key: &str, rendered: &str) -> Symbol {
        self.intern_with_origin(SymbolOrigin::Source, key, rendered)
    }

    /// Returns the one `Symbol` every frontend uses for the source name `key`,
    /// interning it rendered as `rendered` if no frontend has yet.
    ///
    /// Each frontend renders source names its own way (TypeScript folds
    /// `labelText` to `label_text`, Python keeps it verbatim), and the
    /// rendering is part of a symbol's identity. In a crate mixing the two,
    /// `p.labelText` written in Python must name the field a TypeScript class
    /// declared, so a frontend's general name interner goes through here and
    /// the first rendering of a key is the crate's. Within one frontend this
    /// is exactly [`Self::intern_rendered`]: it always renders a key the same
    /// way, so the first answer is the answer it would compute.
    pub fn intern_shared(&mut self, key: &str, rendered: &str) -> Symbol {
        if let Some(symbol) = self.shared.get(key) {
            return *symbol;
        }
        let symbol = self.intern_rendered(key, rendered);
        self.shared.insert(key.to_owned(), symbol);
        symbol
    }

    /// The source symbol already interned as `key` rendered `rendered`, if any.
    #[must_use]
    pub fn lookup_rendered(&self, key: &str, rendered: &str) -> Option<Symbol> {
        if self.index.len() == self.symbols.len() {
            return self
                .index
                .get(&(SymbolOrigin::Source, key.to_owned(), rendered.to_owned()))
                .copied();
        }
        // The index is not serialized, and is rebuilt at the next new symbol.
        (0..self.symbols.len())
            .filter(|&idx| self.slot_matches(idx, key, rendered))
            .filter_map(|idx| u32::try_from(idx).ok().map(Symbol))
            .find(|&symbol| self.origin(symbol) == SymbolOrigin::Source)
    }

    /// Returns the `Symbol` of the compiler-minted `name`, rendered verbatim.
    pub fn intern_synthesized(&mut self, name: &SynthesizedName) -> Symbol {
        self.intern_with_origin(SymbolOrigin::Synthesized, name.as_str(), name.as_str())
    }

    /// Returns the `Symbol` of the compiler-minted `name` rendered as
    /// `rendered` (a lowering that case-folds the names it mints the way it
    /// folds source names).
    pub fn intern_synthesized_rendered(
        &mut self,
        name: &SynthesizedName,
        rendered: &str,
    ) -> Symbol {
        self.intern_with_origin(SymbolOrigin::Synthesized, name.as_str(), rendered)
    }

    /// Who wrote `symbol`'s name.
    #[must_use]
    pub fn origin(&self, symbol: Symbol) -> SymbolOrigin {
        self.origins
            .get(symbol.0 as usize)
            .copied()
            .unwrap_or_default()
    }

    /// Interns `key`/`rendered` with `origin`, which is part of the identity.
    fn intern_with_origin(&mut self, origin: SymbolOrigin, key: &str, rendered: &str) -> Symbol {
        if self.index.len() != self.symbols.len() {
            self.rebuild_index();
        }
        if let Some(symbol) = self
            .index
            .get(&(origin, key.to_owned(), rendered.to_owned()))
        {
            debug_assert!(
                self.slot_matches(symbol.0 as usize, key, rendered),
                "the symbol index must agree with the slot it names"
            );
            return *symbol;
        }
        let id = Symbol(id_index(self.symbols.len()));
        self.index
            .insert((origin, key.to_owned(), rendered.to_owned()), id);
        self.origins
            .resize(self.symbols.len(), SymbolOrigin::Source);
        self.origins.push(origin);
        self.symbols.push(rendered.to_owned());
        self.sources.resize(self.symbols.len() - 1, String::new());
        self.sources.push(if key == rendered {
            String::new()
        } else {
            key.to_owned()
        });
        id
    }

    /// Rebuild the identity index from the stored slots, first slot winning.
    ///
    /// A slot's identity key is its stored source spelling, or its rendering
    /// when none is stored -- the same rule [`Self::slot_matches`] applies.
    fn rebuild_index(&mut self) {
        let mut index = std::collections::HashMap::with_capacity(self.symbols.len());
        for (idx, rendered) in self.symbols.iter().enumerate() {
            let stored = self.sources.get(idx).map_or("", String::as_str);
            let key = if stored.is_empty() {
                rendered.as_str()
            } else {
                stored
            };
            let origin = self.origins.get(idx).copied().unwrap_or_default();
            index
                .entry((origin, key.to_owned(), rendered.clone()))
                .or_insert_with(|| Symbol(id_index(idx)));
        }
        self.index = index;
    }

    #[must_use]
    /// Resolves `symbol` back to its Rust-facing rendering, if it still exists.
    pub fn get(&self, symbol: Symbol) -> Option<&str> {
        if symbol.is_own_param() {
            return Some(OWN_PARAM_NAME);
        }
        self.symbols.get(symbol.0 as usize).map(String::as_str)
    }

    #[must_use]
    /// Resolves `symbol` back to the exact source spelling it was interned from.
    pub fn source(&self, symbol: Symbol) -> Option<&str> {
        if symbol.is_own_param() {
            return Some(OWN_PARAM_NAME);
        }
        let idx = symbol.0 as usize;
        let rendered = self.symbols.get(idx).map(String::as_str)?;
        Some(match self.sources.get(idx).map(String::as_str) {
            Some(stored) if !stored.is_empty() => stored,
            _ => rendered,
        })
    }
}

/// Remembers the original source names for symbols.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct OriginalNameTable {
    /// Original names indexed by symbol ID.
    names: Vec<Option<String>>,
}

impl OriginalNameTable {
    /// Records the original textual name for `symbol`.
    pub fn record(&mut self, symbol: Symbol, original: impl Into<String>) {
        let idx = symbol.0 as usize;
        if self.names.len() <= idx {
            self.names.resize_with(idx + 1, || None);
        }
        self.names[idx] = Some(original.into());
    }

    #[must_use]
    /// Returns the recorded original name for `symbol`, if present.
    pub fn get(&self, symbol: Symbol) -> Option<&str> {
        self.names.get(symbol.0 as usize).and_then(Option::as_deref)
    }
}

#[cfg(test)]
mod tests {
    use super::SymbolInterner;

    /// JavaScript names are case-sensitive, so two spellings that fold to the
    /// same Rust identifier must still be two symbols.
    #[test]
    fn case_differing_source_names_get_distinct_symbols() {
        let mut interner = SymbolInterner::default();
        let upper = interner.intern_rendered("Foo", "foo");
        let lower = interner.intern_rendered("foo", "foo");
        assert_ne!(upper, lower);
        assert_eq!(interner.get(upper), Some("foo"));
        assert_eq!(interner.get(lower), Some("foo"));
        assert_eq!(interner.source(upper), Some("Foo"));
        assert_eq!(interner.source(lower), Some("foo"));
    }

    /// A compiler-minted name and a source name of the same text are two
    /// symbols, and each remembers who wrote it.
    #[test]
    fn a_synthesized_name_is_never_the_source_name_of_the_same_text() {
        use super::{SymbolOrigin, SynthesizedName};
        let mut interner = SymbolInterner::default();
        let source = interner.intern("smelt_x");
        let minted = interner.intern_synthesized(&SynthesizedName::new("smelt_x"));
        assert_ne!(source, minted);
        assert_eq!(interner.origin(source), SymbolOrigin::Source);
        assert_eq!(interner.origin(minted), SymbolOrigin::Synthesized);
        assert_eq!(
            interner.intern_synthesized(&SynthesizedName::new("smelt_x")),
            minted
        );
        assert_eq!(interner.get(minted), Some("smelt_x"));
    }

    /// Re-interning the same source spelling is idempotent.
    #[test]
    fn same_source_name_reuses_its_symbol() {
        let mut interner = SymbolInterner::default();
        let first = interner.intern_rendered("fooBar", "foo_bar");
        let second = interner.intern_rendered("fooBar", "foo_bar");
        assert_eq!(first, second);
        assert_eq!(interner.get(first), Some("foo_bar"));
    }

    /// A camel-cased source name and its already-snake_case spelling are two
    /// different source identifiers and must not collide either.
    #[test]
    fn snake_and_camel_spellings_are_distinct() {
        let mut interner = SymbolInterner::default();
        let camel = interner.intern_rendered("fooBar", "foo_bar");
        let snake = interner.intern_rendered("foo_bar", "foo_bar");
        assert_ne!(camel, snake);
    }

    /// Identity is the (rendering, spelling) pair, so a verbatim type name and
    /// a case-folded value name spelled the same stay two symbols — the
    /// renderings differ.
    #[test]
    fn verbatim_and_folded_spellings_of_one_name_stay_distinct() {
        let mut interner = SymbolInterner::default();
        let type_name = interner.intern("Foo");
        let value_name = interner.intern_rendered("Foo", "foo");
        assert_ne!(type_name, value_name);
        assert_eq!(interner.get(type_name), Some("Foo"));
        assert_eq!(interner.get(value_name), Some("foo"));
    }

    /// A folded name whose rendering is unchanged keys exactly like a verbatim
    /// intern of the same string, preserving the historical single-string key.
    #[test]
    fn unfolded_source_name_shares_the_verbatim_key() {
        let mut interner = SymbolInterner::default();
        let verbatim = interner.intern("foo");
        let folded = interner.intern_rendered("foo", "foo");
        assert_eq!(verbatim, folded);
    }
}
