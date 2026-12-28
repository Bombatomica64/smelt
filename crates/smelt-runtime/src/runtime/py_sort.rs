// Python's `list.sort` and `sorted`: a port of CPython 3.14's `listsort`
// (`Objects/listobject.c`), the adaptive merge sort ("timsort" with the
// powersort merge policy) that compares with `<` alone.
//
// A sort over a total order has one stable answer, which Rust's own stable
// sort already gives. Python's floats are not totally ordered: every
// comparison with a NaN is false, and the order `sorted([3.0, nan, 1.0])`
// leaves is whatever CPython's algorithm does with those answers. Following
// that order means running the same algorithm, comparison for comparison:
// the same run detection (`count_run`), binary insertion (`binarysort`),
// galloping merges (`merge_lo`/`merge_hi`, `gallop_left`/`gallop_right`,
// `min_gallop`) and merge schedule (`powerloop`, `found_new_run`,
// `merge_force_collapse`). Each function below names its CPython original.

// @smelt:item smelt_py_sort when py_sort
/// Sorts `items` in place as `CPython`'s `list.sort(reverse=...)` does,
/// comparing with `lt` (Python's `<`) only. `reverse` reverses the list
/// before and after an ascending sort, so equal items keep their order.
#[allow(dead_code)]
fn smelt_py_sort<T: Clone>(items: &mut [T], reverse: bool, mut lt: impl FnMut(&T, &T) -> bool) {
    let Ok(()) = smelt_py_try_sort(items, reverse, |left, right| Ok::<_, ::std::convert::Infallible>(lt(left, right)));
}

/// [`smelt_py_sort`] with a comparison that can raise. The first error ends the
/// sort, and leaves the items in the order they had reached.
#[allow(dead_code)]
fn smelt_py_try_sort<T: Clone, E>(items: &mut [T], reverse: bool, mut lt: impl FnMut(&T, &T) -> Result<bool, E>) -> Result<(), E> {
    if items.len() < 2 {
        return Ok(());
    }
    let mut raised = None;
    let mut asked = |left: &T, right: &T| lt(left, right).map_err(|error| raised = Some(error)).ok();
    if reverse {
        items.reverse();
    }
    let _ = SmeltPySortState { lt: &mut asked, min_gallop: SMELT_PY_SORT_MIN_GALLOP, pending: Vec::new(), list_len: items.len() }.sort(items);
    if reverse {
        items.reverse();
    }
    raised.map_or(Ok(()), Err)
}

/// `list.sort(key=key, reverse=...)`: every key is computed once, in list
/// order, before any comparison (a raising key leaves the list untouched),
/// then the items sort by their keys as [`smelt_py_sort`] sorts.
#[allow(dead_code)]
fn smelt_py_sort_by_key<T: Clone, K: Clone>(
    items: &mut Vec<T>,
    reverse: bool,
    key: impl FnMut(&T) -> K,
    mut lt: impl FnMut(&K, &K) -> bool,
) {
    let Ok(()) = smelt_py_try_sort_by_key(items, reverse, key, |left, right| Ok::<_, ::std::convert::Infallible>(lt(left, right)));
}

/// [`smelt_py_sort_by_key`] with a comparison that can raise, as
/// [`smelt_py_try_sort`].
#[allow(dead_code)]
fn smelt_py_try_sort_by_key<T: Clone, K: Clone, E>(
    items: &mut Vec<T>,
    reverse: bool,
    mut key: impl FnMut(&T) -> K,
    mut lt: impl FnMut(&K, &K) -> Result<bool, E>,
) -> Result<(), E> {
    let mut keyed: Vec<(K, T)> = items.iter().map(|item| (key(item), item.clone())).collect();
    let sorted = smelt_py_try_sort(&mut keyed, reverse, |left, right| lt(&left.0, &right.0));
    items.clear();
    items.extend(keyed.into_iter().map(|(_, item)| item));
    sorted
}

