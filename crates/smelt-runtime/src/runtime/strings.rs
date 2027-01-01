// String collation helpers.
//
// The emitted names live in `smelt_stdlib::runtime_symbols::strings`, and the
// `runtime_manifest_symbol_names_match` test in `smelt-codegen-rust` pins the
// item text below to those constants so the definition and the call sites
// cannot drift.

// @smelt:item smelt_locale_compare when locale_compare
/// JavaScript `String.prototype.localeCompare(other)` with no `locales` or
/// `options` arguments, i.e. the host's default collation.
//~
//~ Returns a negative number when `left` sorts before `right`, a positive
//~ number when it sorts after, and `0` when they collate equal — the contract
//~ `Array.prototype.sort` comparators rely on. V8 answers `-1`/`0`/`1`, so this
//~ does too.
//~
//~ The order is the CLDR root collation, which JavaScript's default locale
//~ (`en-US` in Node) uses untailored: ICU4X's `icu_collator`, the collator
//~ Node's own ICU implements. All three levels apply — base letters, then
//~ accents (`"a" < "ä" < "z"`), then case (`"a" < "A"`) — and punctuation
//~ and digits order as ICU orders them. ASCII texts take a table of that
//~ order; for the rest one collator per thread is built from the compiled-in
//~ data on first use. `locales` and `Intl.Collator` options are not modelled;
//~ one that changes the order of ASCII must not take the table.
fn smelt_locale_compare(left: impl SmeltJsText, right: impl SmeltJsText) -> f64 {
    thread_local! {
        //~ The root collator, `None` only if the compiled-in data could not
        //~ load, in which case the order falls back to code unit order.
        static SMELT_COLLATOR: Option<icu_collator::CollatorBorrowed<'static>> = icu_collator::Collator::try_new(icu_collator::CollatorPreferences::default(), icu_collator::options::CollatorOptions::default()).ok();
    }
    let (left, right) = (left.units(), right.units());
    let ordering = smelt_ascii_collation(left, right).unwrap_or_else(|| SMELT_COLLATOR.with(|collator| collator.as_ref().map_or_else(|| left.cmp(right), |collator| collator.compare_utf16(left, right))));
    match ordering {
        ::std::cmp::Ordering::Less => -1.0,
        ::std::cmp::Ordering::Greater => 1.0,
        ::std::cmp::Ordering::Equal => 0.0,
    }
}
/// The order of two texts when ASCII alone decides it, `None` when a character
/// outside ASCII may have a part in it.
//~
//~ In the CLDR root collation an ASCII character is compared by its place in the
//~ list below, control characters are passed over, and case counts only between
//~ texts that are equal without it, at their first difference. A character
//~ outside ASCII changes at most the one just before it (an accent, or `l·`).
fn smelt_ascii_collation(left: &[u16], right: &[u16]) -> Option<::std::cmp::Ordering> {
    //~ Twice the place, and 1 more for a capital; 0 for a control character.
    const WEIGHTS: [u8; 128] = {
        let order = b"\t\n\x0B\x0C\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789abcdefghijklmnopqrstuvwxyz";
        let mut weights = [0; 128];
        let mut place: u8 = 0;
        while (place as usize) < order.len() {
            let unit = order[place as usize];
            weights[unit.to_ascii_uppercase() as usize] = 2 * place + 2 + unit.is_ascii_lowercase() as u8;
            weights[unit as usize] = 2 * place + 2;
            place += 1;
        }
        weights
    };
    let next = |units: &mut ::std::slice::Iter<'_, u16>| loop {
        let Some(unit) = units.next() else { return Some(0) };
        let weight = *WEIGHTS.get(usize::from(*unit))?;
        if weight != 0 { return Some(weight); }
    };
    let (mut left, mut right) = (left.iter(), right.iter());
    let mut case = ::std::cmp::Ordering::Equal;
    loop {
        let (a, b) = (next(&mut left)?, next(&mut right)?);
        if a / 2 != b / 2 {
            let alone = |rest: &[u16]| rest.first().is_none_or(|unit| *unit < 128);
            return (alone(left.as_slice()) && alone(right.as_slice())).then(|| a.cmp(&b));
        }
        if a == 0 { return Some(case); }
        case = case.then(a.cmp(&b));
    }
}
// @smelt:item-end

