//! Which runtime functions each test's program contains and ran.
//!
//! A records file is text. A line that starts with [`FUNCTIONS`] names the
//! functions the sets of the lines after it number; every other line is one
//! program of a test: the test, a hash of the program's own code, the functions its
//! binary contains, those it ran, and the words of its own code. Several files put
//! one after the other are a records file too.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    io::{self, BufRead as _, Write as _},
    path::{Path, PathBuf},
    time::Duration,
};

use sha2::{Digest as _, Sha256};

use crate::{
    edit::{self, Function, Reach},
    trace,
};

/// Starts the line that numbers the functions; no test has such a name.
const FUNCTIONS: &str = "#functions";

/// Starts the comment line that ends the runtime text of a generated crate.
const RUNTIME_END: &str = "// @smelt:prelude-end";

/// A set of functions by number, printed as hexadecimal digits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Set(Vec<u8>);

impl Set {
    /// Adds a function.
    fn insert(&mut self, number: usize) {
        let digit = number >> 2_u32;
        if self.0.len() <= digit {
            self.0.resize(digit.saturating_add(1), 0);
        }
        if let Some(bits) = self.0.get_mut(digit) {
            *bits |= 1_u8 << (number & 3_usize);
        }
    }

    /// How many functions it has.
    fn size(&self) -> u32 {
        self.0.iter().map(|digit| digit.count_ones()).sum()
    }

    /// Whether a function is in both.
    fn meets(&self, other: &Self) -> bool {
        self.0.iter().zip(&other.0).any(|(one, two)| one & two != 0)
    }

    /// The digits.
    fn print(&self) -> String {
        self.0
            .iter()
            .filter_map(|digit| char::from_digit(u32::from(*digit), 16))
            .collect()
    }

    /// Reads the digits.
    fn parse(text: &str) -> Self {
        Self(
            text.chars()
                .filter_map(|digit| u8::try_from(digit.to_digit(16)?).ok())
                .collect(),
        )
    }
}

impl FromIterator<usize> for Set {
    fn from_iter<I: IntoIterator<Item = usize>>(numbers: I) -> Self {
        let mut set = Self::default();
        for number in numbers {
            set.insert(number);
        }
        set
    }
}

/// The numbered functions of one version of the runtime.
#[derive(Debug, Default)]
struct Numbered {
    /// The functions, each at its number.
    functions: Vec<Function>,
    /// The numbers of the functions of each name.
    by_name: HashMap<String, Vec<usize>>,
}

impl Numbered {
    /// Numbers `functions` in their order.
    fn new(functions: Vec<Function>) -> Self {
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (number, function) in functions.iter().enumerate() {
            by_name
                .entry(function.name.clone())
                .or_default()
                .push(number);
        }
        Self { functions, by_name }
    }

    /// The line of a records file.
    fn print(&self) -> String {
        let mut line = FUNCTIONS.to_owned();
        for function in &self.functions {
            line.push('\t');
            line.push_str(&function.to_string());
        }
        line.push('\n');
        line
    }

    /// Reads that line.
    fn parse(line: &str) -> Self {
        Self::new(
            line.split('\t')
                .skip(1)
                .filter_map(Function::parse)
                .collect(),
        )
    }

    /// The functions a symbol may be, or may be part of, by the names in it.
    fn in_symbol(&self, symbol: &str) -> Vec<usize> {
        let words = trace::names(symbol);
        let has = |part: &Option<String>| part.as_deref().is_none_or(|name| words.contains(&name));
        words
            .iter()
            .filter_map(|word| self.by_name.get(*word))
            .flatten()
            .copied()
            .filter(|number| {
                self.functions
                    .get(*number)
                    .is_some_and(|function| has(&function.of_trait) && has(&function.of_type))
            })
            .collect()
    }

