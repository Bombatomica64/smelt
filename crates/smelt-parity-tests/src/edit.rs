//! What an edit of the runtime's source changes.
//!
//! [`parse`] cuts the source into functions and other items, and [`between`] compares
//! two versions. A changed function counts itself. Another changed item counts every
//! function whose text names it, also through a constant, an alias or a macro. It is
//! enough to look for the name of a changed type: a program has no value of a type
//! before it runs code that names it. For the same reason a type that holds a changed
//! type is not followed.
//!
//! The record of one run shows the functions that ran then, and a value such as the time
//! can make others run next. So a program that ran a function which reads one
//! ([`Reach::varying`]) counts as running all it contains. A memory address is such a
//! value as well, and no rule covers it. The runtime only uses addresses as the keys of
//! tables and to compare: their order is never seen, and the `eq` that a full table slot
//! may or may not call counts as run in every program.
//!
//! Where the source does not say who depends on an item, every program does
//! ([`Reach::everything`]).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ffi::OsStr,
    fmt, fs, io,
    ops::Range,
    path::Path,
};

use syn::spanned::Spanned as _;

/// The texts that read a value of the machine or of the moment.
const READS: [&str; 24] = [
    "Instant::now",
    "SystemTime::now",
    "spawn(",
    "getrandom",
    "RandomState",
    "env::var",
    "env::vars",
    "env::var_os",
    "env::vars_os",
    "env::args",
    "env::args_os",
    "env::current_dir",
    "env::current_exe",
    "env::temp_dir",
    "process::id",
    "available_parallelism",
    "is_terminal",
    "read_dir",
    ".accessed(",
    ".modified()",
    ".created()",
    "TcpListener::bind",
    "TcpStream::connect",
    "localtime",
];

/// Whether a text of Rust reads such a value.
fn reads(text: &str) -> bool {
    READS.iter().any(|read| text.contains(read))
}

/// Whether a program with these words of its own may read one itself.
pub(crate) fn may_read(own: &HashSet<&str>) -> bool {
    READS
        .iter()
        .any(|read| words(read).all(|word| own.contains(word.as_str())))
}

/// A function as its symbols name it. A trait or type that is absent is one the
/// source has no single name for: `impl<T> Trait for T`, `impl Trait for (A, B)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[expect(clippy::exhaustive_structs, reason = "a plain name in three parts")]
pub struct Function {
    /// The trait it is a method of.
    pub of_trait: Option<String>,
    /// The type it is a method of; none for a trait's default.
    pub of_type: Option<String>,
    /// Its own name.
    pub name: String,
}

impl Function {
    /// Reads what it is printed as.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let part = |name: &str| (!name.is_empty()).then(|| name.to_owned());
        let mut parts = text.split('|');
        Some(Self {
            of_trait: part(parts.next()?),
            of_type: part(parts.next()?),
            name: parts.next()?.to_owned(),
        })
    }
}

impl fmt::Display for Function {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let part = |name: &Option<String>| name.clone().unwrap_or_default();
        write!(
            out,
            "{}|{}|{}",
            part(&self.of_trait),
            part(&self.of_type),
            self.name
        )
    }
}

/// The text of a function.
#[derive(Debug, Clone)]
struct Text {
    /// What its symbols call it.
    key: Function,
    /// Everything before the body.
    head: String,
    /// The body.
    body: String,
    /// May run in a constant or leave no symbol, so whoever names it runs it.
    inlined: bool,
    /// Every word of it, and its type's name.
    words: HashSet<String>,
}

/// What an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    /// Holds one function and has no text of its own.
    Function,
    /// A struct or an enum.
    Type,
    /// Read where it is named: a constant, a static, an alias.
    Value,
    /// A `macro_rules!`.
    Macro,
    /// A macro used as an item, named after the macro.
    Use,
    /// A trait.
    Trait,
    /// An `impl`, of a trait or not.
    Impl,
    /// Anything else, such as an import.
    Other,
}

/// An item, with its functions apart.
#[derive(Debug, Clone)]
struct Item {
    /// What it is.
    kind: Kind,
    /// What other code calls it; for an `impl`, its trait.
    name: Option<String>,
    /// For an `impl`, its type.
    of_type: Option<String>,
    /// Its text without its functions.
    text: String,
    /// The words of that text.
    words: HashSet<String>,
    /// Its functions.
    functions: Vec<Text>,
    /// The functions `derive` makes for it, which have no text.
    derived: Vec<Function>,
}

