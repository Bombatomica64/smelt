// One JavaScript array seen at several element types.
//
// `Dog[]` handed to an `Animal[]` parameter, `number[]` to `unknown[]`, is the
// SAME array there: a write through either is read through the other, `===`
// holds, however long both live. A Rust `Vec` has one element type, so each
// element type the array is seen at has a buffer of its own, a VIEW, and the
// views of one array form a GROUP that keeps them in step.

// @smelt:item smelt_list_sync when list_groups
//~ How a group stays in step.
//~
//~ The group counts the writes (`now`), and each view records the count its
//~ buffer holds (`at`). A view used while behind is brought up first, by an
//~ EDGE: the conversion, made where the program converted the list, from a view
//~ that is up to date. Reads after reads cost nothing, and only the first use
//~ after a write elsewhere converts the elements. An index store or a push
//~ spelled `set_index`/`push_item` copies just that element to every view that
//~ was in step (`smelt_list_mirror`), so a loop alternating between two views
//~ stays linear.
//~
//~ A view has at most one buffer per element type: a second conversion hands
//~ out the same one.
//~
//~ Ownership: the table holds `Weak`s. It holds a buffer STRONGLY in two cases:
//~ the view wrote last and another one is still behind, so dropping its last
//~ list (a callee returning after `xs.reverse()`) loses nothing; or it stands
//~ between two others, whose only path it is. A view no list uses and neither
//~ case holds leaves the group, and a group of one is no group: the list left
//~ is a plain list again, and its accesses skip the table (its buffer has no
//~ weak handle). The check for held views nobody uses runs once per as many
//~ list operations as there are held ones, and a new link sweeps the table once
//~ it has doubled, so all of it is O(1) amortized.
//~
//~ A value a narrower view cannot hold (an `Animal` pushed into a `Dog[]`
//~ through `Animal[]`, which TypeScript accepts) stays in the wider ones. The
//~ narrow view still knows the array's length, and an element that is not
//~ that value; a use that meets the value throws a `TypeError`.
//~
//~ The table keys are buffer addresses, which the `Weak`s keep from being
//~ reused.

//~ How bringing one view up to date from another went.
enum SmeltListStep {
    //~ In step.
    Done,
    //~ A borrow is outstanding: stay behind, and try again on the next use.
    Busy,
    //~ A buffer is gone.
    Gone,
    //~ The source holds a value this element type cannot hold: the error a use of it throws.
    Foreign(SmeltPanic),
}

/// One element type's buffer of an array.
struct SmeltListView {
    //~ The buffer's address.
    address: usize,
    //~ The buffer's element type.
    element: ::std::any::TypeId,
    //~ The buffer.
    buffer: ::std::rc::Weak<dyn ::std::any::Any>,
    //~ A strong handle on the buffer while the group needs it (see the item comment).
    held: ::std::cell::RefCell<Option<::std::rc::Rc<dyn ::std::any::Any>>>,
    //~ The write the buffer's contents are of.
    at: ::std::cell::Cell<u64>,
    //~ The write this view last refused (it cannot hold a value of it), so a
    //~ read of one element does not try the whole buffer again.
    refused_at: ::std::cell::Cell<u64>,
    //~ The buffer's length.
    count: ::std::rc::Rc<dyn Fn() -> Option<usize>>,
    //~ Puts the buffer's elements at these indices, in this order, in place of all of them.
    rearrange: ::std::rc::Rc<dyn Fn(&[usize])>,
}
impl SmeltListView {
    fn new<T: Clone + 'static>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, at: u64) -> Self {
        let weak = ::std::rc::Rc::downgrade(values);
        let (buffer, reordered): (::std::rc::Weak<dyn ::std::any::Any>, _) = (weak.clone(), weak.clone());
        Self { address: smelt_list_address(values), element: ::std::any::TypeId::of::<T>(), buffer, held: ::std::cell::RefCell::new(None), at: ::std::cell::Cell::new(at), refused_at: ::std::cell::Cell::new(u64::MAX), count: ::std::rc::Rc::new(move || weak.upgrade().and_then(|values| values.try_borrow().ok().map(|values| values.len()))), rearrange: ::std::rc::Rc::new(move |order: &[usize]| if let Some(values) = reordered.upgrade() { let mut values = values.borrow_mut(); *values = order.iter().filter_map(|index| values.get(*index).cloned()).collect(); }) }
    }
    //~ Whether no list has this buffer any more.
    fn is_unused(&self) -> bool { self.buffer.strong_count() == usize::from(self.held.borrow().is_some()) }
}

/// The conversion of one view of an array to another.
struct SmeltListEdge {
    //~ The buffers' addresses.
    from: usize,
    to: usize,
    //~ Rebuild the whole target.
    all: ::std::rc::Rc<dyn Fn() -> SmeltListStep>,
    //~ Copy one element (`usize::MAX`: none) and any change of length.
    one: ::std::rc::Rc<dyn Fn(usize) -> SmeltListStep>,
    //~ One element converted, as a `Box<T>`; `None` past the end.
    element: ::std::rc::Rc<dyn Fn(usize) -> Option<Result<Box<dyn ::std::any::Any>, SmeltPanic>>>,
    //~ Put a `Vec` of the source's elements in the target, at a position, in
    //~ place of a number of its own: a write by a view that is behind.
    splice: ::std::rc::Rc<dyn Fn(usize, usize, Box<dyn ::std::any::Any>) -> SmeltListStep>,
}

