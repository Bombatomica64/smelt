// The reader of the locale tables in `crates/smelt-runtime/data/`.
//
// The compiler and the generated program read the same form: the compiler has
// the whole table and writes the part of it a program needs. The form is
// described in `scripts/locale_tables.py`, which writes the whole table.

// @smelt:item SmeltLocaleTable when locale_table
/// Texts of many locales. A locale has the entries of its own and those of the locales it inherits from.
struct SmeltLocaleTable { strings: Vec<&'static str>, keys: Vec<&'static str>, locales: Vec<(&'static str, &'static str)> }

impl SmeltLocaleTable {
    fn new(text: &'static str) -> Self {
        let mut lines = text.lines().skip_while(|line| *line != "strings").skip(1);
        let strings = lines.by_ref().take_while(|line| *line != "keys").collect();
        let keys = lines.by_ref().take_while(|line| *line != "locales").collect();
        Self { strings, keys, locales: lines.filter_map(|line| line.split_once(' ')).collect() }
    }

    fn line(&self, tag: &str) -> Option<(&'static str, &'static str)> { self.locales.binary_search_by_key(&tag, |(name, _)| name).ok().map(|at| self.locales[at]) }

    /// The table's own name of a locale, if it has the locale.
    fn name(&self, tag: &str) -> Option<&'static str> { self.line(tag).map(|(name, _)| name) }

    /// Gives `found` the texts of the key numbered `key` on the way up from `tag`; answers the key an alias sends to.
    fn entry(&self, tag: &str, key: usize, mut found: impl FnMut(&'static str)) -> Option<&'static str> {
        let mut line = self.line(tag);
        while let Some((parent, own)) = line.map(|(_, line)| line.split_once(' ').unwrap_or((line, ""))) {
            let mut at = 0;
            for entry in own.split(' ') {
                let value = entry.split_once(':').map_or(entry, |(number, value)| { at = smelt_base36(number); value });
                if at == key && !value.is_empty() {
                    //~ An alias ends the way up: nothing above it counts.
                    if let Some(alias) = value.strip_prefix('@') { return Some(alias); }
                    found(self.strings[smelt_base36(value)]);
                }
                if at >= key { break; }
                at += 1;
            }
            line = self.line(parent);
        }
        None
    }

    /// Every value `key` has on the way from `tag` to `root`, nearest first.
    fn each(&self, tag: &str, key: &str) -> Vec<&'static str> {
        let mut found = Vec::new();
        let mut next = self.keys.binary_search(&key).ok();
        //~ An alias starts again from `tag` under another key.
        while let Some(key) = next { next = self.entry(tag, key, |text| found.push(text)).map(smelt_base36); }
        found
    }

    /// The text at a place in the list `key`: a locale may have some of a list's texts only.
    fn item(&self, tag: &str, key: &str, at: usize) -> &'static str {
        self.each(tag, key).into_iter().filter_map(|list| list.split('|').nth(at)).find(|text| !text.is_empty()).unwrap_or_default()
    }

    /// The value of `key` for the locale `tag`.
    fn get(&self, tag: &str, key: &str) -> Option<&'static str> { self.each(tag, key).first().copied() }
}

fn smelt_base36(number: &str) -> usize { usize::from_str_radix(number, 36).unwrap_or_default() }
// @smelt:item-end
