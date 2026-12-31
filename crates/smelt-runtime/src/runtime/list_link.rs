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

//~ One buffer's end of a link.
struct SmeltListLinkEnd {
    //~ The side that wrote last since the two were in step (0: neither).
    state: ::std::rc::Rc<::std::cell::Cell<u8>>,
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
    pull: ::std::rc::Rc<dyn Fn() -> SmeltListStep>,
    // @smelt:if py_wide
    //~ How one element crosses to the wide view of a Python list (`py_wide.rs`).
    carry: ::std::cell::OnceCell<SmeltPyCarry>,
    // @smelt:end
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

type SmeltListLinkTable = ::std::collections::HashMap<usize, SmeltListLinks>;

thread_local! {
    //~ Every linked buffer, by address.
    static SMELT_LIST_LINKS: ::std::cell::RefCell<SmeltListLinkTable> = ::std::cell::RefCell::new(::std::collections::HashMap::new());
    //~ The table size at which making a link sweeps the links that are over.
    static SMELT_LIST_SWEEP_AT: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(16) };
    //~ The held ends (`SmeltListLinkEnd::held`), each as its buffer's address
    //~ and the other's, and their number: with none, no list can be orphaned.
    static SMELT_LIST_HELD: ::std::cell::RefCell<::std::collections::HashSet<(usize, usize)>> = ::std::cell::RefCell::new(::std::collections::HashSet::new());
    static SMELT_LIST_HELD_COUNT: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(0) };
    //~ List operations since the held ends were last checked for orphans.
    static SMELT_LIST_HELD_AGE: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(0) };
}

/// The key of the buffer `values` in the link table.
fn smelt_list_address<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>) -> usize { ::std::rc::Rc::as_ptr(values).cast::<()>() as usize }

/// Bring the buffer `values` up to date with the lists it is linked to, and
/// record a write through it (`write`).
#[inline]
fn smelt_list_sync<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, write: bool) {
    if SMELT_LIST_HELD_COUNT.with(::std::cell::Cell::get) != 0 { smelt_list_release_orphans(); }
    if ::std::rc::Rc::weak_count(values) == 0 { return; }
    if let Err(error) = smelt_list_settle(smelt_list_address(values), write) { smelt_list_throw(error); }
}