/// The views of one array.
struct SmeltListGroup {
    //~ The writes so far.
    now: ::std::cell::Cell<u64>,
    //~ The view that wrote last.
    writer: ::std::cell::Cell<usize>,
    //~ Whether a view behind refused the last write (a value it cannot hold):
    //~ trying again would convert the whole buffer to the same answer.
    refused: ::std::cell::Cell<bool>,
    views: ::std::cell::RefCell<Vec<::std::rc::Rc<SmeltListView>>>,
    edges: ::std::cell::RefCell<Vec<::std::rc::Rc<SmeltListEdge>>>,
}

type SmeltListEntry = (::std::rc::Rc<SmeltListGroup>, ::std::rc::Rc<SmeltListView>);

thread_local! {
    //~ Every view of a group, by its buffer's address.
    static SMELT_LIST_LINKS: ::std::cell::RefCell<SmeltAddressMap<SmeltListEntry>> = ::std::cell::RefCell::new(SmeltAddressMap::default());
    //~ The table size at which making a link sweeps the views nobody uses.
    static SMELT_LIST_SWEEP_AT: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(16) };
    //~ The addresses of the held views, and their number: with none, no write can be orphaned.
    static SMELT_LIST_HELD: ::std::cell::RefCell<::std::collections::HashSet<usize>> = ::std::cell::RefCell::new(::std::collections::HashSet::new());
    static SMELT_LIST_HELD_COUNT: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(0) };
    //~ List operations since the held views were last checked.
    static SMELT_LIST_HELD_AGE: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(0) };
}

fn smelt_list_address<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>) -> usize { ::std::rc::Rc::as_ptr(values).cast::<()>() as usize }

/// The group and view of the buffer at `address`, when it has one.
fn smelt_list_entry(address: usize) -> Option<SmeltListEntry> { SMELT_LIST_LINKS.with(|links| links.borrow().get(&address).map(|(group, view)| (::std::rc::Rc::clone(group), ::std::rc::Rc::clone(view)))) }

/// Whether a read of the buffer at `address` has nothing to do first: it holds
/// the last write, and every view of its group is in use.
fn smelt_list_in_step(address: usize) -> bool { SMELT_LIST_LINKS.with(|links| links.borrow().get(&address).is_none_or(|(group, view)| view.at.get() == group.now.get() && !group.views.borrow().iter().any(|view| view.is_unused()))) }

impl SmeltListGroup {
    fn view(&self, address: usize) -> Option<::std::rc::Rc<SmeltListView>> { self.views.borrow().iter().find(|view| view.address == address).cloned() }
    //~ The edges into (`to`) or out of the view at `address`.
    fn edges_at(&self, address: usize, to: bool) -> Vec<::std::rc::Rc<SmeltListEdge>> { self.edges.borrow().iter().filter(|edge| (if to { edge.to } else { edge.from }) == address).cloned().collect() }

    //~ Bring `view` up to date. A view whose neighbours are behind as well
    //~ brings one of them up first; one that cannot hold a value is passed by
    //~ when another path leads here. `Ok` with the view still behind: a borrow
    //~ was outstanding.
    fn bring_up(&self, view: &SmeltListView, visited: &mut Vec<usize>) -> Result<(), SmeltPanic> {
        let now = self.now.get();
        if view.at.get() == now { return Ok(()); }
        visited.push(view.address);
        let mut refusal = None;
        let edges = self.edges_at(view.address, true);
        for through in [false, true] {
            for edge in &edges {
                let Some(source) = self.view(edge.from) else { continue };
                if through && source.at.get() != now {
                    if visited.contains(&source.address) { continue; }
                    if let Err(error) = self.bring_up(&source, visited) { refusal = Some(error); }
                } else if through { continue; }
                if source.at.get() != now { continue; }
                match (edge.all)() {
                    SmeltListStep::Done => { view.at.set(now); return Ok(()); }
                    SmeltListStep::Foreign(error) => refusal = Some(error),
                    SmeltListStep::Busy | SmeltListStep::Gone => {}
                }
            }
        }
        refusal.map_or(Ok(()), Err)
    }

    //~ Record a write through `view`.
    fn wrote(&self, view: &SmeltListView) { self.now.set(self.now.get() + 1); view.at.set(self.now.get()); self.writer.set(view.address); self.refused.set(false); }

    //~ Record a write through `view` of its element `index` (`usize::MAX`: none)
    //~ or of its last ones, and copy it to the views that were in step.
    fn spread(&self, view: &SmeltListView, index: usize) {
        let before = self.now.get();
        let in_step = view.at.get() == before;
        self.wrote(view);
        let mut work = if in_step { vec![view.address] } else { Vec::new() };
        while let Some(from) = work.pop() {
            for edge in self.edges_at(from, false) {
                let Some(target) = self.view(edge.to).filter(|target| target.at.get() == before) else { continue };
                // A value the target cannot take leaves it behind: its next use of the list decides.
                if matches!((edge.one)(index), SmeltListStep::Done) { target.at.set(self.now.get()); work.push(target.address); }
            }
        }
        self.settle_holds();
    }

    //~ An edge out of (`to`: into) the view at `address`, whose other end is up to date.
    fn current_edge(&self, address: usize, to: bool) -> Option<::std::rc::Rc<SmeltListEdge>> { self.edges_at(address, to).into_iter().find(|edge| self.view(if to { edge.from } else { edge.to }).is_some_and(|other| other.at.get() == self.now.get())) }

    //~ Whether the view at `address` stands between two others, which convert
    //~ to each other by no other path.
    fn separates(&self, address: usize) -> bool {
        let edges = self.edges.borrow();
        let near = |from: usize| edges.iter().filter(move |edge| edge.from == from && edge.to != address).map(|edge| edge.to);
        let neighbours = near(address).collect::<Vec<_>>();
        let Some(first) = neighbours.first() else { return false };
        if neighbours.len() == 1 { return false; }
        let mut reached = vec![*first];
        let mut next = 0;
        while let Some(from) = reached.get(next).copied() {
            next += 1;
            for to in near(from) { if !reached.contains(&to) { reached.push(to); } }
        }
        neighbours.iter().any(|neighbour| !reached.contains(neighbour))
    }

