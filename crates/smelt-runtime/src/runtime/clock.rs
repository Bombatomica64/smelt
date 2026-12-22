// The clock shared by JavaScript timers and `Date.now()`.
//
// JS code routinely measures elapsed time with `Date.now()` while scheduling
// work with `setTimeout`, and expects the two to agree (a debounce reads
// `Date.now()` to size its `maxWait` timeout, then waits for that timeout to
// fire). Generated Rust runs deterministically on a virtual clock —
// `sleep`/timer draining fast-forwards time instead of really blocking — so
// both readings must come from one timeline.
//
// `SMELT_VIRTUAL_TIME` is the accumulated fast-forward; real wall time keeps
// advancing on top of it so a synchronous busy-loop such as
// `while (Date.now() - start < 320) { ... }` (no `await` to fast-forward) still
// terminates on real elapsed time rather than spinning forever.
//
// Both readings keep the full precision and round to whole milliseconds only at
// the end. The two real clocks under them start their milliseconds at different
// instants, so a fast-forward by a rounded amount could show `Date.now()` one
// millisecond less than the delay that was waited for.
//
// `SMELT_DATE_NOW` and `SMELT_DATE_TIMEZONE_OFFSET` are the two test-visible
// overrides (`vi.setSystemTime`, timezone pinning); they are separate items
// because their gates are separate — a program that only reads `Date.now()`
// must not emit the timer queue.

// @smelt:item SMELT_DATE_NOW when date_now
thread_local! {
    static SMELT_DATE_NOW: ::std::cell::Cell<Option<i64>> = const { ::std::cell::Cell::new(None) };
}

// @smelt:item-end

// @smelt:item SMELT_DATE_TIMEZONE_OFFSET when date_timezone_offset
thread_local! {
    static SMELT_DATE_TIMEZONE_OFFSET: ::std::cell::Cell<Option<f64>> = const { ::std::cell::Cell::new(None) };
}

// @smelt:item-end

// @smelt:item SMELT_VIRTUAL_TIME when virtual_clock
thread_local! {
    static SMELT_VIRTUAL_TIME: ::std::cell::Cell<::std::time::Duration> = const { ::std::cell::Cell::new(::std::time::Duration::ZERO) };
    static SMELT_TIMER_EPOCH: ::std::cell::Cell<Option<::std::time::Instant>> = const { ::std::cell::Cell::new(None) };
}

// @smelt:item-end

// @smelt:item smelt_date_now when date_now
/// `Date.now()`: the wall clock plus the virtual fast-forward, or the time a
/// test pinned.
fn smelt_date_now() -> i64 {
    SMELT_DATE_NOW.with(::std::cell::Cell::get).unwrap_or_else(|| i64::try_from(::std::time::SystemTime::now().duration_since(::std::time::UNIX_EPOCH).unwrap_or_default().saturating_add(SMELT_VIRTUAL_TIME.with(::std::cell::Cell::get)).as_millis()).unwrap_or(i64::MAX))
}

// @smelt:item-end

// @smelt:item smelt_mono_now when virtual_clock
/// Monotonic virtual + wall clock shared by JS timers and `Date.now()`.
//~
//~ Returns real elapsed wall time since a fixed epoch plus the virtual
//~ fast-forward accumulated by `sleep`/timer draining, so `setTimeout`
//~ deadlines and `Date.now()` measurements share one timeline.
fn smelt_mono_now() -> ::std::time::Duration {
    let now = ::std::time::Instant::now();
    let epoch = SMELT_TIMER_EPOCH.with(|epoch| epoch.get().unwrap_or_else(|| { epoch.set(Some(now)); now }));
    now.saturating_duration_since(epoch).saturating_add(SMELT_VIRTUAL_TIME.with(::std::cell::Cell::get))
}

// @smelt:item-end

// @smelt:item smelt_virtual_advance_to when virtual_clock
/// Fast-forward the virtual clock so `smelt_mono_now()` reaches `target`.
fn smelt_virtual_advance_to(target: ::std::time::Duration) {
    let ahead = target.saturating_sub(smelt_mono_now());
    SMELT_VIRTUAL_TIME.with(|virtual_time| virtual_time.set(virtual_time.get().saturating_add(ahead)));
}

// @smelt:item-end

#[cfg(test)]
mod clock_tests {
    use super::{
        SMELT_DATE_NOW, SMELT_DATE_TIMEZONE_OFFSET, smelt_date_now, smelt_mono_now,
        smelt_virtual_advance_to,
    };
    use std::time::Duration;

    /// The clock never runs backwards, whatever the mix of real and virtual time.
    #[test]
    fn the_clock_is_monotonic() {
        let first = smelt_mono_now();
        let second = smelt_mono_now();
        assert!(
            second >= first,
            "clock went backwards: {first:?} then {second:?}"
        );
    }

    /// Fast-forwarding to a future deadline makes the clock read at least it.
    ///
    /// This is what lets a drained `setTimeout(fn, 5000)` observe
    /// `Date.now() - start >= 5000` without the test really waiting five
    /// seconds.
    #[test]
    fn advancing_reaches_the_target() {
        let target = smelt_mono_now().saturating_add(Duration::from_secs(5));
        smelt_virtual_advance_to(target);
        assert!(
            smelt_mono_now() >= target,
            "virtual advance must reach the requested deadline"
        );
    }

    /// `Date.now()` shows at least the delay a drained timer waited for,
    /// wherever in a millisecond each of the two real clocks stands.
    ///
    /// Each round lets some real time pass between scheduling and firing, so
    /// that over all rounds a millisecond boundary of either clock falls there.
    #[test]
    fn date_now_shows_the_whole_delay() {
        for round in 0..400 {
            let started = smelt_date_now();
            let due = smelt_mono_now().saturating_add(Duration::from_millis(10));
            std::thread::sleep(Duration::from_micros(30));
            smelt_virtual_advance_to(due);
            let shown = smelt_date_now() - started;
            assert!(shown >= 10, "round {round}: 10 ms waited, {shown} ms shown");
        }
    }

    /// Advancing to an already-passed deadline is a no-op, not a rewind.
    #[test]
    fn advancing_to_the_past_does_not_rewind() {
        let before = smelt_mono_now();
        smelt_virtual_advance_to(Duration::ZERO);
        assert!(
            smelt_mono_now() >= before,
            "a stale deadline must not move the clock back"
        );
    }

    /// The `Date` override slots start unset, so `Date.now()` reads the clock
    /// and `getTimezoneOffset()` the process time zone.
    ///
    /// Corrected expectation. Old requirement: the offset slot starts at `0.0`,
    /// because the generated date model kept local time at UTC. New
    /// requirement: the slot starts unset (`None`), because local time is now
    /// the process time zone (`TZ`, as Node reads it) and only a test spy
    /// pins an offset; with no spy, `getTimezoneOffset()` answers the zone's
    /// offset at the date (`date_local_tz` parity fixture). The guarantee the
    /// test kept, that nothing is pinned until a test pins it, is unchanged.
    #[test]
    fn date_overrides_default_to_unset() {
        assert_eq!(
            SMELT_DATE_NOW.with(::std::cell::Cell::get),
            None,
            "no pinned system time until a test sets one"
        );
        assert_eq!(
            SMELT_DATE_TIMEZONE_OFFSET.with(::std::cell::Cell::get),
            None,
            "no pinned timezone offset until a test spy sets one"
        );
    }
}