/// Bring the buffer at `address` up to date, or answer the error of a value
/// written through another view that its element cannot hold.
fn smelt_list_settle(address: usize, write: bool) -> Result<(), SmeltPanic> {
    if !SMELT_LIST_LINKS.with(|links| smelt_list_is_current(&links.borrow(), address, None)) { smelt_list_refresh(address, None)?; }
    if write { smelt_list_wrote(address, None); }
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
            match (end.pull)() {
                SmeltListStep::Done => smelt_list_pulled(address, &end),
                SmeltListStep::Gone => { smelt_list_unlink(address, end.other); continue; }
                // @smelt:if py_wide
                SmeltListStep::Foreign(error) => { smelt_py_refuse(address, end.other); return Err(error); }
                // @smelt:else
//=                 SmeltListStep::Foreign(error) => return Err(error),
                // @smelt:end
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
    end.state.set(0);
    smelt_list_hold(end.other, address, false);
    smelt_list_wrote(address, Some(end.other));
}

/// Record a write to the buffer at `address` on its links, but for the one to `from`.
fn smelt_list_wrote(address: usize, from: Option<usize>) {
    let mut index = 0;
    while let Some(end) = smelt_list_end(address, index) {
        index += 1;
        if Some(end.other) == from { continue; }
        end.refused.set(false);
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
            SmeltListStep::Busy | SmeltListStep::Foreign(_) => { end.state.set(end.side); smelt_list_hold(address, end.other, true); }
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
    if age < SMELT_LIST_HELD_COUNT.with(::std::cell::Cell::get) { SMELT_LIST_HELD_AGE.with(|at| at.set(age)); return; }
    SMELT_LIST_HELD_AGE.with(|at| at.set(0));
    let orphans = SMELT_LIST_LINKS.with(|links| { let links = links.borrow(); let end = |at: usize, to: usize| links.get(&at).and_then(|node| node.ends.iter().find(|end| end.other == to)); SMELT_LIST_HELD.with(|held| held.borrow().iter().filter(|(address, other)| end(*address, *other).is_some_and(|own| (!own.refused.get() || own.is_over()) && own.held.borrow().as_ref().is_some_and(|buffer| links[address].is_orphan(buffer)))).filter_map(|(address, other)| end(*other, *address).map(|puller| (*address, *other, ::std::rc::Rc::clone(puller)))).collect::<Vec<_>>()) });
    for (address, other, puller) in orphans {
        match (puller.pull)() {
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
fn smelt_list_throw(error: SmeltPanic) -> ! { /*@if py_wide*/if error.class == SMELT_PY_STRAY { smelt_panic_throw(smelt_py_type_error(&error.message)) } /*@end*/smelt_panic_raise(error) }

/// Bring `target` to `source`'s length and copy `source[index]` across, each
/// element converted by `convert`.
fn smelt_list_mirror_into<S: Clone, D>(source: &[S], target: &mut Vec<D>, index: usize, convert: &dyn Fn(usize, S) -> Result<D, SmeltPanic>) -> SmeltListStep {
    if source.len() < target.len() { target.truncate(source.len()); }
    let start = target.len();
    for (at, value) in source.iter().enumerate().skip(start) { match convert(at, value.clone()) { Ok(converted) => target.push(converted), Err(error) => return SmeltListStep::Foreign(error) } }
    if index < start && let (Some(value), Some(slot)) = (source.get(index), target.get_mut(index)) { match convert(index, value.clone()) { Ok(converted) => *slot = converted, Err(error) => return SmeltListStep::Foreign(error) } }
    SmeltListStep::Done
}

//~ How a step that converts elements is run (`smelt_list_typed_step`).
type SmeltListRun = fn(&dyn Fn() -> SmeltListStep) -> SmeltListStep;

//~ What a step does to the elements it took: `(taken, before, source, from, index)`,
//~ where `taken[from..]` and `taken[index]` are the ones it converted and
//~ `before` is what a whole pull replaces (a mirrored element: nothing).
type SmeltListSettled<S, D> = ::std::rc::Rc<dyn Fn(&mut [D], &[D], &::std::cell::RefCell<Vec<S>>, usize, usize)>;
//~ One direction of a link: the conversion `C` of an element (called straight,
//~ since a step converts a whole list), what ends a step, and how one is run.
type SmeltListEnd<C, S, D> = (C, SmeltListSettled<S, D>, SmeltListRun);

/// The steps that carry `source`'s elements into `target`: `source`'s `mirror`
/// and `target`'s `pull`.
fn smelt_list_steps<S: Clone + 'static, D: 'static>(source: &::std::rc::Rc<::std::cell::RefCell<Vec<S>>>, target: &::std::rc::Rc<::std::cell::RefCell<Vec<D>>>, convert: impl Fn(usize, S) -> Result<D, SmeltPanic> + 'static, settled: SmeltListSettled<S, D>, run: SmeltListRun) -> (::std::rc::Rc<dyn Fn(usize) -> SmeltListStep>, ::std::rc::Rc<dyn Fn() -> SmeltListStep>) {
    let (source_weak, target_weak, convert) = (::std::rc::Rc::downgrade(source), ::std::rc::Rc::downgrade(target), ::std::rc::Rc::new(convert));
    let mirror = { let (source_weak, target_weak, convert, settled) = (source_weak.clone(), target_weak.clone(), ::std::rc::Rc::clone(&convert), ::std::rc::Rc::clone(&settled)); move |index: usize| {
        let (Some(source), Some(target)) = (source_weak.upgrade(), target_weak.upgrade()) else { return SmeltListStep::Gone };
        run(&|| {
            let (Ok(items), Ok(mut target)) = (source.try_borrow(), target.try_borrow_mut()) else { return SmeltListStep::Busy };
            let held = target.len();
            let step = smelt_list_mirror_into(&items, &mut target, index, &*convert);
            drop(items);
            if matches!(step, SmeltListStep::Done) { settled(&mut target, &[], &source, held, index); }
            step
        })
    } };
    let pull = move || {
        let (Some(source), Some(target)) = (source_weak.upgrade(), target_weak.upgrade()) else { return SmeltListStep::Gone };
        run(&|| {
            let Ok(items) = source.try_borrow() else { return SmeltListStep::Busy };
            let mut values = Vec::with_capacity(items.len());
            for (at, value) in items.iter().enumerate() { match convert(at, value.clone()) { Ok(converted) => values.push(converted), Err(error) => return SmeltListStep::Foreign(error) } }
            drop(items);
            let Ok(replaced) = target.try_borrow_mut().map(|mut target| { settled(&mut values, &target, &source, 0, 0); ::std::mem::replace(&mut *target, values) }) else { return SmeltListStep::Busy };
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
    fn linked_view<D: Clone + 'static>(self, forward: impl Fn(S) -> Result<D, SmeltPanic> + 'static, back: impl Fn(D) -> Result<S, SmeltPanic> + 'static, settled: SmeltListSettled<D, S>, run_back: SmeltListRun) -> SmeltList<D> {
        match self.try_linked_view((move |_, value| forward(value), ::std::rc::Rc::new(|_, _, _, _, _| {}), |step| step()), (move |_, value| back(value), settled, run_back)) { Ok(view) => view, Err(error) => smelt_list_throw(error) }
    }
    //~ `linked_view`, or the error of an element `D` cannot hold, and then
    //~ nothing is linked.
    fn try_linked_view<D: Clone + 'static>(self, forward: SmeltListEnd<impl Fn(usize, S) -> Result<D, SmeltPanic> + 'static, S, D>, back: SmeltListEnd<impl Fn(usize, D) -> Result<S, SmeltPanic> + 'static, D, S>) -> Result<SmeltList<D>, SmeltPanic> {
        let own = self.storage();
        let address = smelt_list_address(&own);
        if let Some(existing) = SMELT_LIST_LINKS.with(|links| smelt_list_view(&links.borrow(), address, None)) { return Ok(SmeltList::with_storage(self.id(), existing)); }
        let view = ::std::rc::Rc::new(::std::cell::RefCell::new(Vec::new()));
        let view_address = smelt_list_address(&view);
        let (own_mirror, view_pull) = smelt_list_steps(&own, &view, forward.0, forward.1, forward.2);
        let (view_mirror, own_pull) = smelt_list_steps(&view, &own, back.0, back.1, back.2);
        if let SmeltListStep::Foreign(error) = view_pull() { return Err(error); }
        let (own_any, view_any): (::std::rc::Rc<dyn ::std::any::Any>, ::std::rc::Rc<dyn ::std::any::Any>) = (::std::rc::Rc::clone(&own) as _, ::std::rc::Rc::clone(&view) as _);
        let state = ::std::rc::Rc::new(::std::cell::Cell::new(0));
        let end = |side, other, own: &::std::rc::Rc<dyn ::std::any::Any>, across: &::std::rc::Rc<dyn ::std::any::Any>, mirror, pull| ::std::rc::Rc::new(SmeltListLinkEnd { state: ::std::rc::Rc::clone(&state), side, other, own: ::std::rc::Rc::downgrade(own), across: ::std::rc::Rc::downgrade(across), held: ::std::cell::RefCell::new(None), refused: ::std::cell::Cell::new(false), mirror, pull/*@if py_wide*/, carry: ::std::cell::OnceCell::new()/*@end*/ });
        smelt_list_sweep_links();
        SMELT_LIST_LINKS.with(|links| {
            let mut links = links.borrow_mut();
            let node = links.entry(address).or_default();
            node.ends.push(end(1, view_address, &own_any, &view_any, own_mirror, own_pull));
            if node.ends.len() == 2 { node.kept = Some(::std::rc::Rc::clone(&own_any)); }
            links.entry(view_address).or_default().ends.push(end(2, address, &view_any, &own_any, view_mirror, view_pull));
        });
        Ok(SmeltList::with_storage(self.id(), view))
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
            Err(_) => self.linked_view(move |value| Ok(forward(value)), move |value| Ok(back(value)), ::std::rc::Rc::new(|_, _, _, _, _| {}), |step| step()),
        }
    }
}
// @smelt:item-end

// @smelt:item into_linked_function_list when function_list_links
/// Put back each function of `taken` that `before` had already: converted there
/// and back it is an adapter of its own adapter, one deeper at every step.
fn smelt_list_keep_functions<S, F: ?Sized + 'static>(taken: &mut [::std::rc::Rc<F>], before: &[::std::rc::Rc<F>], _source: &::std::cell::RefCell<Vec<S>>, _from: usize, _index: usize) {
    let identity = |function: &::std::rc::Rc<F>| smelt_function_identity_of(::std::rc::Rc::as_ptr(function).cast::<()>() as usize);
    let held = before.iter().map(|function| (identity(function), function)).collect::<::std::collections::HashMap<_, _>>();
    for function in taken { if let Some(kept) = held.get(&identity(function)) { *function = ::std::rc::Rc::clone(kept); } }
}
impl<F: ?Sized + 'static> SmeltList<::std::rc::Rc<F>> {
    //~ This list at a slot whose functions have another type (a `((n: number)
    //~ => void)[]` at `((x: T) => void)[]` where `T` stays erased): the same
    //~ array, linked to it (see `smelt_list_sync`). `forward` and `back` wrap one
    //~ function each way, and a wrapped function is the function it wraps.
    fn into_linked_function_list<G: ?Sized + 'static>(self, forward: impl Fn(::std::rc::Rc<F>) -> ::std::rc::Rc<G> + 'static, back: impl Fn(::std::rc::Rc<G>) -> ::std::rc::Rc<F> + 'static) -> SmeltList<::std::rc::Rc<G>> {
        let own: ::std::rc::Rc<dyn ::std::any::Any> = self.storage();
        if let Ok(same) = own.downcast() { return SmeltList::with_storage(self.id(), same); }
        match self.try_linked_view((move |_, value| Ok(forward(value)), ::std::rc::Rc::new(smelt_list_keep_functions), |step| step()), (move |_, value| Ok(back(value)), ::std::rc::Rc::new(smelt_list_keep_functions), |step| step())) { Ok(view) => view, Err(error) => smelt_list_throw(error) }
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
//~ (`smelt_list_hole_from`) and a value like any other elsewhere: an element
//~ type that excludes it throws.

/// The `TypeError` of a typed list that holds a value of another kind.
fn smelt_list_foreign(expected: &str, actual: &str) -> SmeltPanic { SmeltPanic { class: "TypeError".to_owned(), message: format!("Smelt list cast: expected {expected}, got {actual}") } }

/// Run `step`, which converts erased elements to the typed element. A value
/// whose own conversion throws (`undefined` at a record) is one the element
/// cannot hold like any other, so the throw is answered: the code that runs a
/// step may be the erased side writing, or a use of an unrelated list.
fn smelt_list_typed_step(step: impl FnOnce() -> SmeltListStep) -> SmeltListStep { smelt_converted(step).unwrap_or_else(SmeltListStep::Foreign) }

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
            Err(_) => self.linked_view(move |value| smelt_list_cross(&erase(&value), erase_view), move |value| smelt_list_cross(&erase_view(&value), erase), ::std::rc::Rc::new(|_, _, _, _, _| {}), |step| smelt_list_typed_step(step)),
        }
    }
}
// @smelt:item-end

// @smelt:item into_linked_unknown_list when unknown & list_links
impl<T: 'static> SmeltList<T> {
    //~ The erased list this one is linked to, when there is one: it may hold
    //~ values this one cannot, so it is what the array erases to. Only a
    //~ linked buffer has weak handles.
    fn erased_view(&self) -> Option<SmeltList<SmeltUnknown>> {
        if ::std::rc::Rc::weak_count(&self.values) == 0 { return None; }
        SMELT_LIST_LINKS.with(|links| smelt_list_view(&links.borrow(), smelt_list_address(&self.values), None)).map(|erased| SmeltList::with_storage(self.id(), erased))
    }
}

