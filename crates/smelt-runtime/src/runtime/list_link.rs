// One JavaScript array seen at several element types.

// @smelt:item smelt_list_sync when linked_lists
//~ A list at a slot of another element type (`fill(nums as unknown[])`, a
//~ `{ a: number }[]` at `items: Record<string, number>[]`, the `T[]` parameter
//~ of a generic function whose `T` stays erased) is the SAME array there.
//~
//~ A `SmeltList<S>` and a `SmeltList<D>` cannot share one `Vec`. The conversion
//~ links the two buffers instead: the new list takes the source's identity and
//~ a buffer of its elements converted, and each buffer gets an end of the link
//~ in a table, which records which side wrote last. A side that is read or
//~ written after the OTHER side was mutably borrowed first pulls the other's
//~ elements across, so a write through either handle (`push`, `pop`, `splice`,
//~ `sort`, `length = n`, an index store) is read through the other however long
//~ both live. Reads after reads cost nothing; only the first access after a
//~ write on the other side converts the elements. An index store or a push
//~ spelled `set_index`/`push_item` copies just that one element across
//~ (`smelt_list_mirror`).
//~
//~ One array can be seen at more than two element types (`{ a: number }[]`,
//~ then `Record<string, number>[]`, then `unknown[]`). Each view is linked to
//~ the list it was made from, so the views of an array form a tree, and a view
//~ that is brought up to date first brings up to date the one between it and
//~ the last write. A buffer with two links or more is KEPT by the table: the
//~ views on either side of it still meet when its own last list is gone.
//~
//~ A side holding writes the other has not pulled yet is HELD by the link (a
//~ strong handle on its buffer), so dropping its last list (a callee returning
//~ after `xs.reverse()` on its parameter) loses nothing: a later list operation
//~ of the program sees that the held side has no list left, pulls its writes
//~ into the other side, and lets the buffer go (`smelt_list_release_orphans`).
//~
//~ Cost: every end holds `Weak`s of both buffers, so a buffer with no weak
//~ handle is not linked and its accesses skip the table. A link one of whose
//~ sides is gone is over: the other side's next access drops it, and so does
//~ the sweep a new link runs once the table has doubled. The orphan check runs
//~ once per as many list operations as there are held buffers. All three are
//~ O(1) amortized, however many lists are linked at once.
//~
//~ The table keys are buffer addresses. Each end holds `Weak` handles on both
//~ buffers, which keeps their allocations (so the addresses) from being reused
//~ while the end exists.

//~ How bringing one side of a link up to date went.
#[allow(dead_code)]
enum SmeltListStep {
    //~ In step.
    Done,
    //~ A borrow is outstanding: stay out of step, and try again on the next access.
    Busy,
    //~ A buffer is gone: the link is over.
    Gone,
    //~ The other side holds a value this side's element cannot hold: the error this side's next use throws.
    Foreign(SmeltPanic),
}

//~ What an access does to a buffer, each including the ones before it.
#[derive(Clone, Copy)]
enum SmeltListAccess { Read = 0, Append = 2, Write = 3 }

//~ One buffer's end of a link.
struct SmeltListLinkEnd {
    //~ The side that wrote last since the two were in step (0: neither).
    state: ::std::rc::Rc<::std::cell::Cell<u8>>,
    //~ How many elements, from the first, are still in step: a side that was only
    //~ appended to since is brought up to date by the elements past them.
    kept: ::std::rc::Rc<::std::cell::Cell<usize>>,
    //~ The length of this side's buffer.
    length: ::std::rc::Rc<dyn Fn() -> usize>,
    //~ This end's side, 1 or 2.
    side: u8,
    //~ The other end's buffer address.
    other: usize,
    //~ This end's own buffer.
    own: ::std::rc::Weak<dyn ::std::any::Any>,
    //~ The other end's buffer.
    across: ::std::rc::Weak<dyn ::std::any::Any>,
    //~ A strong handle on this end's buffer while it holds writes the other
    //~ side has not pulled (see the item comment).
    held: ::std::cell::RefCell<Option<::std::rc::Rc<dyn ::std::any::Any>>>,
    //~ Whether the other side refused this held side's writes (a value its
    //~ element cannot hold) since the last of them: pulling them again would
    //~ convert the whole buffer to the same answer.
    refused: ::std::cell::Cell<bool>,
    //~ Copy this side's element `index` (`usize::MAX`: none) and any change of
    //~ length to the other side. The O(1) path of an index store or a push, so
    //~ a loop alternating between the two handles never converts the whole list.
    mirror: ::std::rc::Rc<dyn Fn(usize) -> SmeltListStep>,
    //~ Refresh this side's buffer from the other's.
    pull: ::std::rc::Rc<dyn Fn(usize) -> SmeltListStep>,
}
impl SmeltListLinkEnd {
    //~ Whether one side has no buffer left, so nothing needs keeping in step.
    //~ Writes the live side has not pulled keep the other side's buffer (`held`).
    fn is_over(&self) -> bool { self.own.strong_count() == 0 || self.across.strong_count() == 0 }
    //~ Whether the other side wrote last, so this one is out of date.
    fn is_behind(&self) -> bool { let last = self.state.get(); last != 0 && last != self.side }
}