    /// Those of `functions` this version has.
    fn set(&self, functions: &BTreeSet<Function>) -> Set {
        self.functions
            .iter()
            .enumerate()
            .filter(|(_, function)| functions.contains(function))
            .map(|(number, _)| number)
            .collect()
    }
}

/// A records file being written.
#[derive(Debug)]
pub struct Writer {
    /// Where it is.
    file: PathBuf,
    /// The functions its lines number.
    numbered: Numbered,
}

/// How to run a program once more, when it does the same each time.
#[derive(Clone, Copy)]
#[expect(clippy::exhaustive_structs, reason = "the two arguments of `reached`")]
pub struct Again<'a> {
    /// What the test set for its own run.
    pub configure: &'a trace::Configure<'a>,
    /// How long it may take.
    pub limit: Duration,
}

/// A place in a binary where functions start.
struct Place {
    /// Its address.
    address: u64,
    /// The numbers of the functions.
    functions: Vec<usize>,
}

/// The functions that start at `places`.
fn at<'a>(places: impl Iterator<Item = &'a Place>) -> Set {
    places.flat_map(|place| &place.functions).copied().collect()
}

/// Opens `path` to append, alone until the file is dropped.
fn locked(path: &Path) -> io::Result<fs::File> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let file = fs::File::options()
        .create(true)
        .read(true)
        .append(true)
        .open(path)?;
    file.lock()?;
    Ok(file)
}

impl Writer {
    /// Opens `file` for programs built with the runtime source in `runtime`. The
    /// first process to do so numbers the functions.
    ///
    /// # Errors
    /// When the file cannot be written or the source cannot be read.
    pub fn open(file: &Path, runtime: &Path) -> io::Result<Self> {
        let mut open = locked(file)?;
        let mut line = String::new();
        io::BufReader::new(&open).read_line(&mut line)?;
        if line.is_empty() {
            let functions = edit::read(runtime)?.functions();
            line = Numbered::new(functions.into_iter().collect()).print();
            open.write_all(line.as_bytes())?;
        }
        Ok(Self {
            file: file.to_owned(),
            numbered: Numbered::parse(line.trim_end()),
        })
    }

    /// Records a program of `test` generated in `crate_dir` and built as `binary`.
    ///
    /// It runs `again` to see which functions it runs. Without that, or when it fails,
    /// the program counts as running all it contains.
    ///
    /// # Errors
    /// When the binary cannot be read or the file cannot be written.
    pub fn add(
        &self,
        test: &str,
        crate_dir: &Path,
        binary: &Path,
        again: Option<Again<'_>>,
    ) -> io::Result<()> {
        let places: Vec<Place> = trace::symbols(binary)?
            .into_iter()
            .map(|symbol| Place {
                address: symbol.address,
                functions: self.numbered.in_symbol(&symbol.name),
            })
            .filter(|place| !place.functions.is_empty())
            .collect();
        let linked = at(places.iter());
        let addresses: Vec<u64> = places.iter().map(|place| place.address).collect();
        let reached =
            again.and_then(|run| trace::reached(binary, &addresses, run.configure, run.limit).ok());
        let ran = reached.map_or_else(
            || linked.clone(),
            |hit| {
                let mut ran = at(places.iter().filter(|place| hit.contains(&place.address)));
                self.add_compared(&linked, &mut ran);
                ran
            },
        );
        let own = Own::of(crate_dir)?;
        let own_words: Vec<String> = own.words.into_iter().collect();
        let fields = [
            test,
            &own.hash,
            &linked.print(),
            &ran.print(),
            &own_words.join(" "),
        ];
        self.line(&fields.join("\t"))
    }

    /// Adds the comparisons in `linked`: a hash table makes one when two keys share a
    /// slot, which depends on the run.
    fn add_compared(&self, linked: &Set, ran: &mut Set) {
        for (number, function) in self.numbered.functions.iter().enumerate() {
            if function.of_trait.as_deref() == Some("PartialEq")
                && linked.meets(&Set::from_iter([number]))
            {
                ran.insert(number);
            }
        }
    }

