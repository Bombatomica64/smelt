// `SmeltSlots`: the insertion-ordered entries behind every Map, Set, dict and record.

// @smelt:item SmeltSlots when slots
/// How many values a removal still closes up by shifting.
//~
//~ Below it a shift costs less than a hole does to every later scan. A field
//~ store keeps no index up to this size, so such a store never holds a hole.
const SMELT_SLOT_SHIFT_LIMIT: usize = 12;

/// How many entries a `Map` or a `Set` searches from the front, without a hash table.
//~
//~ No more than `SMELT_SLOT_SHIFT_LIMIT`, so what is searched has no hole.
#[allow(dead_code)]
const SMELT_SLOT_SCAN_LIMIT: usize = 8;

/// Values in insertion order, each at a position that never changes.
//~
//~ A SLOT is an index into the storage, what a hash index remembers. A
//~ POSITION is what a running loop remembers: the n-th value ever appended is
//~ at position n for as long as it is held, and no later value takes its
//~ position. `for (const [k] of m) m.delete(k)` therefore visits every key,
//~ and a key deleted and added again is visited again, at its new position.
//~
//~ `take` leaves a hole, and the holes close once they outnumber the values
//~ (V8's and CPython's scheme), so a removal costs constant time on average
//~ and the storage stays proportional to the values held. Closing them moves
//~ slots, never positions: `SmeltMovedSlots::runs` says which positions the
//~ slots hold. No loop has to be registered or told.
//~
//~ Until a value is removed, `values` is a plain `Vec` whose slots are its
//~ positions (`SmeltSlotPlaces::Plain`). A small container still is one after
//~ a removal: which positions its slots hold fits in one word
//~ (`SmeltSlotPlaces::Near`).
#[derive(Clone)]
pub struct SmeltSlots<T> {
    values: Vec<T>,
    places: SmeltSlotPlaces<T>,
}

/// The position each slot of a `SmeltSlots` holds.
#[derive(Clone)]
enum SmeltSlotPlaces<T> {
    //~ Slot `n` holds position `n`: no value was ever removed. A state of its
    //~ own, so that a loop asks one question per step (measured: a walk over
    //~ `Near { first: 0, kept: 0 }` takes a fifth longer).
    Plain,
    //~ No slot is a hole. With `kept == 0` the slots hold consecutive
    //~ positions from `first` on. Otherwise bit `i` of `kept` says whether
    //~ position `first + i` is held, the slots being its set bits in order,
    //~ and the highest set bit is the position the next value takes. Bit 0 is
    //~ then set.
    Near { first: usize, kept: u64 },
    Far(Box<SmeltMovedSlots<T>>),
}

/// The places of a `SmeltSlots` with a hole, or whose positions are too far
/// apart for one word.
#[derive(Clone)]
struct SmeltMovedSlots<T> {
    //~ The values while some slot is a hole, `SmeltSlots::values` being empty
    //~ then; empty when there is none. The last slot is never a hole.
    holed: Vec<Option<T>>,
    //~ How many slots of `holed` hold a value.
    live: usize,
    //~ How many holes `holed` starts with: a queue drained from the front
    //~ finds its first value without walking over them.
    leading: usize,
    //~ The slots in order, split where their positions stop being consecutive.
    runs: Vec<SmeltSlotRun>,
    //~ The position the next value appended takes.
    end: usize,
}

/// Consecutive slots holding consecutive positions, up to the next run.
#[derive(Clone, Copy)]
struct SmeltSlotRun { slot: usize, position: usize }

/// How a removal renumbered the remaining slots.
enum SmeltSlotMoves {
    None,
    //~ Every slot after this one moved down by one.
    Shifted(usize),
    //~ The holes closed: the new slot of each old one.
    Closed(Vec<usize>),
}

impl SmeltSlotMoves {
    //~ Whether every slot is where it was.
    const fn is_none(&self) -> bool { matches!(self, Self::None) }
    //~ Where the value of `slot` is now.
    fn of(&self, slot: usize) -> usize { match self { Self::None => slot, Self::Shifted(removed) => slot - usize::from(slot > *removed), Self::Closed(slots) => slots[slot] } }
}