//~ The links of one buffer.
#[derive(Default)]
struct SmeltListLinks {
    //~ Its end of each.
    ends: Vec<::std::rc::Rc<SmeltListLinkEnd>>,
    //~ The buffer itself while two links or more meet in it.
    kept: Option<::std::rc::Rc<dyn ::std::any::Any>>,
}
impl SmeltListLinks {
    //~ Whether only the table still has a handle on the buffer.
    fn is_orphan(&self, buffer: &::std::rc::Rc<dyn ::std::any::Any>) -> bool { ::std::rc::Rc::strong_count(buffer) == usize::from(self.kept.is_some()) + self.ends.iter().filter(|end| end.held.borrow().is_some()).count() }
}

//~ The table's keys are addresses, already spread out: one multiplication hashes one.
#[derive(Clone, Copy, Default)]
struct SmeltLinkHasher(u64);
impl ::std::hash::Hasher for SmeltLinkHasher {
    fn finish(&self) -> u64 { self.0 }
    fn write(&mut self, bytes: &[u8]) { for byte in bytes { self.write_usize(usize::from(*byte)); } }
    fn write_usize(&mut self, value: usize) { self.0 = (self.0 ^ value as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29); }
}
type SmeltListLinkTable = ::std::collections::HashMap<usize, SmeltListLinks, ::std::hash::BuildHasherDefault<SmeltLinkHasher>>;

thread_local! {
    //~ Every linked buffer, by address.
    static SMELT_LIST_LINKS: ::std::cell::RefCell<SmeltListLinkTable> = ::std::cell::RefCell::new(SmeltListLinkTable::default());
    //~ The table size at which making a link sweeps the links that are over.
    static SMELT_LIST_SWEEP_AT: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(16) };
    //~ The held ends (`SmeltListLinkEnd::held`), each as its buffer's address
    //~ and the other's, and their number: with none, no list can be orphaned.
    static SMELT_LIST_HELD: ::std::cell::RefCell<::std::collections::HashSet<(usize, usize), ::std::hash::BuildHasherDefault<SmeltLinkHasher>>> = ::std::cell::RefCell::new(::std::collections::HashSet::default());
    static SMELT_LIST_HELD_COUNT: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(0) };
    //~ List operations since the held ends were last checked for orphans.
    static SMELT_LIST_HELD_AGE: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(0) };
    //~ Buffers known to be up to date (and, with the lowest bit of the second
    //~ field, to be recorded as written) while the count of link changes is
    //~ still the one noted: their next access need not ask the table.
    static SMELT_LIST_CHANGES: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(1) };
    static SMELT_LIST_SETTLED: [::std::cell::Cell<(usize, usize)>; 16] = const { [const { ::std::cell::Cell::new((0, 0)) }; 16] };
}

/// Forget which buffers are up to date: a link was made, dropped, written across or pulled.
fn smelt_list_changed() { SMELT_LIST_CHANGES.with(|changes| changes.set(changes.get().wrapping_add(1))); }

/// The key of the buffer `values` in the link table.
fn smelt_list_address<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>) -> usize { ::std::rc::Rc::as_ptr(values).cast::<()>() as usize }

/// Bring the buffer `values` up to date with the lists it is linked to, and
/// record a write through it (`write`).
#[inline]
fn smelt_list_sync<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, write: bool) { smelt_list_access(values, if write { SmeltListAccess::Write } else { SmeltListAccess::Read }); }

/// `smelt_list_sync` for any `access`.
#[inline]
fn smelt_list_access<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, access: SmeltListAccess) {
    if SMELT_LIST_HELD_COUNT.with(::std::cell::Cell::get) != 0 { smelt_list_release_orphans(); }
    if ::std::rc::Rc::weak_count(values) == 0 { return; }
    if let Err(error) = smelt_list_settle(smelt_list_address(values), access) { smelt_list_throw(error); }
}

/// Note that nothing is to do for the buffer at `address` up to the access
/// `level` while no link changes. Level 1: its last append went across at once.
fn smelt_list_note(address: usize, level: usize) {
    let now = SMELT_LIST_CHANGES.with(::std::cell::Cell::get);
    SMELT_LIST_SETTLED.with(|slots| slots[(address >> 4) & 15].set((address, now << 2 | level)));
}

