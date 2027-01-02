// Python's `argparse`: `CPython`'s rules for a command line, and its texts.
//
// The values go into a record the compiler writes, `N`, with a typed field for
// every `dest` of the program. An argument knows how to store its own words in
// it, so nothing here holds a value without a type.

// @smelt:item SmeltPyArgumentParser when py_argparse
/// What an argument does with the words it takes, for the record `N`.
type SmeltPyArgumentStore<N> = ::std::rc::Rc<dyn Fn(&N, &[String], &str) -> Result<(), SmeltPyArgumentFailure>>;
/// Stores the default of an argument.
type SmeltPyArgumentDefault<N> = ::std::rc::Rc<dyn Fn(&N) -> Result<(), SmeltPyArgumentFailure>>;

/// Why words are not taken.
#[allow(dead_code)]
enum SmeltPyArgumentFailure {
    /// An `ArgumentError`, about the argument at hand.
    Words(String),
    /// An `ArgumentError` about no argument, or with its name already.
    Line(String),
    /// Another exception.
    Raised(Box<dyn ::std::error::Error>),
}

impl From<Box<dyn ::std::error::Error>> for SmeltPyArgumentFailure { fn from(error: Box<dyn ::std::error::Error>) -> Self { Self::Raised(error) } }

/// How many words an argument takes: `nargs`.
#[derive(Clone, PartialEq, Eq)]
#[allow(dead_code)]
enum SmeltPyTakes { One, AtMostOne, Any, AtLeastOne, Rest, Command, Exactly(usize) }

#[allow(dead_code)]
impl SmeltPyTakes {
    //~ The words it takes, over a line written as `A` for a word, `O` for an
    //~ option and `-` for `--`.
    fn pattern(&self, is_option: bool) -> String {
        let pattern = match (self, is_option) {
            (Self::One, true) => "([A])",
            (Self::One, false) => "(-*A-*)",
            (Self::AtMostOne, true) => "(A?)",
            (Self::AtMostOne, false) => "(-*A?-*)",
            (Self::Any, true) => "(A*)",
            (Self::Any, false) => "(-*[A-]*)",
            (Self::AtLeastOne, true) => "(A+)",
            (Self::AtLeastOne, false) => "(-*A[A-]*)",
            (Self::Rest, true) => "([AO]*)",
            (Self::Rest, false) => "(.*)",
            (Self::Command, true) => "(A[AO]*)",
            (Self::Command, false) => "(-*A[-AO]*)",
            (Self::Exactly(count), true) => return format!("([AO]{{{count}}})"),
            (Self::Exactly(count), false) => return format!("((?:-*A){{{count}}}-*)"),
        };
        pattern.to_owned()
    }

    fn expected(&self) -> String {
        match self {
            Self::One => "expected one argument".to_owned(),
            Self::AtMostOne => "expected at most one argument".to_owned(),
            Self::AtLeastOne => "expected at least one argument".to_owned(),
            Self::Exactly(1) => "expected 1 argument".to_owned(),
            Self::Exactly(count) => format!("expected {count} arguments"),
            Self::Any | Self::Rest | Self::Command => "expected any arguments".to_owned(),
        }
    }
}

/// What meeting an argument does besides storing.
#[allow(dead_code)]
enum SmeltPyArgumentAction<N> {
    Store(SmeltPyArgumentStore<N>),
    Help,
    Version(Option<String>),
    /// `add_subparsers`: the parsers by name, with the text each has in the
    /// help, and what stores the name.
    Commands(SmeltPyCommands<N>, Option<SmeltPyArgumentStore<N>>),
}

/// The parsers of `add_subparsers`.
#[allow(dead_code)]
struct SmeltPyCommands<N>(::std::rc::Rc<SmeltPyCommandTable<N>>);

#[allow(dead_code)]
struct SmeltPyCommandTable<N> {
    //~ What the name of each parser begins with.
    prog: String,
    entries: ::std::cell::RefCell<Vec<SmeltPyCommand<N>>>,
}

#[allow(dead_code)]
struct SmeltPyCommand<N> { names: Vec<String>, help: Option<String>, parser: SmeltPyArgumentParser<N> }

/// Whether an option takes words.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum SmeltPyArgumentForm {
    Worded,
    //~ `nargs=0`.
    Flag,
    //~ A flag whose `--flag` has a `--no-flag`.
    PairedFlag,
}

/// One argument of a parser, as `add_argument` describes it.
#[allow(dead_code)]
struct SmeltPyArgument<N> {
    flags: Vec<String>,
    dest: Option<String>,
    takes: SmeltPyTakes,
    form: SmeltPyArgumentForm,
    metavar: Option<Vec<String>>,
    //~ `str` of each choice.
    choices: Option<Vec<String>>,
    help: Option<String>,
    //~ `help=SUPPRESS`.
    is_hidden: bool,
    is_required: bool,
    //~ Whether it adds to what the `dest` holds.
    is_adding: bool,
    //~ What `%(default)s` and the like show, as `str` and as `repr`.
    shown: Vec<(&'static str, String, String)>,
    action: SmeltPyArgumentAction<N>,
    default: Option<SmeltPyArgumentDefault<N>>,
}

#[allow(dead_code)]
impl<N: 'static> SmeltPyArgument<N> {
    fn new(flags: Vec<String>, action: SmeltPyArgumentAction<N>) -> Self {
        Self { flags, dest: None, takes: SmeltPyTakes::One, form: SmeltPyArgumentForm::Worded, metavar: None, choices: None, help: None, is_hidden: false, is_required: false, is_adding: false, shown: Vec::new(), action, default: None }
    }

    const fn is_option(&self) -> bool { !self.flags.is_empty() }

    const fn is_flag(&self) -> bool { !matches!(self.form, SmeltPyArgumentForm::Worded) }

    //~ The name an error gives it.
    fn name(&self) -> Option<String> {
        if self.is_option() { return Some(self.flags.join("/")); }
        if let Some(metavar) = &self.metavar {
            let [first, rest] = &**metavar else { return Some(metavar.join(", ")) };
            let is_list = matches!(self.takes, SmeltPyTakes::Any | SmeltPyTakes::AtLeastOne);
            return Some(if is_list { format!("{first}[, {rest}]") } else { metavar.join(", ") });
        }
        self.dest.clone().or_else(|| self.choice_list())
    }

    //~ `str` of each value it may be; for a command, the names of the parsers.
    fn choices(&self) -> Option<Vec<String>> {
        if let SmeltPyArgumentAction::Commands(commands, _) = &self.action { return Some(commands.0.entries.borrow().iter().flat_map(|command| command.names.clone()).collect()); }
        self.choices.clone()
    }
    fn choice_list(&self) -> Option<String> { self.choices().map(|choices| format!("{{{}}}", choices.join(","))) }

    //~ What stands for its `count` words in the help.
    fn metavars(&self, count: usize) -> Vec<String> {
        if let Some(metavar) = self.metavar.as_ref().filter(|metavar| metavar.len() > 1) { return metavar.clone(); }
        let dest = self.dest.clone().unwrap_or_default();
        let one = self.metavar.as_ref().and_then(|metavar| metavar.first().cloned()).or_else(|| self.choice_list());
        vec![one.unwrap_or_else(|| if self.is_option() { dest.to_uppercase() } else { dest }); count]
    }