/// One version of the runtime's source.
#[derive(Debug, Default)]
pub struct Source {
    /// Every item, in no order that counts.
    items: Vec<Item>,
    /// Template lines outside every item: slots, and text the compiled crate cannot see.
    loose: Vec<String>,
}

/// The programs an edit concerns.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Reach {
    /// One that ran any of these may print something else.
    pub ran: BTreeSet<Function>,
    /// One that contains any of these may not compile.
    pub linked: BTreeSet<Function>,
    /// So may one whose own code has any of these words, or it may mean something else.
    pub named: BTreeSet<String>,
    /// Why every program is concerned, when it is.
    pub everything: BTreeSet<String>,
    /// One that ran any of these does not do the same in each run.
    pub varying: BTreeSet<Function>,
    /// Those of the new version that may not compile.
    pub checked: BTreeSet<Function>,
    /// The names of the items whose text changed.
    pub edited: BTreeSet<String>,
    /// Their texts, old and new.
    pub(crate) texts: Vec<String>,
}

/// The words of a text of Rust.
pub fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|letter: char| !letter.is_alphanumeric() && letter != '_')
        .filter(|word| word.starts_with(|first: char| first.is_alphabetic() || first == '_'))
        .map(str::to_owned)
}

/// The names of the statics a text declares.
fn statics(text: &str) -> impl Iterator<Item = String> + '_ {
    let pieces = text.split("static ");
    let before = pieces.clone();
    let after = pieces.skip(1).zip(before);
    after
        .filter(|(_, piece)| !piece.ends_with('\''))
        .filter_map(|(rest, _)| words(rest).find(|word| !matches!(word.as_str(), "mut" | "ref")))
}

/// The text with single spaces, without the comment lines the emitter drops.
fn plain(text: &str) -> String {
    let comment = |line: &&str| {
        line.starts_with("//") && !line.starts_with("// @smelt:") && !line.starts_with("//= ")
    };
    text.lines()
        .map(str::trim)
        .filter(|line| !comment(line))
        .flat_map(str::split_whitespace)
        .flat_map(|word| [word, " "])
        .collect()
}

/// The last name of a path.
fn last_name(path: &syn::Path) -> Option<String> {
    path.segments
        .last()
        .map(|segment| segment.ident.to_string())
}

/// The one name of a type, unless its symbols may spell it otherwise.
fn type_name(ty: &syn::Type, generics: &syn::Generics) -> Option<String> {
    let syn::Type::Path(path) = ty else {
        return None;
    };
    let name = last_name(&path.path)?;
    let is_parameter = generics
        .type_params()
        .any(|parameter| parameter.ident == name);
    (!is_parameter && !["Rc", "Box", "String", "Vec"].contains(&name.as_str())).then_some(name)
}

/// The functions that the `derive` attributes in the text of the type `name` make.
fn derived(text: &str, name: &str) -> Vec<Function> {
    const MADE: [(&str, &str); 9] = [
        ("Clone", "clone"),
        ("Debug", "fmt"),
        ("Default", "default"),
        ("Deserialize", "deserialize"),
        ("Hash", "hash"),
        ("Ord", "cmp"),
        ("PartialEq", "eq"),
        ("PartialOrd", "partial_cmp"),
        ("Serialize", "serialize"),
    ];
    let lists = text
        .split("derive(")
        .skip(1)
        .filter_map(|rest| rest.split(')').next());
    lists
        .flat_map(words)
        .filter_map(|of_trait| {
            let (_, made) = MADE.iter().find(|(known, _)| *known == of_trait)?;
            Some(Function {
                of_trait: Some(of_trait),
                of_type: Some(name.to_owned()),
                name: (*made).to_owned(),
            })
        })
        .collect()
}