impl<T> SmeltMovedSlots<T> {
    //~ The runs of slots holding `positions`, in order.
    fn runs_of(positions: impl Iterator<Item = usize>) -> Vec<SmeltSlotRun> {
        let mut runs: Vec<SmeltSlotRun> = Vec::new();
        for (slot, position) in positions.enumerate() {
            if runs.last().is_none_or(|run| run.position + (slot - run.slot) != position) { runs.push(SmeltSlotRun { slot, position }); }
        }
        runs
    }
    fn position(&self, slot: usize) -> usize { let run = self.runs[self.runs.partition_point(|run| run.slot <= slot) - 1]; run.position + (slot - run.slot) }
    //~ The first slot at or after `position`, of `count` slots.
    fn slot(&self, position: usize, count: usize) -> usize {
        let next = self.runs.partition_point(|run| run.position <= position);
        let end = self.runs.get(next).map_or(count, |run| run.slot);
        if next == 0 { return end; }
        let run = self.runs[next - 1];
        end.min(run.slot + (position - run.position))
    }
    //~ Forget the slots from `count` on.
    fn truncate(&mut self, count: usize) { while self.runs.last().is_some_and(|run| run.slot >= count) { self.runs.pop(); } }
}

//~ The bits of `kept` for `count` values at consecutive positions.
const fn smelt_dense_slots(count: usize) -> u64 { u64::MAX >> (63 - count) }
//~ The highest bit set in `kept`.
const fn smelt_top_slot(kept: u64) -> usize { 63 - kept.leading_zeros() as usize }
//~ The bit of `kept` that stands for `slot`.
fn smelt_slot_bit(mut kept: u64, slot: usize) -> usize { for _ in 0..slot { kept &= kept - 1; } kept.trailing_zeros() as usize }

impl<T> SmeltSlotPlaces<T> {
    //~ The places of slots that hold the positions `kept` has set, counted from `first`.
    fn near(first: usize, kept: u64) -> Self {
        let leading = kept.trailing_zeros();
        let kept = kept >> leading;
        Self::Near { first: first + leading as usize, kept: if kept & kept.wrapping_add(1) == 0 { 0 } else { kept } }
    }
    //~ The position after the last of `count` values.
    #[inline]
    fn end(&self, count: usize) -> usize { match self { Self::Plain => count, Self::Near { first, kept: 0 } => first + count, Self::Near { first, kept } => first + smelt_top_slot(*kept), Self::Far(moved) => moved.end } }
    fn position(&self, slot: usize) -> usize { match self { Self::Plain => slot, Self::Near { first, kept: 0 } => first + slot, Self::Near { first, kept } => first + smelt_slot_bit(*kept, slot), Self::Far(moved) => moved.position(slot) } }
    //~ Forget `slot`, one of `count` slots without a hole.
    fn forget(&mut self, slot: usize, count: usize) {
        if let Self::Far(moved) = self && slot + 1 == count { moved.truncate(slot); return; }
        if matches!(self, Self::Plain) { *self = Self::Near { first: 0, kept: 0 }; }
        let left = match &*self {
            Self::Near { first, kept } if *kept != 0 || count < 64 => {
                let kept = if *kept == 0 { smelt_dense_slots(count) } else { *kept };
                Self::near(*first, kept & !(1 << smelt_slot_bit(kept, slot)))
            }
            places => {
                let end = places.end(count);
                let positions = || (0..count).filter(|other| *other != slot).map(|other| places.position(other));
                match positions().next() {
                    None => Self::Near { first: end, kept: 0 },
                    Some(first) if end - first < 64 => Self::near(first, positions().fold(1 << (end - first), |kept, position| kept | 1 << (position - first))),
                    Some(_) => Self::Far(Box::new(SmeltMovedSlots { holed: Vec::new(), live: 0, leading: 0, runs: SmeltMovedSlots::<T>::runs_of(positions()), end })),
                }
            }
        };
        *self = left;
    }
    //~ These places written as runs, for `count` slots.
    fn far(&mut self, count: usize) -> &mut SmeltMovedSlots<T> {
        if !matches!(self, Self::Far(_)) {
            let runs = SmeltMovedSlots::<T>::runs_of((0..count).map(|slot| self.position(slot)));
            *self = Self::Far(Box::new(SmeltMovedSlots { holed: Vec::new(), live: 0, leading: 0, runs, end: self.end(count) }));
        }
        match self { Self::Far(moved) => moved, Self::Plain | Self::Near { .. } => unreachable!("the places were just written as runs") }
    }
}

