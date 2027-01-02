//! What a program settles about its `Intl.DateTimeFormat`s before it runs.
//!
//! A format has a locale, options and a time zone. Each one that the program writes
//! out is settled here, by the code the generated program would run for it
//! (`smelt_runtime::locale`), and then the program holds neither that code nor the
//! data of other locales. [`DateFormats::of`] reads every format of a program: what
//! they ask of the runtime ([`DateFormats::needs`]), and which part of the locale
//! tables they can reach ([`DateFormats::date_table`], [`DateFormats::zone_table`]).

use std::collections::BTreeMap;

use smelt_hir::{DateFormatCall, DateFormatOp, DateFormatOption};
use smelt_mir::{
    BasicBlock, Callee, Constant, LocalDecl, LocalId, LocalKind, Mir, Operand, Place, Rvalue,
    Statement, Terminator,
};
use smelt_runtime::locale::{
    DateHalf, KnownLocale, KnownOptions, KnownZone, Needs, OptionValue, Reach, compares_zones,
    known_locale, known_zone,
};

use crate::runtime_demand::Need;

/// A body, as far as its constants go.
#[derive(Clone, Copy)]
pub(crate) struct Body<'a> {
    pub(crate) locals: &'a [LocalDecl],
    pub(crate) blocks: &'a [BasicBlock],
}

/// An option of a format, with its value.
pub(crate) type GivenOption = (DateFormatOption, Operand);

/// One format, with each part that the program writes out; the others are `None`.
pub(crate) struct Settled {
    /// The locale.
    pub(crate) locale: Option<KnownLocale>,
    /// The options.
    pub(crate) options: Option<KnownOptions>,
    /// The time zone.
    pub(crate) zone: Zone,
}

/// The time zone of a format.
pub(crate) enum Zone {
    /// The machine's: the program names none.
    Machine,
    /// One the program writes out.
    Known(KnownZone),
    /// One the program finds out.
    Asked,
}

/// What a call of each kind shows when its options name no field: the half in which
/// one field is enough to have named some, and the half that is shown.
pub(crate) const fn halves(call: DateFormatCall) -> (DateHalf, DateHalf) {
    match call {
        DateFormatCall::Constructor => (DateHalf::Both, DateHalf::Date),
        DateFormatCall::LocaleString => (DateHalf::Both, DateHalf::Both),
        DateFormatCall::LocaleDateString => (DateHalf::Date, DateHalf::Date),
        DateFormatCall::LocaleTimeString => (DateHalf::Time, DateHalf::Time),
    }
}

/// The value an operand has whenever it is read, if the body says so.
fn constant<'a>(body: Body<'a>, operand: &'a Operand) -> Option<&'a Constant> {
    match operand {
        Operand::Const(constant) => Some(constant),
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
            match only_value(body, *local)? {
                Rvalue::Use(Operand::Const(constant)) => Some(constant),
                _ => None,
            }
        }
        Operand::Copy(_) | Operand::Move(_) => None,
    }
}

/// The one value a temporary is given.
fn only_value(body: Body<'_>, local: LocalId) -> Option<&Rvalue> {
    let declared = body.locals.get(usize::try_from(local.0).ok()?)?;
    if !matches!(declared.kind, LocalKind::Temp) {
        return None;
    }
    let mut values = body.blocks.iter().flat_map(|block| {
        block
            .statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::Assign { dest, value } if *dest == local => Some(value),
                _ => None,
            })
    });
    values.next().filter(|_| values.next().is_none())
}

fn text(constant: &Constant) -> Option<&str> {
    match constant {
        Constant::String(text) | Constant::Variant(_, text) => Some(text),
        _ => None,
    }
}

/// The tags an operand gives a format, if the program writes them out.
fn known_tags(body: Body<'_>, locales: Option<&Operand>) -> Option<Vec<String>> {
    let Some(locales) = locales else {
        return Some(Vec::new());
    };
    if let Some(constant) = constant(body, locales) {
        return match constant {
            Constant::Undefined => Some(Vec::new()),
            constant => Some(vec![text(constant)?.to_owned()]),
        };
    }
    let (Operand::Copy(Place::Local(list)) | Operand::Move(Place::Local(list))) = locales else {
        return None;
    };
    let Rvalue::List(items) = only_value(body, *list)? else {
        return None;
    };
    items
        .iter()
        .map(|item| constant(body, item).and_then(text).map(str::to_owned))
        .collect()
}

/// What the program writes for an option: `Ok(None)` is an absent value, `Err` one it finds out.
fn known_option(
    body: Body<'_>,
    options: &[GivenOption],
    wanted: DateFormatOption,
) -> Result<Option<OptionValue>, ()> {
    let Some((_, operand)) = options.iter().find(|(option, _)| *option == wanted) else {
        return Ok(None);
    };
    match constant(body, operand).ok_or(())? {
        Constant::Undefined => Ok(None),
        Constant::Bool(value) => Ok(Some(OptionValue::Bool(*value))),
        #[expect(clippy::cast_precision_loss, reason = "an option is from 1 to 3")]
        Constant::Int(number) => Ok(Some(OptionValue::Number(*number as f64))),
        Constant::Float(number) => Ok(Some(OptionValue::Number(*number))),
        constant => text(constant)
            .map(|text| Some(OptionValue::Text(text.to_owned())))
            .ok_or(()),
    }
}