    fn usage_words(&self) -> String {
        match &self.takes {
            SmeltPyTakes::One => self.metavars(1).concat(),
            SmeltPyTakes::AtMostOne => format!("[{}]", self.metavars(1).concat()),
            SmeltPyTakes::Any => match &*self.metavars(1) { [first, rest] => format!("[{first} [{rest} ...]]"), words => format!("[{} ...]", words.concat()) },
            SmeltPyTakes::AtLeastOne => { let words = self.metavars(2); format!("{} [{} ...]", words[0], words[1]) }
            SmeltPyTakes::Rest => "...".to_owned(),
            SmeltPyTakes::Command => format!("{} ...", self.metavars(1).concat()),
            SmeltPyTakes::Exactly(count) => self.metavars(*count).join(" "),
        }
    }

    //~ What the help lists it under.
    fn invocation(&self) -> String {
        if !self.is_option() { return self.metavars(1).join(" "); }
        let flags = self.flags.join(", ");
        if self.is_flag() { flags } else { format!("{flags} {}", self.usage_words()) }
    }

    //~ `help % vars(action)`.
    fn help_text(&self, prog: &str) -> Result<String, Box<dyn ::std::error::Error>> {
        let help = self.help.clone().unwrap_or_default();
        if !help.contains('%') { return Ok(help); }
        let bad = || smelt_py_value_error("badly formed help string");
        let list = |words: &[String]| words.join(", ");
        let mut text = String::new();
        let mut rest = help.as_str();
        while let Some((before, after)) = rest.split_once('%') {
            text.push_str(before);
            if let Some(after) = after.strip_prefix('%') { text.push('%'); rest = after; continue; }
            let (name, after) = after.strip_prefix('(').and_then(|after| after.split_once(')')).ok_or_else(bad)?;
            let mut letters = after.chars();
            let is_repr = match letters.next() { Some('s' | 'd' | 'i') => false, Some('r') => true, _ => return Err(bad()) };
            let none = || Some("None".to_owned());
            let plain = |value: Option<String>| value.map(|value| { let repr = value.py_repr(); if is_repr { repr } else { value } });
            let shown = self.shown.iter().find(|(shown, _, _)| *shown == name).map(|(_, text, repr)| if is_repr { repr } else { text }.clone());
            let value = shown.or_else(|| match name {
                "prog" => plain(Some(prog.to_owned())),
                "dest" => plain(self.dest.clone()).or_else(none),
                "metavar" => plain(self.metavar.as_deref().map(list)).or_else(none),
                "choices" => self.choices().as_deref().map(list).or_else(none),
                "required" => Some(if self.is_required { "True" } else { "False" }.to_owned()),
                "help" => plain(Some(help.clone())),
                "default" | "type" | "const" => none(),
                "nargs" => match &self.takes {
                    _ if self.is_flag() => Some("0".to_owned()),
                    SmeltPyTakes::One => none(),
                    SmeltPyTakes::AtMostOne => plain(Some("?".to_owned())),
                    SmeltPyTakes::Any => plain(Some("*".to_owned())),
                    SmeltPyTakes::AtLeastOne => plain(Some("+".to_owned())),
                    SmeltPyTakes::Rest => plain(Some("...".to_owned())),
                    SmeltPyTakes::Command => plain(Some("A...".to_owned())),
                    SmeltPyTakes::Exactly(count) => Some(count.to_string()),
                },
                _ => None,
            });
            text.push_str(&value.ok_or_else(bad)?);
            rest = letters.as_str();
        }
        text.push_str(rest);
        Ok(text)
    }
}

/// A Python `argparse.ArgumentParser`, or one of its groups of arguments.
#[allow(dead_code)]
struct SmeltPyArgumentParser<N> {
    state: ::std::rc::Rc<::std::cell::RefCell<SmeltPyParserState<N>>>,
    //~ The section of the help `add_argument` adds to; that of its kind when
    //~ there is none.
    section: Option<usize>,
    //~ The exclusive group `add_argument` adds to.
    group: Option<usize>,
}

impl<N> Clone for SmeltPyArgumentParser<N> { fn clone(&self) -> Self { Self { state: self.state.clone(), section: self.section, group: self.group } } }
impl<N> Clone for SmeltPyCommands<N> { fn clone(&self) -> Self { Self(self.0.clone()) } }

/// How the help breaks its lines: the `formatter_class`.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum SmeltPyHelpFormat { Wrapped, RawDescription, RawText, Defaults }

#[allow(dead_code)]
struct SmeltPyParserState<N> {
    prog: String,
    usage: Option<String>,
    description: Option<String>,
    epilog: Option<String>,
    format: SmeltPyHelpFormat,
    allows_short_forms: bool,
    arguments: Vec<::std::rc::Rc<SmeltPyArgument<N>>>,
    sections: Vec<SmeltPyHelpSection>,
    //~ `add_mutually_exclusive_group`: whether one is required, and which.
    groups: Vec<(bool, Vec<usize>)>,
    //~ `set_defaults`.
    defaults: Vec<(String, SmeltPyArgumentDefault<N>)>,
}

#[allow(dead_code)]
struct SmeltPyHelpSection { title: Option<String>, description: Option<String>, members: Vec<usize> }