    //~ Hold the buffers the group needs and let go of the others.
    fn settle_holds(&self) {
        let now = self.now.get();
        let views = self.views.borrow().clone();
        let behind = views.iter().any(|view| view.at.get() != now);
        for view in &views {
            let hold = (behind && self.writer.get() == view.address) || self.separates(view.address);
            if hold == view.held.borrow().is_some() { continue; }
            let buffer = if hold { view.buffer.upgrade() } else { None };
            smelt_list_held_changed(view.address, buffer.is_some());
            drop(view.held.replace(buffer));
        }
    }

    //~ Drop the views no list uses and no other view needs.
    fn prune(&self) {
        loop {
            let now = self.now.get();
            let views = self.views.borrow().clone();
            let all_unused = views.iter().all(|view| view.is_unused());
            let gone = views.iter().filter(|view| view.is_unused() && (all_unused || (!self.separates(view.address) && (view.at.get() != now || views.iter().any(|other| other.address != view.address && other.at.get() == now))))).map(|view| view.address).take(if all_unused { usize::MAX } else { 1 }).collect::<Vec<_>>();
            if gone.is_empty() { break; }
            for address in gone { self.leave(address); }
        }
        let last = match self.views.borrow().as_slice() { [last] => Some(last.address), _ => None };
        if let Some(last) = last { self.leave(last); } else { self.settle_holds(); }
    }

    //~ Take the view at `address` out of the group.
    fn leave(&self, address: usize) {
        let dropped = (SMELT_LIST_LINKS.with(|links| links.borrow_mut().remove(&address)), self.view(address));
        self.views.borrow_mut().retain(|view| view.address != address);
        let edges = { let mut edges = self.edges.borrow_mut(); let (gone, kept): (Vec<_>, Vec<_>) = edges.drain(..).partition(|edge| edge.from == address || edge.to == address); *edges = kept; gone };
        smelt_list_held_changed(address, false);
        drop((dropped, edges));
    }
}

/// Record that the view at `address` is held (`held`) or no longer is.
fn smelt_list_held_changed(address: usize, held: bool) {
    let count = SMELT_LIST_HELD.with(|views| { let mut views = views.borrow_mut(); if held { views.insert(address); } else { views.remove(&address); } views.len() });
    SMELT_LIST_HELD_COUNT.with(|total| total.set(count));
}

/// Bring the buffer `values` up to date with the array it is a view of, and
/// record a write through it (`write`).
#[inline]
fn smelt_list_sync<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, write: bool) {
    if SMELT_LIST_HELD_COUNT.with(::std::cell::Cell::get) != 0 { smelt_list_release_orphans(); }
    if ::std::rc::Rc::weak_count(values) == 0 { return; }
    smelt_list_sync_linked(smelt_list_address(values), write);
}

/// [`smelt_list_sync`] for a buffer that has a weak handle.
#[inline(never)]
fn smelt_list_sync_linked(address: usize, write: bool) {
    if !write && smelt_list_in_step(address) { return; }
    if let Err(error) = smelt_list_settle(address, write) { smelt_list_throw(error); }
}

/// Bring the buffer at `address` up to date, or answer the error of a value
/// written through another view that its element cannot hold.
fn smelt_list_settle(address: usize, write: bool) -> Result<(), SmeltPanic> {
    let Some((group, view)) = smelt_list_entry(address) else { return Ok(()) };
    let behind = view.at.get() != group.now.get();
    if behind && let Err(error) = group.bring_up(&view, &mut Vec::new()) { view.refused_at.set(group.now.get()); return Err(error); }
    if write { group.wrote(&view); }
    if behind || write { group.settle_holds(); }
    if group.views.borrow().iter().any(|view| view.is_unused()) { group.prune(); }
    Ok(())
}

/// Copy element `index` of the buffer `values` (and any change of length) to
/// the views that were in step with it, after an index store or a push.
fn smelt_list_mirror<T>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, index: usize) {
    if ::std::rc::Rc::weak_count(values) == 0 { return; }
    let Some((group, view)) = smelt_list_entry(smelt_list_address(values)) else { return };
    group.spread(&view, index);
}

/// The view of `values` in its group when it is left behind by a value it
/// cannot hold; `None` once its own buffer is the answer.
#[inline]
fn smelt_list_refusing<T: 'static>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>) -> Option<SmeltListEntry> {
    if !smelt_list_may_link::<T>() { return None; }
    if SMELT_LIST_HELD_COUNT.with(::std::cell::Cell::get) != 0 { smelt_list_release_orphans(); }
    if ::std::rc::Rc::weak_count(values) == 0 { return None; }
    smelt_list_refusing_linked(smelt_list_address(values))
}

/// [`smelt_list_refusing`] for a buffer that has a weak handle.
#[inline(never)]
fn smelt_list_refusing_linked(address: usize) -> Option<SmeltListEntry> {
    if smelt_list_in_step(address) { return None; }
    let (group, view) = smelt_list_entry(address)?;
    if view.refused_at.get() != group.now.get() { smelt_list_settle(address, false).err()?; }
    Some((group, view))
}

/// The length of the array `values` is a view of, while it holds a value this
/// view cannot; `None` when the buffer's own length is the answer.
#[inline]
fn smelt_list_count<T: 'static>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>) -> Option<usize> {
    let (group, _) = smelt_list_refusing(values)?;
    let writer = group.view(group.writer.get())?;
    (writer.count)()
}

