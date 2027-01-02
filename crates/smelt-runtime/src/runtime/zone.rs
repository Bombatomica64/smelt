// The time zones of the tz database, which `jiff` carries.
//
// A zone is read from `jiff` once, as the list of its changes: a program asks for
// the offset of one zone again and again, and a search in the list takes a third
// of the time the rules take.

// @smelt:item SmeltZone when zones
/// From a moment on, in ms since 1970, the offset of a zone from UTC in seconds, and whether that is summer time.
#[derive(Clone, Copy)]
struct SmeltZoneChange { from: i64, offset: i32, summer: bool }

/// A time zone: its name and its changes, oldest first.
pub struct SmeltZone { name: String, changes: Vec<SmeltZoneChange> }

/// The years after which the calendar, and a zone's rules with it, repeat: 400, in ms.
const SMELT_ZONE_CYCLE: i64 = 12_622_780_800_000;
/// The start of the year 2100. The rules of every zone hold from then on.
const SMELT_ZONE_SETTLED: i64 = 4_102_444_800_000;

thread_local! { static SMELT_ZONES: ::std::cell::RefCell<::std::collections::HashMap<String, Option<::std::rc::Rc<SmeltZone>>>> = ::std::cell::RefCell::default(); }

// @smelt:if written_zones
/// The zones that the program names, each with its changes.
static SMELT_WRITTEN_ZONES: &[(&str, &str)] = &[
// @smelt:slot written_zones
];
// @smelt:end

/// The zone of an IANA name, an alias too.
fn smelt_zone_named(name: &str) -> Option<::std::rc::Rc<SmeltZone>> {
    SMELT_ZONES.with_borrow_mut(|zones| {
        if let Some(zone) = zones.get(name) { return zone.clone(); }
        let zone = /*@if written_zones*/SmeltZone::written(name)/*@end*//*@if written_zones & zone_rules*/.or_else(|| /*@end*//*@if zone_rules*/SmeltZone::read(name)/*@end*//*@if written_zones & zone_rules*/)/*@end*/.map(::std::rc::Rc::new);
        zones.insert(name.to_owned(), zone.clone());
        zone
    })
}

// @smelt:if zone_rules
/// The summer times of the System V zones that are not the rule's: none before 1902, and two long ones in the oil crisis.
fn smelt_first_summers(changes: &mut Vec<SmeltZoneChange>) {
    const DAY: i64 = 86_400_000;
    //~ 28 April and 27 October 1974, 27 April 1975, and how many days from the rule's day the clocks changed.
    for (day, shift) in [(1_578, -112), (1_760, 28), (1_942, -63)] {
        for change in changes.iter_mut().filter(|change| change.from.div_euclid(DAY) == day) { change.from += shift * DAY; }
    }
    changes.retain(|change| change.from == i64::MIN || change.from >= -24_837 * DAY);
}

// @smelt:end