#[allow(dead_code)]
impl<N: 'static> SmeltPyArgumentParser<N> {
    fn new(prog: &Option<String>, usage: &Option<String>, description: &Option<String>, epilog: &Option<String>, format: SmeltPyHelpFormat, allows_short_forms: bool, has_help: bool) -> Self {
        let section = |title: &str| SmeltPyHelpSection { title: Some(title.to_owned()), description: None, members: Vec::new() };
        let prog = prog.clone().unwrap_or_else(|| ::std::env::args_os().next().map(|word| ::std::path::PathBuf::from(word).file_name().unwrap_or_default().to_string_lossy().into_owned()).unwrap_or_default());
        let state = SmeltPyParserState { prog, usage: usage.clone(), description: description.clone(), epilog: epilog.clone(), format, allows_short_forms, arguments: Vec::new(), sections: vec![section("positional arguments"), section("options")], groups: Vec::new(), defaults: Vec::new() };
        let parser = Self { state: ::std::rc::Rc::new(::std::cell::RefCell::new(state)), section: None, group: None };
        if has_help {
            let mut help = SmeltPyArgument::new(vec!["-h".to_owned(), "--help".to_owned()], SmeltPyArgumentAction::Help);
            help.form = SmeltPyArgumentForm::Flag;
            help.dest = Some("help".to_owned());
            help.help = Some("show this help message and exit".to_owned());
            parser.state.borrow_mut().put(help, None, None);
        }
        parser
    }

    fn add(&self, mut argument: SmeltPyArgument<N>) -> Result<(), Box<dyn ::std::error::Error>> {
        if argument.dest.is_none() && argument.is_option() {
            let long = argument.flags.iter().find(|flag| flag.starts_with("--")).or_else(|| argument.flags.first());
            argument.dest = long.map(|flag| flag.trim_start_matches('-').replace('-', "_"));
        }
        if argument.form == SmeltPyArgumentForm::PairedFlag {
            argument.flags = argument.flags.iter().flat_map(|flag| ::std::iter::once(flag.clone()).chain(flag.strip_prefix("--").map(|name| format!("--no-{name}")))).collect();
        }
        if !argument.is_option() { argument.is_required = !matches!(argument.takes, SmeltPyTakes::AtMostOne | SmeltPyTakes::Any | SmeltPyTakes::Rest) && (argument.is_required || argument.takes != SmeltPyTakes::Command); }
        let mut state = self.state.borrow_mut();
        argument.help_text(&state.prog)?;
        let is_taken = |flag: &&String| state.arguments.iter().any(|other| other.flags.contains(flag));
        let taken: Vec<_> = argument.flags.iter().filter(is_taken).cloned().collect();
        if !taken.is_empty() {
            let message = format!("argument {}: conflicting option string{}: {}", argument.name().unwrap_or_default(), if taken.len() == 1 { "" } else { "s" }, taken.join(", "));
            return Err(smelt_py_error(&["ArgumentError", "Exception", "BaseException"], &message));
        }
        if self.group.is_some() && argument.is_required { return Err(smelt_py_value_error("mutually exclusive arguments must be optional")); }
        state.put(argument, self.section, self.group);
        Ok(())
    }

    fn add_section(&self, title: &Option<String>, description: &Option<String>) -> Self {
        let mut state = self.state.borrow_mut();
        state.sections.push(SmeltPyHelpSection { title: title.clone(), description: description.clone(), members: Vec::new() });
        Self { state: self.state.clone(), section: Some(state.sections.len() - 1), group: self.group }
    }

    fn add_group(&self, required: bool) -> Self {
        let mut state = self.state.borrow_mut();
        state.groups.push((required, Vec::new()));
        Self { state: self.state.clone(), section: self.section, group: Some(state.groups.len() - 1) }
    }

    fn set_default(&self, dest: &str, default: SmeltPyArgumentDefault<N>) {
        let mut state = self.state.borrow_mut();
        state.defaults.retain(|(name, _)| name != dest);
        state.defaults.push((dest.to_owned(), default));
    }

    //~ `parents=[parent]`: its arguments, in sections of the same titles.
    fn adopt(&self, parent: &Self) -> Result<(), Box<dyn ::std::error::Error>> {
        let other = parent.state.borrow();
        let mut state = self.state.borrow_mut();
        let mut groups = Vec::new();
        for (required, _) in &other.groups { groups.push(state.groups.len()); state.groups.push((*required, Vec::new())); }
        for section in &other.sections {
            let place = state.sections.iter().position(|own| own.title == section.title).unwrap_or_else(|| {
                state.sections.push(SmeltPyHelpSection { title: section.title.clone(), description: section.description.clone(), members: Vec::new() });
                state.sections.len() - 1
            });
            for at in &section.members {
                let argument = other.arguments[*at].clone();
                let taken: Vec<_> = argument.flags.iter().filter(|flag| state.arguments.iter().any(|own| own.flags.contains(flag))).cloned().collect();
                if !taken.is_empty() {
                    let message = format!("argument {}: conflicting option string{}: {}", argument.name().unwrap_or_default(), if taken.len() == 1 { "" } else { "s" }, taken.join(", "));
                    return Err(smelt_py_error(&["ArgumentError", "Exception", "BaseException"], &message));
                }
                let group = other.groups.iter().position(|(_, members)| members.contains(at)).map(|group| groups[group]);
                state.share(argument, Some(place), group);
            }
        }
        for (dest, default) in &other.defaults { state.defaults.retain(|(name, _)| name != dest); state.defaults.push((dest.clone(), default.clone())); }
        Ok(())
    }

    //~ `add_subparsers`: the table `add_parser` adds to.
    fn commands(&self, prog: &Option<String>) -> SmeltPyCommands<N> {
        let state = self.state.borrow();
        let prog = match prog {
            Some(prog) => prog.clone(),
            None => {
                let positional: Vec<usize> = (0..state.arguments.len()).filter(|at| !state.arguments[*at].is_option()).collect();
                state.usage_of(&positional, "").trim().to_owned()
            }
        };
        SmeltPyCommands(::std::rc::Rc::new(SmeltPyCommandTable { prog, entries: ::std::cell::RefCell::default() }))
    }

    fn usage(&self) -> String { let state = self.state.borrow(); let all: Vec<usize> = (0..state.arguments.len()).collect(); format!("{}\n", state.usage_text(&all, "usage: ").trim_matches('\n')) }
    fn help(&self) -> Result<String, Box<dyn ::std::error::Error>> { self.state.borrow().help_text() }
    fn print_usage(&self) { smelt_print(format_args!("{}", self.usage())); }
    fn print_help(&self) -> Result<(), Box<dyn ::std::error::Error>> { smelt_print(format_args!("{}", self.help()?)); Ok(()) }

    fn exit(status: i64) -> Box<dyn ::std::error::Error> { SmeltPyException::new(&["SystemExit", "BaseException"], vec![SmeltPyException::typed_arg(&SmeltPyInt::from(status))]).into_error() }

    //~ `parser.error`: the exception that ends the program with status 2.
    fn error(&self, message: &str) -> Box<dyn ::std::error::Error> {
        smelt_print_error(format_args!("{}{}: error: {message}\n", self.usage(), self.state.borrow().prog));
        Self::exit(2)
    }

    fn parse(&self, words: &[String], into: &N) -> Result<(), Box<dyn ::std::error::Error>> {
        let extra = self.parse_known(words, into)?;
        if extra.is_empty() { Ok(()) } else { Err(self.error(&format!("unrecognized arguments: {}", extra.join(" ")))) }
    }

    //~ Stores what `words` say, and answers the words nothing takes.
    fn parse_known(&self, words: &[String], into: &N) -> Result<Vec<String>, Box<dyn ::std::error::Error>> {
        let arguments = self.state.borrow().arguments.clone();
        let line = SmeltPyArgumentLine { parser: self, arguments: &arguments, words, into, extra: Vec::new(), seen: vec![false; arguments.len()], given: vec![false; arguments.len()], stored: ::std::collections::HashSet::new() };
        line.run().map_err(|failure| match failure {
            SmeltPyArgumentFailure::Raised(error) => error,
            SmeltPyArgumentFailure::Words(message) | SmeltPyArgumentFailure::Line(message) => self.error(&message),
        })
    }
}

/// What a function that stores words answers: nothing, or that it raised.
#[allow(dead_code)]
trait SmeltPyStored: 'static { fn stored(self) -> Result<(), SmeltPyArgumentFailure>; }
impl SmeltPyStored for () { fn stored(self) -> Result<(), SmeltPyArgumentFailure> { Ok(()) } }
impl SmeltPyStored for Result<(), Box<dyn ::std::error::Error>> {
    fn stored(self) -> Result<(), SmeltPyArgumentFailure> {
        self.map_err(|error| {
            let raised = SmeltPyException::from_error(&*error);
            if raised.caught_by(&["ArgumentTypeError"], false) { SmeltPyArgumentFailure::Words(raised.to_string()) } else { SmeltPyArgumentFailure::Raised(error) }
        })
    }
}