/// What the program writes for an option whose value is a text.
fn known_text(
    body: Body<'_>,
    options: &[GivenOption],
    wanted: DateFormatOption,
) -> Result<Option<String>, ()> {
    match known_option(body, options, wanted)? {
        None => Ok(None),
        Some(OptionValue::Text(text)) => Ok(Some(text)),
        Some(_) => Err(()),
    }
}

/// Whether an option belongs to the choice of a pattern, and not to the locale or the time zone.
pub(crate) const fn is_of_pattern(option: DateFormatOption) -> bool {
    !matches!(
        option,
        DateFormatOption::Calendar | DateFormatOption::NumberingSystem | DateFormatOption::TimeZone
    )
}

/// Settles the format that `Rvalue::DateFormatNew` makes in `body`.
pub(crate) fn settle(
    body: Body<'_>,
    call: DateFormatCall,
    locales: Option<&Operand>,
    options: &[GivenOption],
) -> Settled {
    let (required, defaults) = halves(call);
    let values = options
        .iter()
        .filter(|(option, _)| is_of_pattern(*option))
        .filter_map(|(option, _)| match known_option(body, options, *option) {
            Ok(value) => value.map(|value| Ok((option.property().to_owned(), value))),
            Err(()) => Some(Err(())),
        })
        .collect::<Result<Vec<_>, ()>>();
    let known = values
        .ok()
        .and_then(|values| KnownOptions::new(values, required, defaults));
    let names_clock = [DateFormatOption::Hour12, DateFormatOption::HourCycle]
        .map(|option| known_option(body, options, option).map(|value| value.is_some()));
    let own_clock = match names_clock {
        [Ok(true), _] | [_, Ok(true)] => Some(true),
        [Ok(false), Ok(false)] => Some(false),
        _ => None,
    };
    let locale = (|| {
        let calendar = known_text(body, options, DateFormatOption::Calendar).ok()?;
        let digits = known_text(body, options, DateFormatOption::NumberingSystem).ok()?;
        known_locale(
            &known_tags(body, locales)?,
            calendar.as_deref(),
            digits.as_deref(),
            own_clock?,
        )
    })();
    let zone = match known_text(body, options, DateFormatOption::TimeZone) {
        Ok(None) => Zone::Machine,
        Ok(Some(name)) => known_zone(&name).map_or(Zone::Asked, Zone::Known),
        Err(()) => Zone::Asked,
    };
    Settled {
        locale,
        options: known,
        zone,
    }
}

/// The letters of the time zone names that options may ask for which are not all written out.
fn possible_zone_letters(body: Body<'_>, options: &[GivenOption]) -> Vec<(char, usize)> {
    let mut letters = Vec::new();
    match known_option(body, options, DateFormatOption::TimeZoneName) {
        Ok(None) => {}
        _ => letters.extend([('z', 1), ('z', 4), ('O', 1), ('O', 4), ('v', 1), ('v', 4)]),
    }
    match known_text(body, options, DateFormatOption::TimeStyle)
        .as_ref()
        .map(Option::as_deref)
    {
        Ok(None | Some("medium" | "short")) => {}
        _ => letters.extend([('z', 1), ('z', 4)]),
    }
    letters
}

/// The formats of a program.
#[derive(Default)]
pub(crate) struct DateFormats {
    tables: Needs,
    needs: Vec<Need>,
    /// The time zones written out, by the name each is asked for.
    zones: BTreeMap<String, String>,
}

impl DateFormats {
    /// Reads every format of `mir`.
    pub(crate) fn of(mir: &Mir) -> Self {
        let mut formats = Self::default();
        for found in mir.bodies() {
            let body = Body {
                locals: found.locals,
                blocks: found.blocks,
            };
            for block in found.blocks {
                let called = match &block.terminator {
                    Some(Terminator::Call {
                        callee: Callee::Op(value, _),
                        ..
                    }) => Some(&**value),
                    _ => None,
                };
                for value in block
                    .statements
                    .iter()
                    .filter_map(Statement::value)
                    .chain(called)
                {
                    formats.read(body, value);
                }
            }
        }
        formats.settle_needs();
        formats
    }

    fn need(&mut self, need: Need) {
        if !self.needs.contains(&need) {
            self.needs.push(need);
        }
    }