/// Append `value` to the buffer `values`. The first append after another view
/// was written goes across at once; from the next on, the other views take
/// them together when they are used.
fn smelt_list_append<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, value: T) {
    let address = smelt_list_address(values);
    let mirrored = ::std::rc::Rc::weak_count(values) != 0 && {
        let (noted, at) = SMELT_LIST_SETTLED.with(|slots| slots[(address >> 4) & 15].get());
        noted != address || at >> 2 != SMELT_LIST_CHANGES.with(::std::cell::Cell::get) || at & 3 == 0
    };
    smelt_list_access(values, if mirrored { SmeltListAccess::Read } else { SmeltListAccess::Append });
    values.borrow_mut().push(value);
    if mirrored { smelt_list_mirror(values, usize::MAX); smelt_list_changed(); smelt_list_note(address, 1); }
}

/// Bring the buffer at `address` up to date, or answer the error of a value
/// written through another view that its element cannot hold.
fn smelt_list_settle(address: usize, access: SmeltListAccess) -> Result<(), SmeltPanic> {
    let slot = (address >> 4) & 15;
    let (noted, at) = SMELT_LIST_SETTLED.with(|slots| slots[slot].get());
    let now = SMELT_LIST_CHANGES.with(::std::cell::Cell::get);
    if noted == address && at >> 2 == now && at & 3 >= access as usize { return Ok(()); }
    if !SMELT_LIST_LINKS.with(|links| smelt_list_is_current(&links.borrow(), address, None)) { smelt_list_refresh(address, None)?; }
    match access {
        SmeltListAccess::Read => {}
        SmeltListAccess::Append => if let Some(end) = smelt_list_end(address, 0) { smelt_list_wrote(address, None, (end.length)()); },
        SmeltListAccess::Write => smelt_list_wrote(address, None, 0),
    }
    smelt_list_note(address, access as usize);
    Ok(())
}

/// Whether the buffer at `address` has nothing to pull and no link that is
/// over. `from` is the link this question came in by.
fn smelt_list_is_current(links: &SmeltListLinkTable, address: usize, from: Option<usize>) -> bool {
    links.get(&address).is_none_or(|node| node.ends.iter().filter(|end| Some(end.other) != from).all(|end| !end.is_over() && !end.is_behind() && smelt_list_is_current(links, end.other, Some(address))))
}

/// The buffer at `address`'s end number `index`.
fn smelt_list_end(address: usize, index: usize) -> Option<::std::rc::Rc<SmeltListLinkEnd>> { SMELT_LIST_LINKS.with(|links| links.borrow().get(&address)?.ends.get(index).cloned()) }

/// Bring the buffer at `address` up to date with every view it is linked to,
/// each of them brought up to date first, but for the one at `from`.
fn smelt_list_refresh(address: usize, from: Option<usize>) -> Result<(), SmeltPanic> {
    let mut index = 0;
    while let Some(end) = smelt_list_end(address, index) {
        if Some(end.other) == from { index += 1; continue; }
        if end.is_over() { smelt_list_unlink(address, end.other); continue; }
        smelt_list_refresh(end.other, Some(address))?;
        if end.is_behind() {
            match (end.pull)(end.kept.get()) {
                SmeltListStep::Done => smelt_list_pulled(address, &end),
                SmeltListStep::Gone => { smelt_list_unlink(address, end.other); continue; }
                SmeltListStep::Foreign(error) => return Err(error),
                SmeltListStep::Busy => {}
            }
        }
        index += 1;
    }
    Ok(())
}

/// Record that the buffer at `address` pulled the writes across `end`: the two
/// are in step, and its other links have those writes still to pull.
fn smelt_list_pulled(address: usize, end: &SmeltListLinkEnd) {
    smelt_list_changed();
    end.state.set(0);
    smelt_list_hold(end.other, address, false);
    smelt_list_wrote(address, Some(end.other), end.kept.get());
}

/// Record a write to the buffer at `address` on its links, but for the one to `from`.
fn smelt_list_wrote(address: usize, from: Option<usize>, kept: usize) {
    smelt_list_changed();
    let mut index = 0;
    while let Some(end) = smelt_list_end(address, index) {
        index += 1;
        if Some(end.other) == from { continue; }
        end.refused.set(false);
        end.kept.set(if end.state.get() == end.side { end.kept.get().min(kept) } else { kept });
        end.state.set(end.side);
        smelt_list_hold(address, end.other, true);
    }
}

/// Copy element `index` of the buffer `values` (and any change of length) to
/// the buffers it is linked to, after an index store or a push through it.
fn smelt_list_mirror<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, index: usize) {
    if ::std::rc::Rc::weak_count(values) != 0 { smelt_list_mirror_on(smelt_list_address(values), None, index); }
}