/// What the program calls: `ArgumentParser(...)`, and for each `add_argument` the
/// operation the compiler writes, with the functions that store its words.
#[allow(dead_code)]
impl<N: Clone + 'static> SmeltPyArgumentParser<N> {
    fn create(prog: &Option<String>, usage: &Option<String>, description: &Option<String>, epilog: &Option<String>, parents: &SmeltList<Self>, format: &str, has_help: bool, allows_short_forms: bool) -> Result<Self, Box<dyn ::std::error::Error>> {
        let format = match format { "RawDescriptionHelpFormatter" => SmeltPyHelpFormat::RawDescription, "RawTextHelpFormatter" => SmeltPyHelpFormat::RawText, "ArgumentDefaultsHelpFormatter" => SmeltPyHelpFormat::Defaults, _ => SmeltPyHelpFormat::Wrapped };
        let parser = Self::new(prog, usage, description, epilog, format, allows_short_forms, has_help);
        for parent in parents.to_vec() { parser.adopt(&parent)?; }
        Ok(parser)
    }

    fn storing<R: SmeltPyStored>(store: &::std::rc::Rc<dyn Fn(N, &SmeltList<String>, String) -> R>) -> SmeltPyArgumentStore<N> {
        let store = store.clone();
        ::std::rc::Rc::new(move |options: &N, words: &[String], flag: &str| store(options.clone(), &SmeltList::new(words.to_vec()), flag.to_owned()).stored())
    }
    fn unsetting<R: SmeltPyStored>(unset: &::std::rc::Rc<dyn Fn(N) -> R>) -> SmeltPyArgumentDefault<N> {
        let unset = unset.clone();
        ::std::rc::Rc::new(move |options: &N| unset(options.clone()).stored())
    }

    fn argument<R: SmeltPyStored, S: SmeltPyStored>(&self, flags: &SmeltList<String>, dest: &str, takes: &str, metavar: &Option<SmeltList<String>>, choices: &Option<SmeltList<String>>, help: &Option<String>, is_hidden: bool, required: bool, kind: &str, shown: &SmeltList<String>, store: &::std::rc::Rc<dyn Fn(N, &SmeltList<String>, String) -> R>, unset: &::std::rc::Rc<dyn Fn(N) -> S>) -> Result<(), Box<dyn ::std::error::Error>> {
        let mut argument = SmeltPyArgument::new(flags.to_vec(), SmeltPyArgumentAction::Store(Self::storing(store)));
        argument.dest = Some(dest.to_owned());
        argument.takes = match takes { "" => SmeltPyTakes::One, "?" => SmeltPyTakes::AtMostOne, "*" => SmeltPyTakes::Any, "+" => SmeltPyTakes::AtLeastOne, "..." => SmeltPyTakes::Rest, count => SmeltPyTakes::Exactly(count.parse().map_err(|_no_number| smelt_py_value_error("invalid nargs value"))?) };
        argument.metavar = metavar.as_ref().map(SmeltList::to_vec);
        argument.choices = choices.as_ref().map(SmeltList::to_vec);
        argument.help.clone_from(help);
        argument.is_hidden = is_hidden;
        argument.is_required = required;
        argument.form = match kind { "boolean flag" => SmeltPyArgumentForm::PairedFlag, _ if kind.ends_with("flag") => SmeltPyArgumentForm::Flag, _ => SmeltPyArgumentForm::Worded };
        argument.is_adding = kind.starts_with("add");
        if let [default, default_repr, name, constant] = &*shown.to_vec() {
            argument.shown = vec![("default", default.clone(), default_repr.clone()), ("type", name.clone(), name.py_repr()), ("const", constant.clone(), constant.clone())];
        }
        argument.default = Some(Self::unsetting(unset));
        self.add(argument)
    }

    fn help_argument(&self, flags: &SmeltList<String>, help: &Option<String>) -> Result<(), Box<dyn ::std::error::Error>> {
        let mut argument = SmeltPyArgument::new(flags.to_vec(), SmeltPyArgumentAction::Help);
        argument.form = SmeltPyArgumentForm::Flag;
        argument.help.clone_from(help);
        self.add(argument)
    }

    fn version_argument(&self, flags: &SmeltList<String>, help: &Option<String>, version: &Option<String>) -> Result<(), Box<dyn ::std::error::Error>> {
        let mut argument = SmeltPyArgument::new(flags.to_vec(), SmeltPyArgumentAction::Version(version.clone()));
        argument.form = SmeltPyArgumentForm::Flag;
        argument.help = Some(help.clone().unwrap_or_else(|| "show program's version number and exit".to_owned()));
        self.add(argument)
    }

    fn argument_group(&self, title: &Option<String>, description: &Option<String>) -> Self { self.add_section(title, description) }
    fn exclusive_group(&self, required: bool) -> Self { self.add_group(required) }

    fn default_of<R: SmeltPyStored>(&self, dest: &str, unset: &::std::rc::Rc<dyn Fn(N) -> R>) { self.set_default(dest, Self::unsetting(unset)); }

    fn command_table<R: SmeltPyStored, S: SmeltPyStored>(&self, dest: &Option<String>, required: bool, help: &Option<String>, title: &Option<String>, description: &Option<String>, metavar: &Option<String>, prog: &Option<String>, store: &::std::rc::Rc<dyn Fn(N, &SmeltList<String>, String) -> R>, unset: &::std::rc::Rc<dyn Fn(N) -> S>) -> Result<SmeltPyCommands<N>, Box<dyn ::std::error::Error>> {
        let commands = self.commands(prog);
        let store = dest.as_ref().map(|_| Self::storing(store));
        let mut argument = SmeltPyArgument::new(Vec::new(), SmeltPyArgumentAction::Commands(commands.clone(), store));
        argument.takes = SmeltPyTakes::Command;
        argument.dest.clone_from(dest);
        argument.is_required = required;
        argument.help.clone_from(help);
        argument.metavar = metavar.as_ref().map(|metavar| vec![metavar.clone()]);
        argument.default = dest.as_ref().map(|_| Self::unsetting(unset));
        if title.is_none() && description.is_none() { self.add(argument)?; } else { self.add_section(&Some(title.clone().unwrap_or_else(|| "subcommands".to_owned())), description).add(argument)?; }
        Ok(commands)
    }

    fn parsed(&self, words: &Option<SmeltList<String>>, options: &N) -> Result<N, Box<dyn ::std::error::Error>> { self.parse(&Self::words(words), options)?; Ok(options.clone()) }
    fn parsed_known(&self, words: &Option<SmeltList<String>>, options: &N) -> Result<(N, SmeltList<String>), Box<dyn ::std::error::Error>> { let extra = self.parse_known(&Self::words(words), options)?; Ok((options.clone(), SmeltList::new(extra))) }
    fn words(words: &Option<SmeltList<String>>) -> Vec<String> { words.as_ref().map_or_else(|| SmeltPyOs::argv().to_vec().split_off(1), SmeltList::to_vec) }

    //~ The exception `parser.error(message)` raises, after what it prints.
    fn error_exit(&self, message: &str) -> SmeltPyException { SmeltPyException::from_error(&*self.error(message)) }
    fn status_exit(_: &Self, status: &SmeltPyInt, message: &Option<String>) -> SmeltPyException {
        if let Some(message) = message { smelt_print_error(format_args!("{message}")); }
        SmeltPyException::new(&["SystemExit", "BaseException"], vec![SmeltPyException::typed_arg(status)])
    }
}