/// Element `index` of the array `values` is a view of, or the error of one this
/// view cannot hold. Such a value elsewhere in the array does not matter.
fn smelt_list_try_item<T: Clone + 'static>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, index: usize) -> Result<Option<T>, SmeltPanic> {
    if let Some((group, view)) = smelt_list_refusing(values) {
        let Some(edge) = group.current_edge(view.address, true) else { return smelt_list_settle(view.address, false).map(|()| None) };
        return match (edge.element)(index) { None => Ok(None), Some(Ok(value)) => Ok(value.downcast::<T>().ok().map(|value| *value)), Some(Err(error)) => Err(error) };
    }
    Ok(values.borrow().get(index).cloned())
}

/// Element `index` of the array `values` is a view of; one it cannot hold throws.
fn smelt_list_item<T: Clone + 'static>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, index: usize) -> Option<T> { smelt_list_try_item(values, index).unwrap_or_else(|error| smelt_list_throw(error)) }

/// Put `items` in place of `delete` elements from `start` of the array `behind`
/// is a view of. It stays behind, left there by a value it cannot hold: the
/// write goes to an up-to-date view, and touches that value only where it
/// replaces it.
fn smelt_list_splice_behind<T: 'static>((group, view): &SmeltListEntry, start: usize, delete: usize, items: Vec<T>) {
    let Some((edge, target)) = group.current_edge(view.address, false).and_then(|edge| { let target = group.view(edge.to)?; Some((edge, target)) }) else {
        // No view that is up to date takes this one's elements: this write throws, as a read would.
        if let Err(error) = smelt_list_settle(view.address, false) { smelt_list_throw(error); }
        return;
    };
    let (added, before) = (items.len(), (target.count)().unwrap_or(0));
    if let SmeltListStep::Foreign(error) = (edge.splice)(start, delete, Box::new(items)) { smelt_list_throw(error); }
    // One element, or a change at the end, reaches the other views as a store
    // or a push does; any other change leaves them behind.
    if (added == 1 && delete == 1) || (added.min(delete) == 0 && start.saturating_add(delete) >= before) { group.spread(&target, start); } else { group.wrote(&target); group.settle_holds(); }
    // The value it refuses is still there.
    if delete == 0 { view.refused_at.set(group.now.get()); }
}

/// Put the elements of the array `behind` is a view of in the order `order`
/// answers for their number. It stays behind, left there by a value it cannot
/// hold, which moves with the others: no element is converted.
fn smelt_list_rearrange_behind((group, view): &SmeltListEntry, order: impl FnOnce(usize) -> Vec<usize>) {
    let current = group.views.borrow().iter().find(|other| other.at.get() == group.now.get()).cloned();
    let Some(current) = current else {
        if let Err(error) = smelt_list_settle(view.address, false) { smelt_list_throw(error); }
        return;
    };
    (current.rearrange)(&order((current.count)().unwrap_or(0)));
    group.wrote(&current);
    group.settle_holds();
}

/// The elements of a list, read one at a time.
#[allow(dead_code)]
enum SmeltListElements<'a, T> {
    //~ The list's own buffer.
    Whole(::std::cell::Ref<'a, Vec<T>>),
    //~ The buffer lacks a value another view holds: each element is asked for
    //~ when it is reached, and kept.
    Each(&'a SmeltList<T>, Vec<::std::cell::OnceCell<T>>),
}
#[allow(dead_code)]
impl<T: Clone + 'static> SmeltListElements<'_, T> {
    fn len(&self) -> usize { match self { Self::Whole(values) => values.len(), Self::Each(_, cells) => cells.len() } }
    //~ The element at `index`; `None` for one the list cannot hold.
    fn held_at(&self, index: usize) -> Option<&T> {
        match self {
            Self::Whole(values) => values.get(index),
            Self::Each(list, cells) => { let cell = cells.get(index)?; if cell.get().is_none() && let Ok(Some(value)) = smelt_list_try_item(&list.values, index) { let _ = cell.set(value); } cell.get() }
        }
    }
    //~ Every element, for code that is handed it: one the list cannot hold throws when it is reached.
    fn iter(&self) -> impl ::std::iter::DoubleEndedIterator<Item = &T> + ::std::iter::ExactSizeIterator {
        (0..self.len()).map(|index| self.held_at(index).unwrap_or_else(|| {
            let error = match self { Self::Each(list, _) => smelt_list_try_item(&list.values, index).err(), Self::Whole(_) => None };
            // The code that was handed an element before this one shortened the list.
            smelt_list_throw(error.unwrap_or_else(|| smelt_list_foreign("an element", "undefined")))
        }))
    }
    //~ The elements the list can hold, each with its index, for a search among
    //~ them: any other is none of the values the list's type has.
    fn held(&self) -> impl ::std::iter::DoubleEndedIterator<Item = (usize, &T)> { (0..self.len()).filter_map(|index| Some((index, self.held_at(index)?))) }
}

/// Bring the views in use up to date with every held one no list uses, and let
/// its buffer go. Checks the held views once per as many calls as there are.
#[cold]
fn smelt_list_release_orphans() {
    let age = SMELT_LIST_HELD_AGE.with(::std::cell::Cell::get) + 1;
    if age < SMELT_LIST_HELD_COUNT.with(::std::cell::Cell::get) { SMELT_LIST_HELD_AGE.with(|at| at.set(age)); return; }
    SMELT_LIST_HELD_AGE.with(|at| at.set(0));
    let held = SMELT_LIST_HELD.with(|held| held.borrow().iter().copied().collect::<Vec<_>>());
    for address in held {
        let Some((group, view)) = smelt_list_entry(address) else { continue };
        if !view.is_unused() { continue; }
        let views = group.views.borrow().clone();
        if !group.refused.get() {
            for other in views.iter().filter(|other| !other.is_unused()) {
                // It throws when a list next uses it.
                if group.bring_up(other, &mut Vec::new()).is_err() { group.refused.set(true); }
            }
        } else if views.iter().any(|other| !other.is_unused()) { continue; }
        group.settle_holds();
        group.prune();
    }
}

/// Drop every view nobody uses, once the table has doubled since the last sweep.
fn smelt_list_sweep_links() {
    if SMELT_LIST_LINKS.with(|links| links.borrow().len()) < SMELT_LIST_SWEEP_AT.with(::std::cell::Cell::get) { return; }
    let unused = SMELT_LIST_LINKS.with(|links| links.borrow().values().filter(|(_, view)| view.is_unused()).map(|(group, _)| ::std::rc::Rc::clone(group)).collect::<Vec<_>>());
    for group in unused { group.prune(); }
    SMELT_LIST_SWEEP_AT.with(|at| at.set((2 * SMELT_LIST_LINKS.with(|links| links.borrow().len())).max(16)));
}

/// The `TypeError` of a typed list that holds a value of another kind.
fn smelt_list_foreign(expected: &str, actual: &str) -> SmeltPanic { SmeltPanic { class: "TypeError".to_owned(), message: format!("Smelt list cast: expected {expected}, got {actual}") } }

/// Throw the `TypeError` of a typed list that holds a value of another kind.
#[cold]
#[inline(never)]
fn smelt_list_throw(error: SmeltPanic) -> ! { smelt_panic_raise(error) }

/// Run `step`, which converts elements to a narrower type. A value
/// whose own conversion throws (`undefined` at a record) is one the element
/// cannot hold like any other, so the throw is answered: the code that runs a
/// step may be another view writing, or a use of an unrelated list.
fn smelt_list_typed_step(step: impl FnOnce() -> SmeltListStep) -> SmeltListStep {
    smelt_panic_catch_enter();
    let stepped = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(step));
    smelt_panic_catch_leave();
    stepped.unwrap_or_else(|thrown| { /*@if unknown*/SMELT_PANIC_VALUE.with(|slot| slot.borrow_mut().take()); /*@end*/match thrown.downcast::<SmeltPanic>() { Ok(error) => SmeltListStep::Foreign(*error), Err(other) => ::std::panic::resume_unwind(other) } })
}

