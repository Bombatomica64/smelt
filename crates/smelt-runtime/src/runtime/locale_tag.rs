// The locale a program asks for, as ECMA-402 9.2 reads it: a BCP 47 tag, its
// canonical form, and the nearest locale there is data for.
//
// `icu_locale` parses a tag and replaces its old names. ICU, and so Node, also
// replaces old names of the values after `-u-` and `-t-`, which the table has.

// @smelt:item SmeltLocale when locale_tag
/// A locale with data.
struct SmeltLocale {
    /// Its name in the tables.
    tag: &'static str,
    /// What the tag asks for after `-u-`, each only if there is data for it.
    calendar: Option<String>,
    digits: Option<String>,
    clock: Option<String>,
    posix: bool,
}

/// The canonical form of a language tag, or what the `RangeError` says.
fn smelt_canonical_locale(table: &SmeltLocaleTable, tag: &str) -> Result<icu_locale::Locale, String> {
    //~ A language may have up to eight letters, but none has more than three: such a tag is right and has no data.
    let language = tag.split('-').next().unwrap_or_default();
    let known = if matches!(language.len(), 5..=8) && language.bytes().all(|byte| byte.is_ascii_alphabetic()) { format!("und{}", &tag[language.len()..]) } else { tag.to_owned() };
    let mut locale: icu_locale::Locale = known.parse().map_err(|_| smelt_locale_error(tag))?;
    //~ V8 takes a tag of two small letters as it is, but for the seven old names it knows.
    let short = tag.len() == 2 && tag.bytes().all(|byte| byte.is_ascii_lowercase()) && !["in", "iw", "ji", "jw", "mo", "sh", "tl"].contains(&tag);
    if !short { icu_locale::LocaleCanonicalizer::new_extended().canonicalize(&mut locale); }
    let posix = icu_locale::subtags::variant!("posix");
    if locale.id.variants.iter().eq([&posix]) {
        locale.id.variants.clear();
        let kind = icu_locale::extensions::unicode::key!("va");
        if locale.extensions.unicode.keywords.get(&kind).is_none() { locale.extensions.unicode.keywords.set(kind, icu_locale::extensions::unicode::value!("posix")); }
    }
    let now = |key: &str, value: &str| table.get("root", &format!("type.{key}.{value}"));
    let asked: Vec<_> = locale.extensions.unicode.keywords.iter().filter_map(|(key, value)| Some((*key, now(key.as_str(), &value.to_string())?.parse().ok()?))).collect();
    for (key, value) in asked { locale.extensions.unicode.keywords.set(key, value); }
    for key in ["d0", "h0", "i0", "k0", "m0", "s0", "t0", "x0"] {
        let Ok(field) = key.parse() else { continue };
        if let Some(value) = locale.extensions.transform.fields.get(&field).and_then(|value| now(key, &value.to_string())?.parse().ok()) { locale.extensions.transform.fields.set(field, value); }
    }
    Ok(locale)
}

/// V8 has one message for a tag that does not start as one, and another for a mistake after that.
fn smelt_locale_error(tag: &str) -> String {
    let mut parts = tag.split('-').peekable();
    let letters = |part: &str| part.bytes().all(|byte| byte.is_ascii_alphabetic());
    let word = |part: &str| part.bytes().all(|byte| byte.is_ascii_alphanumeric());
    let language = parts.next().is_some_and(|part| letters(part) && matches!(part.len(), 2 | 3 | 5..=8));
    let _ = parts.next_if(|part| part.len() == 4 && letters(part));
    let _ = parts.next_if(|part| part.len() == 2 && letters(part) || part.len() == 3 && part.bytes().all(|byte| byte.is_ascii_digit()));
    while parts.next_if(|part| word(part) && (matches!(part.len(), 5..=8) || part.len() == 4 && part.as_bytes()[0].is_ascii_digit())).is_some() {}
    if language && parts.peek().is_none_or(|part| part.len() < 2) { format!("Invalid language tag: {}", tag.to_ascii_lowercase()) } else { "Incorrect locale information provided".to_owned() }
}

/// The nearest locale of `table` to a canonical tag: `de-CH-1996` has the data of `de-CH`, `de-XX` that of `de`.
fn smelt_nearest_locale(table: &SmeltLocaleTable, locale: &icu_locale::Locale) -> Option<&'static str> {
    let mut tag = locale.id.to_string();
    if smelt_posix_locale(locale) && let Some(found) = table.name(&format!("{tag}-u-va-posix")) { return Some(found); }
    loop {
        if let Some(found) = table.name(&tag) { return Some(found); }
        tag.truncate(tag.rfind('-')?);
    }
}

fn smelt_posix_locale(locale: &icu_locale::Locale) -> bool {
    locale.extensions.unicode.keywords.get(&icu_locale::extensions::unicode::key!("va")).is_some_and(|kind| *kind == icu_locale::extensions::unicode::value!("posix"))
}

/// The first locale asked for that has data, `en-US` when none has.
fn smelt_resolved_locale(table: &SmeltLocaleTable, asked: &[icu_locale::Locale]) -> SmeltLocale {
    let Some((tag, locale)) = asked.iter().find_map(|locale| Some((smelt_nearest_locale(table, locale)?, locale))) else {
        return SmeltLocale { tag: "en-US", calendar: None, digits: None, clock: None, posix: false };
    };
    let value = |key: icu_locale::extensions::unicode::Key| locale.extensions.unicode.keywords.get(&key).map(ToString::to_string);
    SmeltLocale {
        tag,
        calendar: value(icu_locale::extensions::unicode::key!("ca")).filter(|calendar| smelt_calendar_code(calendar).is_some()),
        digits: value(icu_locale::extensions::unicode::key!("nu")).filter(|digits| table.get("root", &format!("{digits}.digits")).is_some()),
        clock: value(icu_locale::extensions::unicode::key!("hc")).filter(|clock| matches!(clock.as_str(), "h11" | "h12" | "h23" | "h24")),
        posix: smelt_posix_locale(locale),
    }
}

impl SmeltLocale {
    /// `resolvedOptions().locale`: with the values after `-u-` that an option did not replace.
    fn name(&self, calendar: Option<&str>, digits: Option<&str>, clock: bool) -> String {
        let kept = |asked: &Option<String>, option: Option<&str>| asked.clone().filter(|asked| option.is_none_or(|option| option == asked));
        let kept = [("ca", kept(&self.calendar, calendar)), ("hc", self.clock.clone().filter(|_| !clock)), ("nu", kept(&self.digits, digits)), ("va", self.posix.then(|| "posix".to_owned()))];
        let mut name = self.tag.trim_end_matches("-u-va-posix").to_owned();
        for (key, value) in kept {
            let Some(value) = value else { continue };
            if !name.contains("-u-") { name += "-u"; }
            name += &format!("-{key}-{value}");
        }
        name
    }
}

/// The start of a calendar's keys in the table, by the name it has after `-u-ca-`.
fn smelt_calendar_code(calendar: &str) -> Option<&'static str> {
    Some(match calendar {
        "gregory" => "gr", "buddhist" => "bu", "chinese" => "ch", "coptic" => "co", "dangi" => "da", "ethiopic" => "et", "ethioaa" => "ea", "hebrew" => "he", "indian" => "in",
        "islamic" => "is", "islamic-civil" => "ic", "islamic-rgsa" => "ir", "islamic-tbla" => "it", "islamic-umalqura" => "iu", "iso8601" => "86", "japanese" => "ja", "persian" => "pe", "roc" => "ro",
        _ => return None,
    })
}
// @smelt:item-end