#[allow(dead_code)]
impl<N: Clone + 'static> SmeltPyCommands<N> {
    fn add_parser(&self, name: &str, help: &Option<String>, aliases: &SmeltList<String>, prog: &Option<String>, usage: &Option<String>, description: &Option<String>, epilog: &Option<String>, parents: &SmeltList<SmeltPyArgumentParser<N>>, format: &str, has_help: bool, allows_short_forms: bool) -> Result<SmeltPyArgumentParser<N>, Box<dyn ::std::error::Error>> {
        let names: Vec<String> = ::std::iter::once(name.to_owned()).chain(aliases.to_vec()).collect();
        if let Some(taken) = names.iter().find(|name| self.0.entries.borrow().iter().any(|command| command.names.contains(name))) {
            let kind = if taken == name { "subparser" } else { "subparser alias" };
            return Err(smelt_py_value_error(&format!("conflicting {kind}: {taken}")));
        }
        let prog = prog.clone().unwrap_or_else(|| format!("{} {name}", self.0.prog));
        let parser = SmeltPyArgumentParser::create(&Some(prog), usage, description, epilog, parents, format, has_help, allows_short_forms)?;
        self.0.entries.borrow_mut().push(SmeltPyCommand { names, help: help.clone(), parser: parser.clone() });
        Ok(parser)
    }
}

impl<N> PartialEq for SmeltPyArgumentParser<N> { fn eq(&self, other: &Self) -> bool { ::std::rc::Rc::ptr_eq(&self.state, &other.state) } }
impl<N> PartialEq for SmeltPyCommands<N> { fn eq(&self, other: &Self) -> bool { ::std::rc::Rc::ptr_eq(&self.0, &other.0) } }

/// One reading of an option: the argument it is, the flag, and the word joined
/// to it, with whether an `=` joins them.
type SmeltPyOptionReading = (Option<usize>, String, Option<(bool, String)>);

/// A command line being read.
#[allow(dead_code)]
struct SmeltPyArgumentLine<'line, N> {
    parser: &'line SmeltPyArgumentParser<N>,
    arguments: &'line [::std::rc::Rc<SmeltPyArgument<N>>],
    words: &'line [String],
    into: &'line N,
    extra: Vec<String>,
    //~ Which arguments were met, and which were given a word or a flag.
    seen: Vec<bool>,
    given: Vec<bool>,
    //~ The names that hold more than their default.
    stored: ::std::collections::HashSet<String>,
}

#[allow(dead_code)]
impl<N: 'static> SmeltPyArgumentLine<'_, N> {
    fn run(mut self) -> Result<Vec<String>, SmeltPyArgumentFailure> {
        let mut options: ::std::collections::BTreeMap<usize, Vec<SmeltPyOptionReading>> = ::std::collections::BTreeMap::new();
        let mut kinds = String::new();
        let mut is_after = false;
        for (at, word) in self.words.iter().enumerate() {
            let readings = if is_after || word == "--" { None } else { self.readings(word) };
            kinds.push(if is_after { 'A' } else if word == "--" { '-' } else if readings.is_some() { 'O' } else { 'A' });
            is_after |= word == "--";
            if let Some(readings) = readings { options.insert(at, readings); }
        }
        let mut positional: Vec<usize> = (0..self.arguments.len()).filter(|at| !self.arguments[*at].is_option()).collect();
        let mut at = 0;
        while let Some((&next, _)) = options.range(at..).next() {
            if at != next {
                let end = self.take_positional(&mut positional, at, &kinds)?;
                if end > at { at = end; continue; }
            }
            if !options.contains_key(&at) { self.extra.extend_from_slice(&self.words[at..next]); at = next; }
            at = self.take_option(at, &options[&at], &kinds)?;
        }
        let end = self.take_positional(&mut positional, at, &kinds)?;
        self.extra.extend_from_slice(&self.words[end..]);
        self.finish()?;
        Ok(self.extra)
    }

    //~ The options `word` may be; `None` for one that is no option.
    fn readings(&self, word: &str) -> Option<Vec<SmeltPyOptionReading>> {
        let find = |flag: &str| self.arguments.iter().position(|argument| argument.flags.iter().any(|own| own == flag));
        if !word.starts_with('-') { return None; }
        if let Some(found) = find(word) { return Some(vec![(Some(found), word.to_owned(), None)]); }
        if word.len() == 1 { return None; }
        if let Some((flag, joined)) = word.split_once('=') && let Some(found) = find(flag) { return Some(vec![(Some(found), flag.to_owned(), Some((true, joined.to_owned())))]); }
        let (start, joined) = word.split_once('=').map_or((word, None), |(start, joined)| (start, Some((true, joined.to_owned()))));
        let allows_short_forms = self.parser.state.borrow().allows_short_forms;
        let mut found = Vec::new();
        for (at, argument) in self.arguments.iter().enumerate() {
            for flag in &argument.flags {
                let letter = word.char_indices().nth(2).map_or(word, |(end, _)| &word[..end]);
                if !word.starts_with("--") && flag == letter {
                    found.push((Some(at), flag.clone(), Some((false, word[letter.len()..].to_owned()))));
                } else if allows_short_forms && flag.starts_with(start) {
                    found.push((Some(at), flag.clone(), joined.clone()));
                }
            }
        }
        if !found.is_empty() { return Some(found); }
        let is_number = |word: &str| fancy_regex::Regex::new(r"^-(?:\d+(?:_\d+)*(?:\.\d+(?:_\d+)*)?|\.\d+(?:_\d+)*)$").is_ok_and(|number| number.is_match(word).unwrap_or(false));
        if is_number(word) && !self.arguments.iter().any(|argument| argument.flags.iter().any(|flag| is_number(flag))) { return None; }
        if word.contains(' ') { return None; }
        Some(vec![(None, word.to_owned(), None)])
    }

    //~ How many words of a line of `kinds` the arguments take.
    fn matched(pattern: &str, kinds: &str) -> Option<(Vec<usize>, usize)> {
        let found = fancy_regex::Regex::new(&format!("^(?:{pattern})")).ok()?.captures(kinds).ok()??;
        Some((found.iter().skip(1).map(|group| group.map_or(0, |group| group.range().len())).collect(), found.get(0)?.end()))
    }

    fn count(&self, at: usize, kinds: &str) -> Result<usize, SmeltPyArgumentFailure> {
        let argument = &self.arguments[at];
        if argument.is_flag() { return Ok(0); }
        let found = Self::matched(&argument.takes.pattern(argument.is_option()), kinds);
        found.map(|(counts, _)| counts[0]).ok_or_else(|| self.about(at, &argument.takes.expected()))
    }

