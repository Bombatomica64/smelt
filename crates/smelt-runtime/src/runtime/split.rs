// A loop marked `@parallel`, whose turns run on several threads in pieces
// (`docs/design/multi-core.md`, proved in `proofs/src/Split.antt`).
//
// The generated code keeps its loop, for few turns. For many it runs them in pieces instead
// and puts together what they give.

// @smelt:item smelt_split when split_loops
/// What a counted loop goes up by one from, and to.
trait SmeltCounter { fn turns(self, end: Self) -> Option<::std::ops::Range<usize>>; }
impl SmeltCounter for usize { #[inline] fn turns(self, end: Self) -> Option<::std::ops::Range<usize>> { Some(self..end) } }
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "not below 0")]
impl SmeltCounter for i64 { #[inline] fn turns(self, end: Self) -> Option<::std::ops::Range<usize>> { (self >= 0).then(|| self as usize..end.max(0) as usize) } }
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "from 0 to 2^53")]
impl SmeltCounter for f64 {
    //~ A whole number counts exactly up to 2^53.
    #[inline]
    fn turns(self, end: Self) -> Option<::std::ops::Range<usize>> { (self >= 0.0 && self.fract() == 0.0 && end <= 9_007_199_254_740_992.0).then(|| self as usize..end.ceil() as usize) }
}
//~ The turns from `from` up to `end`, if there are more than `few`: fewer cannot take the
//~ time that makes it worth to wake other threads.
#[inline]
fn smelt_many_turns<T: SmeltCounter>(from: T, end: T, few: usize) -> Option<::std::ops::Range<usize>> { from.turns(end).filter(|turns| turns.len() > few) }
// @smelt:if linked_lists
//~ It rests on this: two lists of other item types are one list only through a link, and each end of a
//~ link holds a weak handle on both (`smelt_list_steps`, and `SmeltPyCarry::new` in Python). Two lists of
//~ one item type are asked for by `Rc::ptr_eq`. Should two types ever share one storage without a link,
//~ this has to see it: `a_list_seen_at_another_type_is_linked`.
/// Whether no other list shows the elements of `list` at another type: a write to one is a
/// write to both, and the first read of one may throw.
#[inline]
fn smelt_is_unlinked<T>(list: &SmeltList<T>) -> bool { ::std::rc::Rc::weak_count(&list.values) == 0 }
// @smelt:end
/// What the turns of a loop write, cut in two between two turns.
trait SmeltCut: Sized + Send { fn cut(self, turns: usize) -> (Self, Self); }
impl SmeltCut for () { fn cut(self, _: usize) -> (Self, Self) { ((), ()) } }
impl<T: Send> SmeltCut for &mut [T] { fn cut(self, turns: usize) -> (Self, Self) { self.split_at_mut(turns) } }
impl<A: SmeltCut, B: SmeltCut> SmeltCut for (A, B) { fn cut(self, turns: usize) -> (Self, Self) { let (own, rest) = (self.0.cut(turns), self.1.cut(turns)); ((own.0, rest.0), (own.1, rest.1)) } }
//~ The threads, made when a loop first needs them: at most 8, or as many as
//~ `RAYON_NUM_THREADS` says. `None` if there is only one, or none can be started.
fn smelt_threads() -> Option<&'static ::rayon::ThreadPool> {
    static THREADS: ::std::sync::OnceLock<Option<::rayon::ThreadPool>> = ::std::sync::OnceLock::new();
    THREADS.get_or_init(|| {
        let count = if ::std::env::var_os("RAYON_NUM_THREADS").is_some() { 0 } else { ::std::thread::available_parallelism().map_or(1, |count| count.get().min(8)) };
        ::rayon::ThreadPoolBuilder::new().num_threads(count).build().ok().filter(|threads| threads.current_num_threads() > 1)
    }).as_ref()
}
//~ One piece, in a function of its own: written into `smelt_split` at each call, the sums of a
//~ tight turn went through the stack.
#[inline(never)]
fn smelt_piece<W, S, P>(piece: &impl Fn(::std::ops::Range<usize>, W, Option<S>) -> P, turns: ::std::ops::Range<usize>, writes: W, sums: Option<S>) -> P { piece(turns, writes, sums) }
//~ Runs all `turns`. Those here go on from `sums`, one after the other as the loop does. Once
//~ a part says that the rest takes 200 us or more, the rest goes to other threads, in pieces
//~ that start from nothing. Gives the sums after the turns here, the turn after those, and what
//~ the pieces give, in order.
//~ `cold` keeps the registers for the loop beside the step, which is all that a short list runs.
#[cold]
#[inline(never)]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, clippy::cast_sign_loss, reason = "how long the turns take is an estimate")]
fn smelt_split<W: SmeltCut, S: Send, Z: Send>(turns: ::std::ops::Range<usize>, few: usize, mut writes: W, mut sums: S, piece: &(impl Fn(::std::ops::Range<usize>, W, Option<S>) -> (S, Z) + Sync)) -> (S, usize, Vec<(S, Z)>) {
    use ::rayon::iter::{IndexedParallelIterator, IntoParallelIterator, ParallelIterator};
    let (mut from, mut size) = (turns.start, (few / 64).max(1));
    while size < turns.end - from {
        let clock = ::std::time::Instant::now();
        let (own, later) = writes.cut(size);
        sums = smelt_piece(piece, from..from + size, own, Some(sums)).0;
        from += size;
        writes = later;
        //~ Under 1 us the clock says little.
        let (left, time) = (turns.end - from, clock.elapsed().as_secs_f64());
        let (is_timed, turn) = (time >= 0.000_001, time / size as f64);
        if is_timed && turn * left as f64 >= 0.0002 && let Some(threads) = smelt_threads() {
            //~ Eight pieces for each thread, so that one that is late holds up little, but none under 50 us.
            size = (left / (threads.current_num_threads() * 8)).max((0.00005 / turn) as usize).max(1);
            let next = from;
            let mut pieces = Vec::with_capacity(left / size + 1);
            while size < turns.end - from {
                let (own, later) = writes.cut(size);
                pieces.push((from..from + size, own));
                from += size;
                writes = later;
            }
            pieces.push((from..turns.end, writes));
            return (sums, next, threads.install(|| pieces.into_par_iter().with_max_len(1).map(|(turns, writes)| smelt_piece(piece, turns, writes, None)).collect()));
        }
        size = size.saturating_mul(if is_timed { 8 } else { 64 });
    }
    (smelt_piece(piece, from..turns.end, writes, Some(sums)).0, turns.end, Vec::new())
}
//~ The sum that the ordinary loop has after all pieces, each with the sum of its terms and
//~ of their sizes. `None` where it could have rounded: below 2^53 a whole number is exact.
#[cold]
#[inline(never)]
fn smelt_whole_sum(start: f64, parts: impl Iterator<Item = (f64, f64)>) -> Option<f64> {
    let (sum, size) = parts.fold((start, start.abs()), |(sum, size), part| (sum + part.0, size + part.1));
    (start.fract() == 0.0 && size < 9_007_199_254_740_992.0).then_some(sum)
}

