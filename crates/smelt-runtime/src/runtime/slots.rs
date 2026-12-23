// `SmeltSlots`: the insertion-ordered entries behind every Map, Set, dict and record.

// @smelt:item SmeltSlots when slots
/// How many values a removal still closes up by shifting.
//~
//~ Below it a shift costs less than a hole does to every later scan. A field
//~ store keeps no index up to this size, so such a store never holds a hole.
const SMELT_SLOT_SHIFT_LIMIT: usize = 12;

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
//~ `moved` is `None` until the first removal: until then slot and position
//~ are one number, and `values` is a plain `Vec` read as one.
#[derive(Clone)]
pub struct SmeltSlots<T> {
    values: Vec<T>,
    moved: Option<Box<SmeltMovedSlots<T>>>,
}

/// What a `SmeltSlots` some value was removed from also keeps.
#[derive(Clone)]
struct SmeltMovedSlots<T> {
    //~ The values while some slot is a hole; empty when there is none, and
    //~ then `SmeltSlots::values` holds them. The last slot is never a hole.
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
            if !runs.last().is_some_and(|run| run.position + (slot - run.slot) == position) { runs.push(SmeltSlotRun { slot, position }); }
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

impl<T> SmeltSlots<T> {
    const fn new() -> Self { Self { values: Vec::new(), moved: None } }
    fn with_capacity(capacity: usize) -> Self { Self { values: Vec::with_capacity(capacity), moved: None } }
    //~ The slots, when one of them is a hole.
    #[inline]
    fn holed(&self) -> Option<&SmeltMovedSlots<T>> { self.moved.as_deref().filter(|moved| !moved.holed.is_empty()) }
    //~ How many values are held.
    #[inline]
    fn len(&self) -> usize { self.holed().map_or(self.values.len(), |moved| moved.live) }
    #[inline]
    fn is_empty(&self) -> bool { self.len() == 0 }
    //~ How many slots there are, holes included: the slot `push` fills next.
    #[inline]
    fn slot_count(&self) -> usize { self.holed().map_or(self.values.len(), |moved| moved.holed.len()) }
    #[inline]
    fn get(&self, slot: usize) -> Option<&T> { match self.holed() { None => self.values.get(slot), Some(moved) => moved.holed.get(slot)?.as_ref() } }
    #[inline]
    fn get_mut(&mut self, slot: usize) -> Option<&mut T> { match &mut self.moved { Some(moved) if !moved.holed.is_empty() => moved.holed.get_mut(slot)?.as_mut(), _ => self.values.get_mut(slot) } }
    fn last_value(&self) -> Option<&T> { self.get(self.slot_count().checked_sub(1)?) }
    //~ The values in order. Without a hole the second half is empty, and with
    //~ one the first is.
    #[inline]
    fn iter(&self) -> impl Iterator<Item = &T> { self.values.iter().chain(self.moved.iter().flat_map(|moved| moved.holed.iter().flatten())) }
    fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> { self.values.iter_mut().chain(self.moved.iter_mut().flat_map(|moved| moved.holed.iter_mut().flatten())) }
    //~ The slot of the first value `matches` accepts.
    #[inline]
    fn find_slot(&self, mut matches: impl FnMut(&T) -> bool) -> Option<usize> { match self.holed() { None => self.values.iter().position(matches), Some(moved) => moved.holed.iter().position(|value| value.as_ref().is_some_and(&mut matches)) } }
    fn to_vec(&self) -> Vec<T> where T: Clone { if self.holed().is_none() { self.values.clone() } else { self.iter().cloned().collect() } }
    fn into_vec(self) -> Vec<T> { match self.moved { Some(moved) if !moved.holed.is_empty() => moved.holed.into_iter().flatten().collect(), _ => self.values } }