/// Bring `target` to `source`'s length and copy `source[index]` across, each
/// element converted by `convert`.
fn smelt_list_mirror_into<S: Clone, D>(source: &[S], target: &mut Vec<D>, index: usize, convert: &dyn Fn(S) -> Result<D, SmeltPanic>) -> SmeltListStep {
    if source.len() < target.len() { target.truncate(source.len()); }
    let start = target.len();
    for value in source.iter().skip(start) { match convert(value.clone()) { Ok(converted) => target.push(converted), Err(error) => return SmeltListStep::Foreign(error) } }
    if index < start && let (Some(value), Some(slot)) = (source.get(index), target.get_mut(index)) { match convert(value.clone()) { Ok(converted) => *slot = converted, Err(error) => return SmeltListStep::Foreign(error) } }
    SmeltListStep::Done
}

/// The conversion of the view `from` to the view `to`, each element by
/// `convert`. `throws`: a conversion may raise instead of answering an error.
/// `adopt(converted, source, from, index)` runs once the elements `from..` and
/// `index` are converted, with the source free to change.
fn smelt_list_edge<S: Clone + 'static, T: 'static>(from: &::std::rc::Rc<::std::cell::RefCell<Vec<S>>>, to: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, throws: bool, convert: impl Fn(S) -> Result<T, SmeltPanic> + 'static, adopt: impl Fn(&[T], &::std::cell::RefCell<Vec<S>>, usize, usize) + 'static) -> ::std::rc::Rc<SmeltListEdge> {
    let (source, target) = (::std::rc::Rc::downgrade(from), ::std::rc::Rc::downgrade(to));
    let (convert, adopt) = (::std::rc::Rc::new(convert), ::std::rc::Rc::new(adopt));
    let run = move |step: &dyn Fn() -> SmeltListStep| if throws { smelt_list_typed_step(step) } else { step() };
    let all = { let (source, target, convert, adopt) = (source.clone(), target.clone(), ::std::rc::Rc::clone(&convert), ::std::rc::Rc::clone(&adopt)); move || {
        let (Some(source), Some(target)) = (source.upgrade(), target.upgrade()) else { return SmeltListStep::Gone };
        run(&|| {
            let Ok(elements) = source.try_borrow() else { return SmeltListStep::Busy };
            let mut values = Vec::with_capacity(elements.len());
            for value in elements.iter() { match convert(value.clone()) { Ok(converted) => values.push(converted), Err(error) => return SmeltListStep::Foreign(error) } }
            drop(elements);
            target.try_borrow_mut().map_or(SmeltListStep::Busy, |mut target| { adopt(&values, &source, 0, 0); *target = values; SmeltListStep::Done })
        })
    } };
    let one = { let (source, target, convert) = (source.clone(), target.clone(), ::std::rc::Rc::clone(&convert)); move |index| {
        let (Some(source), Some(target)) = (source.upgrade(), target.upgrade()) else { return SmeltListStep::Gone };
        run(&|| {
            let (Ok(elements), Ok(mut target)) = (source.try_borrow(), target.try_borrow_mut()) else { return SmeltListStep::Busy };
            let held = target.len();
            let step = smelt_list_mirror_into(&elements, &mut target, index, &*convert);
            drop(elements);
            if matches!(step, SmeltListStep::Done) { adopt(&target, &source, held, index); }
            step
        })
    } };
    let splice = { let convert = ::std::rc::Rc::clone(&convert); move |start: usize, delete: usize, items: Box<dyn ::std::any::Any>| {
        let (Some(target), Ok(items)) = (target.upgrade(), items.downcast::<Vec<S>>()) else { return SmeltListStep::Gone };
        run(&|| {
            let mut values = Vec::with_capacity(items.len());
            for value in items.iter() { match convert(value.clone()) { Ok(converted) => values.push(converted), Err(error) => return SmeltListStep::Foreign(error) } }
            let mut elements = target.borrow_mut();
            let start = start.min(elements.len());
            let end = start.saturating_add(delete).min(elements.len());
            elements.splice(start..end, values).for_each(drop);
            SmeltListStep::Done
        })
    } };
    let element = move |index: usize| {
        let value = source.upgrade()?.try_borrow().ok()?.get(index).cloned()?;
        let mut answer = None;
        let step = smelt_list_typed_step(|| match convert(value) { Ok(converted) => { answer = Some(converted); SmeltListStep::Done } Err(error) => SmeltListStep::Foreign(error) });
        match (step, answer) { (SmeltListStep::Foreign(error), _) => Some(Err(error)), (_, Some(converted)) => Some(Ok(Box::new(converted) as Box<dyn ::std::any::Any>)), _ => None }
    };
    ::std::rc::Rc::new(SmeltListEdge { from: smelt_list_address(from), to: smelt_list_address(to), all: ::std::rc::Rc::new(all), one: ::std::rc::Rc::new(one), element: ::std::rc::Rc::new(element), splice: ::std::rc::Rc::new(splice) })
}

