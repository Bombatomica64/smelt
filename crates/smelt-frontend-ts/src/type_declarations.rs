//! Name → item index of the crate's type declarations (classes, interfaces
//! and type aliases), for the "declaration named `X`" lookups lowering makes.
//!
//! Lowering asks for the class, interface or alias a name resolves to on every
//! member read, contextual literal type and heritage clause, so a walk of the
//! crate's `items` per ask made a union of `n` declared shapes, or an
//! intersection of `n` interfaces, quadratic in the frontend (#571, measured by
//! `crates/smelt-codegen-rust/tests/compile_scaling.rs`).
//!
//! # How the index stays in step with `items`
//!
//! `Crate::items` is a public `Vec` that lowering grows and rewrites from many
//! places, so the index does not own it: every lookup is handed the current
//! `items`, and the index brings itself up to date first.
//!
//! * **Appends** (`Crate::push_item`, the only way items are added): the index
//!   records how many leading items it has read and reads the new suffix.
//! * **Truncation**: the speculation rollback (`lowering::speculation`) calls
//!   [`TypeDeclarationIndex::forget_from`]; any other shrink is seen as
//!   `items` being shorter than what was read, and treated the same way.
//! * **In-place replacement**: `Crate::upsert_interface` replaces an interface
//!   by one of the same name at the same position, which leaves every entry
//!   valid; the function slots lowering rewrites are not type declarations,
//!   and a class is rewritten in place under its own name. A
//!   hit is still checked against the item it points at, and a stale one
//!   (the item was replaced by something else) rebuilds the index from
//!   scratch, so a replacement can cost time but never return a wrong item.
//!
//! The answer is therefore exactly what the linear walk returned: the
//! declaration of that kind and name at the highest position (a walk from the
//! end) or at the lowest (a walk from the start).

use std::cell::RefCell;

use smelt_hir::{Class, Interface, Item, Span, Symbol, TypeAlias};

/// Which kind of type declaration an entry names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum DeclarationKind {
    /// `Item::Class`.
    Class,
    /// `Item::Interface`.
    Interface,
    /// `Item::TypeAlias`.
    TypeAlias,
}

impl DeclarationKind {
    /// The kind and name of `item` when it is a type declaration.
    const fn of(item: &Item) -> Option<(Self, Symbol)> {
        match item {
            Item::Class(class) => Some((Self::Class, class.name)),
            Item::Interface(interface) => Some((Self::Interface, interface.name)),
            Item::TypeAlias(alias) => Some((Self::TypeAlias, alias.name)),
            _ => None,
        }
    }
}

/// The classes, interfaces and type aliases of each name among the crate's
/// items.
///
/// Interior mutability: lookups take `&self` (they run under the shared
/// borrows lowering holds on the context), and bringing the index up to date
/// is a cache fill, invisible to callers.
#[derive(Debug, Default, Clone)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "`HirCtx` holds the index and lowering queries it through the context; `pub` here would be an unreachable_pub"
)]
pub(crate) struct TypeDeclarationIndex {
    /// The index proper; see [`IndexState`].
    state: RefCell<IndexState>,
}

/// Which of several same-named declarations of one kind a lookup wants.
#[derive(Clone, Copy, Debug)]
enum Which {
    /// The one at the lowest position.
    First,
    /// The one at the highest position: the one lowered last.
    Latest,
}

/// Where `IndexState::positions` holds the declarations of `kind` named `name`:
/// symbols count from 0, so a table finds them without hashing.
fn place(kind: DeclarationKind, name: Symbol) -> usize {
    let of_name = match kind {
        DeclarationKind::Class => 0,
        DeclarationKind::Interface => 1,
        DeclarationKind::TypeAlias => 2,
    };
    usize::try_from(name.0)
        .unwrap_or(usize::MAX)
        .saturating_mul(3)
        .saturating_add(of_name)
}

/// What [`TypeDeclarationIndex`] has read of `items`.
#[derive(Debug, Default, Clone)]
struct IndexState {
    /// How many leading items have been read.
    read: usize,
    /// At the [`place`] of a kind and name, the positions of its declarations,
    /// ascending: the last is the latest, and the earlier ones are what a
    /// truncation falls back to.
    positions: Vec<Vec<usize>>,
    /// Every indexed declaration in position order, so a truncation removes
    /// exactly the entries past the cut without scanning every name.
    log: Vec<(usize, DeclarationKind, Symbol)>,
}