/// `smelt_list_mirror` for the buffer at `address`, which got the element from
/// the one at `from`.
fn smelt_list_mirror_on(address: usize, from: Option<usize>, element: usize) {
    let mut index = 0;
    while let Some(end) = smelt_list_end(address, index) {
        index += 1;
        if Some(end.other) == from { continue; }
        end.refused.set(false);
        match (end.mirror)(element) {
            SmeltListStep::Done => smelt_list_mirror_on(end.other, Some(address), element),
            SmeltListStep::Gone => { smelt_list_unlink(address, end.other); index -= 1; }
            // A value the other side cannot take stays on this side: the other
            // side pulls it, and throws, when it next uses the list.
            SmeltListStep::Busy | SmeltListStep::Foreign(_) => { smelt_list_changed(); end.kept.set(0); end.state.set(end.side); smelt_list_hold(address, end.other, true); }
        }
    }
}

/// Hold (`hold`) or release the buffer at `address` for its link to `other`.
fn smelt_list_hold(address: usize, other: usize, hold: bool) {
    let released = SMELT_LIST_LINKS.with(|links| { let links = links.borrow(); let end = links.get(&address)?.ends.iter().find(|end| end.other == other)?; let mut buffer = end.held.borrow_mut(); if buffer.is_some() == hold { return None; } Some(::std::mem::replace(&mut *buffer, if hold { end.own.upgrade() } else { None })) });
    if released.is_some() { smelt_list_held_changed(&[(address, other)], hold); }
}

/// Record that `ends` are held (`hold`) or no longer are.
fn smelt_list_held_changed(ends: &[(usize, usize)], hold: bool) {
    let count = SMELT_LIST_HELD.with(|all| { let mut all = all.borrow_mut(); for end in ends { if hold { all.insert(*end); } else { all.remove(end); } } all.len() });
    SMELT_LIST_HELD_COUNT.with(|total| total.set(count));
}

/// Drop both ends of the link between `address` and `other`.
fn smelt_list_unlink(address: usize, other: usize) {
    smelt_list_changed();
    let dropped = SMELT_LIST_LINKS.with(|links| { let mut links = links.borrow_mut(); [(address, other), (other, address)].map(|(at, to)| { let node = links.get_mut(&at)?; let end = node.ends.iter().position(|end| end.other == to).map(|index| node.ends.swap_remove(index)); let kept = if node.ends.len() < 2 { node.kept.take() } else { None }; if node.ends.is_empty() { links.remove(&at); } Some((end, kept)) }) });
    smelt_list_held_changed(&[(address, other), (other, address)], false);
    drop(dropped);
}

/// Drop every link one of whose sides is gone, once the table has doubled
/// since the last sweep.
fn smelt_list_sweep_links() {
    if SMELT_LIST_LINKS.with(|links| links.borrow().len()) < SMELT_LIST_SWEEP_AT.with(::std::cell::Cell::get) { return; }
    let over = SMELT_LIST_LINKS.with(|links| links.borrow().iter().flat_map(|(address, node)| node.ends.iter().filter(|end| end.side == 1 && end.is_over()).map(|end| (*address, end.other))).collect::<Vec<_>>());
    for (address, other) in over { smelt_list_unlink(address, other); }
    let live = SMELT_LIST_LINKS.with(|links| links.borrow().len());
    SMELT_LIST_SWEEP_AT.with(|at| at.set((2 * live).max(16)));
}

/// Pull the writes of every held side whose lists are all gone into the side
/// it is linked to, and let its buffer go (see `smelt_list_sync`). Checks the
/// held ends once per as many calls as there are.
#[cold]
fn smelt_list_release_orphans() {
    let age = SMELT_LIST_HELD_AGE.with(::std::cell::Cell::get) + 1;
    if age < SMELT_LIST_HELD_COUNT.with(::std::cell::Cell::get).max(64) { SMELT_LIST_HELD_AGE.with(|at| at.set(age)); return; }
    SMELT_LIST_HELD_AGE.with(|at| at.set(0));
    let orphans = SMELT_LIST_LINKS.with(|links| { let links = links.borrow(); let end = |at: usize, to: usize| links.get(&at).and_then(|node| node.ends.iter().find(|end| end.other == to)); SMELT_LIST_HELD.with(|held| held.borrow().iter().filter(|(address, other)| end(*address, *other).is_some_and(|own| (!own.refused.get() || own.is_over()) && own.held.borrow().as_ref().is_some_and(|buffer| links[address].is_orphan(buffer)))).filter_map(|(address, other)| end(*other, *address).map(|puller| (*address, *other, ::std::rc::Rc::clone(puller)))).collect::<Vec<_>>()) });
    for (address, other, puller) in orphans {
        match (puller.pull)(puller.kept.get()) {
            SmeltListStep::Done => smelt_list_pulled(other, &puller),
            SmeltListStep::Gone => smelt_list_unlink(address, other),
            SmeltListStep::Busy => {}
            // The pulling side throws when it next uses the list, or is gone by then.
            SmeltListStep::Foreign(_) => SMELT_LIST_LINKS.with(|links| if let Some(own) = links.borrow().get(&address).and_then(|node| node.ends.iter().find(|own| own.other == other)) { own.refused.set(true); }),
        }
    }
}