#[cfg(test)]
mod strings_tests {
    use super::{JsString, smelt_ascii_collation};

    /// [`super::smelt_locale_compare`] of two literals.
    fn smelt_locale_compare(left: &str, right: &str) -> f64 {
        super::smelt_locale_compare(JsString::from(left), JsString::from(right))
    }

    /// Equal strings collate equal.
    #[test]
    fn equal_strings_collate_equal() {
        assert_eq!(smelt_locale_compare("abc", "abc"), 0.0);
        assert_eq!(smelt_locale_compare("", ""), 0.0);
    }

    /// The primary level is case-insensitive, unlike a scalar comparison.
    #[test]
    fn the_primary_level_ignores_case() {
        assert!("a" > "B", "scalar order puts uppercase first");
        assert!(
            smelt_locale_compare("a", "B") < 0.0,
            "collation compares the case-folded letters"
        );
        assert!(smelt_locale_compare("B", "a") > 0.0);
    }

    /// Case only breaks a tie, with lowercase first.
    #[test]
    fn case_breaks_a_primary_tie_lowercase_first() {
        assert!(smelt_locale_compare("a", "A") < 0.0);
        assert!(smelt_locale_compare("A", "a") > 0.0);
        assert!(smelt_locale_compare("ab", "aB") < 0.0);
    }

    /// A prefix sorts before the longer string.
    #[test]
    fn a_prefix_sorts_first() {
        assert!(smelt_locale_compare("ab", "abc") < 0.0);
        assert!(smelt_locale_compare("abc", "ab") > 0.0);
    }

    /// Ordinary lowercase ASCII keeps plain alphabetical order.
    #[test]
    fn lowercase_ascii_is_alphabetical() {
        assert!(smelt_locale_compare("a", "b") < 0.0);
        assert!(smelt_locale_compare("c", "b") > 0.0);
    }

    /// An accent sorts after its base letter and before the next letter, as
    /// the root collation (and Node) orders it; a raw comparison put every
    /// accented letter after `z`.
    #[test]
    fn accents_sort_beside_their_base_letter() {
        assert!(smelt_locale_compare("ä", "z") < 0.0, "ä before z");
        assert!(smelt_locale_compare("a", "ä") < 0.0, "a before ä");
        assert!(smelt_locale_compare("résumé", "resume") > 0.0, "the accent breaks the tie");
    }

    /// Where the table answers, it answers as ICU: every two ASCII characters in
    /// every place of a short text, and texts of a few characters, some of which
    /// are outside ASCII, where it must answer for ASCII alone.
    #[test]
    fn the_ascii_table_orders_as_icu() {
        let collator = icu_collator::Collator::try_new(
            icu_collator::CollatorPreferences::default(),
            icu_collator::options::CollatorOptions::default(),
        )
        .expect("the root collation");
        let check = |left: &[u16], right: &[u16]| match smelt_ascii_collation(left, right) {
            Some(order) => assert_eq!(order, collator.compare_utf16(left, right), "{left:?} {right:?}"),
            None => assert!(left.iter().chain(right).any(|unit| *unit > 127), "{left:?} {right:?}"),
        };
        for a in 0..128 {
            for b in 0..128 {
                check(&[a], &[b]);
                check(&[a, b], &[a]);
                check(&[a, b], &[b]);
                check(&[a, b], &[b, a]);
                check(&[a, 65, b], &[b, 97, a]);
            }
        }
        // `a`, `A`, `l`, `-`, a control character, an accent, `·`, `é`, half an emoji.
        let units = [97, 65, 108, 45, 1, 0x301, 0xB7, 0xE9, 0xD83D];
        let text = |mut number: usize| {
            let mut text = Vec::new();
            while number > 0 {
                text.push(units[number % 10 % 9]);
                number /= 10;
            }
            text
        };
        for left in 0..1000 {
            for right in 0..1000 {
                check(&text(left), &text(right));
            }
        }
    }
}
