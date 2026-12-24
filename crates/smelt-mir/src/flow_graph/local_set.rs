//! A set of the locals of one body.

use crate::LocalId;

/// A set of locals, one bit per local id.
///
/// The dataflow analyses hold one or two of these per block or program point
/// and copy them along every edge, so the representation decides their cost: a
/// hash set makes each copy as long as the body's locals are many, a bit set
/// makes it a few words.
#[derive(Debug, Clone, Default)]
pub struct LocalSet {
    /// Bit `id % 64` of word `id / 64` is set when local `id` is in the set.
    words: Vec<u64>,
}

impl LocalSet {
    /// The empty set, with room for the first `count` locals.
    pub(crate) fn with_room(count: usize) -> Self {
        Self {
            words: vec![0; count.div_ceil(64)],
        }
    }

    /// Every local of a body of `count` locals.
    #[must_use]
    pub fn all(count: usize) -> Self {
        Self {
            words: vec![u64::MAX; count.div_ceil(64)],
        }
    }

    /// The word and bit of `local`.
    fn position(local: LocalId) -> (usize, u64) {
        let index = local.index();
        (index >> 6, 1_u64 << (index & 63))
    }

    /// Whether `local` is in the set.
    #[must_use]
    pub fn contains(&self, local: LocalId) -> bool {
        let (word, bit) = Self::position(local);
        self.words.get(word).is_some_and(|found| found & bit != 0)
    }

    /// Adds `local`.
    pub fn insert(&mut self, local: LocalId) {
        let (word, bit) = Self::position(local);
        if self.words.len() <= word {
            self.words.resize(word.saturating_add(1), 0);
        }
        if let Some(found) = self.words.get_mut(word) {
            *found |= bit;
        }
    }

    /// Takes `local` out.
    pub fn remove(&mut self, local: LocalId) {
        let (word, bit) = Self::position(local);
        if let Some(found) = self.words.get_mut(word) {
            *found &= !bit;
        }
    }

    /// Adds every local `other` holds; answers whether any was new.
    pub fn union(&mut self, other: &Self) -> bool {
        self.union_without(other, &Self::default())
    }

    /// Adds the locals of `other` that are not in `removed`; answers whether
    /// any was new.
    pub(crate) fn union_without(&mut self, other: &Self, removed: &Self) -> bool {
        if self.words.len() < other.words.len() {
            self.words.resize(other.words.len(), 0);
        }
        let mut changed = false;
        for (index, (word, incoming)) in self.words.iter_mut().zip(&other.words).enumerate() {
            let joined = *word | (incoming & !removed.word(index));
            changed |= joined != *word;
            *word = joined;
        }
        changed
    }

    /// Keeps only the locals `other` also holds; answers whether any was dropped.
    pub(crate) fn intersect(&mut self, other: &Self) -> bool {
        let mut changed = false;
        for (index, word) in self.words.iter_mut().enumerate() {
            let kept = *word & other.word(index);
            changed |= kept != *word;
            *word = kept;
        }
        changed
    }

    /// The word at `index`, empty past the last one.
    fn word(&self, index: usize) -> u64 {
        self.words.get(index).copied().unwrap_or(0)
    }
}

impl PartialEq for LocalSet {
    /// The same locals, whatever trailing empty words either holds.
    fn eq(&self, other: &Self) -> bool {
        let longest = self.words.len().max(other.words.len());
        (0..longest).all(|index| self.word(index) == other.word(index))
    }
}

impl Eq for LocalSet {}