/// Throw the `TypeError` of a list that was written a value of another kind.
#[cold]
#[inline(never)]
fn smelt_list_throw(error: SmeltPanic) -> ! { smelt_panic_raise(error) }

/// Bring `target` to `source`'s length and copy `source[index]` across, each
/// element converted by `convert`.
fn smelt_list_mirror_into<S: Clone, D>(source: &[S], target: &mut Vec<D>, index: usize, convert: &dyn Fn(S) -> Result<D, SmeltPanic>) -> SmeltListStep {
    if source.len() < target.len() { target.truncate(source.len()); }
    let start = target.len();
    for value in source.iter().skip(start) { match convert(value.clone()) { Ok(converted) => target.push(converted), Err(error) => return SmeltListStep::Foreign(error) } }
    if index < start && let (Some(value), Some(slot)) = (source.get(index), target.get_mut(index)) { match convert(value.clone()) { Ok(converted) => *slot = converted, Err(error) => return SmeltListStep::Foreign(error) } }
    SmeltListStep::Done
}

//~ How one element crosses a link in one direction.
type SmeltListConvert<S, D> = ::std::rc::Rc<dyn Fn(S) -> Result<D, SmeltPanic>>;
//~ How a step that converts elements is run (`smelt_list_typed_step`).
type SmeltListRun = fn(&dyn Fn() -> SmeltListStep) -> SmeltListStep;

//~ What a step does once `target` holds the elements it took: `(taken, source, from, index)`,
//~ where `taken[from..]` and `taken[index]` are the ones it converted.
type SmeltListSettled<S, D> = ::std::rc::Rc<dyn Fn(&[D], &::std::cell::RefCell<Vec<S>>, usize, usize)>;

/// The steps that carry `source`'s elements into `target`: `source`'s `mirror`
/// and `target`'s `pull`.
fn smelt_list_steps<S: Clone + 'static, D: 'static>(source: &::std::rc::Rc<::std::cell::RefCell<Vec<S>>>, target: &::std::rc::Rc<::std::cell::RefCell<Vec<D>>>, convert: SmeltListConvert<S, D>, settled: SmeltListSettled<S, D>, run: SmeltListRun) -> (::std::rc::Rc<dyn Fn(usize) -> SmeltListStep>, ::std::rc::Rc<dyn Fn(usize) -> SmeltListStep>) {
    let (source_weak, target_weak) = (::std::rc::Rc::downgrade(source), ::std::rc::Rc::downgrade(target));
    let mirror = { let (source_weak, target_weak, convert, settled) = (source_weak.clone(), target_weak.clone(), ::std::rc::Rc::clone(&convert), ::std::rc::Rc::clone(&settled)); move |index: usize| {
        let (Some(source), Some(target)) = (source_weak.upgrade(), target_weak.upgrade()) else { return SmeltListStep::Gone };
        run(&|| {
            let (Ok(items), Ok(mut target)) = (source.try_borrow(), target.try_borrow_mut()) else { return SmeltListStep::Busy };
            let held = target.len();
            let step = smelt_list_mirror_into(&items, &mut target, index, &*convert);
            drop(items);
            if matches!(step, SmeltListStep::Done) { settled(&target, &source, held, index); }
            step
        })
    } };
    let pull = move |kept: usize| {
        let (Some(source), Some(target)) = (source_weak.upgrade(), target_weak.upgrade()) else { return SmeltListStep::Gone };
        run(&|| {
            let (Ok(items), Ok(held)) = (source.try_borrow(), target.try_borrow().map(|held| held.len())) else { return SmeltListStep::Busy };
            let kept = kept.min(items.len()).min(held);
            let mut values = Vec::with_capacity(items.len() - kept);
            for value in &items[kept..] { match convert(value.clone()) { Ok(converted) => values.push(converted), Err(error) => return SmeltListStep::Foreign(error) } }
            drop(items);
            let Ok(mut held) = target.try_borrow_mut() else { return SmeltListStep::Busy };
            let replaced = if kept == 0 { ::std::mem::replace(&mut *held, values) } else { let replaced = held.split_off(kept); held.extend(values); replaced };
            settled(&held, &source, kept, kept);
            drop(held);
            drop(replaced);
            SmeltListStep::Done
        })
    };
    (::std::rc::Rc::new(mirror), ::std::rc::Rc::new(pull))
}

/// The view of the array at `address` whose elements are `T`s, when there is one.
fn smelt_list_view<T: 'static>(links: &SmeltListLinkTable, address: usize, from: Option<usize>) -> Option<::std::rc::Rc<::std::cell::RefCell<Vec<T>>>> {
    links.get(&address)?.ends.iter().filter(|end| Some(end.other) != from).find_map(|end| end.across.upgrade().and_then(|buffer| buffer.downcast().ok()).or_else(|| smelt_list_view(links, end.other, Some(address))))
}