impl<T: SmeltFromUnknown + Clone + 'static> SmeltList<T> {
    //~ This list at an erased-element slot: an erased-element list with this
    //~ list's identity, linked to it (see `smelt_list_sync`). `expected` is the
    //~ element's JavaScript kind; `erase` erases one element.
    fn into_linked_unknown_list(self, expected: &'static str, erase: impl Fn(T) -> SmeltUnknown + 'static) -> SmeltList<SmeltUnknown> {
        let erase = ::std::rc::Rc::new(erase);
        let forward = { let erase = ::std::rc::Rc::clone(&erase); move |value| Ok(smelt_list_slot_unknown(value, &*erase)) };
        let adopt = { let erase = ::std::rc::Rc::clone(&erase); move |typed: &mut [T], _: &[T], erased: &::std::cell::RefCell<Vec<SmeltUnknown>>, from: usize, index: usize| smelt_list_adopt_slots(typed, erased, from, index, &*erase) };
        //~ Only a `number` has a value for a hole (`smelt_list_hole_from`).
        let holds_holes = ::std::any::TypeId::of::<T>() == ::std::any::TypeId::of::<f64>();
        //~ One erased element at the typed element type, or the error when it does not round-trip.
        let narrow = move |value: SmeltUnknown| { if matches!(value, SmeltUnknown::Undefined) && holds_holes { return Ok(smelt_list_hole_from(&T::smelt_from_unknown)); } let held = T::smelt_from_unknown(value.clone()); if smelt_live_same_content(&erase(held.clone()), &value, 0) { Ok(held) } else { Err(smelt_list_foreign(expected, value.list_item_kind())) } };
        self.linked_view(forward, narrow, ::std::rc::Rc::new(adopt), |step| smelt_list_typed_step(step))
    }
}