    /// Records only the own code of a program of `test`, which was not built.
    ///
    /// # Errors
    /// When the crate cannot be read or the file cannot be written.
    pub fn add_unbuilt(&self, test: &str, crate_dir: &Path) -> io::Result<()> {
        self.line(&[test, &Own::of(crate_dir)?.hash].join("\t"))
    }

    /// Adds a line.
    fn line(&self, line: &str) -> io::Result<()> {
        locked(&self.file)?.write_all([line, "\n"].concat().as_bytes())
    }
}

/// What a generated crate holds besides the runtime.
struct Own {
    /// A hash of it, without the comments, which name temporary folders.
    hash: String,
    /// Its words.
    words: BTreeSet<String>,
}

impl Own {
    /// Reads the crate in `crate_dir`.
    fn of(crate_dir: &Path) -> io::Result<Self> {
        let mut digest = Sha256::new();
        let mut words = BTreeSet::new();
        digest.update(fs::read(crate_dir.join("Cargo.toml"))?);
        for text in edit::sources(&crate_dir.join("src"))?.values() {
            let own = text
                .split_once(RUNTIME_END)
                .map_or(text.as_str(), |(_, program)| program);
            for line in own
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
            {
                digest.update(line);
                digest.update("\n");
            }
            words.extend(edit::words(own));
        }
        let mut hash = hex::encode(digest.finalize());
        hash.truncate(16);
        Ok(Self { hash, words })
    }
}

/// One line of a records file about a program.
struct Line<'a> {
    /// The test.
    test: &'a str,
    /// The hash of its own code.
    own: &'a str,
    /// The rest, when it was built: what it contains, what it ran, its own words.
    built: Option<[&'a str; 3]>,
}

impl<'a> Line<'a> {
    /// Reads a line that is not about functions.
    fn parse(line: &'a str) -> Option<Self> {
        let mut fields = line.split('\t');
        let (test, own) = (fields.next()?, fields.next()?);
        let built = match (fields.next(), fields.next(), fields.next()) {
            (Some(linked), Some(ran), Some(own_words)) => Some([linked, ran, own_words]),
            _ => None,
        };
        Some(Self { test, own, built })
    }
}

/// The tests a records file has a word on.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Tests<'a> {
    /// Those an edit concerns.
    pub concerned: BTreeSet<&'a str>,
    /// Those whose programs were all recorded.
    pub known: BTreeSet<&'a str>,
}

/// The tests in `records`, for the edit that `reach` describes.
#[must_use]
pub fn tests<'a>(records: &'a str, reach: &Reach) -> Tests<'a> {
    let mut tests = Tests::default();
    let mut unknown = BTreeSet::new();
    let [mut ran, mut linked, mut varying] = <[Set; 3]>::default();
    for text in records.lines() {
        if text.starts_with(FUNCTIONS) {
            let numbered = Numbered::parse(text);
            ran = numbered.set(&reach.ran);
            linked = numbered.set(&reach.linked);
            varying = numbered.set(&reach.varying);
        } else if let Some(line) = Line::parse(text) {
            let Some([contains, runs, own_words]) = line.built else {
                unknown.insert(line.test);
                continue;
            };
            tests.known.insert(line.test);
            let own: HashSet<&str> = own_words.split(' ').collect();
            let (held, ran_here) = (Set::parse(contains), Set::parse(runs));
            let may_differ = || edit::may_read(&own) || ran_here.meets(&varying);
            if !reach.everything.is_empty()
                || held.meets(&linked)
                || ran_here.meets(&ran)
                || own.iter().any(|word| reach.named.contains(*word))
                || held.meets(&ran) && may_differ()
            {
                tests.concerned.insert(line.test);
            }
        }
    }
    tests.known.retain(|test| !unknown.contains(test));
    tests
}

/// A test, after the size of its program.
type Holder<'a> = (u32, &'a str);

