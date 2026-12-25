// Loops over a collection that changes while they run.
//
// The specification is ECMA-262's own: a `Map` or `Set` is a list of entries, a
// deletion empties the entry, nothing ever moves, and an iterator is an index
// into that list. The containers here must answer what that list answers, while
// keeping their storage proportional to the entries they hold.

use proptest::prelude::*;
use proptest::test_runner::RngSeed;

/// The list of ECMA-262: one place per entry ever added.
#[derive(Default)]
struct Specified {
    /// The entries, `None` once deleted.
    entries: Vec<Option<(u16, usize)>>,
}

impl Specified {
    /// Where the entry of `key` is.
    fn find(&self, key: u16) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.is_some_and(|(held, _)| held == key))
    }
    /// `map.set(key, value)`.
    fn insert(&mut self, key: u16, value: usize) {
        match self.find(key) {
            Some(place) => self.entries[place] = Some((key, value)),
            None => self.entries.push(Some((key, value))),
        }
    }
    /// The entries held, in order.
    fn held(&self) -> Vec<(u16, usize)> {
        self.entries.iter().flatten().copied().collect()
    }
    /// One step of the iterator at `place`.
    fn step(&self, place: &mut usize) -> Option<(u16, usize)> {
        while let Some(entry) = self.entries.get(*place) {
            *place += 1;
            if entry.is_some() {
                return *entry;
            }
        }
        None
    }
}

/// A container under test, seen as a map from `u16` to `usize`.
trait Walked {
    /// What a deleted entry is stored as elsewhere: whether values are kept.
    const KEEPS_VALUES: bool = true;
    fn insert_entry(&mut self, key: u16, value: usize);
    fn remove_entry(&mut self, key: u16);
    fn clear_entries(&mut self);
    fn held(&self) -> Vec<(u16, usize)>;
    fn has(&self, key: u16) -> bool;
    fn count(&self) -> usize;
    /// How many slots the storage has.
    fn slots(&self) -> usize;
    fn next(&self, from: usize) -> usize;
    fn read(&self, position: usize) -> Option<(u16, usize)>;
    /// The same two steps by slot, for a loop that writes nothing.
    fn next_slot(&self, from: usize) -> usize;
    fn read_slot(&self, slot: usize) -> Option<(u16, usize)>;
}

/// A key no container treats as an array index.
fn name(key: u16) -> JsString {
    JsString::from(format!("k{key}"))
}

/// The number in a [`name`].
fn number(name: &JsString) -> u16 {
    name.to_string()
        .trim_start_matches('k')
        .parse()
        .unwrap_or(u16::MAX)
}

impl Walked for SmeltJsMap<f64, usize> {
    fn insert_entry(&mut self, key: u16, value: usize) {
        self.insert(f64::from(key), value);
    }
    fn remove_entry(&mut self, key: u16) {
        self.remove(&f64::from(key));
    }
    fn clear_entries(&mut self) {
        self.clear();
    }
    fn held(&self) -> Vec<(u16, usize)> {
        self.iter()
            .map(|(key, value)| (key as u16, value))
            .collect()
    }
    fn has(&self, key: u16) -> bool {
        self.contains_key(&f64::from(key))
    }
    fn count(&self) -> usize {
        self.len()
    }
    fn slots(&self) -> usize {
        self.store.borrow().entries.slot_count()
    }
    fn next(&self, from: usize) -> usize {
        self.smelt_next_position(from)
    }
    fn read(&self, position: usize) -> Option<(u16, usize)> {
        self.smelt_entry_at(position)
            .map(|(key, value)| (key as u16, value))
    }
    fn next_slot(&self, from: usize) -> usize {
        self.smelt_next_slot(from)
    }
    fn read_slot(&self, slot: usize) -> Option<(u16, usize)> {
        self.smelt_entry_in(slot)
            .map(|(key, value)| (key as u16, value))
    }
}