impl SmeltZone {
// @smelt:if written_zones
    /// A zone that stands in the program. Its text has the kinds of time it keeps, "3600 7200s" with an `s` for
    /// summer time, and for each change the number of the kind and the seconds since the change before, in base 36.
    fn written(name: &str) -> Option<Self> {
        let (name, text) = SMELT_WRITTEN_ZONES.iter().find(|(known, _)| *known == name)?;
        let (kinds, changes) = text.split_once('|')?;
        let kinds: Vec<(i32, bool)> = kinds.split(' ').filter_map(|kind| Some((kind.trim_end_matches('s').parse().ok()?, kind.ends_with('s')))).collect();
        let change = |from: i64, kind: &str| { let (offset, summer) = *kinds.get(usize::from_str_radix(kind, 36).ok()?)?; Some(SmeltZoneChange { from, offset, summer }) };
        let mut seconds = 0;
        let later = changes.split(' ').filter_map(|entry| { let (kind, since) = entry.split_at_checked(1)?; seconds += i64::from_str_radix(since, 36).ok()?; change(seconds * 1_000, kind) });
        Some(Self { name: (*name).to_owned(), changes: change(i64::MIN, "0").into_iter().chain(later).collect() })
    }
// @smelt:end

// @smelt:if zone_rules
    fn read(name: &str) -> Option<Self> {
        let known = |name: &str| jiff::tz::TimeZone::get(name).ok();
        //~ One that only ICU has is another zone, or a rule.
        let rules = known(name).or_else(|| {
            let (_, now) = SMELT_OLD_ZONES.iter().find(|(old, _)| old.eq_ignore_ascii_case(name))?;
            known(now).or_else(|| jiff::tz::TimeZone::posix(now).ok())
        })?;
        let first = rules.to_offset(jiff::Timestamp::MIN).seconds();
        let mut changes = vec![SmeltZoneChange { from: i64::MIN, offset: first, summer: false }];
        for change in rules.following(jiff::Timestamp::MIN).take_while(|change| change.timestamp().as_millisecond() < SMELT_ZONE_SETTLED + SMELT_ZONE_CYCLE) {
            changes.push(SmeltZoneChange { from: change.timestamp().as_millisecond(), offset: change.offset().seconds(), summer: change.dst().is_dst() });
        }
        if name.starts_with("SystemV/") { smelt_first_summers(&mut changes); }
// @smelt:if locale_zone
        //~ Irish law calls the winter time the exception, and so did Morocco's and Namibia's. CLDR names them the other way round.
        for at in 1..changes.len() {
            let exception = changes[at];
            if !exception.summer || changes[at - 1].summer || changes[at - 1].offset <= exception.offset { continue; }
            changes[at].summer = false;
            for beside in [at - 1, at + 1] { if let Some(change) = changes.get_mut(beside).filter(|change| change.offset > exception.offset) { change.summer = true; } }
        }
// @smelt:end
        Some(Self { name: rules.iana_name().unwrap_or(name).to_owned(), changes })
    }
// @smelt:end

    /// `t`, or a time the list has with the same rules.
    const fn listed(t: i64) -> i64 { if t > SMELT_ZONE_SETTLED { SMELT_ZONE_SETTLED + (t - SMELT_ZONE_SETTLED) % SMELT_ZONE_CYCLE } else { t } }

    /// The place in the list of what holds at the time value `t`.
    fn at(&self, t: i64) -> usize { self.changes.partition_point(|change| change.from <= t) - 1 }

    /// The offset from UTC at the time value `t`, in seconds.
    pub fn offset(&self, t: i64) -> i32 { self.changes[self.at(Self::listed(t))].offset }

    /// The offset with which the zone reads the wall-clock time whose UTC fields `t` has.
    pub fn wall_offset(&self, t: i64) -> i32 { self.wall(t).offset }

    /// What holds when the clocks of the zone show the UTC fields of `t`: for a time that they
    /// skip or repeat what held before the change, as `UTC(t)` has it.
    fn wall(&self, t: i64) -> SmeltZoneChange {
        let t = Self::listed(t);
        //~ The clocks show a change at most a day after `t` read as UTC.
        let begun = |at: &usize| { let [before, change] = [self.changes[*at - 1], self.changes[*at]]; change.from + i64::from(change.offset.max(before.offset)) * 1_000 <= t };
        self.changes[(1..=self.at(t + 86_400_000)).rev().find(begun).unwrap_or_default()]
    }

// @smelt:if locale_zone
    /// What the name of the zone at the time value `t` depends on.
    fn time(&self, t: i64) -> SmeltZoneTime {
        const HALF_A_YEAR: i64 = 184 * 86_400_000;
        let t = Self::listed(t);
        let at = self.at(t);
        let near = |at: usize, far: &dyn Fn(i64) -> bool| self.changes.get(at).is_some_and(|change| far(change.from));
        let (before, after) = (at > 0 && near(at, &|from| t - from < HALF_A_YEAR), near(at + 1, &|from| from - t < HALF_A_YEAR));
        let now = self.changes[at];
        SmeltZoneTime { offset: now.offset, summer: now.summer, changes: now.summer || before && self.changes[at - 1].summer || after && self.changes[at + 1].summer }
    }
// @smelt:end
}
// @smelt:item-end