/// The test with the smallest program that contains a function, for each of `functions`
/// some program contains.
#[must_use]
pub fn holders<'a>(
    records: &'a str,
    functions: &'a BTreeSet<Function>,
) -> BTreeMap<&'a Function, &'a str> {
    let mut best: BTreeMap<&Function, Holder<'_>> = BTreeMap::new();
    let mut wanted: Vec<(&Function, Set)> = Vec::new();
    for text in records.lines() {
        if text.starts_with(FUNCTIONS) {
            let numbered = Numbered::parse(text);
            let numbers = |one: &Function| numbered.set(&BTreeSet::from([one.clone()]));
            wanted = functions.iter().map(|one| (one, numbers(one))).collect();
        } else if let Some(line) = Line::parse(text)
            && let Some([contains, _, _]) = line.built
        {
            let linked = Set::parse(contains);
            for (function, _) in wanted.iter().filter(|(_, number)| linked.meets(number)) {
                let least = best.entry(function).or_insert((u32::MAX, line.test));
                *least = (*least).min((linked.size(), line.test));
            }
        }
    }
    best.into_iter()
        .map(|(function, (_, test))| (function, test))
        .collect()
}

/// The programs a records file has of a test.
#[derive(Default)]
struct Programs<'a> {
    /// Some were not built.
    unbuilt: bool,
    /// Hashes of their own code.
    own: BTreeSet<&'a str>,
}

/// The programs of each test.
fn programs(records: &str) -> BTreeMap<&str, Programs<'_>> {
    let mut programs: BTreeMap<&str, Programs<'_>> = BTreeMap::new();
    let lines = records.lines().filter(|text| !text.starts_with(FUNCTIONS));
    for line in lines.filter_map(Line::parse) {
        let entry = programs.entry(line.test).or_default();
        entry.unbuilt |= line.built.is_none();
        entry.own.insert(line.own);
    }
    programs
}

/// The lines of `records` about the tests `wanted` takes, with the functions they number.
fn part(records: &str, wanted: impl Fn(&str) -> bool) -> String {
    let mut kept = String::new();
    let mut functions = None;
    for text in records.lines() {
        if text.starts_with(FUNCTIONS) {
            functions = Some(text);
        } else if wanted(text.split('\t').next().unwrap_or_default()) {
            for line in functions.take().into_iter().chain([text]) {
                kept.push_str(line);
                kept.push('\n');
            }
        }
    }
    kept
}

/// The records that hold after the edit that `reach` describes.
///
/// `run` is what the tests it `asked` for left, and those that `passed` are known now; the
/// others of them, whatever they left, are not. Any other test keeps the record `old` has
/// if the edit does not concern it, and if the programs that `run` names of it have the
/// same code of their own. One that `passed` and left no program has none, which is worth
/// a record too: no edit of the runtime concerns it.
#[must_use]
pub fn renewed(
    old: &str,
    run: &str,
    asked: &BTreeSet<&str>,
    passed: &BTreeSet<&str>,
    reach: &Reach,
) -> String {
    let (before, after) = (programs(old), programs(run));
    let concerned = tests(old, reach).concerned;
    let is_kept = |test: &str| {
        !asked.contains(test)
            && !concerned.contains(test)
            && match (before.get(test), after.get(test)) {
                (Some(was), Some(now)) => now.unbuilt && !was.unbuilt && was.own == now.own,
                (_, None) => true,
                (None, Some(_)) => false,
            }
    };
    let is_new =
        |test: &str| passed.contains(test) && after.get(test).is_some_and(|now| !now.unbuilt);
    let mut text = [part(old, is_kept), part(run, is_new)].concat();
    for test in passed.iter().filter(|test| !after.contains_key(*test)) {
        text.push_str(test);
        text.push_str("\tnone\t\t\t\n");
    }
    text
}

#[cfg(test)]
mod tests;