    //~ Append `value`, at the next slot and the next position.
    #[inline]
    fn push(&mut self, value: T) {
        let slot = self.slot_count();
        let Some(moved) = &mut self.moved else { self.values.push(value); return };
        if !moved.runs.last().is_some_and(|run| run.position + (slot - run.slot) == moved.end) { moved.runs.push(SmeltSlotRun { slot, position: moved.end }); }
        moved.end += 1;
        if moved.holed.is_empty() { self.values.push(value); } else { moved.holed.push(Some(value)); moved.live += 1; }
    }
    //~ Remove the value of `slot`, which holds one, and say how that
    //~ renumbered the other slots.
    fn take(&mut self, slot: usize) -> (T, SmeltSlotMoves) {
        let count = self.values.len();
        let moved = self.moved.get_or_insert_with(|| Box::new(SmeltMovedSlots { holed: Vec::new(), live: 0, leading: 0, runs: vec![SmeltSlotRun { slot: 0, position: 0 }], end: count }));
        if moved.holed.is_empty() {
            if slot + 1 == count || count <= SMELT_SLOT_SHIFT_LIMIT {
                if slot + 1 == count { moved.truncate(slot); } else { moved.runs = SmeltMovedSlots::<T>::runs_of((0..count).filter(|kept| *kept != slot).map(|kept| moved.position(kept))); }
                return (self.values.remove(slot), if slot + 1 == count { SmeltSlotMoves::None } else { SmeltSlotMoves::Shifted(slot) });
            }
            moved.holed = ::std::mem::take(&mut self.values).into_iter().map(Some).collect();
            moved.live = count;
            moved.leading = 0;
        }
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
        let Some(moved) = self.moved.as_deref_mut().filter(|moved| !moved.holed.is_empty()) else { return SmeltSlotMoves::None };
        let mut next = 0;
        let slots = moved.holed.iter().map(|value| { let slot = next; next += usize::from(value.is_some()); slot }).collect::<Vec<_>>();
        moved.runs = SmeltMovedSlots::<T>::runs_of(moved.holed.iter().enumerate().filter(|(_, value)| value.is_some()).map(|(slot, _)| moved.position(slot)));
        self.values = ::std::mem::take(&mut moved.holed).into_iter().flatten().collect();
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
        let moved = (end >= values.len()).then(|| Box::new(SmeltMovedSlots { holed: Vec::new(), live: 0, leading: 0, runs: vec![SmeltSlotRun { slot: 0, position: end + 1 - values.len() }], end: end + 1 }));
        Self { values, moved }
    }
    //~ Remove every value. A loop over them goes on with what is added next.
    fn clear(&mut self) {
        let end = self.end();
        self.values.clear();
        if end != 0 { self.moved = Some(Box::new(SmeltMovedSlots { holed: Vec::new(), live: 0, leading: 0, runs: Vec::new(), end })); }
    }

    //~ The position after the last value: the bound of a loop over the
    //~ values, read again at every step.
    #[inline]
    fn end(&self) -> usize { self.moved.as_ref().map_or(self.values.len(), |moved| moved.end) }
    //~ The position of the first value at or after `from`, else `end()`.
    #[inline]
    fn next_position(&self, from: usize) -> usize {
        let Some(moved) = &self.moved else { return from.min(self.values.len()) };
        let count = self.slot_count();
        let mut slot = moved.slot(from, count);
        if !moved.holed.is_empty() {
            slot = slot.max(moved.leading);
            while moved.holed.get(slot).is_some_and(Option::is_none) { slot += 1; }
        }
        if slot < count { moved.position(slot) } else { moved.end }
    }
    //~ The value at a position `next_position` answered.
    #[inline]
    fn at(&self, position: usize) -> Option<&T> { self.get(self.moved.as_ref().map_or(position, |moved| moved.slot(position, self.slot_count()))) }
}

impl<T> Default for SmeltSlots<T> { fn default() -> Self { Self::new() } }
impl<T> From<Vec<T>> for SmeltSlots<T> { fn from(values: Vec<T>) -> Self { Self { values, moved: None } } }
impl<T: ::std::fmt::Debug> ::std::fmt::Debug for SmeltSlots<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.debug_list().entries(self.iter()).finish() } }

// @smelt:item-end