    //~ An error about one argument.
    fn about(&self, at: usize, message: &str) -> SmeltPyArgumentFailure {
        SmeltPyArgumentFailure::Line(self.arguments[at].name().map_or_else(|| message.to_owned(), |name| format!("argument {name}: {message}")))
    }

    fn take_positional(&mut self, left: &mut Vec<usize>, mut start: usize, kinds: &str) -> Result<usize, SmeltPyArgumentFailure> {
        let rest = &kinds[start..];
        let counts = (1..=left.len()).rev().find_map(|length| {
            let pattern: String = left[..length].iter().map(|at| self.arguments[*at].takes.pattern(false)).collect();
            let (mut counts, end) = Self::matched(&pattern, rest)?;
            if rest[end..].starts_with('O') { while counts.last() == Some(&0) { counts.pop(); } }
            Some(counts)
        }).unwrap_or_default();
        for (at, count) in left.drain(..counts.len()).collect::<Vec<_>>().into_iter().zip(counts) {
            let mut words = self.words[start..start + count].to_vec();
            let takes = &self.arguments[at].takes;
            let has_dashes = match takes {
                SmeltPyTakes::Command => kinds[start..].starts_with('-'),
                SmeltPyTakes::Rest => false,
                _ => kinds[start..start + count].contains('-'),
            };
            if has_dashes && let Some(dashes) = words.iter().position(|word| word == "--") { words.remove(dashes); }
            start += count;
            self.take(at, &words, "")?;
        }
        Ok(start)
    }

    fn take_option(&mut self, at: usize, readings: &[SmeltPyOptionReading], kinds: &str) -> Result<usize, SmeltPyArgumentFailure> {
        let [(found, flag, joined)] = readings else {
            let flags: Vec<_> = readings.iter().map(|(_, flag, _)| flag.as_str()).collect();
            return Err(SmeltPyArgumentFailure::Line(format!("ambiguous option: {} could match {}", self.words[at], flags.join(", "))));
        };
        let (mut found, mut flag, mut joined) = (*found, flag.clone(), joined.clone());
        let mut taken = Vec::new();
        let stop = loop {
            let Some(option) = found else { self.extra.push(self.words[at].clone()); return Ok(at + 1); };
            let Some((has_sign, word)) = joined else {
                let count = self.count(option, &kinds[at + 1..])?;
                taken.push((option, self.words[at + 1..at + 1 + count].to_vec(), flag));
                break at + 1 + count;
            };
            match self.count(option, "A")? {
                0 if !flag.starts_with("--") && !word.is_empty() => {
                    if has_sign || word.starts_with('-') { return Err(self.about(option, &format!("ignored explicit argument {}", word.py_repr()))); }
                    taken.push((option, Vec::new(), flag));
                    let mut letters = word.chars();
                    flag = format!("-{}", letters.next().unwrap_or_default());
                    let rest = letters.as_str();
                    found = self.arguments.iter().position(|argument| argument.flags.contains(&flag));
                    if found.is_none() { self.extra.push(format!("-{word}")); break at + 1; }
                    joined = if rest.is_empty() { None } else { Some(rest.strip_prefix('=').map_or_else(|| (false, rest.to_owned()), |rest| (true, rest.to_owned()))) };
                }
                1 => { taken.push((option, vec![word], flag)); break at + 1; }
                _ => return Err(self.about(option, &format!("ignored explicit argument {}", word.py_repr()))),
            }
        };
        for (option, words, flag) in taken { self.take(option, &words, &flag)?; }
        Ok(stop)
    }

    //~ Stores the default of `dest`: that of its first argument.
    fn store_default(&self, dest: &str) -> Result<(), SmeltPyArgumentFailure> {
        let own = self.arguments.iter().enumerate().find_map(|(at, argument)| argument.default.as_ref().filter(|_| argument.dest.as_deref() == Some(dest)).map(|default| (at, default.clone())));
        let own = own.or_else(|| self.parser.state.borrow().defaults.iter().find(|(name, _)| name == dest).map(|(_, default)| (0, default.clone())));
        let Some((at, default)) = own else { return Ok(()) };
        self.told(at, default(self.into))
    }

    //~ `result`, with the argument named in what it says about its words.
    fn told(&self, at: usize, result: Result<(), SmeltPyArgumentFailure>) -> Result<(), SmeltPyArgumentFailure> {
        result.map_err(|failure| if let SmeltPyArgumentFailure::Words(message) = failure { self.about(at, &message) } else { failure })
    }

    fn take(&mut self, at: usize, words: &[String], flag: &str) -> Result<(), SmeltPyArgumentFailure> {
        self.seen[at] = true;
        let argument = self.arguments[at].clone();
        let dest = argument.dest.clone().unwrap_or_default();
        let is_default = !argument.is_option() && words.is_empty() && matches!(argument.takes, SmeltPyTakes::AtMostOne | SmeltPyTakes::Any);
        if argument.is_adding && !self.stored.contains(&dest) { self.store_default(&dest)?; }
        //~ `CPython` converts the words before it looks at the group; a command
        //~ runs after.
        let store = |this: &Self| match &argument.action {
            SmeltPyArgumentAction::Store(_) if is_default => match &argument.default { Some(default) => this.told(at, default(this.into)), None => Ok(()) },
            SmeltPyArgumentAction::Store(store) => this.told(at, store(this.into, words, flag)),
            _ => Ok(()),
        };
        store(self)?;
        if argument.is_option() || !words.is_empty() {
            self.given[at] = true;
            let other = self.parser.state.borrow().groups.iter().filter(|(_, members)| members.contains(&at)).flat_map(|(_, members)| members.iter().copied()).find(|other| *other != at && self.given[*other]);
            if let Some(other) = other {
                return Err(self.about(at, &format!("not allowed with argument {}", self.arguments[other].name().unwrap_or_default())));
            }
        }
        self.stored.insert(dest);
        match &argument.action {
            SmeltPyArgumentAction::Store(_) => {}
            SmeltPyArgumentAction::Help => { self.parser.print_help()?; return Err(SmeltPyArgumentParser::<N>::exit(0).into()); }
            SmeltPyArgumentAction::Version(version) => {
                let state = self.parser.state.borrow();
                let text = version.clone().unwrap_or_default().replace("%(prog)s", &state.prog);
                smelt_print(format_args!("{}\n", state.filled(&text, 0, state.format != SmeltPyHelpFormat::Wrapped).trim_matches('\n')));
                return Err(SmeltPyArgumentParser::<N>::exit(0).into());
            }
            SmeltPyArgumentAction::Commands(commands, store) => {
                let Some((name, rest)) = words.split_first() else { return Ok(()) };
                let entries = commands.0.entries.borrow();
                let Some(command) = entries.iter().find(|command| command.names.contains(name)) else {
                    let names: Vec<_> = entries.iter().flat_map(|command| &command.names).map(|name| name.py_repr()).collect();
                    return Err(self.about(at, &format!("invalid choice: {} (choose from {})", name.py_repr(), names.join(", "))));
                };
                if let Some(store) = store { store(self.into, ::std::slice::from_ref(name), flag)?; }
                let left = command.parser.parse_known(rest, self.into)?;
                self.extra.extend(left);
            }
        }
        Ok(())
    }