    fn read(&mut self, body: Body<'_>, value: &Rvalue) {
        match value {
            Rvalue::DateFormatNew {
                call,
                locales,
                options,
            } => {
                self.tables.writes = true;
                let settled = settle(body, *call, locales.as_ref(), options);
                self.read_format(body, *call, &settled, options);
            }
            Rvalue::DateFormatLocales { .. } => {
                self.need(Need::LocaleTag);
                self.tables.locales = Reach::All;
                self.tables.reads_tags = true;
            }
            Rvalue::DateFormatOp { op, .. } => match op {
                DateFormatOp::Format | DateFormatOp::DateText => {}
                DateFormatOp::Parts => self.need(Need::DateFormatParts),
                DateFormatOp::Range => self.need(Need::DateFormatRange),
                DateFormatOp::RangeParts => {
                    self.need(Need::DateFormatRange);
                    self.need(Need::DateFormatParts);
                }
                DateFormatOp::Resolved(_) => self.need(Need::DateFormatResolved),
            },
            _ => {}
        }
    }

    fn read_format(
        &mut self,
        body: Body<'_>,
        call: DateFormatCall,
        settled: &Settled,
        options: &[GivenOption],
    ) {
        self.need(Need::DateFormat);
        if let Some(locale) = &settled.locale {
            self.tables.locales.add(locale.tag.to_owned());
            self.tables.calendars.add(locale.calendar.to_owned());
            self.tables.numberings.add(locale.numbering.clone());
            if let Some(clock) = locale.clock {
                self.tables.clocks.add(clock);
            }
        } else {
            self.need(Need::LocaleTag);
            self.tables.reads_tags = true;
            self.tables.locales = Reach::All;
            self.tables.calendars = Reach::All;
            self.tables.numberings = Reach::All;
            self.tables.clocks = Reach::All;
        }
        let letters: Vec<(char, usize)> = if let Some(known) = &settled.options {
            self.need(Need::DateFormatListed);
            if !self.tables.formats.contains(known) {
                self.tables.formats.push(known.clone());
            }
            known.zone_letters().into_iter().collect()
        } else {
            self.need(Need::DateFormatChoice);
            self.tables.chooses = true;
            possible_zone_letters(body, options)
        };
        if !letters.is_empty() {
            self.need(Need::LocaleZone);
        }
        match &settled.zone {
            Zone::Machine => {
                if !letters.is_empty() {
                    self.need(Need::DateZoneId);
                    self.need(Need::ZoneRules);
                    self.tables.zones = Reach::All;
                }
            }
            Zone::Known(KnownZone::Fixed { name, .. }) => self.tables.zones.add(name.clone()),
            Zone::Known(KnownZone::Changing { zone, changes, .. }) => {
                self.tables.zones.add(zone.clone());
                self.zones.insert(zone.clone(), changes.clone());
            }
            // A zone this does not know is no part of `KnownZone` yet.
            Zone::Known(_) | Zone::Asked => {
                self.need(Need::ZoneAsked);
                self.tables.zones = Reach::All;
                self.tables.shows_zones = true;
            }
        }
        self.tables.zone_letters.extend(letters);
        if call != DateFormatCall::Constructor && !is_settled(settled) {
            self.need(Need::DateFormatKept);
        }
    }

    fn settle_needs(&mut self) {
        let has = |need: Need| self.needs.contains(&need);
        self.tables.ranges = has(Need::DateFormatRange);
        self.tables.shows_zones |= has(Need::DateFormatResolved);
        // The zone that is nearest in name is found among all.
        let compares = compares_zones(&self.tables.zone_letters);
        let calendars = !matches!(
            &self.tables.calendars,
            Reach::Only(names) if names.iter().all(|name| name == "gregory")
        );
        if compares {
            self.need(Need::ZoneRules);
        }
        if calendars {
            self.need(Need::LocaleCalendars);
        }
        if !self.zones.is_empty() {
            self.need(Need::WrittenZones);
        }
    }

    /// What the formats ask of the runtime.
    pub(crate) fn needs(&self) -> &[Need] {
        &self.needs
    }

    /// The place of the format with the options `known` in the program's table.
    pub(crate) fn place(&self, known: &KnownOptions) -> Option<usize> {
        self.tables
            .formats
            .iter()
            .position(|listed| listed == known)
    }

    /// The program's part of the table of locales.
    pub(crate) fn date_table(&self) -> String {
        smelt_runtime::locale::date_table(&self.tables)
    }

    /// The program's part of the table of time zone names.
    pub(crate) fn zone_table(&self) -> String {
        smelt_runtime::locale::zone_table(&self.tables)
    }

    /// The time zones written out: the name of each, and its changes.
    pub(crate) fn zones(&self) -> impl Iterator<Item = (&str, &str)> {
        self.zones
            .iter()
            .map(|(name, changes)| (name.as_str(), changes.as_str()))
    }
}

/// Whether the program writes out all of a format.
pub(crate) const fn is_settled(settled: &Settled) -> bool {
    settled.locale.is_some() && settled.options.is_some() && !matches!(settled.zone, Zone::Asked)
}