/// The buffer of the array at `address` whose elements are `T`s.
fn smelt_list_view_of<T: 'static>(address: usize) -> Option<::std::rc::Rc<::std::cell::RefCell<Vec<T>>>> {
    let (group, _) = smelt_list_entry(address)?;
    let view = group.views.borrow().iter().find(|view| view.element == ::std::any::TypeId::of::<T>()).and_then(|view| view.buffer.upgrade())?;
    view.downcast().ok()
}

/// The array `list` at the element type `T`: the same array, each element
/// converted by `to` there and by `back` here. `back` answers the error of a
/// value `S` cannot hold.
fn smelt_list_link<S: Clone + 'static, T: Clone + 'static>(list: SmeltList<S>, to: impl Fn(S) -> T + 'static, back: impl Fn(T) -> Result<S, SmeltPanic> + 'static) -> SmeltList<T> { smelt_list_link_adopting(list, to, back, |_, _, _, _| {}) }

/// [`smelt_list_link`], with what the conversion back does to the elements it
/// read (`smelt_list_edge`).
fn smelt_list_link_adopting<S: Clone + 'static, T: Clone + 'static>(list: SmeltList<S>, to: impl Fn(S) -> T + 'static, back: impl Fn(T) -> Result<S, SmeltPanic> + 'static, adopt: impl Fn(&[S], &::std::cell::RefCell<Vec<T>>, usize, usize) + 'static) -> SmeltList<T> {
    let id = list.id();
    let own = list.values;
    let address = smelt_list_address(&own);
    if let Some(existing) = smelt_list_view_of::<T>(address) { return SmeltList::with_storage(id, existing); }
    // A list left behind by a value it cannot hold gives what it has, and its
    // new view is as far behind: the first use of that one decides.
    let _ = smelt_list_refusing(&own);
    let values = ::std::rc::Rc::new(::std::cell::RefCell::new(own.borrow().iter().cloned().map(&to).collect::<Vec<T>>()));
    let (group, at) = smelt_list_group_of(&own);
    smelt_list_join(&group, &values, at);
    group.edges.borrow_mut().extend([smelt_list_edge(&own, &values, true, move |value| Ok(to(value)), |_, _, _, _| {}), smelt_list_edge(&values, &own, true, back, adopt)]);
    group.settle_holds();
    SmeltList::with_storage(id, values)
}

/// The group of the buffer `values`, a new one when it has none, and the write
/// its contents are of.
fn smelt_list_group_of<T: Clone + 'static>(values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>) -> (::std::rc::Rc<SmeltListGroup>, u64) {
    let address = smelt_list_address(values);
    if let Some((group, view)) = smelt_list_entry(address) { return (group, view.at.get()); }
    let group = ::std::rc::Rc::new(SmeltListGroup { now: ::std::cell::Cell::new(0), writer: ::std::cell::Cell::new(address), refused: ::std::cell::Cell::new(false), views: ::std::cell::RefCell::new(Vec::new()), edges: ::std::cell::RefCell::new(Vec::new()) });
    smelt_list_sweep_links();
    smelt_list_join(&group, values, 0);
    (group, 0)
}

/// Let the views of the array `list` at the element types `A` and `C`, when it
/// has both, convert to each other without the view between them, which may
/// not hold what both can.
fn smelt_list_bridge<A: Clone + 'static, C: Clone + 'static, L>(list: &SmeltList<L>, there: impl Fn(A) -> Result<C, SmeltPanic> + 'static, back: impl Fn(C) -> Result<A, SmeltPanic> + 'static) { smelt_list_bridge_adopting(list, there, back, |_, _, _, _| {}); }

/// [`smelt_list_bridge`], with what the conversion back does to the elements it
/// read (`smelt_list_edge`).
fn smelt_list_bridge_adopting<A: Clone + 'static, C: Clone + 'static, L>(list: &SmeltList<L>, there: impl Fn(A) -> Result<C, SmeltPanic> + 'static, back: impl Fn(C) -> Result<A, SmeltPanic> + 'static, adopt: impl Fn(&[A], &::std::cell::RefCell<Vec<C>>, usize, usize) + 'static) {
    let address = smelt_list_address(&list.values);
    let (Some((group, _)), Some(one), Some(other)) = (smelt_list_entry(address), smelt_list_view_of::<A>(address), smelt_list_view_of::<C>(address)) else { return };
    if group.edges.borrow().iter().any(|edge| edge.from == smelt_list_address(&one) && edge.to == smelt_list_address(&other)) { return; }
    group.edges.borrow_mut().extend([smelt_list_edge(&one, &other, true, there, |_, _, _, _| {}), smelt_list_edge(&other, &one, true, back, adopt)]);
    group.settle_holds();
}