/// The conditions each line of `text` is emitted under, after where the line starts.
fn conditions(text: &str) -> Vec<(usize, String)> {
    let mut open: Vec<String> = Vec::new();
    let mut at = 0_usize;
    let mut lines = Vec::new();
    for full in text.split_inclusive('\n') {
        let line = full.trim();
        if let Some(item) = line.strip_prefix("// @smelt:item ") {
            let when = item.split_once(" when ").map_or("", |(_, when)| when);
            open.push(when.to_owned());
        } else if let Some(when) = line.strip_prefix("// @smelt:if ") {
            open.push(when.to_owned());
        } else if line == "// @smelt:else" {
            if let Some(last) = open.last_mut() {
                last.insert(0, '!');
            }
        } else if line == "// @smelt:end" || line == "// @smelt:item-end" {
            open.pop();
        }
        lines.push((at, open.join(" ")));
        at = at.saturating_add(full.len());
    }
    lines
}

/// A function in a file, as `syn` reads it.
struct Written<'a> {
    /// Its attributes.
    attributes: &'a [syn::Attribute],
    /// Its name, arguments and result.
    signature: &'a syn::Signature,
    /// Its body.
    block: &'a syn::Block,
    /// Where all of it is.
    whole: Range<usize>,
}

/// Reads the items of one file.
struct Reader<'a> {
    /// The file.
    text: &'a str,
    /// What [`conditions`] says of it.
    lines: Vec<(usize, String)>,
}