/// The erased array `array` at the element type `T`: the typed list it is a view
/// of, the typed view it already has, or a new one linked to it
/// (`smelt_list_sync`), so a write through either is one write. `convert` and
/// `erase` convert one element each way; `convert` is told its place, which says
/// what an element of a tuple is.
//~
//~ The array may hold a value `T` cannot (a string where the source asserts
//~ `number[]`): the typed side reads what `convert` makes of it, as a single
//~ read `o.xs[0] as number` does, and the array keeps the value itself until
//~ typed code writes that slot (`smelt_list_keep_slots`).
fn smelt_typed_array_list<T: Clone + 'static>(array: impl Into<SmeltArray>, convert: impl Fn(usize, SmeltUnknown) -> T + Clone + 'static, erase: impl Fn(T) -> SmeltUnknown + Clone + 'static) -> SmeltList<T> {
    let array: SmeltArray = array.into();
    if let Some(live) = array.live_typed::<T>() { return live; }
    if let Some(shared) = smelt_shared_list::<T>(&array) { return shared; }
    array.widen_view();
    let (typed, erased) = smelt_erased_link(convert, erase);
    let list = match SmeltList::<SmeltUnknown>::with_storage(array.id(), array.storage()).try_linked_view(typed, erased) { Ok(list) => list, Err(error) => smelt_list_throw(error) };
    //~ Properties of the array itself (`xs.total = 3`) live as long as either.
    smelt_array_props_adopt(array.id(), &list.storage());
    list
}