// @smelt:if py_list_sort
/// Sorts the items of `list` with `sort`, which may run code that reaches the
/// list: as in `CPython` the list is empty meanwhile, and one given items by
/// then is reported as modified after the sorted items are back. They are put
/// back when `sort` raises too.
#[allow(dead_code)]
fn smelt_py_sort_held<T>(list: &SmeltList<T>, sort: impl FnOnce(&mut Vec<T>) -> Result<(), Box<dyn ::std::error::Error>>) -> Result<(), Box<dyn ::std::error::Error>> {
    /// The items taken out of the list, stored back when the sort ends.
    struct Taken<'a, T> {
        list: &'a SmeltList<T>,
        items: Vec<T>,
    }
    impl<T> Drop for Taken<'_, T> {
        fn drop(&mut self) {
            *self.list.borrow_mut() = ::std::mem::take(&mut self.items);
        }
    }
    let items = ::std::mem::take(&mut *list.borrow_mut());
    let mut taken = Taken { list, items };
    sort(&mut taken.items)?;
    if list.is_empty() { Ok(()) } else { Err(smelt_py_value_error("list modified during sort")) }
}
// @smelt:end

/// `MIN_GALLOP`: the initial number of consecutive wins that switches a
/// merge into galloping mode.
const SMELT_PY_SORT_MIN_GALLOP: usize = 7;

/// `MAX_MINRUN`: runs shorter than `minrun` are extended by binary insertion.
const SMELT_PY_SORT_MAX_MINRUN: usize = 64;

/// A pending run (`struct s_slice`): where it starts, its length, and its
/// powersort node power.
#[derive(Clone, Copy)]
struct SmeltPySortRun {
    /// Index of the run's first item.
    base: usize,
    /// Number of items in the run.
    len: usize,
    /// The run's power (`powerloop`), compared when a new run arrives.
    power: u32,
}

/// `MergeState`: the comparison, the galloping threshold and the run stack.
struct SmeltPySortState<'a, T> {
    /// Python's `<` on two items, nothing once it raised.
    lt: &'a mut dyn FnMut(&T, &T) -> Option<bool>,
    /// The adaptive galloping threshold (`ms->min_gallop`).
    min_gallop: usize,
    /// Runs found and not yet merged (`ms->pending`).
    pending: Vec<SmeltPySortRun>,
    /// Length of the whole list (`ms->listlen`).
    list_len: usize,
}