impl<'a> Reader<'a> {
    /// The text at `range`.
    fn slice(&self, range: Range<usize>) -> &'a str {
        self.text.get(range).unwrap_or_default()
    }

    /// `range` as text to compare, after the conditions it starts under.
    fn read(&self, range: Range<usize>) -> String {
        let after = self
            .lines
            .partition_point(|(start, _)| *start <= range.start);
        let line = after.checked_sub(1).and_then(|at| self.lines.get(at));
        let when = line.map_or("", |(_, when)| when);
        format!("{when} | {}", plain(self.slice(range)))
    }

    /// Whether an attribute of `attributes` has the text `word`.
    fn is_marked(&self, attributes: &[syn::Attribute], word: &str) -> bool {
        attributes
            .iter()
            .any(|attribute| self.slice(attribute.span().byte_range()).contains(word))
    }

    /// The text of a function of `of_trait` and `of_type`.
    fn function(&self, item: &Item, function: &Written<'_>) -> Text {
        let of_impl = item.kind == Kind::Impl || item.kind == Kind::Trait;
        let key = Function {
            of_trait: item.name.clone().filter(|_| of_impl),
            of_type: item.of_type.clone(),
            name: function.signature.ident.to_string(),
        };
        let block = function.block.span().byte_range();
        let head = self.read(function.whole.start..block.start);
        let body = plain(self.slice(block));
        let words = words(&head)
            .chain(words(&body))
            .chain(key.of_type.clone())
            .collect();
        Text {
            key,
            head,
            body,
            inlined: function.signature.constness.is_some()
                || self.is_marked(function.attributes, "always")
                || self.is_marked(function.attributes, "cfg"),
            words,
        }
    }

    /// The item at `whole`, with all its text.
    fn item(&self, kind: Kind, name: Option<String>, whole: Range<usize>) -> Item {
        let text = self.read(whole);
        Item {
            kind,
            name,
            of_type: None,
            words: words(&text).collect(),
            text,
            functions: Vec::new(),
            derived: Vec::new(),
        }
    }

    /// `item` with `functions` cut out of its text, which is at `whole`.
    fn cut(&self, mut item: Item, functions: &[Written<'_>], whole: &Range<usize>) -> Item {
        item.functions = functions
            .iter()
            .map(|function| self.function(&item, function))
            .collect();
        item.text.clear();
        let mut from = whole.start;
        for function in functions {
            item.text.push_str(&self.read(from..function.whole.start));
            from = function.whole.end;
        }
        item.text.push_str(&self.read(from..whole.end));
        item.words = words(&item.text).collect();
        item
    }

    /// Adds the items of `item`, usually itself.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "`syn::Item` is `#[non_exhaustive]`, and most kinds never occur"
    )]
    fn add(&self, item: &syn::Item, out: &mut Vec<Item>) {
        let whole = item.span().byte_range();
        let named =
            |kind, name: &syn::Ident| self.item(kind, Some(name.to_string()), whole.clone());
        match item {
            syn::Item::Struct(syn::ItemStruct { ident, .. })
            | syn::Item::Enum(syn::ItemEnum { ident, .. }) => {
                let mut added = named(Kind::Type, ident);
                added.derived = derived(&added.text, &ident.to_string());
                out.push(added);
            }
            syn::Item::Type(syn::ItemType { ident, .. })
            | syn::Item::Const(syn::ItemConst { ident, .. })
            | syn::Item::Static(syn::ItemStatic { ident, .. }) => {
                out.push(named(Kind::Value, ident));
            }
            syn::Item::Fn(function) => {
                let written = Written {
                    attributes: &function.attrs,
                    signature: &function.sig,
                    block: &function.block,
                    whole: whole.clone(),
                };
                let around = self.item(Kind::Function, None, whole.start..whole.start);
                out.push(self.cut(around, &[written], &whole));
            }
            syn::Item::Impl(block) => out.push(self.add_impl(block, &whole)),
            syn::Item::Trait(block) => out.push(self.add_trait(block, &whole)),
            syn::Item::Macro(used) => self.add_macro(used, whole, out),
            syn::Item::Mod(module) if self.is_marked(&module.attrs, "test") => {}
            syn::Item::Mod(module) => {
                for inner in module.content.iter().flat_map(|(_, items)| items) {
                    self.add(inner, out);
                }
            }
            _ => out.push(self.item(Kind::Other, None, whole)),
        }
    }

    /// An `impl` at `whole`.
    fn add_impl(&self, block: &syn::ItemImpl, whole: &Range<usize>) -> Item {
        let of_trait = block.trait_.as_ref();
        let name = of_trait.and_then(|(_, path, _)| last_name(path));
        let mut item = self.item(Kind::Impl, name, whole.clone());
        item.of_type = type_name(&block.self_ty, &block.generics);
        let functions = block.items.iter().filter_map(|inner| {
            let syn::ImplItem::Fn(function) = inner else {
                return None;
            };
            Some(Written {
                attributes: &function.attrs,
                signature: &function.sig,
                block: &function.block,
                whole: function.span().byte_range(),
            })
        });
        self.cut(item, &functions.collect::<Vec<_>>(), whole)
    }

    /// A trait at `whole`; its functions are those with a default.
    fn add_trait(&self, block: &syn::ItemTrait, whole: &Range<usize>) -> Item {
        let item = self.item(Kind::Trait, Some(block.ident.to_string()), whole.clone());
        let functions = block.items.iter().filter_map(|inner| {
            let syn::TraitItem::Fn(function) = inner else {
                return None;
            };
            Some(Written {
                attributes: &function.attrs,
                signature: &function.sig,
                block: function.default.as_ref()?,
                whole: function.span().byte_range(),
            })
        });
        self.cut(item, &functions.collect::<Vec<_>>(), whole)
    }

    /// A macro, or what one makes: `thread_local` makes statics.
    fn add_macro(&self, used: &syn::ItemMacro, whole: Range<usize>, out: &mut Vec<Item>) {
        let name = last_name(&used.mac.path);
        if let Some(own) = &used.ident {
            out.push(self.item(Kind::Macro, Some(own.to_string()), whole));
        } else if name.as_deref() == Some("thread_local") {
            let all = self.item(Kind::Value, None, whole);
            out.extend(statics(&all.text).map(|own| Item {
                name: Some(own),
                ..all.clone()
            }));
        } else {
            out.push(self.item(Kind::Use, name, whole));
        }
    }
}

/// The Rust files in `folder` and below, by path.
///
/// # Errors
/// When one cannot be read.
pub fn sources(folder: &Path) -> io::Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(next) = folders.pop() {
        for entry in fs::read_dir(next)? {
            let path = entry?.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension() == Some(OsStr::new("rs")) {
                files.insert(path.display().to_string(), fs::read_to_string(&path)?);
            }
        }
    }
    Ok(files)
}

/// Reads the source in `folder`.
///
/// # Errors
/// When a file cannot be read or is not Rust.
pub fn read(folder: &Path) -> io::Result<Source> {
    parse(
        sources(folder)?
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str())),
    )
    .map_err(io::Error::other)
}