impl Walked for SmeltJsMap<JsString, usize> {
    fn insert_entry(&mut self, key: u16, value: usize) {
        self.insert(name(key), value);
    }
    fn remove_entry(&mut self, key: u16) {
        self.remove(&name(key));
    }
    fn clear_entries(&mut self) {
        self.clear();
    }
    fn held(&self) -> Vec<(u16, usize)> {
        self.iter()
            .map(|(key, value)| (number(&key), value))
            .collect()
    }
    fn has(&self, key: u16) -> bool {
        self.contains_key(&name(key))
    }
    fn count(&self) -> usize {
        self.len()
    }
    fn slots(&self) -> usize {
        self.store.borrow().entries.slot_count()
    }
    fn next(&self, from: usize) -> usize {
        self.smelt_next_position(from)
    }
    fn read(&self, position: usize) -> Option<(u16, usize)> {
        self.smelt_entry_at(position)
            .map(|(key, value)| (number(&key), value))
    }
    fn next_slot(&self, from: usize) -> usize {
        self.smelt_next_slot(from)
    }
    fn read_slot(&self, slot: usize) -> Option<(u16, usize)> {
        self.smelt_entry_in(slot)
            .map(|(key, value)| (number(&key), value))
    }
}

impl Walked for SmeltJsSet<f64> {
    const KEEPS_VALUES: bool = false;
    fn insert_entry(&mut self, key: u16, _value: usize) {
        self.insert(f64::from(key));
    }
    fn remove_entry(&mut self, key: u16) {
        self.remove(&f64::from(key));
    }
    fn clear_entries(&mut self) {
        self.clear();
    }
    fn held(&self) -> Vec<(u16, usize)> {
        self.iter().map(|key| (key as u16, 0)).collect()
    }
    fn has(&self, key: u16) -> bool {
        self.contains(&f64::from(key))
    }
    fn count(&self) -> usize {
        self.len()
    }
    fn slots(&self) -> usize {
        self.store.borrow().entries.slot_count()
    }
    fn next(&self, from: usize) -> usize {
        self.smelt_next_position(from)
    }
    fn read(&self, position: usize) -> Option<(u16, usize)> {
        self.smelt_member_at(position).map(|key| (key as u16, 0))
    }
    fn next_slot(&self, from: usize) -> usize {
        self.smelt_next_slot(from)
    }
    fn read_slot(&self, slot: usize) -> Option<(u16, usize)> {
        self.smelt_member_in(slot).map(|key| (key as u16, 0))
    }
}

impl Walked for SmeltPrimSet<u16> {
    const KEEPS_VALUES: bool = false;
    fn insert_entry(&mut self, key: u16, _value: usize) {
        self.insert(key);
    }
    fn remove_entry(&mut self, key: u16) {
        self.remove(&key);
    }
    fn clear_entries(&mut self) {
        self.clear();
    }
    fn held(&self) -> Vec<(u16, usize)> {
        self.iter().map(|key| (key, 0)).collect()
    }
    fn has(&self, key: u16) -> bool {
        self.contains(&key)
    }
    fn count(&self) -> usize {
        self.len()
    }
    fn slots(&self) -> usize {
        self.store.borrow().entries.slot_count()
    }
    fn next(&self, from: usize) -> usize {
        self.smelt_next_position(from)
    }
    fn read(&self, position: usize) -> Option<(u16, usize)> {
        self.smelt_member_at(position).map(|key| (key, 0))
    }
    fn next_slot(&self, from: usize) -> usize {
        self.smelt_next_slot(from)
    }
    fn read_slot(&self, slot: usize) -> Option<(u16, usize)> {
        self.smelt_member_in(slot).map(|key| (key, 0))
    }
}