impl<S: Clone + 'static> SmeltList<S> {
    //~ This list at the element type `D`: the view the array already has at it,
    //~ or a new one linked to this list (see `smelt_list_sync`). `forward` and
    //~ `back` convert one element each way; `run_back` runs a step of `back`,
    //~ and `settled` ends it.
    fn linked_view<D: Clone + 'static>(self, forward: SmeltListConvert<S, D>, back: SmeltListConvert<D, S>, settled: SmeltListSettled<D, S>, run_back: SmeltListRun) -> SmeltList<D> {
        let own = self.storage();
        let address = smelt_list_address(&own);
        if let Some(existing) = SMELT_LIST_LINKS.with(|links| smelt_list_view(&links.borrow(), address, None)) { return SmeltList::with_storage(self.id(), existing); }
        let view = ::std::rc::Rc::new(::std::cell::RefCell::new(Vec::new()));
        let view_address = smelt_list_address(&view);
        let (own_mirror, view_pull) = smelt_list_steps(&own, &view, forward, ::std::rc::Rc::new(|_, _, _, _| {}), |step| step());
        let (view_mirror, own_pull) = smelt_list_steps(&view, &own, back, settled, run_back);
        match view_pull(0) { SmeltListStep::Foreign(error) => smelt_list_throw(error), SmeltListStep::Done | SmeltListStep::Busy | SmeltListStep::Gone => {} }
        let (own_any, view_any): (::std::rc::Rc<dyn ::std::any::Any>, ::std::rc::Rc<dyn ::std::any::Any>) = (::std::rc::Rc::clone(&own) as _, ::std::rc::Rc::clone(&view) as _);
        let state = ::std::rc::Rc::new(::std::cell::Cell::new(0));
        let kept = ::std::rc::Rc::new(::std::cell::Cell::new(0));
        let own_length: ::std::rc::Rc<dyn Fn() -> usize> = { let own = ::std::rc::Rc::downgrade(&own); ::std::rc::Rc::new(move || own.upgrade().map_or(0, |own| own.try_borrow().map_or(0, |own| own.len()))) };
        let view_length: ::std::rc::Rc<dyn Fn() -> usize> = { let view = ::std::rc::Rc::downgrade(&view); ::std::rc::Rc::new(move || view.upgrade().map_or(0, |view| view.try_borrow().map_or(0, |view| view.len()))) };
        let end = |side, other, own: &::std::rc::Rc<dyn ::std::any::Any>, across: &::std::rc::Rc<dyn ::std::any::Any>, (mirror, pull, length)| ::std::rc::Rc::new(SmeltListLinkEnd { state: ::std::rc::Rc::clone(&state), kept: ::std::rc::Rc::clone(&kept), length, side, other, own: ::std::rc::Rc::downgrade(own), across: ::std::rc::Rc::downgrade(across), held: ::std::cell::RefCell::new(None), refused: ::std::cell::Cell::new(false), mirror, pull });
        smelt_list_sweep_links();
        smelt_list_changed();
        SMELT_LIST_LINKS.with(|links| {
            let mut links = links.borrow_mut();
            let node = links.entry(address).or_default();
            node.ends.push(end(1, view_address, &own_any, &view_any, (own_mirror, own_pull, own_length)));
            if node.ends.len() == 2 { node.kept = Some(::std::rc::Rc::clone(&own_any)); }
            links.entry(view_address).or_default().ends.push(end(2, address, &view_any, &own_any, (view_mirror, view_pull, view_length)));
        });
        SmeltList::with_storage(self.id(), view)
    }
}
// @smelt:item-end

// @smelt:item into_linked_list when record_list_links
impl<S: Clone + 'static> SmeltList<S> {
    //~ This list at a slot whose elements are the same objects at another
    //~ record type (a `{ a: number }[]` as a `Record<string, number>[]`): the
    //~ same array, linked to it (see `smelt_list_sync`). Each conversion hands
    //~ back the object the other one started from.
    fn into_linked_list<D: Clone + 'static>(self, forward: impl Fn(S) -> D + 'static, back: impl Fn(D) -> S + 'static) -> SmeltList<D> {
        let own: ::std::rc::Rc<dyn ::std::any::Any> = self.storage();
        match own.downcast() {
            Ok(same) => SmeltList::with_storage(self.id(), same),
            Err(_) => self.linked_view(::std::rc::Rc::new(move |value| Ok(forward(value))), ::std::rc::Rc::new(move |value| Ok(back(value))), ::std::rc::Rc::new(|_, _, _, _| {}), |step| step()),
        }
    }
}
// @smelt:item-end