/// The lines of a text between items that the emitter reads.
fn loose(between: &str) -> impl Iterator<Item = String> + '_ {
    between
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("//= ") || line.starts_with("// @smelt:slot "))
        .map(str::to_owned)
}

/// Reads a source given as names and texts of files.
///
/// # Errors
/// When a file is not Rust.
pub fn parse<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Source, String> {
    let mut source = Source::default();
    for (name, text) in files {
        let file = syn::parse_file(text).map_err(|error| {
            let start = error.span().start();
            format!("{name}:{}:{}: {error}", start.line, start.column)
        })?;
        let reader = Reader {
            text,
            lines: conditions(text),
        };
        let mut from = 0;
        for item in &file.items {
            let whole = item.span().byte_range();
            source.loose.extend(loose(reader.slice(from..whole.start)));
            from = whole.end;
            reader.add(item, &mut source.items);
        }
        source.loose.extend(loose(reader.slice(from..text.len())));
    }
    source.loose.sort_unstable();
    Ok(source)
}

/// The names in the text of a macro after each `before`; `None` when an argument of
/// the macro gives one.
fn given(item: &Item, before: &str) -> Option<BTreeSet<String>> {
    let after = item.text.split(before).skip(1);
    after
        .map(|rest| {
            words(rest)
                .next()
                .filter(|name| rest.starts_with(name.as_str()))
        })
        .collect()
}

impl Source {
    /// Every function with a text.
    fn texts(&self) -> impl Iterator<Item = &Text> {
        self.items.iter().flat_map(|item| &item.functions)
    }

    /// Every function of the source.
    #[must_use]
    pub fn functions(&self) -> BTreeSet<Function> {
        let macros = self.items.iter().filter(|item| item.kind == Kind::Macro);
        self.texts()
            .map(|text| text.key.clone())
            .chain(
                self.items
                    .iter()
                    .flat_map(|item| item.derived.iter().cloned()),
            )
            .chain(macros.flat_map(|item| self.made_by(item)))
            .collect()
    }

    /// Whether the source has an item of `kind` called `name`.
    fn defines(&self, kind: Kind, name: &str) -> bool {
        self.items
            .iter()
            .any(|item| item.kind == kind && item.name.as_deref() == Some(name))
    }

    /// The functions a macro defines. When an argument names them, any word given to
    /// the macro may be one.
    fn made_by(&self, item: &Item) -> BTreeSet<Function> {
        let used = || {
            let uses = self
                .items
                .iter()
                .filter(|other| other.kind == Kind::Use && other.name == item.name);
            uses.flat_map(|other| other.words.iter().cloned()).collect()
        };
        let names = given(item, "fn ").unwrap_or_else(used);
        let method = |name| Function {
            of_trait: None,
            of_type: None,
            name,
        };
        names.into_iter().map(method).collect()
    }

    /// The constants and types an `impl` or a trait gives to code that knows only the
    /// trait; with `from`, those that name it. A trait of a library is known by its
    /// values instead.
    fn offered(&self, item: &Item, from: Option<&str>) -> Vec<String> {
        let is_ours = |name: &String| self.defines(Kind::Trait, name);
        if !item.name.as_ref().is_some_and(is_ours) {
            return Vec::new();
        }
        [" type ", " const "]
            .iter()
            .flat_map(|before| item.text.split(before).skip(1))
            .filter_map(|rest| {
                let given = rest.split(';').next()?;
                let mut inside = words(given);
                let name = inside
                    .next()
                    .filter(|name| given.starts_with(name.as_str()))?;
                let is_from = from.is_none_or(|made| inside.any(|word| word == made));
                is_from.then_some(name)
            })
            .collect()
    }

    /// Whether `word` is anywhere in the source.
    fn has(&self, word: &str) -> bool {
        self.items.iter().any(|item| item.words.contains(word))
            || self.texts().any(|text| text.words.contains(word))
    }

    /// The functions whose text has the word `name`.
    fn naming(&self, name: &str) -> impl Iterator<Item = Function> {
        self.texts()
            .filter(|text| text.words.contains(name))
            .map(|text| text.key.clone())
    }