    //~ The defaults of what was not given, and what had to be.
    fn finish(&mut self) -> Result<(), SmeltPyArgumentFailure> {
        let mut missing = Vec::new();
        for at in 0..self.arguments.len() {
            let argument = self.arguments[at].clone();
            if self.seen[at] { continue; }
            if argument.is_required { missing.push(argument.name().unwrap_or_default()); continue; }
            if let Some(dest) = argument.dest.clone() && !self.stored.contains(&dest) { self.store_default(&dest)?; self.stored.insert(dest); }
        }
        if !missing.is_empty() { return Err(SmeltPyArgumentFailure::Line(format!("the following arguments are required: {}", missing.join(", ")))); }
        let (defaults, groups) = { let state = self.parser.state.borrow(); (state.defaults.clone(), state.groups.clone()) };
        for (dest, default) in defaults { if !self.stored.contains(&dest) { default(self.into)?; } }
        for (required, members) in groups {
            if required && !members.iter().any(|at| self.given[*at]) {
                let names: Vec<_> = members.iter().filter(|at| !self.arguments[**at].is_hidden).filter_map(|at| self.arguments[*at].name()).collect();
                return Err(SmeltPyArgumentFailure::Line(format!("one of the arguments {} is required", names.join(" "))));
            }
        }
        Ok(())
    }
}

#[allow(dead_code)]
impl<N: 'static> SmeltPyParserState<N> {
    fn put(&mut self, argument: SmeltPyArgument<N>, section: Option<usize>, group: Option<usize>) { self.share(::std::rc::Rc::new(argument), section, group); }
    fn share(&mut self, argument: ::std::rc::Rc<SmeltPyArgument<N>>, section: Option<usize>, group: Option<usize>) {
        let at = self.arguments.len();
        self.sections[section.unwrap_or_else(|| usize::from(argument.is_option()))].members.push(at);
        if let Some(group) = group { self.groups[group].1.push(at); }
        self.arguments.push(argument);
    }

    //~ The columns a help text may fill.
    fn width() -> usize { SmeltPyOs::getenv("COLUMNS").and_then(|columns| columns.parse().ok()).filter(|columns| *columns > 0).unwrap_or(80_usize).saturating_sub(2) }

    //~ The parts of the usage, options first, and where the others begin.
    fn usage_parts(&self, shown: &[usize]) -> (Vec<String>, usize) {
        let mut left: Vec<usize> = shown.iter().copied().filter(|at| !self.arguments[*at].is_hidden).collect();
        let all = left.clone();
        let group_of = |at: usize| self.groups.iter().rev().find(|(_, members)| members.contains(&at));
        let mut lists = [Vec::new(), Vec::new()];
        for wants_option in [false, true] {
            for &at in &all {
                if self.arguments[at].is_option() != wants_option || !left.contains(&at) { continue; }
                left.retain(|other| *other != at);
                let mut members = Vec::new();
                let group = group_of(at);
                for &other in group.map_or(&[][..], |(_, members)| members) {
                    if self.arguments[other].is_option() && left.contains(&other) { left.retain(|one| *one != other); members.push(other); }
                }
                if wants_option { members.insert(0, at); } else { members.push(at); }
                lists[usize::from(!wants_option)].push((group.is_some_and(|(required, _)| *required), members));
            }
        }
        let mut parts = Vec::new();
        let mut options = 0;
        for (is_positional, list) in lists.iter().enumerate() {
            if is_positional == 1 { options = parts.len(); }
            for (required, members) in list {
                let start = parts.len();
                let in_group = members.len() > 1;
                for at in members {
                    let argument = &self.arguments[*at];
                    parts.push(if argument.is_option() {
                        let words = match argument.form { SmeltPyArgumentForm::PairedFlag => argument.flags.join(" | "), SmeltPyArgumentForm::Flag => argument.flags[0].clone(), SmeltPyArgumentForm::Worded => format!("{} {}", argument.flags[0], argument.usage_words()) };
                        if argument.is_required || *required || in_group { words } else { format!("[{words}]") }
                    } else {
                        let words = argument.usage_words();
                        let bare = words.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')).filter(|_| in_group).map(str::to_owned);
                        bare.unwrap_or(words)
                    });
                }
                if in_group {
                    let last = parts.len() - 1;
                    parts[start].insert(0, if *required { '(' } else { '[' });
                    for part in &mut parts[start..last] { part.push_str(" |"); }
                    parts[last].push(if *required { ')' } else { ']' });
                }
            }
        }
        (parts, options)
    }

    fn usage_text(&self, shown: &[usize], prefix: &str) -> String {
        if let Some(usage) = &self.usage { return format!("{prefix}{}\n\n", usage.replace("%(prog)s", &self.prog).replace("%%", "%")); }
        self.usage_of(shown, prefix)
    }

    //~ The usage the arguments give.
    fn usage_of(&self, shown: &[usize], prefix: &str) -> String {
        let length = |text: &str| text.chars().count();
        let (parts, options) = self.usage_parts(shown);
        let usage = ::std::iter::once(self.prog.as_str()).chain(parts.iter().map(String::as_str)).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
        let width = Self::width();
        if length(prefix) + length(&usage) <= width { return format!("{prefix}{usage}\n\n"); }
        let lines = |parts: &[String], indent: usize, first: Option<usize>| {
            let mut lines: Vec<String> = Vec::new();
            let mut line: Vec<&str> = Vec::new();
            //~ The column the next part begins at.
            let mut column = first.unwrap_or(indent);
            for part in parts {
                let size = length(part);
                if column + size > width && !line.is_empty() {
                    lines.push(format!("{}{}", " ".repeat(indent), line.join(" ")));
                    line.clear();
                    column = indent;
                }
                line.push(part);
                column += size + 1;
            }
            if !line.is_empty() { lines.push(format!("{}{}", " ".repeat(indent), line.join(" "))); }
            if first.is_some() && let Some(line) = lines.first_mut() { line.drain(..indent); }
            lines
        };
        let (options, positional) = parts.split_at(options);
        let lines = if (length(prefix) + length(&self.prog)) as f64 <= 0.75 * width as f64 {
            let indent = length(prefix) + length(&self.prog) + 1;
            let begin = |parts: &[String]| lines(&[::std::slice::from_ref(&self.prog), parts].concat(), indent, Some(length(prefix)));
            if !options.is_empty() { let mut found = begin(options); found.extend(lines(positional, indent, None)); found }
            else if !positional.is_empty() { begin(positional) }
            else { vec![self.prog.clone()] }
        } else {
            let indent = length(prefix);
            let mut found = lines(&parts, indent, None);
            if found.len() > 1 { found = lines(options, indent, None); found.extend(lines(positional, indent, None)); }
            found.insert(0, self.prog.clone());
            found
        };
        format!("{prefix}{}\n\n", lines.join("\n"))
    }

    //~ A text of its own in the help.
    fn filled(&self, text: &str, indent: usize, is_raw: bool) -> String {
        let text = if text.contains("%(prog)") { text.replace("%(prog)s", &self.prog).replace("%%", "%") } else { text.to_owned() };
        let margin = " ".repeat(indent);
        if is_raw { return format!("{}\n\n", smelt_py_split_lines_keeping(&text).into_iter().flat_map(|line| [margin.as_str(), line]).collect::<String>()); }
        let width = Self::width().saturating_sub(indent).max(11);
        let lines: Vec<_> = smelt_py_wrapped(&text, width.saturating_sub(indent)).iter().map(|line| format!("{margin}{line}")).collect();
        format!("{}\n\n", lines.join("\n"))
    }

    fn help_text(&self) -> Result<String, Box<dyn ::std::error::Error>> {
        let is_raw = matches!(self.format, SmeltPyHelpFormat::RawDescription | SmeltPyHelpFormat::RawText);
        let length = |text: &str| text.chars().count();
        let all: Vec<usize> = (0..self.arguments.len()).collect();
        let mut text = self.usage_text(&all, "usage: ");
        if let Some(description) = &self.description { text.push_str(&self.filled(description, 0, is_raw)); }
        //~ Where the texts of the arguments begin.
        let commands = |argument: &SmeltPyArgument<N>| if let SmeltPyArgumentAction::Commands(commands, _) = &argument.action { commands.0.entries.borrow().iter().filter_map(|command| Some((command.title(), command.help.clone()?))).collect() } else { Vec::new() };
        let shown: Vec<_> = self.arguments.iter().filter(|argument| !argument.is_hidden).collect();
        let longest = shown.iter().flat_map(|argument| ::std::iter::once(length(&argument.invocation()) + 2).chain(commands(argument).into_iter().map(|(title, _)| length(&title) + 4))).max().unwrap_or(0);
        let width = Self::width();
        let place = (longest + 2).min(24.min(width.saturating_sub(20).max(4)));
        let line = |text: &mut String, indent: usize, title: &str, help: &str| {
            let margin = " ".repeat(indent);
            let end = indent + length(title);
            let is_beside = !help.is_empty() && end + 2 <= place;
            text.extend([margin.as_str(), title]);
            if is_beside { text.push_str(&" ".repeat(place - end)); } else { text.push('\n'); }
            if help.trim().is_empty() { if is_beside { text.push('\n'); } return; }
            let columns = width.saturating_sub(place).max(11);
            let lines = if self.format == SmeltPyHelpFormat::RawText { help.lines().map(str::to_owned).collect() } else { smelt_py_wrapped(help, columns) };
            for (at, line) in lines.iter().enumerate() { text.extend([&" ".repeat(if at == 0 && is_beside { 0 } else { place }), line.as_str(), "\n"]); }
        };
        for section in &self.sections {
            let mut body = section.description.as_ref().map(|description| self.filled(description, 2, is_raw)).unwrap_or_default();
            for argument in section.members.iter().map(|at| &self.arguments[*at]).filter(|argument| !argument.is_hidden) {
                let mut help = argument.help_text(&self.prog)?;
                let shows_default = self.format == SmeltPyHelpFormat::Defaults && argument.help.is_some() && !help.is_empty() && !argument.help.as_ref().is_some_and(|help| help.contains("%(default)"));
                if shows_default && (argument.is_option() || matches!(argument.takes, SmeltPyTakes::AtMostOne | SmeltPyTakes::Any)) && !matches!(argument.action, SmeltPyArgumentAction::Help | SmeltPyArgumentAction::Version(_)) && !argument.is_required {
                    let default = argument.shown.iter().find(|(name, _, _)| *name == "default").map_or("None", |(_, text, _)| text);
                    help.extend([" (default: ", default, ")"]);
                }
                line(&mut body, 2, &argument.invocation(), &help);
                for (title, help) in commands(argument) { line(&mut body, 4, &title, &help); }
            }
            if body.is_empty() { continue; }
            text.push('\n');
            if let Some(title) = &section.title { text.extend([title, ":\n"]); }
            text.push_str(&body);
            text.push('\n');
        }
        if let Some(epilog) = &self.epilog { text.push_str(&self.filled(epilog, 0, is_raw)); }
        let mut short = String::new();
        let mut ends = 0;
        for letter in text.chars() { ends = if letter == '\n' { ends + 1 } else { 0 }; if ends <= 2 { short.push(letter); } }
        Ok(format!("{}\n", short.trim_matches('\n')))
    }
}