// @smelt:item smelt_list_foreign when unknown & typed_list_links
//~ The link of a typed list to an erased-element slot.
//~
//~ A value the typed element cannot hold, written through the erased side (a
//~ string pushed into a `number[]` through `unknown[]`, which TypeScript
//~ accepts), stays in the erased buffer, and the typed side's next use of the
//~ list throws a `TypeError` naming both kinds (`smelt_list_throw`): the typed
//~ code observes a value its static type excludes, which is the rule a union
//~ arm the static type excludes follows (`smelt_throw_union_arm`). The erased
//~ side keeps the value and goes on as JavaScript does. `undefined`, which is
//~ also what a slot left empty past the end holds, is the hole of a `number[]`
//~ (`smelt_list_hole`) and a value like any other elsewhere: an element
//~ type that excludes it throws.

/// The `TypeError` of a typed list that holds a value of another kind.
fn smelt_list_foreign(expected: &str, actual: &str) -> SmeltPanic { SmeltPanic { class: "TypeError".to_owned(), message: format!("Smelt list cast: expected {expected}, got {actual}") } }

/// Run `step`, which converts erased elements to the typed element. A value
/// whose own conversion throws (`undefined` at a record) is one the element
/// cannot hold like any other, so the throw is answered: the code that runs a
/// step may be the erased side writing, or a use of an unrelated list.
fn smelt_list_typed_step(step: impl FnOnce() -> SmeltListStep) -> SmeltListStep {
    smelt_panic_catch_enter();
    let stepped = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(step));
    smelt_panic_catch_leave();
    stepped.unwrap_or_else(|thrown| { SMELT_PANIC_VALUE.with(|slot| slot.borrow_mut().take()); match thrown.downcast::<SmeltPanic>() { Ok(error) => SmeltListStep::Foreign(*error), Err(other) => ::std::panic::resume_unwind(other) } })
}

impl SmeltUnknown {
    /// The JavaScript kind of this value, as a `TypeError` names it.
    const fn list_item_kind(&self) -> &'static str { match self { Self::Undefined => "undefined", Self::Null => "null", Self::Bool(_) => "boolean", Self::Number(_) => "number", /*@if bigint*/Self::BigInt(_) => "bigint", /*@end*/Self::String(_) => "string", Self::Symbol(_) => "symbol", Self::Function(_) => "function", Self::Array(_) => "array", _ => "object" } }
}

// @smelt:item-end

// @smelt:item into_viewed_list when unknown & viewed_lists
/// `value` at the element type `T`, or the `TypeError` of a list that holds a
/// value `T` cannot: it does not come back from `erase` as it was.
fn smelt_list_cross<T: SmeltFromUnknown + Clone>(value: &SmeltUnknown, erase: fn(&T) -> SmeltUnknown) -> Result<T, SmeltPanic> {
    let held = T::smelt_from_unknown(value.clone());
    let kind = |value: &SmeltUnknown| value.list_item_kind();
    if smelt_live_same_content(&erase(&held), value, 0) { Ok(held) } else { Err(smelt_list_foreign(kind(&erase(&held)), kind(value))) }
}
impl<S: SmeltFromUnknown + Clone + 'static> SmeltList<S> {
    //~ This list, a field of a generic class's instance, through a handle at
    //~ other type arguments: the same array, linked to it (`smelt_list_sync`).
    fn into_viewed_list<D: SmeltFromUnknown + Clone + 'static>(self, erase: fn(&S) -> SmeltUnknown, erase_view: fn(&D) -> SmeltUnknown) -> SmeltList<D> {
        let own: ::std::rc::Rc<dyn ::std::any::Any> = self.storage();
        match own.downcast() {
            Ok(same) => SmeltList::with_storage(self.id(), same),
            Err(_) => self.linked_view(::std::rc::Rc::new(move |value| smelt_list_cross(&erase(&value), erase_view)), ::std::rc::Rc::new(move |value| smelt_list_cross(&erase_view(&value), erase)), ::std::rc::Rc::new(|_, _, _, _| {}), |step| smelt_list_typed_step(step)),
        }
    }
}
// @smelt:item-end