impl IndexState {
    /// Drop every entry at or past `len`.
    fn forget_from(&mut self, len: usize) {
        while let Some(&(position, kind, name)) = self.log.last() {
            if position < len {
                break;
            }
            self.log.pop();
            if let Some(stack) = self.positions.get_mut(place(kind, name)) {
                stack.pop();
            }
        }
        self.read = self.read.min(len);
    }

    /// Read the items appended since the last call (after dropping what a
    /// shrink of `items` removed).
    fn catch_up(&mut self, items: &[Item]) {
        if items.len() < self.read {
            self.forget_from(items.len());
        }
        for (position, item) in items.iter().enumerate().skip(self.read) {
            if let Some((kind, name)) = DeclarationKind::of(item) {
                let place = place(kind, name);
                if self.positions.len() <= place {
                    self.positions
                        .resize_with(place.saturating_add(1), Vec::new);
                }
                if let Some(stack) = self.positions.get_mut(place) {
                    stack.push(position);
                }
                self.log.push((position, kind, name));
            }
        }
        self.read = items.len();
    }

    /// The positions of every declaration of `kind` named `name`, ascending.
    fn declarations(&self, kind: DeclarationKind, name: Symbol) -> &[usize] {
        self.positions
            .get(place(kind, name))
            .map_or(&[], Vec::as_slice)
    }

    /// The position of the `which` declaration of `kind` named `name`.
    fn position(&self, which: Which, kind: DeclarationKind, name: Symbol) -> Option<usize> {
        let stack = self.declarations(kind, name);
        match which {
            Which::First => stack.first(),
            Which::Latest => stack.last(),
        }
        .copied()
    }
}

impl TypeDeclarationIndex {
    /// `answer` on the index brought up to date with `items`, where `answer`
    /// returns `None` when an entry it read no longer names the item at its
    /// position (the item was replaced in place); the index is then read
    /// again from scratch and asked once more.
    fn answer<R>(&self, items: &[Item], answer: impl Fn(&IndexState) -> Option<R>) -> Option<R> {
        let mut state = self.state.borrow_mut();
        state.catch_up(items);
        if let Some(answered) = answer(&state) {
            return Some(answered);
        }
        *state = IndexState::default();
        state.catch_up(items);
        answer(&state)
    }

    /// Whether the item at `position` is still the declaration of `kind`
    /// named `name` the index recorded there.
    fn still_there(items: &[Item], position: usize, kind: DeclarationKind, name: Symbol) -> bool {
        items
            .get(position)
            .and_then(DeclarationKind::of)
            .is_some_and(|entry| entry == (kind, name))
    }

    /// The position of the `which` declaration of `kind` named `name` in
    /// `items`.
    fn find(
        &self,
        items: &[Item],
        which: Which,
        kind: DeclarationKind,
        name: Symbol,
    ) -> Option<usize> {
        self.answer(items, |state| {
            state
                .position(which, kind, name)
                .map_or(Some(None), |found| {
                    Self::still_there(items, found, kind, name).then_some(Some(found))
                })
        })
        .flatten()
    }

