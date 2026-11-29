// Python's memoizing decorators: the store behind `@functools.cache` and
// `@functools.lru_cache`.
//
// A memoized function owns one store, a module-level `thread_local!` cell the
// emitter declares per function (`emitter/py_memo.rs` in smelt-codegen-rust),
// keyed by the call's argument values (one parameter's value, or the tuple of
// several) and holding the function's results. The function's wrapper asks
// `contains`, answers a hit with `hit`, and otherwise calls the undecorated
// body and hands the result to `store`: the store never runs source code, so
// no borrow of the cell is held across the body's (possibly recursive) call.
//
// Both stores hash keys by value, as a Python dict does. Each operation is
// O(1); the bounded store's recency list is the `lru` crate's intrusive one.

// @smelt:item SmeltPyCache when py_memo
/// The store of `@functools.cache` / `@functools.lru_cache(maxsize=None)`:
/// every result the function returned, by its argument values.
#[allow(dead_code)]
struct SmeltPyCache<K, V> {
    /// Each argument tuple's result.
    entries: ::std::collections::HashMap<K, V>,
}

#[allow(dead_code)]
impl<K: ::std::hash::Hash + Eq, V: Clone> SmeltPyCache<K, V> {
    /// An empty store.
    fn new() -> Self {
        Self { entries: ::std::collections::HashMap::new() }
    }

    /// Whether a result for `key` is stored.
    fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// The result stored for `key`, which `contains` has just found.
    fn hit(&self, key: &K) -> V {
        self.entries
            .get(key)
            .map_or_else(|| unreachable!("a memo hit is read right after `contains` found it"), Clone::clone)
    }

    /// Stores the result the function returned for `key`. `CPython`'s
    /// unbounded wrapper sets the key unconditionally, so a result a recursive
    /// call stored for the same key is replaced.
    fn store(&mut self, key: K, value: V) {
        self.entries.insert(key, value);
    }
}

// @smelt:item-end

// @smelt:item SmeltPyLruCache when py_lru_cache
/// The store of `@functools.lru_cache(maxsize=n)`: the `n` most recently used
/// results, by their argument values.
///
/// Recency follows `CPython`'s `bounded_lru_cache_wrapper`: a hit makes its
/// entry the most recently used; a result is stored after the call returns,
/// unless a recursive call already stored one for the same key (that entry
/// and its recency are kept); and storing into a full cache first evicts the
/// least recently used entry.
#[allow(dead_code)]
struct SmeltPyLruCache<K, V> {
    /// The results, in recency order.
    entries: ::lru::LruCache<K, V>,
}

#[allow(dead_code)]
impl<K: ::std::hash::Hash + Eq, V: Clone> SmeltPyLruCache<K, V> {
    /// An empty store keeping at most `maxsize` results (`maxsize > 0`: the
    /// frontend calls a function with no positive bound straight through).
    fn new(maxsize: usize) -> Self {
        let capacity = ::std::num::NonZeroUsize::new(maxsize).unwrap_or(::std::num::NonZeroUsize::MIN);
        Self { entries: ::lru::LruCache::new(capacity) }
    }

    /// Whether a result for `key` is stored. Leaves recency unchanged.
    fn contains(&self, key: &K) -> bool {
        self.entries.contains(key)
    }

    /// The result stored for `key`, which `contains` has just found, now the
    /// most recently used.
    fn hit(&mut self, key: &K) -> V {
        self.entries
            .get(key)
            .map_or_else(|| unreachable!("a memo hit is read right after `contains` found it"), Clone::clone)
    }

    /// Stores the result the function returned for `key`, evicting the least
    /// recently used result when full; keeps the entry a recursive call
    /// already stored for `key`.
    fn store(&mut self, key: K, value: V) {
        if !self.entries.contains(&key) {
            self.entries.put(key, value);
        }
    }
}

// @smelt:item-end

//~ Tests of the two stores' semantics.
#[cfg(test)]
mod py_memo_tests {
    use super::{SmeltPyCache, SmeltPyLruCache};

    /// A hit refreshes recency, so the entry evicted on a full miss is the
    /// least recently used, not the oldest inserted.
    #[test]
    fn lru_hit_refreshes_and_full_miss_evicts_least_recent() {
        let mut cache = SmeltPyLruCache::new(2);
        cache.store(1, "one");
        cache.store(2, "two");
        assert!(cache.contains(&1), "1 was stored");
        assert_eq!(cache.hit(&1), "one", "the stored result");
        cache.store(3, "three");
        assert!(cache.contains(&1), "1 was used last, so it stays");
        assert!(!cache.contains(&2), "2 was least recently used, so it goes");
        assert!(cache.contains(&3), "3 was just stored");
    }

    /// `contains` reads without refreshing.
    #[test]
    fn lru_contains_leaves_recency() {
        let mut cache = SmeltPyLruCache::new(2);
        cache.store(1, 10);
        cache.store(2, 20);
        assert!(cache.contains(&1), "1 was stored");
        cache.store(3, 30);
        assert!(!cache.contains(&1), "a `contains` is not a use");
    }

    /// A result a recursive call stored first is kept by the bounded store and
    /// replaced by the unbounded one, as `CPython`'s two wrappers do.
    #[test]
    fn a_key_stored_during_the_call_is_kept_by_lru_and_replaced_by_cache() {
        let mut lru = SmeltPyLruCache::new(4);
        lru.store("k", 1);
        lru.store("k", 2);
        assert_eq!(lru.hit(&"k"), 1, "the bounded store keeps the first result");
        let mut unbounded = SmeltPyCache::new();
        unbounded.store("k", 1);
        unbounded.store("k", 2);
        assert_eq!(unbounded.hit(&"k"), 2, "the unbounded store sets the key");
    }
}
