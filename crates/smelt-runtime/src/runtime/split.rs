// A loop marked `@parallel`, whose turns run on several threads in pieces
// (`docs/design/multi-core.md`, proved in `proofs/src/Split.antt`).
//
// The generated code keeps its loop. Before it stands a step that runs turns in
// pieces and puts together what they give, and the loop goes on from there.

// @smelt:item smelt_split when split_loops
/// What a counted loop goes up by one from, and to.
trait SmeltCounter { fn turns(self, end: Self) -> Option<::std::ops::Range<usize>>; }
impl SmeltCounter for usize { #[inline] fn turns(self, end: Self) -> Option<::std::ops::Range<usize>> { Some(self..end) } }
impl SmeltCounter for f64 {
    //~ A whole number counts exactly up to 2^53.
    #[inline]
    fn turns(self, end: Self) -> Option<::std::ops::Range<usize>> { (self >= 0.0 && self.fract() == 0.0 && end <= 9007199254740992.0).then(|| self as usize..end.ceil() as usize) }
}
//~ The turns from `from` up to `end`, if there are more than `few`: fewer cannot take the
//~ time that makes it worth to wake other threads.
#[inline]
fn smelt_many_turns<T: SmeltCounter>(from: T, end: T, few: usize) -> Option<::std::ops::Range<usize>> { from.turns(end).filter(|turns| turns.len() > few) }
/// What the turns of a loop write, cut in two between two turns.
trait SmeltCut: Sized + Send { fn cut(self, turns: usize) -> (Self, Self); }
impl SmeltCut for () { fn cut(self, _: usize) -> (Self, Self) { ((), ()) } }
impl<T: Send> SmeltCut for &mut [T] { fn cut(self, turns: usize) -> (Self, Self) { self.split_at_mut(turns) } }
impl<A: SmeltCut, B: SmeltCut> SmeltCut for (A, B) { fn cut(self, turns: usize) -> (Self, Self) { let (a, b) = (self.0.cut(turns), self.1.cut(turns)); ((a.0, b.0), (a.1, b.1)) } }
//~ The threads, made when a loop first needs them: at most 8, or as many as
//~ `RAYON_NUM_THREADS` says. `None` if there is only one, or none can be started.
fn smelt_threads() -> Option<&'static ::rayon::ThreadPool> {
    static THREADS: ::std::sync::OnceLock<Option<::rayon::ThreadPool>> = ::std::sync::OnceLock::new();
    THREADS.get_or_init(|| {
        let count = if ::std::env::var_os("RAYON_NUM_THREADS").is_some() { 0 } else { ::std::thread::available_parallelism().map_or(1, |count| count.get().min(8)) };
        ::rayon::ThreadPoolBuilder::new().num_threads(count).build().ok().filter(|threads| threads.current_num_threads() > 1)
    }).as_ref()
}
//~ Runs all `turns`, and gives what `piece` gives for each part of them, in order. They go to
//~ other threads once those that ran say that the rest takes 2 ms or more.
#[inline(never)]
fn smelt_split<W: SmeltCut, P: Send>(turns: ::std::ops::Range<usize>, few: usize, writes: W, piece: impl Fn(::std::ops::Range<usize>, W) -> P + Sync) -> Vec<P> {
    use ::rayon::iter::{IntoParallelIterator, ParallelIterator};
    let clock = ::std::time::Instant::now();
    let (first, mut from, mut writes, mut size) = (turns.start, turns.start, writes, (few / 64).max(1));
    let mut parts = Vec::new();
    while size < turns.end - from {
        let (own, later) = writes.cut(size);
        parts.push(piece(from..from + size, own));
        from += size;
        writes = later;
        let (left, turn) = (turns.end - from, clock.elapsed().as_secs_f64() / (from - first) as f64);
        if turn * left as f64 >= 0.002 && let Some(threads) = smelt_threads() {
            //~ Eight pieces for each thread, so that one that is late holds up little, but none under 50 us.
            size = (left / (threads.current_num_threads() * 8)).max((0.00005 / turn) as usize).max(1);
            let mut pieces = Vec::with_capacity(left / size + 1);
            while size < turns.end - from {
                let (own, later) = writes.cut(size);
                pieces.push((from..from + size, own));
                from += size;
                writes = later;
            }
            pieces.push((from..turns.end, writes));
            parts.extend(threads.install(|| pieces.into_par_iter().with_max_len(1).map(|(turns, writes)| piece(turns, writes)).collect::<Vec<P>>()));
            return parts;
        }
        size = size.saturating_mul(64);
    }
    parts.push(piece(from..turns.end, writes));
    parts
}
//~ The sum that the ordinary loop has after all pieces, each with the sum of its terms and
//~ of their sizes. `None` where it could have rounded: below 2^53 a whole number is exact.
fn smelt_whole_sum(start: f64, parts: impl Iterator<Item = (f64, f64)>) -> Option<f64> {
    let (sum, size) = parts.fold((start, start.abs()), |(sum, size), part| (sum + part.0, size + part.1));
    (start.fract() == 0.0 && size < 9007199254740992.0).then_some(sum)
}

// @smelt:item-end