impl Walked for SmeltRecord<JsString, usize> {
    fn insert_entry(&mut self, key: u16, value: usize) {
        self.insert(name(key), value);
    }
    fn remove_entry(&mut self, key: u16) {
        self.remove(&name(key));
    }
    // A record's `clear` starts its positions again, as a Python `dict`'s does.
    fn clear_entries(&mut self) {
        for (key, _) in self.iter() {
            self.remove(&key);
        }
    }
    fn held(&self) -> Vec<(u16, usize)> {
        self.iter()
            .map(|(key, value)| (number(&key), value))
            .collect()
    }
    fn has(&self, key: u16) -> bool {
        self.contains_key(&name(key))
    }
    fn count(&self) -> usize {
        self.len()
    }
    fn slots(&self) -> usize {
        self.store.borrow().entries.slot_count()
    }
    fn next(&self, from: usize) -> usize {
        self.smelt_next_position(from)
    }
    fn read(&self, position: usize) -> Option<(u16, usize)> {
        self.smelt_entry_at(position)
            .map(|(key, value)| (number(&key), value))
    }
    fn next_slot(&self, from: usize) -> usize {
        self.smelt_next_slot(from)
    }
    fn read_slot(&self, slot: usize) -> Option<(u16, usize)> {
        self.smelt_entry_in(slot)
            .map(|(key, value)| (number(&key), value))
    }
}

/// One thing a program does between two steps of its loops.
#[derive(Debug, Clone, Copy)]
enum Action {
    /// Add or replace an entry.
    Insert(u16),
    /// Delete one by key.
    Remove(u16),
    /// Delete the entry a loop is at.
    RemoveVisited(usize),
    /// Delete every entry.
    Clear,
    /// Begin a loop, in one of the places for one.
    Begin(usize),
    /// Take a step of a loop.
    Step(usize),
}

/// How many loops run at once.
const LOOPS: usize = 3;

/// Actions over few keys, so entries go away and come back, or over many, so
/// the storage grows past what is searched without an index.
fn actions() -> impl Strategy<Value = Vec<Action>> {
    prop::sample::select(vec![6_u16, 30, 200]).prop_flat_map(|keys| {
        prop::collection::vec(
            prop_oneof![
                6 => (0..keys).prop_map(Action::Insert),
                4 => (0..keys).prop_map(Action::Remove),
                4 => (0..LOOPS).prop_map(Action::RemoveVisited),
                1 => Just(Action::Clear),
                1 => (0..LOOPS).prop_map(Action::Begin),
                8 => (0..LOOPS).prop_map(Action::Step),
            ],
            1..400,
        )
    })
}

/// `walked` holds what `specified` says after `action`, in bounded storage.
fn check_entries<W: Walked>(
    walked: &W,
    specified: &Specified,
    action: &Action,
    turn: usize,
) -> Result<(), TestCaseError> {
    let held = specified.held();
    prop_assert_eq!(walked.count(), held.len(), "the size at turn {}", turn);
    prop_assert!(
        walked.slots() <= 2 * held.len(),
        "{} slots for {} entries",
        walked.slots(),
        held.len()
    );
    if let Action::Insert(key) | Action::Remove(key) = *action {
        prop_assert_eq!(
            walked.has(key),
            specified.find(key).is_some(),
            "key {} at turn {}",
            key,
            turn
        );
    }
    prop_assert_eq!(walked.held(), &held[..], "the entries at turn {}", turn);
    let mut slot = walked.next_slot(0);
    let mut stepped = Vec::new();
    while slot != usize::MAX {
        stepped.extend(walked.read_slot(slot));
        slot = walked.next_slot(slot + 1);
    }
    prop_assert_eq!(stepped, held, "a walk by slot at turn {}", turn);
    Ok(())
}