/// The two directions, to the typed side and to the erased one, of a link whose
/// erased side may hold what a `T` cannot.
fn smelt_erased_link<T: Clone + 'static>(convert: impl Fn(usize, SmeltUnknown) -> T + Clone + 'static, erase: impl Fn(T) -> SmeltUnknown + Clone + 'static) -> (SmeltListEnd<impl Fn(usize, SmeltUnknown) -> Result<T, SmeltPanic> + 'static, SmeltUnknown, T>, SmeltListEnd<impl Fn(usize, T) -> Result<SmeltUnknown, SmeltPanic> + 'static, T, SmeltUnknown>) {
    //~ `undefined` is the hole of a `number[]` (`smelt_list_hole_from`).
    let read = move |index: usize, value: SmeltUnknown| match (&smelt_number_hole() as &dyn ::std::any::Any).downcast_ref::<T>() { Some(hole) if matches!(value, SmeltUnknown::Undefined) => hole.clone(), _ => convert(index, value) };
    let adopt = { let erase = erase.clone(); move |typed: &mut [T], _: &[T], erased: &::std::cell::RefCell<Vec<SmeltUnknown>>, from: usize, index: usize| smelt_list_adopt_slots(typed, erased, from, index, &erase) };
    let keep = { let (read, erase) = (read.clone(), erase.clone()); move |taken: &mut [SmeltUnknown], before: &[SmeltUnknown], typed: &::std::cell::RefCell<Vec<T>>, _: usize, _: usize| {
        //~ A mirrored element replaces nothing.
        if before.is_empty() { return; }
        let erased = |index: usize| typed.try_borrow().ok()?.get(index).cloned().map(|value| smelt_list_slot_unknown(value, &erase));
        smelt_list_keep_slots(taken, before, &erased, &|index, value| smelt_list_slot_unknown(read(index, value), &erase));
    } };
    let widen = move |_, value| Ok(smelt_list_slot_unknown(value, &erase));
    ((move |index, value| Ok(read(index, value)), ::std::rc::Rc::new(adopt), |step| smelt_list_typed_step(step)), (widen, ::std::rc::Rc::new(keep), |step| step()))
}

