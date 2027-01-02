// The name of a time zone in the words of a locale: `timeZoneName`.
//
// The rules are UTS 35's ("Time Zone Format Terminology") as ICU has them
// (`tzfmt.cpp`, `tzgnames.cpp`). A zone keeps the time of a larger area for a
// while, "Central European Time", and has that area's names then.

// @smelt:item SmeltZoneNames when locale_zone
/// What a zone does at one moment: how far it is ahead of UTC, in seconds,
/// whether that is summer time, and whether it has summer time within half a year.
#[derive(Clone, Copy, PartialEq)]
struct SmeltZoneTime { offset: i32, summer: bool, changes: bool }

/// The names of the zone `zone` in the locale `tag`.
struct SmeltZoneNames<'a> { table: &'a SmeltLocaleTable, tag: &'a str, zone: &'a str, digits: &'a str }

impl SmeltZoneNames<'_> {
    /// An empty name says that the locale has none, whatever its parent has.
    fn text(&self, kind: &str, of: &str) -> Option<&'static str> { self.table.get(self.tag, &format!("{kind}.{of}")).filter(|name| !name.is_empty()) }

    /// The name for the letters of a pattern at the time value `time`; `at` tells the offset of
    /// another zone when its clocks show a time, and whether that is summer time.
    fn name(&self, letter: char, count: usize, time: i64, now: SmeltZoneTime, at: &dyn Fn(&str, i64) -> Option<(i32, bool)>) -> String {
        let now = SmeltZoneTime { summer: now.summer || self.stays(self.canonical(), time), ..now };
        let width = if count < 4 { "s" } else { "l" };
        let name = match letter {
            'z' => self.own(&format!("{width}{}", if now.summer { "d" } else { "s" }), time).map(str::to_owned),
            'v' => self.general(width, time, now, at).or_else(|| self.place_time()),
            _ => None,
        };
        name.unwrap_or_else(|| self.distance(now.offset, count >= 4))
    }

    /// Whether the clocks of a zone stay on summer time for good, as ICU goes on calling it.
    fn stays(&self, zone: &str, time: i64) -> bool {
        self.table.get("root", &format!("summer.{zone}")).and_then(|minute| minute.parse::<i64>().ok()).is_some_and(|minute| time >= minute * 60_000)
    }

    /// The canonical name, by which the table knows the zone.
    fn canonical(&self) -> &str { self.table.get("root", &format!("alias.{}", self.zone)).unwrap_or(self.zone) }

    /// The area whose time the zone keeps at `time`.
    fn area(&self, time: i64) -> Option<&'static str> {
        let minute = time.div_euclid(60_000);
        self.table.get("root", &format!("time.{}", self.canonical()))?.split('|').find_map(|span| {
            let mut parts = span.split(' ');
            let area = parts.next()?;
            let mut edge = || parts.next().and_then(|minute| minute.parse::<i64>().ok());
            //~ One without times is the zone's for good. The data starts with 1970.
            (edge().unwrap_or(0)..edge().unwrap_or(i64::MAX)).contains(&minute).then_some(area)
        })
    }

    /// The name of one kind: the zone's own, or its area's.
    fn own(&self, kind: &str, time: i64) -> Option<&'static str> { self.text(kind, self.canonical()).or_else(|| self.text(kind, self.area(time)?)) }

    /// The name that is the same all year round.
    fn general(&self, width: &str, time: i64, now: SmeltZoneTime, at: &dyn Fn(&str, i64) -> Option<(i32, bool)>) -> Option<String> {
        let kind = format!("{width}g");
        if let Some(own) = self.text(&kind, self.canonical()) { return Some(own.to_owned()); }
        let area = self.area(time)?;
        let all_year = self.text(&kind, area);
        //~ A zone without summer time has the name of its standard time, unless the two are one word.
        if !now.changes && !now.summer && let Some(standard) = self.own(&format!("{width}s"), time) && all_year.is_none_or(|name| name.to_lowercase() != standard.to_lowercase()) { return Some(standard.to_owned()); }
        let name = all_year?;
        let zones = self.table.get("root", &format!("zones.{area}")).unwrap_or_default();
        let zone_of = |country: &str| zones.split(' ').find_map(|entry| entry.strip_prefix(country)?.strip_prefix(':'));
        let main = zone_of(self.table.get(self.tag, "region").unwrap_or("001")).or_else(|| zone_of("001")).unwrap_or_default();
        let local = time + i64::from(now.offset) * 1_000;
        if main == self.canonical() || at(main, local).is_none_or(|(offset, summer)| (offset, summer || self.stays(main, time)) == (now.offset, now.summer)) { return Some(name.to_owned()); }
        //~ The clocks differ, so the place is named too.
        let country = self.country().map(|(country, _)| country);
        let place = match country { Some(country) if zone_of(country) == Some(self.canonical()) => Some(self.text("name", country).unwrap_or(country).to_owned()), _ => None }.unwrap_or_else(|| self.city());
        Some(self.table.get(self.tag, "partly").unwrap_or("{1} ({0})").replace("{1}", name).replace("{0}", &place))
    }

    /// The country of the zone, and whether the zone stands for it all.
    fn country(&self) -> Option<(&'static str, bool)> {
        let country = self.table.get("root", &format!("country.{}", self.canonical()))?;
        Some(country.split_once(' ').map_or((country, false), |(country, _)| (country, true)))
    }

    fn city(&self) -> String {
        self.text("city", self.canonical()).map_or_else(|| self.canonical().rsplit('/').next().unwrap_or_default().replace('_', " "), str::to_owned)
    }

    /// "Italy Time".
    fn place_time(&self) -> Option<String> {
        let (country, main) = self.country()?;
        let place = if main { self.text("name", country).unwrap_or(country).to_owned() } else { self.city() };
        Some(self.table.get(self.tag, "place").unwrap_or("{0}").replace("{0}", &place))
    }

    /// "GMT+1", or "GMT+01:00" when `long`. ICU no longer has a word of its own for 0.
    fn distance(&self, offset: i32, long: bool) -> String {
        let part = |name: &str| self.table.get(self.tag, name).unwrap_or_default();
        let (ahead, behind) = part("gmtHour").split_once(';').unwrap_or(("+HH:mm", "-HH:mm"));
        let form = if offset >= 0 { ahead } else { behind };
        let (hours, minutes, seconds) = (offset.abs() / 3_600, offset.abs() / 60 % 60, offset.abs() % 60);
        let number = |value: i32, width: usize| smelt_locale_number(i64::from(value), width, self.digits, "");
        let hour = form.find('H').unwrap_or_default();
        let minute = form.find('m').unwrap_or(form.len());
        let between = form[hour..minute].trim_start_matches('H');
        let mut text = format!("{}{}", &form[..hour], number(hours, if long { 2 } else { 1 }));
        if long || minutes != 0 || seconds != 0 {
            text += &format!("{between}{}", number(minutes, 2));
            if seconds != 0 { text += &format!("{between}{}", number(seconds, 2)); }
            text += form[minute..].trim_start_matches('m');
        }
        part("gmt").replace("{0}", &text)
    }
}
// @smelt:item-end