impl<T> SmeltSlots<T> {
    const fn new() -> Self { Self { values: Vec::new(), places: SmeltSlotPlaces::Plain } }
    fn with_capacity(capacity: usize) -> Self { Self { values: Vec::with_capacity(capacity), ..Self::new() } }
    //~ The slots, when one of them is a hole.
    #[inline]
    fn holed(&self) -> Option<&SmeltMovedSlots<T>> { match &self.places { SmeltSlotPlaces::Far(moved) if !moved.holed.is_empty() => Some(moved), _ => None } }
    #[inline]
    fn holed_mut(&mut self) -> Option<&mut SmeltMovedSlots<T>> { match &mut self.places { SmeltSlotPlaces::Far(moved) if !moved.holed.is_empty() => Some(moved), _ => None } }
    //~ How many values are held.
    //~
    //~ Here and below, `values` holding anything says that no slot is a hole,
    //~ so the common case looks at nothing else.
    #[inline]
    fn len(&self) -> usize { match self.values.len() { 0 => self.holed().map_or(0, |moved| moved.live), held => held } }
    #[inline]
    fn is_empty(&self) -> bool { self.len() == 0 }
    //~ How many slots there are, holes included: the slot `push` fills next.
    #[inline]
    fn slot_count(&self) -> usize { match self.values.len() { 0 => self.holed().map_or(0, |moved| moved.holed.len()), held => held } }
    #[inline]
    fn get(&self, slot: usize) -> Option<&T> { match self.values.get(slot) { None => self.holed_value(slot), value => value } }
    #[cold]
    fn holed_value(&self, slot: usize) -> Option<&T> { self.holed()?.holed.get(slot)?.as_ref() }
    #[inline]
    fn get_mut(&mut self, slot: usize) -> Option<&mut T> { if self.values.is_empty() { self.holed_mut()?.holed.get_mut(slot)?.as_mut() } else { self.values.get_mut(slot) } }
    fn last_value(&self) -> Option<&T> { self.get(self.slot_count().checked_sub(1)?) }
    //~ The values in order. Without a hole the second half is empty, and with
    //~ one the first is.
    #[inline]
    fn iter(&self) -> impl Iterator<Item = &T> { self.values.iter().chain(self.holed().into_iter().flat_map(|moved| moved.holed.iter().flatten())) }
    fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        let holed = match &mut self.places { SmeltSlotPlaces::Far(moved) => Some(moved.holed.iter_mut().flatten()), SmeltSlotPlaces::Plain | SmeltSlotPlaces::Near { .. } => None };
        self.values.iter_mut().chain(holed.into_iter().flatten())
    }
    //~ `read` of every value, in order.
    fn collect_with<R>(&self, read: impl FnMut(&T) -> R) -> Vec<R> { match self.holed() { None => self.values.iter().map(read).collect(), Some(moved) => moved.holed.iter().flatten().map(read).collect() } }
    //~ The slot of the first value `matches` accepts.
    #[inline]
    fn find_slot(&self, mut matches: impl FnMut(&T) -> bool) -> Option<usize> { match self.values.iter().position(&mut matches) { None if self.values.is_empty() => self.holed()?.holed.iter().position(|value| value.as_ref().is_some_and(&mut matches)), found => found } }
    fn to_vec(&self) -> Vec<T> where T: Clone { if self.holed().is_none() { self.values.clone() } else { self.iter().cloned().collect() } }
    fn into_vec(self) -> Vec<T> { match self.places { SmeltSlotPlaces::Far(moved) if !moved.holed.is_empty() => moved.holed.into_iter().flatten().collect(), _ => self.values } }

    // @smelt:if wide_stores
    //~ What `read` answers for every value, each in the slot and at the position
    //~ of its own, so a running loop goes on where it was.
    #[allow(dead_code)]
    fn same_places<R>(&self, mut read: impl FnMut(&T) -> R) -> SmeltSlots<R> {
        let places = match &self.places {
            SmeltSlotPlaces::Plain => SmeltSlotPlaces::Plain,
            SmeltSlotPlaces::Near { first, kept } => SmeltSlotPlaces::Near { first: *first, kept: *kept },
            SmeltSlotPlaces::Far(moved) => SmeltSlotPlaces::Far(Box::new(SmeltMovedSlots { holed: moved.holed.iter().map(|value| value.as_ref().map(&mut read)).collect(), live: moved.live, leading: moved.leading, runs: moved.runs.clone(), end: moved.end })),
        };
        SmeltSlots { values: self.values.iter().map(read).collect(), places }
    }
    // @smelt:end
    //~ Append `value`, at the next slot and the next position.
    #[inline]
    fn push(&mut self, value: T) {
        match &mut self.places {
            SmeltSlotPlaces::Plain | SmeltSlotPlaces::Near { kept: 0, .. } => self.values.push(value),
            SmeltSlotPlaces::Near { kept, .. } if *kept >> 63 == 0 => { *kept |= 2 << smelt_top_slot(*kept); self.values.push(value); }
            _ => self.push_far(value),
        }
    }
    fn push_far(&mut self, value: T) {
        let slot = self.slot_count();
        let moved = self.places.far(slot);
        if moved.runs.last().is_none_or(|run| run.position + (slot - run.slot) != moved.end) { moved.runs.push(SmeltSlotRun { slot, position: moved.end }); }
        moved.end += 1;
        if moved.holed.is_empty() { self.values.push(value); } else { moved.holed.push(Some(value)); moved.live += 1; }
    }
    //~ Remove the value of `slot`, which holds one, and say how that
    //~ renumbered the other slots.
    fn take(&mut self, slot: usize) -> (T, SmeltSlotMoves) {
        if self.holed().is_none() {
            let count = self.values.len();
            let last = slot + 1 == count;
            if last || count <= SMELT_SLOT_SHIFT_LIMIT {
                self.places.forget(slot, count);
                return (self.values.remove(slot), if last { SmeltSlotMoves::None } else { SmeltSlotMoves::Shifted(slot) });
            }
            let moved = self.places.far(count);
            moved.holed = ::std::mem::take(&mut self.values).into_iter().map(Some).collect();
            moved.live = count;
            moved.leading = 0;
        }
        let moved = self.holed_mut().expect("the slots have a hole, or are about to");
        let value = moved.holed[slot].take().expect("the slot of an entry holds it");
        moved.live -= 1;
        while moved.holed.last().is_some_and(Option::is_none) { moved.holed.pop(); }
        moved.truncate(moved.holed.len());
        while moved.holed.get(moved.leading).is_some_and(Option::is_none) { moved.leading += 1; }
        let crowded = moved.holed.len() > moved.live * 2;
        (value, if crowded { self.close_holes() } else { SmeltSlotMoves::None })
    }
    //~ Close every hole, keeping each value's position.
    fn close_holes(&mut self) -> SmeltSlotMoves {
        let Some(moved) = self.holed_mut() else { return SmeltSlotMoves::None };
        let mut next = 0;
        let slots = moved.holed.iter().map(|value| { let slot = next; next += usize::from(value.is_some()); slot }).collect::<Vec<_>>();
        moved.runs = SmeltMovedSlots::<T>::runs_of(moved.holed.iter().enumerate().filter(|(_, value)| value.is_some()).map(|(slot, _)| moved.position(slot)));
        let values = ::std::mem::take(&mut moved.holed).into_iter().flatten().collect();
        self.values = values;
        SmeltSlotMoves::Closed(slots)
    }
    //~ These values with `value` put after the leading ones `before` accepts.
    //~ They are numbered afresh, so only an order that is not insertion
    //~ order (JavaScript's own keys, which no loop walks by position) asks
    //~ for it.
    #[allow(dead_code)]
    fn with_inserted(self, value: T, before: impl FnMut(&T) -> bool) -> Self {
        let end = self.end();
        let mut values = self.into_vec();
        values.insert(values.partition_point(before), value);
        let first = end + 1 - values.len();
        Self { values, places: SmeltSlotPlaces::Near { first, kept: 0 } }
    }
    //~ Remove every value. A loop over them goes on with what is added next.
    fn clear(&mut self) {
        self.places = SmeltSlotPlaces::Near { first: self.end(), kept: 0 };
        self.values.clear();
    }

    //~ The position after the last value, the one the next value takes.
    fn end(&self) -> usize { self.places.end(self.values.len()) }
    //~ The position of the first value at or after `from`; `usize::MAX`, which
    //~ no value ever takes, when there is none. So a loop knows it is done from
    //~ the position alone.
    #[inline]
    fn next_position(&self, from: usize) -> usize {
        match &self.places {
            SmeltSlotPlaces::Plain => if from < self.values.len() { from } else { usize::MAX },
            SmeltSlotPlaces::Near { first, kept: 0 } => { let position = from.max(*first); if position - first < self.values.len() { position } else { usize::MAX } }
            SmeltSlotPlaces::Near { first, kept } => {
                let from = from.saturating_sub(*first).min(smelt_top_slot(*kept));
                let bit = from + (kept >> from).trailing_zeros() as usize;
                if bit == smelt_top_slot(*kept) { usize::MAX } else { first + bit }
            }
            SmeltSlotPlaces::Far(moved) => self.next_far_position(moved, from),
        }
    }
    #[cold]
    fn next_far_position(&self, moved: &SmeltMovedSlots<T>, from: usize) -> usize {
        let count = self.slot_count();
        let mut slot = moved.slot(from, count);
        if !moved.holed.is_empty() {
            slot = slot.max(moved.leading);
            while moved.holed.get(slot).is_some_and(Option::is_none) { slot += 1; }
        }
        if slot < count { moved.position(slot) } else { usize::MAX }
    }
    // @smelt:if slot_walk
    //~ The first slot at or after `from` that holds a value; `usize::MAX` when
    //~ there is none. A loop that changes nothing here can step over slots,
    //~ and has no position to work out.
    #[inline]
    fn next_slot(&self, from: usize) -> usize { if from < self.values.len() { from } else if self.values.is_empty() { self.next_holed_slot(from) } else { usize::MAX } }
    #[cold]
    fn next_holed_slot(&self, from: usize) -> usize {
        let Some(moved) = self.holed() else { return usize::MAX };
        let from = from.max(moved.leading);
        moved.holed.iter().skip(from).position(Option::is_some).map_or(usize::MAX, |ahead| from + ahead)
    }
    // @smelt:end
    //~ The value at a position `next_position` answered.
    #[inline]
    fn at(&self, position: usize) -> Option<&T> {
        match &self.places {
            SmeltSlotPlaces::Plain => self.values.get(position),
            SmeltSlotPlaces::Near { first, kept: 0 } => self.values.get(position.checked_sub(*first)?),
            SmeltSlotPlaces::Near { first, kept } => self.values.get((kept & !(u64::MAX << position.checked_sub(*first).filter(|bit| *bit < 64)?)).count_ones() as usize),
            SmeltSlotPlaces::Far(moved) => self.far_value(moved, position),
        }
    }
    #[cold]
    fn far_value(&self, moved: &SmeltMovedSlots<T>, position: usize) -> Option<&T> { self.get(moved.slot(position, self.slot_count())) }
}

impl<T> Default for SmeltSlots<T> { fn default() -> Self { Self::new() } }
impl<T> From<Vec<T>> for SmeltSlots<T> { fn from(values: Vec<T>) -> Self { Self { values, ..Self::new() } } }
impl<T: ::std::fmt::Debug> ::std::fmt::Debug for SmeltSlots<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.debug_list().entries(self.iter()).finish() } }

// @smelt:item-end