/// The identity of an erased object or array.
const fn smelt_list_identity(value: &SmeltUnknown) -> Option<usize> { match value { SmeltUnknown::Object(object) => Some(object.id), SmeltUnknown::Array(array) => Some(array.id()), _ => None } }

/// Put back in `taken`, the typed side's elements erased, each value of
/// `before` that typed code did not write: the object an element still is,
/// wherever it moved to, and a value that only reads as the element.
/// `erased` erases one typed element again, and `through` is a value read at
/// the typed element and erased again.
//~
//~ An element that is a handle (a reference record, a list) has the same
//~ identity each time it is erased, so it is the object of `before` it was read
//~ from, whatever was written to it, or it is a new one.
//~
//~ A record stored by value has no identity of its own: each erasure of it is a
//~ new object. Such an element is an object of `before` with its content that no
//~ other element is: the one at its place, counted from either end, else the
//~ first left. The same finds a value the element type cannot hold. Values
//~ that read alike are the only ones it can confuse.
fn smelt_list_keep_slots(taken: &mut [SmeltUnknown], before: &[SmeltUnknown], erased: &dyn Fn(usize) -> Option<SmeltUnknown>, through: &dyn Fn(usize, SmeltUnknown) -> SmeltUnknown) {
    let read = before.iter().enumerate().map(|(at, value)| through(at, value.clone())).collect::<Vec<_>>();
    let places_by_identity = |values: &[SmeltUnknown]| values.iter().enumerate().filter_map(|(index, value)| Some((smelt_list_identity(value)?, index))).collect::<::std::collections::HashMap<_, _>>();
    let (objects, handles) = (places_by_identity(before), places_by_identity(&read));
    let all_read_as_themselves = before.iter().zip(&read).all(|(value, read)| smelt_list_identity(value).is_some() || smelt_live_same_content(value, read, 0));
    let (length, mut left, mut moved) = (taken.len(), ::std::vec![true; before.len()], Vec::new());
    let mut keep = |slot: &mut SmeltUnknown, at: Option<usize>| {
        let Some(((value, reads), free)) = at.and_then(|at| before.get(at).zip(read.get(at)).zip(left.get_mut(at))) else { return false };
        let kept = *free && smelt_live_same_content(reads, slot, 0);
        if kept { *slot = value.clone(); *free = false; }
        kept
    };
    for (index, slot) in taken.iter_mut().enumerate() {
        let id = smelt_list_identity(slot);
        if id.is_none() && all_read_as_themselves { continue; }
        if let Some(value) = id.and_then(|id| before.get(*handles.get(&id)?)) { *slot = value.clone(); continue; }
        if let Some(at) = id.and_then(|id| objects.get(&id)) { let _ = keep(slot, Some(*at)); continue; }
        //~ A handle that was read from none of them is a new object.
        if id.is_some() && erased(index).is_some_and(|again| smelt_list_identity(&again) == id) { continue; }
        let from_end = index.checked_add(before.len()).and_then(|end| end.checked_sub(length));
        if !keep(slot, Some(index)) && !keep(slot, from_end) { moved.push(slot); }
    }
    if moved.is_empty() { return; }
    let mut places = ::std::collections::HashMap::<u64, ::std::collections::VecDeque<usize>>::new();
    for (index, value) in read.iter().enumerate() { places.entry(smelt_live_content_hash(value, 0)).or_default().push_back(index); }
    for slot in moved {
        let Some(places) = places.get_mut(&smelt_live_content_hash(slot, 0)) else { continue };
        while let Some(at) = places.pop_front() { if keep(slot, Some(at)) { break; } }
    }
}