// @smelt:item into_linked_unknown_list when unknown & list_links
impl<T: SmeltFromUnknown + Clone + 'static> SmeltList<T> {
    //~ This list at an erased-element slot: an erased-element list with this
    //~ list's identity, linked to it (see `smelt_list_sync`). `expected` is the
    //~ element's JavaScript kind; `erase` erases one element.
    fn into_linked_unknown_list(self, expected: &'static str, erase: impl Fn(T) -> SmeltUnknown + 'static) -> SmeltList<SmeltUnknown> {
        let erase = ::std::rc::Rc::new(erase);
        let forward = { let erase = ::std::rc::Rc::clone(&erase); move |value| Ok(smelt_list_slot_unknown(value, &*erase)) };
        let adopt = { let erase = ::std::rc::Rc::clone(&erase); move |typed: &[T], erased: &::std::cell::RefCell<Vec<SmeltUnknown>>, from: usize, index: usize| smelt_list_adopt_slots(typed, erased, from, index, &*erase) };
        //~ Only a `number` has a value for a hole (`smelt_list_hole`).
        let holds_holes = ::std::any::TypeId::of::<T>() == ::std::any::TypeId::of::<f64>();
        //~ One erased element at the typed element type, or the error when it does not round-trip.
        let narrow = move |value: SmeltUnknown| { if matches!(value, SmeltUnknown::Undefined) && holds_holes { return Ok(smelt_list_hole::<T>()); } let held = T::smelt_from_unknown(value.clone()); if smelt_live_same_content(&erase(held.clone()), &value, 0) { Ok(held) } else { Err(smelt_list_foreign(expected, value.list_item_kind())) } };
        self.linked_view(::std::rc::Rc::new(forward), ::std::rc::Rc::new(narrow), ::std::rc::Rc::new(adopt), |step| smelt_list_typed_step(step))
    }
}

/// `array` as a `SmeltList<T>`, when `T` is the erased value itself: the two
/// hold the same elements, so the list shares the array's buffer.
fn smelt_shared_list<T: 'static>(array: &SmeltArray) -> Option<SmeltList<T>> {
    if ::std::any::TypeId::of::<T>() != ::std::any::TypeId::of::<SmeltUnknown>() { return None; }
    (&SmeltList::<SmeltUnknown>::with_storage(array.id(), array.storage()) as &dyn ::std::any::Any).downcast_ref::<SmeltList<T>>().cloned()
}

/// Whether `array` is a view of a typed list, so a write through either is one write.
fn smelt_array_is_view(array: &SmeltArray) -> bool {
    /*@if live_arrays*/if array.live_view().is_some() { return true; } /*@end*/SMELT_LIST_LINKS.with(|links| links.borrow().contains_key(&(::std::rc::Rc::as_ptr(&array.values).cast::<()>() as usize)))
}

/// Make each array in `erased[from..]` and at `index` the view of the typed list
/// `typed` now holds for it: converting an array code outside put there
/// (`(rows as unknown[]).push([3, 4])`) made a list with a buffer of its own.
/// A step is asked for by any use of either list, so `erased` may be under a read:
/// then its arrays stay as they are, and hold what they held.
fn smelt_list_adopt_slots<T: Clone + 'static>(typed: &[T], erased: &::std::cell::RefCell<Vec<SmeltUnknown>>, from: usize, index: usize, erase: &impl Fn(T) -> SmeltUnknown) {
    let Ok(mut slots) = erased.try_borrow_mut() else { return };
    for at in (from..typed.len()).chain((index < from).then_some(index)) {
        if let (Some(value), Some(slot)) = (typed.get(at), slots.get_mut(at)) && matches!(slot, SmeltUnknown::Array(_)) && let view @ SmeltUnknown::Array(_) = erase(value.clone()) && matches!(&view, SmeltUnknown::Array(array) if smelt_array_is_view(array)) { *slot = view; }
    }
}

impl SmeltList<SmeltUnknown> {
    //~ This list as an element of an erased list: the same array, never a copy.
    fn into_shared_unknown(self) -> SmeltUnknown { SmeltUnknown::Array(self.into()) }
}

/// The erased list `list` at a typed element: the typed list it is linked
/// to (one array, one buffer per element type) when that list's element is
/// `T`, else a list of its elements converted by `convert` with its identity,
/// as an unlinked conversion always was.
fn smelt_narrow_linked_list<T: 'static>(list: impl Into<SmeltList<SmeltUnknown>>, convert: impl Fn(SmeltUnknown) -> T) -> SmeltList<T> {
    let list: SmeltList<SmeltUnknown> = list.into();
    if let Some(typed) = SMELT_LIST_LINKS.with(|links| smelt_list_view(&links.borrow(), smelt_list_address(&list.values), None)) { return SmeltList::with_storage(list.id(), typed); }
    SmeltList::with_id(list.id(), list.into_iter().map(convert).collect())
}
// @smelt:item-end

// @smelt:item smelt_list_check when unknown & list_links & list_check
/// The `TypeError` the next use of `list` would throw, answered instead, so the
/// `try` that use stands in catches it.
fn smelt_list_check<T>(list: &SmeltList<T>) -> Result<(), Box<dyn ::std::error::Error>> { if ::std::rc::Rc::weak_count(&list.values) == 0 { return Ok(()); } smelt_list_settle(::std::rc::Rc::as_ptr(&list.values).cast::<()>() as usize, SmeltListAccess::Read).map_err(|error| { SMELT_PANIC_VALUE.with(|slot| slot.borrow_mut().take()); smelt_throw(smelt_panic_error_value(&error)) }) }
// @smelt:item-end