/// Add the view `values`, up to date with the write `at`, to `group`.
fn smelt_list_join<T: Clone + 'static>(group: &::std::rc::Rc<SmeltListGroup>, values: &::std::rc::Rc<::std::cell::RefCell<Vec<T>>>, at: u64) {
    assert!(smelt_list_may_link::<T>(), "a list is linked at an element type its uses do not ask for");
    let view = SmeltListView::new(values, at);
    let view = ::std::rc::Rc::new(view);
    group.views.borrow_mut().push(::std::rc::Rc::clone(&view));
    SMELT_LIST_LINKS.with(|links| links.borrow_mut().insert(view.address, (::std::rc::Rc::clone(group), view)));
}
// @smelt:item-end

// @smelt:item smelt_list_may_link when list_groups & list_links
/// Whether some list of `T`s may be linked to one of another element type: any
/// may, in a program that also links lists of erased elements. A program that
/// links typed lists only answers it by element type.
#[inline]
#[allow(clippy::extra_unused_type_parameters)]
const fn smelt_list_may_link<T: 'static>() -> bool { true }
// @smelt:item-end

// @smelt:item smelt_narrow_linked_list when unknown & list_links
impl SmeltUnknown {
    /// The JavaScript kind of this value, as a `TypeError` names it.
    const fn list_item_kind(&self) -> &'static str { match self { Self::Undefined => "undefined", Self::Null => "null", Self::Bool(_) => "boolean", Self::Number(_) => "number", /*@if bigint*/Self::BigInt(_) => "bigint", /*@end*/Self::String(_) => "string", Self::Symbol(_) => "symbol", Self::Function(_) => "function", Self::Array(_) => "array", _ => "object" } }
}

impl<T: SmeltFromUnknown + Clone + 'static> SmeltList<T> {
    //~ This list at an erased-element slot (`fill(nums as unknown[])`, the
    //~ `T[]` parameter of a generic function whose `T` stays erased): a view
    //~ of the same array (`smelt_list_sync`). `expected` is the element's
    //~ JavaScript kind; `erase` erases one element. An erased element the typed
    //~ one cannot hold is one that does not survive the round trip.
    //~ `undefined`, which is also what a slot left empty past the end holds, is
    //~ the hole of a `number[]` (`smelt_list_hole`), and elsewhere a value like
    //~ any other: an element type that excludes it throws.
    fn into_linked_unknown_list(self, expected: &'static str, erase: impl Fn(T) -> SmeltUnknown + 'static) -> SmeltList<SmeltUnknown> {
        let (erase, back, adopt) = smelt_list_unknown_ways(expected, erase);
        smelt_list_link_adopting(self, erase, back, adopt)
    }
}

/// The conversions between an element `T` and the erased one (see
/// `into_linked_unknown_list`), and `smelt_list_adopt_slots` between them.
fn smelt_list_unknown_ways<T: SmeltFromUnknown + Clone + 'static>(expected: &'static str, erase: impl Fn(T) -> SmeltUnknown + 'static) -> (impl Fn(T) -> SmeltUnknown + 'static, impl Fn(SmeltUnknown) -> Result<T, SmeltPanic> + 'static, impl Fn(&[T], &::std::cell::RefCell<Vec<SmeltUnknown>>, usize, usize) + 'static) {
    let erase = ::std::rc::Rc::new(erase);
    let (back, view) = (::std::rc::Rc::clone(&erase), ::std::rc::Rc::clone(&erase));
    //~ Only a `number` has a value for a hole.
    let holds_holes = ::std::any::TypeId::of::<T>() == ::std::any::TypeId::of::<f64>();
    (move |value| smelt_list_slot_unknown(value, &*erase), move |value: SmeltUnknown| {
        if matches!(value, SmeltUnknown::Undefined) && holds_holes { return Ok(smelt_list_hole::<T>()); }
        let held = T::smelt_from_unknown(value.clone());
        if smelt_live_same_content(&back(held.clone()), &value, 0) { Ok(held) } else { Err(smelt_list_foreign(expected, value.list_item_kind())) }
    }, move |typed: &[T], erased: &::std::cell::RefCell<Vec<SmeltUnknown>>, from, index| smelt_list_adopt_slots(typed, erased, from, index, &*view))
}

/// [`smelt_list_bridge`] between the views at `T` and at the erased element.
fn smelt_list_bridge_unknown<T: SmeltFromUnknown + Clone + 'static, L>(list: &SmeltList<L>, expected: &'static str, erase: impl Fn(T) -> SmeltUnknown + 'static) {
    let (erase, back, adopt) = smelt_list_unknown_ways(expected, erase);
    smelt_list_bridge_adopting::<T, SmeltUnknown, L>(list, move |value| Ok(erase(value)), back, adopt);
}

/// `array` as a `SmeltList<T>`, when `T` is the erased value itself: the two
/// hold the same elements, so the list shares the array's buffer.
fn smelt_shared_list<T: 'static>(array: &SmeltArray) -> Option<SmeltList<T>> {
    if ::std::any::TypeId::of::<T>() != ::std::any::TypeId::of::<SmeltUnknown>() { return None; }
    (&SmeltList::<SmeltUnknown>::with_storage(array.id(), array.storage()) as &dyn ::std::any::Any).downcast_ref::<SmeltList<T>>().cloned()
}