/// The `SmeltList<T>` the erased array `array` already is: its own buffer when
/// `T` is the erased value itself, or the list of `T`s linked to it.
fn smelt_shared_list<T: 'static>(array: &SmeltArray) -> Option<SmeltList<T>> {
    let erased = ::std::any::TypeId::of::<T>() == ::std::any::TypeId::of::<SmeltUnknown>();
    let buffer = match array.live_typed::<SmeltUnknown>() { Some(widened) => widened.storage(), None if !erased && array.live_view().is_some() => return None, None => array.storage() };
    let shared = match (::std::rc::Rc::clone(&buffer) as ::std::rc::Rc<dyn ::std::any::Any>).downcast() {
        Ok(same) => Some(same),
        Err(_) if ::std::rc::Rc::weak_count(&buffer) == 0 => None,
        Err(_) => SMELT_LIST_LINKS.with(|links| smelt_list_view(&links.borrow(), smelt_list_address(&buffer), None)),
    };
    shared.map(|values| SmeltList::with_storage(array.id(), values))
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
    let holds_arrays = slots.iter().skip(from).chain(slots.get(index)).any(|slot| matches!(slot, SmeltUnknown::Array(_)));
    if !holds_arrays { return; }
    for at in (from..typed.len()).chain((index < from).then_some(index)) {
        if let (Some(value), Some(slot)) = (typed.get(at), slots.get_mut(at)) && matches!(slot, SmeltUnknown::Array(_)) && let view @ SmeltUnknown::Array(_) = erase(value.clone()) && matches!(&view, SmeltUnknown::Array(array) if smelt_array_is_view(array)) { *slot = view; }
    }
}