    /// The functions that read a value which is not the same in each run, or name a static
    /// or a macro that does.
    fn varying(&self) -> BTreeSet<Function> {
        let items = self.items.iter().filter(|item| reads(&item.text));
        // A function that leaves no symbol has no place in a record: who names it has.
        let hidden = self
            .texts()
            .filter(|text| text.inlined && reads(&text.body));
        let names: Vec<&String> = items
            .filter_map(|item| item.name.as_ref())
            .chain(hidden.map(|text| &text.key.name))
            .collect();
        self.texts()
            .filter(|text| reads(&text.body) || names.iter().any(|name| text.words.contains(*name)))
            .map(|text| text.key.clone())
            .collect()
    }

    /// Adds the code that depends on the item `first`.
    fn follow(&self, first: &str, reach: &mut Reach) {
        let mut names = vec![first.to_owned()];
        let mut followed = HashSet::new();
        while let Some(name) = names.pop() {
            if !followed.insert(name.clone()) {
                continue;
            }
            for item in &self.items {
                let naming = item
                    .functions
                    .iter()
                    .filter(|text| text.words.contains(&name));
                for text in naming {
                    reach.ran.insert(text.key.clone());
                    names.extend(text.inlined.then(|| text.key.name.clone()));
                }
                if item.name.as_ref() == Some(&name) {
                    names.extend(self.made(item, reach));
                } else if item.words.contains(&name) {
                    names.extend(self.reading(item, &name));
                }
            }
            reach.named.insert(name);
        }
    }

    /// Adds the functions that a type or a macro makes without a text of their own, and
    /// returns the other items a macro makes.
    fn made(&self, item: &Item, reach: &mut Reach) -> BTreeSet<String> {
        reach.ran.extend(item.derived.iter().cloned());
        reach.linked.extend(item.derived.iter().cloned());
        if item.kind != Kind::Macro {
            return BTreeSet::new();
        }
        let functions = self.made_by(item);
        reach.linked.extend(functions.iter().cloned());
        reach.ran.extend(functions);
        let mut names = BTreeSet::new();
        // With the space before, `'static` and `*const` are none of them.
        for before in [" struct ", " enum ", " const ", " static ", " type "] {
            match given(item, before) {
                Some(more) => names.extend(more.into_iter().filter(|name| name != "fn")),
                None => reach.all("a macro makes items of any name"),
            }
        }
        names
    }

    /// The items to follow because `item` has the word `name`.
    fn reading(&self, item: &Item, name: &str) -> Vec<String> {
        match item.kind {
            Kind::Value | Kind::Macro => item.name.iter().cloned().collect(),
            // The length of an array in a type is a constant it depends on.
            Kind::Type if self.defines(Kind::Value, name) => item.name.iter().cloned().collect(),
            // A constant or a type it gives its trait, made from `name`.
            Kind::Impl | Kind::Trait => self.offered(item, Some(name)),
            Kind::Function | Kind::Type | Kind::Use | Kind::Other => Vec::new(),
        }
    }
}

impl Reach {
    /// Makes the edit concern every program.
    fn all(&mut self, why: &str) {
        self.everything.insert(why.to_owned());
    }

    /// Notes an edited function.
    fn note(&mut self, text: &Text) {
        self.edited.insert(text.key.name.clone());
        self.texts.push(format!("{} {}", text.head, text.body));
    }
}

impl Item {
    /// Whether the two are equal but for their functions.
    fn same(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.name == other.name
            && self.of_type == other.of_type
            && self.text == other.text
    }
}

/// The items of `from` that `other` does not have, counting equal ones.
fn missing<'a>(from: &'a Source, other: &Source) -> Vec<&'a Item> {
    let mut left: HashMap<&str, Vec<&Item>> = HashMap::new();
    for item in &other.items {
        left.entry(item.text.as_str()).or_default().push(item);
    }
    from.items
        .iter()
        .filter(|item| {
            let Some(equal) = left.get_mut(item.text.as_str()) else {
                return true;
            };
            let found = equal.iter().position(|one| one.same(item));
            found.map(|at| equal.swap_remove(at)).is_none()
        })
        .collect()
}