// @smelt:item-end

#[cfg(test)]
mod split_tests {
    use super::*;

    /// Every turn runs once, each on its own element, and what the pieces give is in order.
    /// The sum here goes on from 100, and each piece starts from nothing.
    #[test]
    fn pieces_keep_the_order_and_write_their_own_elements() {
        for turns in [1_usize, 63, 64, 5_000] {
            let mut out = vec![0_usize; turns];
            let (sum, next, parts) = smelt_split(3..turns + 3, 64, ((), &mut out[..]), 100, &|turns: ::std::ops::Range<usize>, ((), out): ((), &mut [usize]), sum: Option<usize>| {
                let mut count = sum.unwrap_or(0);
                let begin = turns.start;
                for (turn, slot) in turns.zip(out) {
                    // Slow enough to be worth other threads.
                    ::std::thread::sleep(::std::time::Duration::from_micros(2));
                    *slot = turn;
                    count += 1;
                }
                (count, begin)
            });
            assert_eq!(out, (3..turns + 3).collect::<Vec<_>>(), "each element by its own turn");
            assert_eq!(sum, 100 + next - 3, "the turns here");
            let mut ahead = next;
            for (count, begin) in &parts {
                assert_eq!(*begin, ahead, "the pieces are in order");
                ahead += count;
            }
            assert_eq!(ahead, turns + 3, "no turn is missing");
        }
    }

    /// A list and its view as `unknown[]` are one, and neither may be in a piece.
    #[test]
    fn a_list_seen_at_another_type_is_linked() {
        let list = SmeltList::new(vec![1.0]);
        assert!(smelt_is_unlinked(&list), "a list of its own");
        let other = list.clone().into_linked_unknown_list("number", SmeltUnknown::Number);
        assert!(!smelt_is_unlinked(&list) && !smelt_is_unlinked(&other), "one list at two types");
    }

    /// A float counts turns as an integer does, from a whole number on.
    #[test]
    fn a_counter_gives_its_turns() {
        assert_eq!(smelt_many_turns(2.0, 9.5, 7), Some(2..10), "8 turns are more than 7");
        assert_eq!(smelt_many_turns(2.0, 9.5, 8), None, "and not more than 8");
        for (from, end) in [(0.5, 9.0), (-1.0, 9.0), (f64::NAN, 9.0), (0.0, f64::NAN), (0.0, f64::INFINITY)] {
            assert_eq!(smelt_many_turns(from, end, 0), None, "{from} to {end}");
        }
        assert_eq!(smelt_many_turns(9_usize, 3, 0), None, "no turn left");
        assert_eq!(smelt_many_turns(2_i64, 9, 0), Some(2..9), "a signed counter");
        assert_eq!(smelt_many_turns(2_i64, -9, 0), None, "an end below zero");
        assert_eq!(smelt_many_turns(-2_i64, 9, 0), None, "a start below zero");
    }

    /// The sum is given only where no step of the loop could round.
    #[test]
    fn a_sum_that_could_round_is_refused() {
        let limit = 9_007_199_254_740_992.0;
        let whole = |start: f64, parts: &[(f64, f64)]| smelt_whole_sum(start, parts.iter().copied());
        assert_eq!(whole(5.0, &[(3.0, 3.0), (-2.0, 8.0)]), Some(6.0), "small");
        assert_eq!(whole(limit - 2.0, &[(1.0, 1.0)]), Some(limit - 1.0), "just below the limit");
        assert_eq!(whole(limit - 1.0, &[(1.0, 1.0)]), None, "at the limit");
        assert_eq!(whole(0.5, &[(1.0, 1.0)]), None, "a start that is not whole");
        assert_eq!(whole(0.0, &[(f64::NAN, f64::NAN)]), None, "no number");
        assert_eq!(whole(0.0, &[(f64::INFINITY, f64::INFINITY)]), None, "infinite");
        assert!(whole(-0.0, &[(-0.0, 0.0)]).is_some_and(f64::is_sign_negative), "-0 stays");
    }
}