/// `array` as an erased-element list: the same array.
fn smelt_array_list(array: SmeltArray) -> SmeltList<SmeltUnknown> { let (id, values) = (array.id(), array.storage()); drop(array); SmeltList::with_storage(id, values) }

/// Whether `array` is a view of a typed list, so a write through either is one write.
fn smelt_array_is_view(array: &SmeltArray) -> bool {
    /*@if live_arrays*/if array.live_view().is_some() { return true; } /*@end*/SMELT_LIST_LINKS.with(|links| links.borrow().contains_key(&smelt_list_address(&array.values)))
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

/// `held`, read out of the erased element `whole`, or the error of one it does
/// not hold unchanged.
fn smelt_list_same_element<T: Clone + IntoSmeltUnknown>(held: T, whole: &SmeltUnknown, expected: &str) -> Result<T, SmeltPanic> { if smelt_live_same_content(&held.clone().into_smelt_unknown(), whole, 0) { Ok(held) } else { Err(smelt_list_foreign(expected, whole.list_item_kind())) } }

impl SmeltList<SmeltUnknown> {
    //~ This list as an element of an erased list: the same array, never a copy.
    fn into_shared_unknown(self) -> SmeltUnknown { SmeltUnknown::Array(self.into()) }
}

/// The erased list `list` at a typed element, whose writes `list` sees: the view
/// of the same array with that element, a new one when it has none, each
/// element converted by `convert` there and by `erase` back. An array nobody else holds, or one with an
/// element `T` does not hold unchanged (`[1] as unknown as string[]`), is
/// converted to a list of its own, as `smelt_narrow_linked_list` does.
fn smelt_list_narrowed_with<T: SmeltFromUnknown + Clone + 'static>(list: impl Into<SmeltList<SmeltUnknown>>, expected: &'static str, convert: impl Fn(SmeltUnknown) -> T, erase: impl Fn(T) -> SmeltUnknown + 'static) -> SmeltList<T> {
    let list: SmeltList<SmeltUnknown> = list.into();
    if let Some(typed) = smelt_list_view_of::<T>(smelt_list_address(&list.values)) { return SmeltList::with_storage(list.id(), typed); }
    let whole = list.to_vec();
    let typed = SmeltList::with_id(list.id(), whole.iter().cloned().map(convert).collect::<Vec<T>>());
    smelt_array_props_adopt(list.id(), &typed.values);
    if ::std::rc::Rc::strong_count(&list.values) == 1 { return typed; }
    let (erase, back, adopt) = smelt_list_unknown_ways(expected, erase);
    let holds = typed.values.borrow().iter().zip(&whole).all(|(held, value)| smelt_live_same_content(&erase(held.clone()), value, 0));
    if !holds { return typed; }
    let (group, at) = smelt_list_group_of(&list.values);
    smelt_list_join(&group, &typed.values, at);
    group.edges.borrow_mut().extend([smelt_list_edge(&typed.values, &list.values, true, move |value| Ok(erase(value)), |_, _, _, _| {}), smelt_list_edge(&list.values, &typed.values, true, back, adopt)]);
    group.settle_holds();
    typed
}

/// [`smelt_list_narrowed_with`] for an element that erases by its own impl.
fn smelt_list_narrowed<T: SmeltFromUnknown + IntoSmeltUnknown + Clone + 'static>(list: impl Into<SmeltList<SmeltUnknown>>, expected: &'static str, convert: impl Fn(SmeltUnknown) -> T) -> SmeltList<T> { smelt_list_narrowed_with(list, expected, convert, T::into_smelt_unknown) }

/// The erased list `list` at a typed element: the view of the same array with
/// that element, when it has one, else a list of its elements converted by
/// `convert` with its identity, as an unlinked conversion always was.
fn smelt_narrow_linked_list<T: 'static>(list: impl Into<SmeltList<SmeltUnknown>>, convert: impl Fn(SmeltUnknown) -> T) -> SmeltList<T> {
    let list: SmeltList<SmeltUnknown> = list.into();
    if let Some(typed) = smelt_list_view_of::<T>(smelt_list_address(&list.values)) { return SmeltList::with_storage(list.id(), typed); }
    SmeltList::with_id(list.id(), list.into_iter().map(convert).collect())
}
// @smelt:item-end

// @smelt:item smelt_list_check when list_groups & list_check
/// The `TypeError` the next use of all of `list` would throw, answered instead,
/// so the `try` that use stands in catches it.
fn smelt_list_check<T>(list: &SmeltList<T>) -> Result<(), Box<dyn ::std::error::Error>> { if ::std::rc::Rc::weak_count(&list.values) == 0 { return Ok(()); } smelt_list_settle(smelt_list_address(&list.values), false).map_err(|error| smelt_list_thrown(&error)) }

/// [`smelt_list_check`] for a use of the one element at `index`.
fn smelt_list_check_item<T: Clone + 'static>(list: &SmeltList<T>, index: usize) -> Result<(), Box<dyn ::std::error::Error>> { if smelt_list_refusing(&list.values).is_none() { return Ok(()); } smelt_list_try_item(&list.values, index).map(drop).map_err(|error| smelt_list_thrown(&error)) }

/// `error` as a throw.
#[allow(unused_mut, unused_assignments)]
fn smelt_list_thrown(error: &SmeltPanic) -> Box<dyn ::std::error::Error> {
    let mut thrown: Box<dyn ::std::error::Error> = error.to_string().into();
    /*@if unknown*/SMELT_PANIC_VALUE.with(|slot| slot.borrow_mut().take()); thrown = smelt_throw(smelt_panic_error_value(error)); /*@end*/thrown
}
// @smelt:item-end