    /// The class named `name` in `items` at position `which`.
    fn class<'items>(
        &self,
        items: &'items [Item],
        which: Which,
        name: Symbol,
    ) -> Option<&'items Class> {
        match items.get(self.find(items, which, DeclarationKind::Class, name)?)? {
            Item::Class(class) => Some(class),
            _ => None,
        }
    }

    /// The latest class named `name` in `items`.
    pub(crate) fn latest_class<'items>(
        &self,
        items: &'items [Item],
        name: Symbol,
    ) -> Option<&'items Class> {
        self.class(items, Which::Latest, name)
    }

    /// The first class named `name` in `items`.
    pub(crate) fn first_class<'items>(
        &self,
        items: &'items [Item],
        name: Symbol,
    ) -> Option<&'items Class> {
        self.class(items, Which::First, name)
    }

    /// Every class and interface named `name` in `items`, in no particular
    /// order.
    pub(crate) fn records_named<'items>(
        &self,
        items: &'items [Item],
        name: Symbol,
    ) -> Vec<&'items Item> {
        self.answer(items, |state| {
            [DeclarationKind::Class, DeclarationKind::Interface]
                .into_iter()
                .flat_map(|kind| {
                    state
                        .declarations(kind, name)
                        .iter()
                        .map(move |position| (kind, *position))
                })
                .map(|(kind, position)| {
                    Self::still_there(items, position, kind, name)
                        .then(|| items.get(position))
                        .flatten()
                })
                .collect::<Option<Vec<_>>>()
        })
        .unwrap_or_default()
    }

    /// Whether `items` declares a class, interface or type alias named `name`.
    pub(crate) fn declares_type_named(&self, items: &[Item], name: Symbol) -> bool {
        [
            DeclarationKind::Class,
            DeclarationKind::Interface,
            DeclarationKind::TypeAlias,
        ]
        .into_iter()
        .any(|kind| self.find(items, Which::Latest, kind, name).is_some())
    }

    /// Whether `items` declares a class, interface or type alias named `name` at
    /// another place than `at`: a declaration lowered before does not count as
    /// another of itself.
    pub(crate) fn declares_type_elsewhere(&self, items: &[Item], name: Symbol, at: Span) -> bool {
        [
            DeclarationKind::Class,
            DeclarationKind::Interface,
            DeclarationKind::TypeAlias,
        ]
        .into_iter()
        .filter_map(|kind| items.get(self.find(items, Which::Latest, kind, name)?))
        .any(|item| match item {
            Item::Class(class) => class.span != at,
            Item::Interface(interface) => interface.span != at,
            Item::TypeAlias(alias) => alias.span != at,
            _ => false,
        })
    }

    /// The latest interface named `name` in `items`.
    pub(crate) fn latest_interface<'items>(
        &self,
        items: &'items [Item],
        name: Symbol,
    ) -> Option<&'items Interface> {
        match items.get(self.find(items, Which::Latest, DeclarationKind::Interface, name)?)? {
            Item::Interface(interface) => Some(interface),
            _ => None,
        }
    }

    /// The latest type alias named `name` in `items`.
    pub(crate) fn latest_type_alias<'items>(
        &self,
        items: &'items [Item],
        name: Symbol,
    ) -> Option<&'items TypeAlias> {
        match items.get(self.find(items, Which::Latest, DeclarationKind::TypeAlias, name)?)? {
            Item::TypeAlias(alias) => Some(alias),
            _ => None,
        }
    }

    /// Whether the latest type declaration named `name` is an alias (`true`)
    /// or an interface (`false`); `None` when `items` declares neither.
    pub(crate) fn latest_is_alias(&self, items: &[Item], name: Symbol) -> Option<bool> {
        let interface = self.find(items, Which::Latest, DeclarationKind::Interface, name);
        let alias = self.find(items, Which::Latest, DeclarationKind::TypeAlias, name);
        match (interface, alias) {
            (None, None) => None,
            (Some(_), None) => Some(false),
            (None, Some(_)) => Some(true),
            (Some(interface), Some(alias)) => Some(alias > interface),
        }
    }

    /// Forget the declarations at or past `len`: `items` was truncated to it.
    pub(crate) fn forget_from(&self, len: usize) {
        self.state.borrow_mut().forget_from(len);
    }
}

#[cfg(test)]
mod tests {
    //! The index answers what the linear walk from the end answered, across
    //! appends, truncation and in-place replacement.

    use super::TypeDeclarationIndex;
    use smelt_hir::{FileId, Interface, Item, Span, Symbol, TypeAlias, TypeId};

    /// An interface named `name`, told apart by `start`.
    fn interface(name: u32, start: u32) -> Item {
        Item::Interface(Interface {
            name: Symbol(name),
            span: Span::new(FileId(0), start, start + 1),
            type_params: Vec::new(),
            extends: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            index: None,
            decode_facts: Vec::new(),
        })
    }

    /// A type alias named `name`.
    fn alias(name: u32) -> Item {
        Item::TypeAlias(TypeAlias {
            name: Symbol(name),
            type_params: Vec::new(),
            ty: TypeId(0),
            span: Span::new(FileId(0), 0, 1),
            decode_facts: None,
        })
    }

    /// The span start of the interface the index returns for `name`.
    fn found(index: &TypeDeclarationIndex, items: &[Item], name: u32) -> Option<u32> {
        index
            .latest_interface(items, Symbol(name))
            .map(|interface| interface.span.start)
    }