impl<N> SmeltPyCommand<N> {
    fn title(&self) -> String { match &*self.names { [name] => name.clone(), names => format!("{} ({})", names[0], names[1..].join(", ")) } }
}

/// `str.splitlines(keepends=True)`, for a text of a program's own.
#[allow(dead_code)]
fn smelt_py_split_lines_keeping(text: &str) -> Vec<&str> { text.split_inclusive('\n').collect() }

/// `textwrap.wrap(" ".join(text.split()), width)`.
#[allow(dead_code)]
fn smelt_py_wrapped(text: &str, width: usize) -> Vec<String> {
    let text = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    let chunks = fancy_regex::Regex::new(concat!(
        r#"[\t\n\x0b\x0c\r ]+|(?<=[\w!"'&.,?])-{2,}(?=\w)|"#,
        r#"[^\t\n\x0b\x0c\r ]+?(?:-(?:(?<=[^\d\W]{2}-)|(?<=[^\d\W]-[^\d\W]-))(?=[^\d\W]-?[^\d\W])|(?=[\t\n\x0b\x0c\r ]|\z)|(?<=[\w!"'&.,?])(?=-{2,}\w))"#
    )).expect("the pattern of `textwrap`");
    let mut left: Vec<String> = chunks.find_iter(&text).filter_map(Result::ok).map(|chunk| chunk.as_str().to_owned()).collect();
    left.reverse();
    let length = |text: &str| text.chars().count();
    let mut lines: Vec<String> = Vec::new();
    while !left.is_empty() {
        let mut line: Vec<String> = Vec::new();
        let mut used = 0;
        if !lines.is_empty() { while left.last().is_some_and(|chunk| chunk.trim().is_empty()) { left.pop(); } }
        while let Some(chunk) = left.last() && used + length(chunk) <= width { used += length(chunk); line.extend(left.pop()); }
        if let Some(chunk) = left.last_mut() && length(chunk) > width {
            let room = if width < 1 { 1 } else { width - used };
            let split = |count: usize| chunk.char_indices().nth(count).map_or(chunk.len(), |(at, _)| at);
            let start = &chunk[..split(room)];
            let end = start.rfind('-').filter(|dash| start[..*dash].contains(|letter| letter != '-') ).map_or(start.len(), |dash| dash + 1);
            let rest = chunk.split_off(end);
            line.push(::std::mem::replace(chunk, rest));
            if left.last().is_some_and(String::is_empty) { left.pop(); }
        }
        if line.last().is_some_and(|chunk| chunk.trim().is_empty()) { line.pop(); }
        if !line.is_empty() { lines.push(line.concat()); }
    }
    lines
}
// @smelt:item-end