impl SmeltList<SmeltUnknown> {
    //~ This list as an element of an erased list: the same array, never a copy.
    fn into_shared_unknown(self) -> SmeltUnknown { SmeltUnknown::Array(self.into()) }
}
// @smelt:item-end

// @smelt:item into_seen_list when unknown & list_links & viewed_lists
impl<S: SmeltFromUnknown + Clone + 'static> SmeltList<S> {
    //~ This list, a property of an object seen through an interface at other
    //~ type arguments: the same array, linked to it (`smelt_list_sync`). An item
    //~ one side cannot hold reads there as its conversion, and stays what it is
    //~ on the other until that place is written.
    fn into_seen_list<D: SmeltFromUnknown + Clone + 'static>(self, erase: fn(&S) -> SmeltUnknown, erase_view: fn(&D) -> SmeltUnknown) -> SmeltList<D> {
        let own: ::std::rc::Rc<dyn ::std::any::Any> = self.storage();
        if let Ok(same) = own.downcast() { return SmeltList::with_storage(self.id(), same); }
        let there = (move |_, value: S| Ok(D::smelt_from_unknown(erase(&value))), ::std::rc::Rc::new(move |taken: &mut [D], before: &[D], _: &::std::cell::RefCell<Vec<S>>, _: usize, _: usize| smelt_list_keep_foreign(taken, before, erase, erase_view)) as SmeltListSettled<S, D>, smelt_list_seen_step as SmeltListRun);
        let back = (move |_, value: D| Ok(S::smelt_from_unknown(erase_view(&value))), ::std::rc::Rc::new(move |taken: &mut [S], before: &[S], _: &::std::cell::RefCell<Vec<D>>, _: usize, _: usize| smelt_list_keep_foreign(taken, before, erase_view, erase)) as SmeltListSettled<D, S>, smelt_list_seen_step as SmeltListRun);
        match self.try_linked_view(there, back) { Ok(view) => view, Err(error) => smelt_list_throw(error) }
    }
}
/// Run a step whose conversion may refuse a value.
fn smelt_list_seen_step(step: &dyn Fn() -> SmeltListStep) -> SmeltListStep { smelt_list_typed_step(step) }
/// Put back in `taken` each item of `before` that an `S` cannot hold and that the side
/// of `S`s did not write.
fn smelt_list_keep_foreign<S: SmeltFromUnknown, D: SmeltFromUnknown>(taken: &mut [D], before: &[D], erase: fn(&S) -> SmeltUnknown, erase_own: fn(&D) -> SmeltUnknown) {
    let through = |value: SmeltUnknown| erase(&S::smelt_from_unknown(value));
    let held = before.iter().map(erase_own).collect::<Vec<_>>();
    if held.iter().all(|value| smelt_live_same_content(&through(value.clone()), value, 0)) { return; }
    let mut slots = taken.iter().map(erase_own).collect::<Vec<_>>();
    smelt_list_keep_slots(&mut slots, &held, &|_| None, &|_, value| through(value));
    for (item, slot) in taken.iter_mut().zip(slots) { if !smelt_live_same_content(&erase_own(item), &slot, 0) { *item = D::smelt_from_unknown(slot); } }
}
// @smelt:item-end

// @smelt:item smelt_list_check when unknown & list_links & list_check
/// The `TypeError` the next use of `list` would throw, answered instead, so the
/// `try` that use stands in catches it.
fn smelt_list_check<T>(list: &SmeltList<T>) -> Result<(), Box<dyn ::std::error::Error>> { if ::std::rc::Rc::weak_count(&list.values) == 0 { return Ok(()); } smelt_list_settle(::std::rc::Rc::as_ptr(&list.values).cast::<()>() as usize, false).map_err(|error| { SMELT_PANIC_VALUE.with(|slot| slot.borrow_mut().take()); smelt_throw(smelt_panic_error_value(&error)) }) }
// @smelt:item-end