/// What the edit from `old` to `new` changes.
#[must_use]
pub fn between(old: &Source, new: &Source) -> Reach {
    let mut reach = Reach::default();
    if old.loose != new.loose {
        reach.all("template text outside every item");
    }
    changed_functions(old, new, &mut reach);
    let (gone, come) = (missing(old, new), missing(new, old));
    for item in gone.iter().chain(&come) {
        reach.texts.push(item.text.clone());
        let name = item.name.clone().or_else(|| item.of_type.clone());
        reach.edited.extend(name);
        // An import under the item's own name adds nothing but a way to compile.
        let renames = item.text.contains(" as ") && !item.text.contains(" as _");
        if item.kind == Kind::Other && (renames || !item.text.contains("use ")) {
            reach.all("an item of a kind nobody follows");
        }
    }
    for item in gone {
        old_item(item, old, &mut reach);
    }
    for item in come {
        new_item(item, old, &mut reach);
    }
    may_break(old, new, &mut reach);
    reach.varying = old.varying();
    reach
}

/// The functions of a source by what their symbols call them, which several can share.
fn by_key(source: &Source) -> BTreeMap<&Function, Vec<&Text>> {
    let mut functions: BTreeMap<&Function, Vec<&Text>> = BTreeMap::new();
    for text in source.texts() {
        functions.entry(&text.key).or_default().push(text);
    }
    functions
}

/// Adds what the functions of `new` that `old` has otherwise, or not at all, change.
fn changed_functions(old: &Source, new: &Source, reach: &mut Reach) {
    let (before, after) = (by_key(old), by_key(new));
    let has = |others: Option<&Vec<&Text>>, one: &Text| {
        others
            .into_iter()
            .flatten()
            .any(|text| text.head == one.head && text.body == one.body)
    };
    for (key, texts) in &before {
        let now = after.get(key);
        for text in texts.iter().filter(|text| !has(now, text)) {
            reach.note(text);
            reach.ran.insert((*key).clone());
            if !now
                .into_iter()
                .flatten()
                .any(|other| other.head == text.head)
            {
                reach.linked.insert((*key).clone());
            }
            if text.inlined {
                old.follow(&key.name, reach);
            }
        }
        if now.is_none() {
            method_moved(key, old, reach);
        }
    }
    for (key, texts) in &after {
        let was = before.get(key);
        for text in texts.iter().filter(|text| !has(was, text)) {
            reach.note(text);
        }
        if was.is_none() {
            method_moved(key, old, reach);
        }
    }
}

/// Adds the functions of `new` that are edited, or use what changed otherwise than in a
/// body.
fn may_break(old: &Source, new: &Source, reach: &mut Reach) {
    let (before, after) = (by_key(old), by_key(new));
    let heads = |texts: Option<&Vec<&Text>>| -> BTreeSet<String> {
        texts
            .into_iter()
            .flatten()
            .map(|text| text.head.clone())
            .collect()
    };
    let keys = before.keys().chain(after.keys()).copied();
    for key in keys.filter(|key| heads(before.get(key)) != heads(after.get(key))) {
        reach.checked.extend(new.naming(&key.name));
        reach.checked.insert(key.clone());
    }
    reach
        .checked
        .extend(reach.ran.union(&reach.linked).cloned());
    reach
        .checked
        .retain(|function| after.contains_key(function));
}

/// Adds the code whose method calls can find another method once `key` is there, or is
/// there no more.
fn method_moved(key: &Function, old: &Source, reach: &mut Reach) {
    let of_new_type = key.of_type.as_ref().is_some_and(|name| !old.has(name));
    if of_new_type || (key.of_trait.is_none() && key.of_type.is_none()) {
        return;
    }
    if let Some(of_trait) = &key.of_trait {
        if !old.defines(Kind::Trait, of_trait) {
            // Its default is in a library, which no record names.
            of_values(key.of_type.as_deref(), old, reach);
        }
        // It takes the place of the trait's default, or gives it back.
        reach.ran.insert(Function {
            of_type: None,
            ..key.clone()
        });
    }
    lookup(&key.name, old, reach);
}

/// Adds the code that calls a method `name`, which may now be another one.
fn lookup(name: &str, old: &Source, reach: &mut Reach) {
    reach.named.insert(name.to_owned());
    reach.ran.extend(old.naming(name));
}