impl<T: Clone> SmeltPySortState<'_, T> {
    /// The main loop of `listsort_impl`: find each run, extend a short one to
    /// `minrun`, push it while keeping the powersort invariant, then merge
    /// everything left.
    fn sort(&mut self, items: &mut [T]) -> Option<()> {
        let minrun = smelt_py_sort_minrun(items.len());
        let mut lo = 0;
        let mut remaining = items.len();
        while remaining > 0 {
            let mut run = smelt_py_sort_count_run(self.lt, &mut items[lo..lo + remaining])?;
            if run < minrun {
                let force = remaining.min(minrun);
                smelt_py_sort_binarysort(self.lt, &mut items[lo..lo + force], run)?;
                run = force;
            }
            self.found_new_run(items, run)?;
            self.pending.push(SmeltPySortRun { base: lo, len: run, power: 0 });
            lo += run;
            remaining -= run;
        }
        // `merge_force_collapse`.
        while self.pending.len() > 1 {
            let mut at = self.pending.len() - 2;
            if at > 0 && self.pending[at - 1].len < self.pending[at + 1].len {
                at -= 1;
            }
            self.merge_at(items, at)?;
        }
        Some(())
    }

    /// `found_new_run`: merge the stack's top runs while their power exceeds
    /// the power of the boundary the new run of `new_len` items makes.
    fn found_new_run(&mut self, items: &mut [T], new_len: usize) -> Option<()> {
        let Some(last) = self.pending.last().copied() else {
            return Some(());
        };
        let power = smelt_py_sort_powerloop(last.base, last.len, new_len, self.list_len);
        while self.pending.len() > 1 && self.pending[self.pending.len() - 2].power > power {
            let at = self.pending.len() - 2;
            self.merge_at(items, at)?;
        }
        if let Some(top) = self.pending.last_mut() {
            top.power = power;
        }
        Some(())
    }

    /// `merge_at`: merge the pending runs at `at` and `at + 1`, first
    /// trimming the items already in place at either end by galloping.
    fn merge_at(&mut self, items: &mut [T], at: usize) -> Option<()> {
        let SmeltPySortRun { base: mut base_a, len: mut len_a, .. } = self.pending[at];
        let SmeltPySortRun { base: base_b, len: len_b, .. } = self.pending[at + 1];
        self.pending[at].len = len_a + len_b;
        self.pending.remove(at + 1);
        let skip = smelt_py_sort_gallop_right(self.lt, &items[base_b], &items[base_a..base_a + len_a], 0)?;
        base_a += skip;
        len_a -= skip;
        if len_a == 0 {
            return Some(());
        }
        let len_b = smelt_py_sort_gallop_left(self.lt, &items[base_a + len_a - 1], &items[base_b..base_b + len_b], len_b - 1)?;
        if len_b == 0 {
            return Some(());
        }
        if len_a <= len_b {
            self.merge_lo(items, base_a, len_a, len_b)
        } else {
            self.merge_hi(items, base_a, len_a, len_b)
        }
    }

    /// `merge_lo`: merge the adjacent runs `a` (`len_a` items from `base_a`,
    /// the shorter) and `b` that follows it, left to right, with `a` copied
    /// aside.
    #[allow(clippy::too_many_lines, reason = "one port of `merge_lo`, step for step")]
    fn merge_lo(&mut self, items: &mut [T], base_a: usize, mut len_a: usize, mut len_b: usize) -> Option<()> {
        let aside: Vec<T> = items[base_a..base_a + len_a].to_vec();
        let mut dest = base_a;
        let mut pa = 0;
        let mut pb = base_a + len_a;
        items[dest] = items[pb].clone();
        dest += 1;
        pb += 1;
        len_b -= 1;
        // `true` when the merge ends by copying `b`'s rest then `a`'s last
        // item (`CopyB`), `false` when `a`'s rest closes it (`Succeed`). `None` once a
        // comparison raised (`Fail`), when the rest set aside goes back too.
        let copy_b = 'merge: {
            if len_b == 0 {
                break 'merge Some(false);
            }
            if len_a == 1 {
                break 'merge Some(true);
            }
            let mut min_gallop = self.min_gallop;
            loop {
                let mut a_count = 0;
                let mut b_count = 0;
                loop {
                    let Some(is_less) = (self.lt)(&items[pb], &aside[pa]) else { break 'merge None };
                    if is_less {
                        items[dest] = items[pb].clone();
                        dest += 1;
                        pb += 1;
                        b_count += 1;
                        a_count = 0;
                        len_b -= 1;
                        if len_b == 0 {
                            break 'merge Some(false);
                        }
                        if b_count >= min_gallop {
                            break;
                        }
                    } else {
                        items[dest] = aside[pa].clone();
                        dest += 1;
                        pa += 1;
                        a_count += 1;
                        b_count = 0;
                        len_a -= 1;
                        if len_a == 1 {
                            break 'merge Some(true);
                        }
                        if a_count >= min_gallop {
                            break;
                        }
                    }
                }
                min_gallop += 1;
                loop {
                    min_gallop -= usize::from(min_gallop > 1);
                    self.min_gallop = min_gallop;
                    let Some(k) = smelt_py_sort_gallop_right(self.lt, &items[pb], &aside[pa..pa + len_a], 0) else { break 'merge None };
                    a_count = k;
                    if k > 0 {
                        items[dest..dest + k].clone_from_slice(&aside[pa..pa + k]);
                        dest += k;
                        pa += k;
                        len_a -= k;
                        if len_a == 1 {
                            break 'merge Some(true);
                        }
                        if len_a == 0 {
                            break 'merge Some(false);
                        }
                    }
                    items[dest] = items[pb].clone();
                    dest += 1;
                    pb += 1;
                    len_b -= 1;
                    if len_b == 0 {
                        break 'merge Some(false);
                    }
                    let Some(k) = smelt_py_sort_gallop_left(self.lt, &aside[pa], &items[pb..pb + len_b], 0) else { break 'merge None };
                    b_count = k;
                    if k > 0 {
                        for offset in 0..k {
                            items[dest + offset] = items[pb + offset].clone();
                        }
                        dest += k;
                        pb += k;
                        len_b -= k;
                        if len_b == 0 {
                            break 'merge Some(false);
                        }
                    }
                    items[dest] = aside[pa].clone();
                    dest += 1;
                    pa += 1;
                    len_a -= 1;
                    if len_a == 1 {
                        break 'merge Some(true);
                    }
                    if a_count < SMELT_PY_SORT_MIN_GALLOP && b_count < SMELT_PY_SORT_MIN_GALLOP {
                        break;
                    }
                }
                min_gallop += 1;
                self.min_gallop = min_gallop;
            }
        };
        if copy_b == Some(true) {
            for offset in 0..len_b {
                items[dest + offset] = items[pb + offset].clone();
            }
            items[dest + len_b] = aside[pa].clone();
        } else if len_a > 0 {
            items[dest..dest + len_a].clone_from_slice(&aside[pa..pa + len_a]);
        }
        copy_b.map(drop)
    }

    /// `merge_hi`: merge the adjacent runs `a` (`len_a` items from `base_a`)
    /// and the shorter `b` that follows it, right to left, with `b` copied
    /// aside. Positions are signed: a cursor steps one before its run's start
    /// as the run empties.
    #[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss, clippy::too_many_lines, reason = "one port of `merge_hi`, step for step")]
    fn merge_hi(&mut self, items: &mut [T], base_a: usize, mut len_a: usize, mut len_b: usize) -> Option<()> {
        let base_b = base_a + len_a;
        let aside: Vec<T> = items[base_b..base_b + len_b].to_vec();
        let at = |index: isize| index as usize;
        let mut dest = (base_b + len_b - 1) as isize;
        let mut pa = (base_a + len_a - 1) as isize;
        let mut pb = (len_b - 1) as isize;
        items[at(dest)] = items[at(pa)].clone();
        dest -= 1;
        pa -= 1;
        len_a -= 1;
        // `true` when the merge ends by moving `a`'s rest then `b`'s first
        // item (`CopyA`), `false` when `b`'s rest closes it (`Succeed`). `None` once a
        // comparison raised (`Fail`), when the rest set aside goes back too.
        let copy_a = 'merge: {
            if len_a == 0 {
                break 'merge Some(false);
            }
            if len_b == 1 {
                break 'merge Some(true);
            }
            let mut min_gallop = self.min_gallop;
            loop {
                let mut a_count = 0;
                let mut b_count = 0;
                loop {
                    let Some(is_less) = (self.lt)(&aside[at(pb)], &items[at(pa)]) else { break 'merge None };
                    if is_less {
                        items[at(dest)] = items[at(pa)].clone();
                        dest -= 1;
                        pa -= 1;
                        a_count += 1;
                        b_count = 0;
                        len_a -= 1;
                        if len_a == 0 {
                            break 'merge Some(false);
                        }
                        if a_count >= min_gallop {
                            break;
                        }
                    } else {
                        items[at(dest)] = aside[at(pb)].clone();
                        dest -= 1;
                        pb -= 1;
                        b_count += 1;
                        a_count = 0;
                        len_b -= 1;
                        if len_b == 1 {
                            break 'merge Some(true);
                        }
                        if b_count >= min_gallop {
                            break;
                        }
                    }
                }
                min_gallop += 1;
                loop {
                    min_gallop -= usize::from(min_gallop > 1);
                    self.min_gallop = min_gallop;
                    let Some(found) = smelt_py_sort_gallop_right(self.lt, &aside[at(pb)], &items[base_a..base_a + len_a], len_a - 1) else { break 'merge None };
                    let k = len_a - found;
                    a_count = k;
                    if k > 0 {
                        dest -= k as isize;
                        pa -= k as isize;
                        for offset in (1..=k as isize).rev() {
                            items[at(dest + offset)] = items[at(pa + offset)].clone();
                        }
                        len_a -= k;
                        if len_a == 0 {
                            break 'merge Some(false);
                        }
                    }
                    items[at(dest)] = aside[at(pb)].clone();
                    dest -= 1;
                    pb -= 1;
                    len_b -= 1;
                    if len_b == 1 {
                        break 'merge Some(true);
                    }
                    let Some(found) = smelt_py_sort_gallop_left(self.lt, &items[at(pa)], &aside[..len_b], len_b - 1) else { break 'merge None };
                    let k = len_b - found;
                    b_count = k;
                    if k > 0 {
                        dest -= k as isize;
                        pb -= k as isize;
                        let (to, from) = (at(dest + 1), at(pb + 1));
                        items[to..to + k].clone_from_slice(&aside[from..from + k]);
                        len_b -= k;
                        if len_b == 1 {
                            break 'merge Some(true);
                        }
                        if len_b == 0 {
                            break 'merge Some(false);
                        }
                    }
                    items[at(dest)] = items[at(pa)].clone();
                    dest -= 1;
                    pa -= 1;
                    len_a -= 1;
                    if len_a == 0 {
                        break 'merge Some(false);
                    }
                    if a_count < SMELT_PY_SORT_MIN_GALLOP && b_count < SMELT_PY_SORT_MIN_GALLOP {
                        break;
                    }
                }
                min_gallop += 1;
                self.min_gallop = min_gallop;
            }
        };
        if copy_a == Some(true) {
            for offset in (1 - len_a as isize..=0).rev() {
                items[at(dest + offset)] = items[at(pa + offset)].clone();
            }
            dest -= len_a as isize;
            items[at(dest)] = aside[0].clone();
        } else if len_b > 0 {
            let to = at(dest - (len_b as isize - 1));
            items[to..to + len_b].clone_from_slice(&aside[..len_b]);
        }
        copy_a.map(drop)
    }
}

/// `merge_compute_minrun`: the run length every short run is extended to.
const fn smelt_py_sort_minrun(mut len: usize) -> usize {
    let mut extra = 0;
    while len >= SMELT_PY_SORT_MAX_MINRUN {
        extra |= len & 1;
        len >>= 1;
    }
    len + extra
}

/// `powerloop`: the powersort power of the boundary between the run of
/// `left` items at `start` and the `right` items after it, in a list of
/// `total` items.
const fn smelt_py_sort_powerloop(start: usize, left: usize, right: usize, total: usize) -> u32 {
    let mut result = 0;
    let mut low = 2 * start + left;
    let mut high = low + left + right;
    loop {
        result += 1;
        if low >= total {
            low -= total;
            high -= total;
        } else if high >= total {
            break;
        }
        low <<= 1;
        high <<= 1;
    }
    result
}

/// `count_run`: the length of the run at the start of `items`, made
/// ascending in place. A descending stretch is reversed, with each block of
/// equal items reversed first so the reversal keeps them in order.
fn smelt_py_sort_count_run<T>(lt: &mut dyn FnMut(&T, &T) -> Option<bool>, items: &mut [T]) -> Option<usize> {
    let remaining = items.len();
    let mut n = 1;
    while n < remaining {
        if lt(&items[n], &items[n - 1])? {
            break;
        }
        n += 1;
    }
    if n == remaining {
        return Some(n);
    }
    if n > 1 {
        if lt(&items[0], &items[n - 1])? {
            return Some(n);
        }
        items[..n].reverse();
    }
    n += 1;
    let mut equal = 0;
    while n < remaining {
        if lt(&items[n], &items[n - 1])? {
            if equal > 0 {
                items[n - equal - 1..n].reverse();
                equal = 0;
            }
        } else if lt(&items[n - 1], &items[n])? {
            break;
        } else {
            equal += 1;
        }
        n += 1;
    }
    if equal > 0 {
        items[n - equal - 1..n].reverse();
    }
    items[..n].reverse();
    while n < remaining {
        if lt(&items[n], &items[n - 1])? {
            break;
        }
        n += 1;
    }
    Some(n)
}

/// `binarysort`: extend the sorted prefix of `sorted` items to all of
/// `items` by binary insertion, each new item after any it compares equal to.
fn smelt_py_sort_binarysort<T>(lt: &mut dyn FnMut(&T, &T) -> Option<bool>, items: &mut [T], sorted: usize) -> Option<()> {
    for next in sorted.max(1)..items.len() {
        let (mut low, mut high) = (0, next);
        while low < high {
            let middle = usize::midpoint(low, high);
            if lt(&items[next], &items[middle])? {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        items[low..=next].rotate_right(1);
    }
    Some(())
}

/// `gallop_left`: where `key` goes in the sorted `items`, before every item
/// equal to it, searching outward from `hint`.
#[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]
fn smelt_py_sort_gallop_left<T>(lt: &mut dyn FnMut(&T, &T) -> Option<bool>, key: &T, items: &[T], hint: usize) -> Option<usize> {
    let len = items.len() as isize;
    let hint = hint as isize;
    let at = |index: isize| &items[index as usize];
    let mut last_ofs: isize = 0;
    let mut ofs: isize = 1;
    if lt(at(hint), key)? {
        let max_ofs = len - hint;
        while ofs < max_ofs {
            if lt(at(hint + ofs), key)? {
                last_ofs = ofs;
                ofs = (ofs << 1) + 1;
            } else {
                break;
            }
        }
        ofs = ofs.min(max_ofs);
        last_ofs += hint;
        ofs += hint;
    } else {
        let max_ofs = hint + 1;
        while ofs < max_ofs {
            if lt(at(hint - ofs), key)? {
                break;
            }
            last_ofs = ofs;
            ofs = (ofs << 1) + 1;
        }
        ofs = ofs.min(max_ofs);
        let k = last_ofs;
        last_ofs = hint - ofs;
        ofs = hint - k;
    }
    last_ofs += 1;
    while last_ofs < ofs {
        let middle = last_ofs + ((ofs - last_ofs) >> 1);
        if lt(at(middle), key)? {
            last_ofs = middle + 1;
        } else {
            ofs = middle;
        }
    }
    Some(ofs as usize)
}

/// `gallop_right`: where `key` goes in the sorted `items`, after every item
/// equal to it, searching outward from `hint`.
#[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]
fn smelt_py_sort_gallop_right<T>(lt: &mut dyn FnMut(&T, &T) -> Option<bool>, key: &T, items: &[T], hint: usize) -> Option<usize> {
    let len = items.len() as isize;
    let hint = hint as isize;
    let at = |index: isize| &items[index as usize];
    let mut last_ofs: isize = 0;
    let mut ofs: isize = 1;
    if lt(key, at(hint))? {
        let max_ofs = hint + 1;
        while ofs < max_ofs {
            if lt(key, at(hint - ofs))? {
                last_ofs = ofs;
                ofs = (ofs << 1) + 1;
            } else {
                break;
            }
        }
        ofs = ofs.min(max_ofs);
        let k = last_ofs;
        last_ofs = hint - ofs;
        ofs = hint - k;
    } else {
        let max_ofs = len - hint;
        while ofs < max_ofs {
            if lt(key, at(hint + ofs))? {
                break;
            }
            last_ofs = ofs;
            ofs = (ofs << 1) + 1;
        }
        ofs = ofs.min(max_ofs);
        last_ofs += hint;
        ofs += hint;
    }
    last_ofs += 1;
    while last_ofs < ofs {
        let middle = last_ofs + ((ofs - last_ofs) >> 1);
        if lt(key, at(middle))? {
            ofs = middle;
        } else {
            last_ofs = middle + 1;
        }
    }
    Some(ofs as usize)
}
// @smelt:item-end