    #[test]
    fn the_latest_declaration_wins_and_appends_are_seen() {
        let index = TypeDeclarationIndex::default();
        let mut items = vec![interface(1, 10), alias(2)];
        assert_eq!(found(&index, &items, 1), Some(10));
        items.push(interface(1, 20));
        assert_eq!(found(&index, &items, 1), Some(20));
        assert_eq!(index.latest_is_alias(&items, Symbol(2)), Some(true));
        items.push(interface(2, 30));
        assert_eq!(index.latest_is_alias(&items, Symbol(2)), Some(false));
        assert!(index.latest_type_alias(&items, Symbol(2)).is_some());
        assert_eq!(index.latest_is_alias(&items, Symbol(3)), None);
    }

    #[test]
    fn truncation_falls_back_to_the_earlier_declaration() {
        let index = TypeDeclarationIndex::default();
        let mut items = vec![interface(1, 10), interface(1, 20)];
        assert_eq!(found(&index, &items, 1), Some(20));
        // Told about it, as the speculation rollback does.
        items.truncate(1);
        index.forget_from(1);
        assert_eq!(found(&index, &items, 1), Some(10));
        // Not told: the shorter `items` is noticed on its own.
        items.push(interface(1, 30));
        assert_eq!(found(&index, &items, 1), Some(30));
        items.truncate(1);
        assert_eq!(found(&index, &items, 1), Some(10));
        // Truncated and regrown to the same length, told: the new item wins.
        items.push(alias(9));
        assert_eq!(found(&index, &items, 1), Some(10));
        items.truncate(1);
        index.forget_from(1);
        items.push(interface(1, 40));
        assert_eq!(found(&index, &items, 1), Some(40));
    }

    #[test]
    fn classes_answer_first_and_latest_and_count_as_type_names() {
        let index = TypeDeclarationIndex::default();
        let class = |name: u32, start: u32| {
            Item::Class(Box::new(smelt_hir::Class {
                name: Symbol(name),
                span: Span::new(FileId(0), start, start + 1),
                kind: smelt_hir::ClassKind::Plain,
                type_params: Vec::new(),
                base: None,
                base_args: Vec::new(),
                fields: Vec::new(),
                constructor: None,
                methods: Vec::new(),
                static_methods: Vec::new(),
                abstract_methods: Vec::new(),
                implements: Vec::new(),
                protocols: Vec::new(),
                static_fields: Vec::new(),
                extra_bases: Vec::new(),
                statics_of: None,
                own_methods: Vec::new(),
                descriptors: Vec::new(),
            }))
        };
        let items = vec![class(1, 10), interface(2, 15), class(1, 20)];
        let start =
            |found: Option<&smelt_hir::Class>| found.map(|found_class| found_class.span.start);
        assert_eq!(start(index.first_class(&items, Symbol(1))), Some(10));
        assert_eq!(start(index.latest_class(&items, Symbol(1))), Some(20));
        assert!(index.latest_class(&items, Symbol(2)).is_none());
        assert!(index.declares_type_named(&items, Symbol(1)));
        assert!(index.declares_type_named(&items, Symbol(2)));
        assert!(!index.declares_type_named(&items, Symbol(3)));
        let latest = index
            .latest_class(&items, Symbol(1))
            .map(|found| found.span);
        let first = index.first_class(&items, Symbol(1)).map(|found| found.span);
        let elsewhere = |at| index.declares_type_elsewhere(&items, Symbol(1), at);
        assert_eq!(latest.map(elsewhere), Some(false));
        assert_eq!(first.map(elsewhere), Some(true));
        assert_eq!(index.records_named(&items, Symbol(1)).len(), 2);
        assert_eq!(index.records_named(&items, Symbol(2)).len(), 1);
        assert!(index.records_named(&items, Symbol(3)).is_empty());
    }

    #[test]
    fn an_in_place_replacement_is_never_returned_stale() {
        let index = TypeDeclarationIndex::default();
        let mut items = vec![interface(1, 10), interface(1, 20)];
        assert_eq!(found(&index, &items, 1), Some(20));
        // `upsert_interface`: the same name at the same position.
        if let Some(slot) = items.get_mut(1) {
            *slot = interface(1, 21);
        }
        assert_eq!(found(&index, &items, 1), Some(21));
        // Replaced by another item: the earlier declaration answers.
        if let Some(slot) = items.get_mut(1) {
            *slot = alias(5);
        }
        assert_eq!(found(&index, &items, 1), Some(10));
        assert!(index.latest_type_alias(&items, Symbol(5)).is_some());
    }
}