/// Adds the programs that have a value of the type `name`: they ran code that names it.
fn of_values(name: Option<&str>, old: &Source, reach: &mut Reach) {
    match name {
        Some(known) if old.has(known) => old.follow(known, reach),
        Some(_) => {}
        None => reach.all("a trait of a type with no single name"),
    }
}

/// Adds the programs an `impl` that comes, goes or changes can concern.
///
/// With another `impl` of a trait, a value of the type may be found, compared,
/// converted, printed or dropped otherwise, in code that names neither. The methods of
/// an `impl` without a trait are found by their names alone ([`method_moved`]).
fn moved_impl(item: &Item, old: &Source, reach: &mut Reach) {
    if item.name.as_ref().is_some_and(|name| old.has(name)) {
        for name in old.offered(item, None) {
            old.follow(&name, reach);
        }
        of_values(item.of_type.as_deref(), old, reach);
    }
}

/// Adds the programs with a value of a type that the use of a macro names: it may have
/// gained or lost an `impl`.
fn moved_use(item: &Item, old: &Source, reach: &mut Reach) {
    match &item.name {
        Some(name) => old.follow(name, reach),
        None => reach.all("a macro with no name"),
    }
    let types = item
        .words
        .iter()
        .filter(|word| old.defines(Kind::Type, word));
    for name in types {
        old.follow(name, reach);
    }
}

/// Adds the code that calls any method of a trait.
fn moved_trait(item: &Item, old: &Source, reach: &mut Reach) {
    let declared = item.text.split("fn ").skip(1);
    for name in declared.filter_map(|rest| words(rest).next()) {
        lookup(&name, old, reach);
    }
    for text in &item.functions {
        lookup(&text.key.name, old, reach);
    }
}

/// Adds what an item that is not there any more, or not like that, changes.
fn old_item(item: &Item, old: &Source, reach: &mut Reach) {
    match item.kind {
        Kind::Use => moved_use(item, old, reach),
        Kind::Impl => {
            let functions = item.functions.iter().map(|text| text.key.clone());
            reach.linked.extend(functions);
            moved_impl(item, old, reach);
        }
        Kind::Type | Kind::Value | Kind::Macro | Kind::Trait => {
            if item.kind == Kind::Trait {
                let all = old.functions().into_iter();
                let methods = all.filter(|function| function.of_trait == item.name);
                reach.linked.extend(methods);
                moved_trait(item, old, reach);
            }
            match &item.name {
                Some(name) => old.follow(name, reach),
                None => reach.all("an item with no name"),
            }
        }
        Kind::Function | Kind::Other => {}
    }
}

/// Adds what an item that was not there changes of the code that was.
fn new_item(item: &Item, old: &Source, reach: &mut Reach) {
    match item.kind {
        Kind::Use => moved_use(item, old, reach),
        Kind::Impl => moved_impl(item, old, reach),
        Kind::Trait => moved_trait(item, old, reach),
        Kind::Function | Kind::Type | Kind::Value | Kind::Macro | Kind::Other => {}
    }
}

/// The names of the tests in `new`, a source of test suites, that an edit concerns.
///
/// Those are the ones edited since `old`, also in a helper they call, and those with a
/// text of their own that occurs in what `reach` says changed in the runtime.
#[must_use]
pub fn tests(old: &Source, new: &Source, reach: &Reach) -> BTreeSet<String> {
    let mut names: Vec<String> = between(old, new).edited.into_iter().collect();
    let mut concerned = BTreeSet::new();
    while let Some(name) = names.pop() {
        if concerned.insert(name.clone()) {
            names.extend(new.naming(&name).map(|function| function.name));
            let items = new.items.iter().filter(|item| item.words.contains(&name));
            names.extend(items.filter_map(|item| item.name.clone()));
        }
    }
    // Shorter ones say nothing about the runtime.
    let is_quote =
        |part: &&str| part.len() >= 8 && reach.texts.iter().any(|text| text.contains(*part));
    let quotes = |test: &&Text| {
        let literals = test.body.split('"').skip(1).step_by(2);
        let mut parts = literals
            .flat_map(|literal| literal.split(['{', '}']))
            .map(str::trim);
        parts.any(|part| is_quote(&part))
    };
    concerned.extend(new.texts().filter(quotes).map(|test| test.key.name.clone()));
    concerned
}

#[cfg(test)]
mod tests;