/// Runs `actions` on `walked` and on the list of the specification.
fn check<W: Walked>(mut walked: W, actions: &[Action]) -> Result<(), TestCaseError> {
    let mut specified = Specified::default();
    // Each loop: its place in the list, its position here, what it is at.
    let mut loops = [(0_usize, 0_usize, None); LOOPS];
    for (turn, action) in actions.iter().enumerate() {
        let value = if W::KEEPS_VALUES { turn } else { 0 };
        let removed = match *action {
            Action::Remove(key) => Some(key),
            Action::RemoveVisited(index) => loops[index].2,
            _ => None,
        };
        if let Some(key) = removed {
            walked.remove_entry(key);
            if let Some(place) = specified.find(key) {
                specified.entries[place] = None;
            }
        }
        match *action {
            Action::Insert(key) => {
                walked.insert_entry(key, value);
                specified.insert(key, value);
            }
            Action::Clear => {
                walked.clear_entries();
                specified.entries.fill(None);
            }
            Action::Begin(index) => loops[index] = (0, 0, None),
            Action::Step(index) => {
                let (place, from, at) = &mut loops[index];
                let expected = specified.step(place);
                let position = walked.next(*from);
                let found = if position == usize::MAX {
                    None
                } else {
                    walked.read(position)
                };
                prop_assert_eq!(found, expected, "step of loop {} at turn {}", index, turn);
                if found.is_some() {
                    *from = position + 1;
                }
                *at = found.map(|(key, _)| key);
            }
            Action::Remove(_) | Action::RemoveVisited(_) => {}
        }
        check_entries(&walked, &specified, action, turn)?;
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, rng_seed: RngSeed::Fixed(0x5e17), failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn a_number_map_walks_as_specified(actions in actions()) { check(SmeltJsMap::<f64, usize>::new(), &actions)?; }
    #[test]
    fn a_string_map_walks_as_specified(actions in actions()) { check(SmeltJsMap::<JsString, usize>::new(), &actions)?; }
    #[test]
    fn a_set_walks_as_specified(actions in actions()) { check(SmeltJsSet::<f64>::new(), &actions)?; }
    #[test]
    fn a_primitive_set_walks_as_specified(actions in actions()) { check(SmeltPrimSet::<u16>::new(), &actions)?; }
    #[test]
    fn a_record_walks_as_specified(actions in actions()) { check(SmeltRecord::<JsString, usize>::new(), &actions)?; }
}

/// A queue keeps a few entries while millions pass through it: its storage, and
/// what remembers the positions, stay as small as the queue.
#[test]
fn a_queue_stays_small() {
    let mut queue: SmeltJsMap<f64, usize> = SmeltJsMap::new();
    for turn in 0..100_000_usize {
        queue.insert(turn as f64, turn);
        if turn >= 100 {
            queue.remove(&((turn - 100) as f64));
        }
    }
    let store = queue.store.borrow();
    let runs = match &store.entries.places {
        SmeltSlotPlaces::Far(moved) => moved.runs.len(),
        SmeltSlotPlaces::Plain | SmeltSlotPlaces::Near { .. } => 0,
    };
    assert_eq!(store.entries.len(), 100, "the queue holds the last hundred");
    assert!(
        store.entries.slot_count() <= 200 && runs <= 200,
        "{} slots, {runs} runs",
        store.entries.slot_count()
    );
}

/// `CPython` 3.14's answers at a step of a loop over a `dict` and a `set`.
#[test]
fn a_python_walk_raises_when_the_size_changed() {
    let step = |set, next, len, seen| {
        smelt_py_next_position(set, next, len, 3, seen).map_err(|error| error.to_string())
    };
    assert_eq!(step(false, 2, 3, 2), Ok(2), "same size: go on");
    assert_eq!(
        step(false, usize::MAX, 3, 3),
        Ok(usize::MAX),
        "nothing left: stop"
    );
    assert_eq!(
        step(false, 4, 3, 3),
        Err("dictionary keys changed during iteration".to_owned())
    );
    assert_eq!(
        step(true, 4, 3, 3),
        Ok(usize::MAX),
        "a set stops after its members"
    );
    assert_eq!(
        step(false, usize::MAX, 2, 3),
        Err("dictionary changed size during iteration".to_owned()),
        "also at the end"
    );
    assert_eq!(
        step(true, 2, 4, 2),
        Err("Set changed size during iteration".to_owned())
    );
}
