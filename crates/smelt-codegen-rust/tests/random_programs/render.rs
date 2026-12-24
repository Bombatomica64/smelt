//! Turning a program tree into TypeScript.
//!
//! The renderer owns every rule that keeps a program well-typed, terminating
//! and deterministic:
//!
//! * a pick chooses among the variables of the right type in scope;
//! * every loop has a constant bound besides its own condition, loops nest at
//!   most twice in one function, and a closure only calls closures that call
//!   none, so the work is bounded;
//! * inside a loop that walks a list, nothing may grow or replace a list, not
//!   even through a call;
//! * a write to an element stays within the list or appends exactly at its
//!   length: beyond it Smelt differs from JavaScript by decision;
//! * the values a type checker would call constant (`1 === 2`, `undefined ?? 1`)
//!   are not written where it rejects them.

use std::fmt::Write as _;

use crate::program::{
    Cond, Field, Head, Helper, Index, Item, List, Maybe, Num, Pick, Program, Stmt, Text, Value,
    Writers, continues,
};

/// What every generated file starts with: the `Item` type and the printers.
const PRELUDE: &str = include_str!("prelude.ts");

/// The numeric edge values, simplest first.
const NUMBERS: [&str; 26] = [
    "0",
    "1",
    "2",
    "3",
    "10",
    "(-1)",
    "0.5",
    "(-0)",
    "(-1.5)",
    "0.1",
    "255",
    "2147483647",
    "2147483648",
    "(-2147483648)",
    "(-2147483649)",
    "4294967295",
    "4294967296",
    "9007199254740991",
    "9007199254740992",
    "(-9007199254740991)",
    "1e21",
    "1e-7",
    "1.7976931348623157e308",
    "Infinity",
    "(-Infinity)",
    "(0 / 0)",
];

/// The string constants, simplest first.
const TEXTS: [&str; 8] = [
    "\"\"",
    "\"a\"",
    "\"b\"",
    "\"xyz\"",
    "\"0\"",
    "\" \"",
    "\"\\u00e9\"",
    "\"NaN\"",
];

/// The record keys; the integer-like ones come first in an object's key order.
const KEYS: [&str; 6] = ["\"a\"", "\"b\"", "\"c\"", "\"2\"", "\"1\"", "\"\""];

/// The type of a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ty {
    /// `number`.
    Num,
    /// `boolean`.
    Cond,
    /// `string`.
    Text,
    /// `number[]`.
    List,
    /// `Item`.
    Item,
    /// `number | undefined`.
    Maybe,
    /// `Record<string, number>`.
    Counts,
    /// `Record<string, number[]>`.
    Groups,
    /// `() => number`.
    Thunk,
    /// `(a: number) => number`.
    Function,
    /// A narrowed `let`, which a closure sees at its declared type.
    Hidden,
}

impl Ty {
    /// The annotation of a variable that is not a closure.
    const fn annotation(self) -> &'static str {
        match self {
            Self::Num => "number",
            Self::Cond => "boolean",
            Self::Text => "string",
            Self::List => "number[]",
            Self::Item => "Item",
            Self::Maybe => "number | undefined",
            Self::Counts => "Record<string, number>",
            Self::Groups => "Record<string, number[]>",
            Self::Thunk | Self::Function | Self::Hidden => "never",
        }
    }
}

/// What running a function can do, beyond computing its result.
#[derive(Debug, Clone, Copy, Default)]
struct Effects {
    /// It can grow a list, or replace the list a variable or field holds.
    grows: bool,
    /// It can change a list, an item or a record in place.
    writes: bool,
    /// It can do so, or assign a variable of an enclosing function.
    mutates: bool,
    /// It calls a closure.
    calls: bool,
}

impl Effects {
    /// Adds what a callee does.
    const fn absorb(&mut self, callee: Self) {
        self.grows |= callee.grows;
        self.writes |= callee.writes;
        self.mutates |= callee.mutates;
        self.calls |= callee.calls;
    }
}

/// A variable in scope.
#[derive(Debug, Clone)]
struct Var {
    /// Its name.
    name: String,
    /// Its type here.
    ty: Ty,
    /// Who may assign it.
    writers: Writers,
    /// Whether a closure assigns it, so a test of it proves nothing later.
    closure_written: bool,
    /// Whether it is the parameter of a closure.
    parameter: bool,
    /// Whether it is a `let` read at a narrowed type.
    narrowed: bool,
    /// For a closure, what calling it can do.
    effects: Effects,
}

/// The function being rendered.
#[derive(Debug, Clone, Default)]
struct Frame {
    /// The labels of the enclosing loops, outermost first.
    loops: Vec<Option<String>>,
    /// Whether an enclosing loop walks a list, so none may grow.
    frozen: bool,
    /// Whether this is the callback of a list method.
    callback: bool,
    /// Whether this is the argument of a closure that mutates: see
    /// [`crate::known::ARGUMENT_READS_CELL`].
    argument: bool,
    /// Whether `return` carries a number.
    returns: bool,
    /// Whether this is a closure's body rather than a top-level function's.
    nested: bool,
    /// How many blocks of the function enclose this place.
    blocks: usize,
    /// The number of variables that belong to enclosing functions.
    outer: usize,
    /// What the function does.
    effects: Effects,
}

/// A program as text.
#[derive(Debug, Clone)]
pub(crate) struct Rendered {
    /// Its functions.
    declarations: String,
    /// The name of its entry function.
    entry: String,
}

/// The environment variable that names the one program of a file to run; unset,
/// all of them do.
pub(crate) const ONLY: &str = "SMELT_ONLY";

/// The printed line that starts the output of the program named `entry`.
pub(crate) fn marker(entry: &str) -> String {
    format!("#{entry}")
}

/// One TypeScript file running `programs` in order, each after its
/// [`marker`] and with its uncaught errors reported.
pub(crate) fn file(programs: &[&Rendered]) -> String {
    let mut out = String::from(PRELUDE);
    for program in programs {
        out.push_str(&program.declarations);
    }
    let _ = writeln!(out, "const only: string = process.env.{ONLY} ?? \"\";");
    for Rendered { entry, .. } in programs {
        let marker = marker(entry);
        let _ = writeln!(
            out,
            "if (only === \"\" || only === \"{entry}\") {{\n  \
             console.log(\"{marker}\");\n  \
             try {{ {entry}(); }} catch (error) {{ console.log(\"uncaught \" + reason(error)); }}\n}}"
        );
    }
    out.push_str("console.log(\"#end\");\n");
    out
}

/// Renders `program`, naming its functions after `entry`.
pub(crate) fn render(program: &Program, entry: &str) -> Rendered {
    let mut renderer = Renderer {
        entry: entry.to_owned(),
        out: String::new(),
        indent: 0,
        vars: Vec::new(),
        helpers: Vec::new(),
        named: 0,
        calls: 0,
        frame: Frame::default(),
    };
    for helper in &program.helpers {
        renderer.helper(helper);
    }
    renderer.line(&format!("function {entry}(): void {{"));
    renderer.indent = 1;
    if !renderer.statements(&program.body) {
        let vars = renderer.vars.clone();
        for (_, var) in (0_u32..)
            .zip(&vars)
            .filter(|(index, _)| program.tail >> (index % 32) & 1 == 1)
        {
            renderer.print_var(var);
        }
    }
    renderer.indent = 0;
    renderer.line("}");
    Rendered {
        declarations: renderer.out,
        entry: entry.to_owned(),
    }
}

/// `candidates[pick % len]`, `None` when there are none.
fn choose<T>(candidates: &[T], pick: Pick) -> Option<&T> {
    let index = usize::from(pick).checked_rem(candidates.len())?;
    candidates.get(index)
}

/// A constant of `pool`.
fn constant<'pool>(pool: &[&'pool str], pick: Pick) -> &'pool str {
    choose(pool, pick).copied().unwrap_or_default()
}

/// `left`, a `number` compared with `right`, at type `number`: TypeScript
/// refuses `===` between constants it knows to differ, and takes a variable
/// found equal to a constant for that constant. Zero changes no comparison.
fn widened(left: &str, right: &str) -> String {
    let is_place = |text: &str| {
        text.starts_with(|ch: char| ch.is_ascii_lowercase())
            && text
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '.')
    };
    if is_place(left) && is_place(right) {
        left.to_owned()
    } else {
        format!("({left} + 0)")
    }
}

/// Renders one program.
#[derive(Clone)]
struct Renderer {
    /// The entry function's name, the prefix of every top-level name.
    entry: String,
    /// The text so far.
    out: String,
    /// The current indentation, in steps of two spaces.
    indent: usize,
    /// The variables in scope, innermost last.
    vars: Vec<Var>,
    /// The top-level functions, by what calling them can do.
    helpers: Vec<(String, Effects)>,
    /// How many names were made.
    named: usize,
    /// How many calls of the program's own functions were written.
    calls: usize,
    /// The function being rendered.
    frame: Frame,
}

impl Renderer {
    /// Appends an indented line.
    fn line(&mut self, text: &str) {
        for _ in 0..self.indent {
            self.out.push_str("  ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    /// A new name starting with `prefix`.
    fn fresh(&mut self, prefix: &str) -> String {
        self.named = self.named.saturating_add(1);
        format!("{prefix}{}", self.named)
    }

    /// Brings `name` into scope.
    fn declare(&mut self, name: &str, ty: Ty, writers: Writers, effects: Effects) {
        self.vars.push(Var {
            name: name.to_owned(),
            ty,
            writers,
            closure_written: false,
            parameter: false,
            narrowed: false,
            effects,
        });
    }

    /// The names in scope at type `ty`. One a closure writes counts several
    /// times: it can change at any call, which is what passes must notice.
    fn names(&self, ty: Ty) -> Vec<String> {
        self.vars
            .iter()
            .filter(|var| var.ty == ty)
            .filter(|var| {
                !self.frame.argument
                    || (!var.closure_written && matches!(ty, Ty::Num | Ty::Cond | Ty::Text))
            })
            .flat_map(|var| {
                let times = if var.closure_written { 4 } else { 1 };
                std::iter::repeat_n(var.name.clone(), times)
            })
            .collect()
    }

    /// The names of type `ty` of the function being rendered: a closure enters
    /// nothing in a captured record, see
    /// [`crate::known::CAPTURED_RECORD_ENTRY`].
    fn own(&self, ty: Ty) -> Vec<String> {
        self.vars
            .iter()
            .skip(self.frame.outer)
            .filter(|var| var.ty == ty)
            .map(|var| var.name.clone())
            .collect()
    }

    /// A readable place of type `ty`: a variable, or that field of an item.
    fn place(&self, ty: Ty, pick: Pick) -> Option<String> {
        let mut places = self.names(ty);
        let field = match ty {
            Ty::Num => Some("n"),
            Ty::Text => Some("s"),
            Ty::List => Some("xs"),
            Ty::Maybe => Some("o"),
            _ => None,
        };
        if let Some(field) = field {
            places.extend(
                self.names(Ty::Item)
                    .iter()
                    .map(|item| format!("{item}.{field}")),
            );
        }
        choose(&places, pick).cloned()
    }

    /// Notes an effect of the current function; `false` when it is not allowed
    /// here.
    const fn grow(&mut self) -> bool {
        if self.frame.frozen || !self.write() {
            return false;
        }
        self.frame.effects.grows = true;
        true
    }

    /// Notes a change in place; `false` when it is not allowed here: see
    /// [`crate::known::CALLBACK_WRITES_LIST`].
    const fn write(&mut self) -> bool {
        if self.frame.callback {
            return false;
        }
        self.frame.effects.writes = true;
        self.frame.effects.mutates = true;
        true
    }

    /// A closure that may be called here, as `name(` with its argument if it
    /// takes one.
    fn call(&mut self, pick: Pick, argument: &Num) -> Option<String> {
        let nested = self.frame.nested;
        let callable: Vec<Var> = self
            .vars
            .iter()
            .filter(|var| matches!(var.ty, Ty::Thunk | Ty::Function))
            .filter(|var| !(self.frame.frozen && var.effects.grows))
            .filter(|var| !(nested && var.effects.calls))
            .filter(|var| !(self.frame.callback && var.effects.writes))
            .cloned()
            .collect();
        let callee = choose(&callable, pick)?.clone();
        self.calls = self.calls.saturating_add(1);
        self.frame.effects.absorb(callee.effects);
        self.frame.effects.calls = true;
        if callee.ty == Ty::Thunk {
            return Some(format!("{}()", callee.name));
        }
        let outer = self.frame.argument;
        self.frame.argument |= callee.effects.mutates;
        let argument = self.num(argument);
        self.frame.argument = outer;
        Some(format!("{}({argument})", callee.name))
    }

    /// Runs `render` as the body of a function nested here: it sees every
    /// variable, but no loop to break out of. Returns what the body does.
    fn nested<T>(&mut self, returns: bool, render: impl FnOnce(&mut Self) -> T) -> (T, Effects) {
        let saved_vars = self.vars.clone();
        for var in &mut self.vars {
            if var.narrowed {
                var.ty = Ty::Hidden;
            }
        }
        let frame = Frame {
            returns,
            nested: true,
            outer: self.vars.len(),
            ..Frame::default()
        };
        let saved_frame = std::mem::replace(&mut self.frame, frame);
        let result = render(self);
        let effects = self.frame.effects;
        self.frame = saved_frame;
        for (var, saved) in self.vars.iter_mut().zip(saved_vars) {
            var.ty = saved.ty;
        }
        (result, effects)
    }

    /// `xs.method((x) => body)`: `body` is given the parameter's name. The
    /// callback runs here and now, so its effects are this function's.
    fn callback(&mut self, body: impl FnOnce(&mut Self, &str) -> String) -> String {
        let parameter = self.fresh("x");
        let frozen = self.frame.frozen;
        let depth = self.vars.len();
        let (text, effects) = self.nested(true, |renderer| {
            renderer.frame.frozen = frozen;
            renderer.frame.callback = true;
            renderer.declare(&parameter, Ty::Num, Writers::Nobody, Effects::default());
            let text = body(renderer, &parameter);
            renderer.vars.truncate(depth);
            text
        });
        self.frame.effects.absorb(effects);
        format!("({parameter}) => {text}")
    }

    /// A `number` expression.
    fn num(&mut self, number: &Num) -> String {
        match number {
            Num::Const(pick) => constant(&NUMBERS, *pick).to_owned(),
            Num::Var(pick) => self
                .place(Ty::Num, *pick)
                .unwrap_or_else(|| constant(&NUMBERS, *pick).to_owned()),
            Num::Binary(op, left, right) => {
                let left = self.num(left);
                let right = self.num(right);
                binary(*op, &left, &right)
            }
            Num::Unary(op, operand) => {
                const OPS: [&str; 9] = [
                    "-",
                    "Math.floor",
                    "Math.abs",
                    "Math.trunc",
                    "Math.ceil",
                    "Math.round",
                    "Math.sign",
                    "Math.sqrt",
                    "~",
                ];
                format!("({}({}))", constant(&OPS, *op), self.num(operand))
            }
            Num::Choose(test, then, other) => {
                format!(
                    "({} ? {} : {})",
                    self.cond(test),
                    self.num(then),
                    self.num(other)
                )
            }
            Num::Call(pick, argument) => self
                .call(*pick, argument)
                .unwrap_or_else(|| self.num(argument)),
            Num::Helper(pick, argument, list) => {
                let nested = self.frame.nested;
                let callable: Vec<(String, Effects)> = self
                    .helpers
                    .iter()
                    .filter(|(_, effects)| !(self.frame.frozen && effects.grows))
                    .filter(|_| !nested)
                    .cloned()
                    .collect();
                let Some((name, effects)) = choose(&callable, *pick).cloned() else {
                    return self.num(argument);
                };
                self.calls = self.calls.saturating_add(1);
                self.frame.effects.absorb(effects);
                let argument = self.num(argument);
                let list = self.list(list);
                format!("{name}({argument}, {list})")
            }
            Num::Length(pick) => self
                .place(Ty::List, *pick)
                .map_or_else(|| "0".to_owned(), |list| format!("{list}.length")),
            Num::Element(pick, index, fallback) => {
                let fallback = constant(&NUMBERS, *fallback);
                let Some(list) = self.place(Ty::List, *pick) else {
                    return fallback.to_owned();
                };
                let index = match index {
                    Index::Small(at) => (at % 4).to_string(),
                    Index::Var(at) => self.place(Ty::Num, *at).unwrap_or_else(|| "0".to_owned()),
                    Index::Last => format!("{list}.length - 1"),
                };
                format!("({list}[{index}] ?? {fallback})")
            }
            Num::TextLength(text) => format!("({}).length", self.text(text)),
            Num::Or(maybe, fallback) => {
                let Some(maybe) = self.maybe_source(maybe) else {
                    return self.num(fallback);
                };
                format!("({maybe} ?? {})", self.num(fallback))
            }
            Num::Count(pick, key, fallback) => {
                let fallback = constant(&NUMBERS, *fallback);
                choose(&self.names(Ty::Counts), *pick).map_or_else(
                    || fallback.to_owned(),
                    |counts| format!("({counts}[{}] ?? {fallback})", constant(&KEYS, *key)),
                )
            }
        }
    }

    /// A `boolean` expression.
    fn cond(&mut self, cond: &Cond) -> String {
        match cond {
            Cond::Compare(op, left, right) => {
                const OPS: [&str; 6] = ["<", "<=", ">", ">=", "===", "!=="];
                let op = constant(&OPS, *op);
                let mut left = self.num(left);
                let right = self.num(right);
                if op.ends_with("==") {
                    left = widened(&left, &right);
                }
                format!("({left} {op} {right})")
            }
            Cond::Var(pick) => choose(&self.names(Ty::Cond), *pick)
                .cloned()
                .unwrap_or_else(|| "(1 < 2)".to_owned()),
            Cond::Not(operand) => format!("(!{})", self.cond(operand)),
            Cond::Both(and, left, right) => {
                let op = if *and { "&&" } else { "||" };
                format!("({} {op} {})", self.cond(left), self.cond(right))
            }
            // The template keeps two constants from having disjoint literal types.
            Cond::SameText(left, right) => {
                format!("(({} + \"\") === {})", self.text(left), self.text(right))
            }
            Cond::Present(maybe) => self.maybe_source(maybe).map_or_else(
                || "(1 < 2)".to_owned(),
                |maybe| format!("({maybe} !== undefined)"),
            ),
            Cond::HasKey(pick, key) => {
                let mut records = self.names(Ty::Counts);
                records.extend(self.names(Ty::Groups));
                choose(&records, *pick).map_or_else(
                    || "(1 < 2)".to_owned(),
                    |record| format!("Object.hasOwn({record}, {})", constant(&KEYS, *key)),
                )
            }
        }
    }

    /// A `string` expression.
    fn text(&mut self, text: &Text) -> String {
        match text {
            Text::Const(pick) => constant(&TEXTS, *pick).to_owned(),
            Text::Var(pick) => self
                .place(Ty::Text, *pick)
                .unwrap_or_else(|| constant(&TEXTS, *pick).to_owned()),
            Text::Append(start, end) => {
                format!("({} + {})", self.text(start), constant(&TEXTS, *end))
            }
            Text::Template(start, number) => {
                format!("`${{{}}}:${{{}}}`", self.text(start), self.num(number))
            }
            Text::Slice(whole, from, to) => {
                format!("({}).slice({}, {})", self.text(whole), from % 4, to % 8)
            }
            Text::Choose(test, then, other) => {
                format!(
                    "({} ? {} : {})",
                    self.cond(test),
                    self.text(then),
                    self.text(other)
                )
            }
        }
    }

    /// A `number[]` expression.
    fn list(&mut self, list: &List) -> String {
        match list {
            List::Literal(items) => {
                let items: Vec<String> = items.iter().map(|item| self.num(item)).collect();
                format!("[{}]", items.join(", "))
            }
            List::Var(pick) => self
                .place(Ty::List, *pick)
                .unwrap_or_else(|| "[1, 2, 3]".to_owned()),
            List::Extend(pick, last) => {
                let start = self
                    .place(Ty::List, *pick)
                    .map_or_else(String::new, |list| format!("...{list}, "));
                format!("[{start}{}]", self.num(last))
            }
            List::Slice(pick, from) => self.place(Ty::List, *pick).map_or_else(
                || "[]".to_owned(),
                |list| format!("{list}.slice({})", from % 4),
            ),
            List::Map(pick, op, operand) => {
                let Some(list) = self.place(Ty::List, *pick) else {
                    return "[4, 5]".to_owned();
                };
                let body = self.callback(|renderer, item| {
                    let operand = renderer.num(operand);
                    binary(*op, item, &operand)
                });
                format!("{list}.map({body})")
            }
            List::Filter(pick, op, operand) => {
                const OPS: [&str; 4] = ["<", ">=", "!==", "==="];
                let Some(list) = self.place(Ty::List, *pick) else {
                    return "[6]".to_owned();
                };
                let body = self.callback(|renderer, item| {
                    format!("{item} {} {}", constant(&OPS, *op), renderer.num(operand))
                });
                format!("{list}.filter({body})")
            }
            List::Group(pick, key) => choose(&self.names(Ty::Groups), *pick).map_or_else(
                || "[7, 8]".to_owned(),
                |groups| format!("({groups}[{}] ?? [])", constant(&KEYS, *key)),
            ),
        }
    }

    /// An `Item` expression.
    fn item(&mut self, item: &Item) -> String {
        match item {
            Item::Literal(number, text, list) => format!(
                "{{ n: {}, s: {}, xs: {} }}",
                self.num(number),
                self.text(text),
                self.list(list)
            ),
            Item::Var(pick) => choose(&self.names(Ty::Item), *pick)
                .cloned()
                .unwrap_or_else(|| "{ n: 1, s: \"i\", xs: [1] }".to_owned()),
            Item::Spread(pick, number) => {
                let number = self.num(number);
                choose(&self.names(Ty::Item), *pick).map_or_else(
                    || format!("{{ n: {number}, s: \"i\", xs: [] }}"),
                    |item| format!("{{ ...{item}, n: {number} }}"),
                )
            }
        }
    }

    /// A `number | undefined` expression TypeScript does not know to be present
    /// or absent; `None` for one it does.
    fn maybe_source(&mut self, maybe: &Maybe) -> Option<String> {
        match maybe {
            Maybe::Absent | Maybe::Of(_) => None,
            Maybe::Var(pick) => self.place(Ty::Maybe, *pick),
            Maybe::Take(pick, last) => {
                let list = self.place(Ty::List, *pick).filter(|_| self.write())?;
                Some(format!("{list}.{}()", if *last { "pop" } else { "shift" }))
            }
            Maybe::Find(pick, bound) => {
                let list = self.place(Ty::List, *pick)?;
                let body =
                    self.callback(|renderer, item| format!("{item} < {}", renderer.num(bound)));
                Some(format!("{list}.find({body})"))
            }
        }
    }

    /// A `number | undefined` expression.
    fn maybe(&mut self, maybe: &Maybe) -> String {
        match maybe {
            Maybe::Of(number) => self.num(number),
            _ => self
                .maybe_source(maybe)
                .unwrap_or_else(|| "undefined".to_owned()),
        }
    }

    /// An expression and its type.
    fn value(&mut self, value: &Value) -> (String, Ty) {
        match value {
            Value::Num(number) => (self.num(number), Ty::Num),
            Value::Cond(cond) => (self.cond(cond), Ty::Cond),
            Value::Text(text) => (self.text(text), Ty::Text),
            Value::List(list) => (self.list(list), Ty::List),
            Value::Item(item) => (self.item(item), Ty::Item),
            Value::Maybe(maybe) => (self.maybe(maybe), Ty::Maybe),
            Value::Counts => ("{}".to_owned(), Ty::Counts),
            Value::Groups => ("{}".to_owned(), Ty::Groups),
        }
    }

    /// Prints `text`, an expression of type `ty`.
    fn print(&mut self, text: &str, ty: Ty) {
        let shown = match ty {
            Ty::Num | Ty::Cond => text.to_owned(),
            Ty::Text => format!("showText({text})"),
            Ty::List => format!("showList({text})"),
            Ty::Item => format!("showItem({text})"),
            Ty::Maybe => format!("showMaybe({text})"),
            Ty::Counts => format!("showCounts({text})"),
            Ty::Groups => format!("showGroups({text})"),
            Ty::Thunk | Ty::Function | Ty::Hidden => return,
        };
        self.line(&format!("console.log({shown});"));
    }

    /// Prints a variable.
    fn print_var(&mut self, var: &Var) {
        self.print(&var.name, var.ty);
    }

    /// The statements of a block, up to the first that leaves it; `true` when
    /// one does. Variables stay in scope: see [`Self::block`].
    fn statements(&mut self, statements: &[Stmt]) -> bool {
        statements.iter().any(|statement| self.statement(statement))
    }

    /// An indented block and its scope; `true` when nothing after it can run.
    fn block(&mut self, statements: &[Stmt]) -> bool {
        let depth = self.vars.len();
        self.indent = self.indent.saturating_add(1);
        self.frame.blocks = self.frame.blocks.saturating_add(1);
        let left = self.statements(statements);
        self.frame.blocks = self.frame.blocks.saturating_sub(1);
        self.indent = self.indent.saturating_sub(1);
        self.vars.truncate(depth);
        left
    }

    /// [`Self::block`] in braces of its own.
    fn bare_block(&mut self, statements: &[Stmt]) -> bool {
        self.line("{");
        let left = self.block(statements);
        self.line("}");
        left
    }

    /// A top-level function.
    fn helper(&mut self, helper: &Helper) {
        let name = format!("{}h{}", self.entry, self.helpers.len());
        let number = self.fresh("a");
        let list = self.fresh("a");
        self.line(&format!(
            "function {name}({number}: number, {list}: number[]): number {{"
        ));
        self.frame = Frame {
            returns: true,
            ..Frame::default()
        };
        self.declare(&number, Ty::Num, Writers::Anyone, Effects::default());
        // Not assigned: see `crate::known::LIST_PARAMETER_ASSIGNED`.
        self.declare(&list, Ty::List, Writers::Nobody, Effects::default());
        self.function_body(&helper.body, &helper.result);
        self.vars.clear();
        let frame = std::mem::take(&mut self.frame);
        self.line("}");
        self.helpers.push((name, frame.effects));
    }

    /// The statements of a function returning `result`.
    fn function_body(&mut self, body: &[Stmt], result: &Num) {
        self.indent = self.indent.saturating_add(1);
        self.statements(body);
        // Also after a statement that always leaves: `statement` says so of
        // some that TypeScript wants a `return` after.
        if !matches!(body.last(), Some(Stmt::Return(_))) {
            let result = self.num(result);
            self.line(&format!("return {result};"));
        }
        self.indent = self.indent.saturating_sub(1);
    }

    /// The position of a variable of type `ty` that can be assigned.
    fn assignable(&self, ty: Ty, pick: Pick) -> Option<usize> {
        let candidates: Vec<usize> = self
            .vars
            .iter()
            .enumerate()
            .filter(|(index, var)| {
                var.ty == ty
                    && match var.writers {
                        Writers::Nobody => false,
                        Writers::Anyone => true,
                        Writers::Closures => *index < self.frame.outer,
                    }
                    // See `crate::known::PARAMETER_WRITTEN_IN_BLOCK`.
                    && !(var.parameter && *index >= self.frame.outer && self.frame.blocks > 0)
            })
            .map(|(index, _)| index)
            .collect();
        choose(&candidates, pick).copied()
    }

    /// The name of the variable at `index`, about to be assigned.
    fn assigned(&mut self, index: usize) -> String {
        let captured = index < self.frame.outer;
        self.frame.effects.mutates |= captured;
        self.vars.get_mut(index).map_or_else(String::new, |var| {
            var.closure_written |= captured;
            var.name.clone()
        })
    }

    /// A statement; `true` when nothing after it in the block can run, or may
    /// not: TypeScript narrows nothing in unreachable code, so what follows is
    /// left out.
    fn statement(&mut self, statement: &Stmt) -> bool {
        match statement {
            Stmt::Log(value) => {
                let (text, ty) = self.value(value);
                self.print(&text, ty);
            }
            Stmt::Let(writers, value) => {
                let (text, ty) = self.value(value);
                let name = self.fresh("v");
                let keyword = if *writers == Writers::Nobody {
                    "const"
                } else {
                    "let"
                };
                self.line(&format!("{keyword} {name}: {} = {text};", ty.annotation()));
                self.declare(&name, ty, *writers, Effects::default());
            }
            Stmt::Assign(pick, value) => self.assign(*pick, value),
            Stmt::Step(pick, step) => {
                if let Some(index) = self.assignable(Ty::Num, *pick) {
                    let name = self.assigned(index);
                    let by = constant(&NUMBERS, step / 5);
                    self.line(&match step % 5 {
                        0 => format!("{name}++;"),
                        1 => format!("{name}--;"),
                        2 => format!("{name} += {by};"),
                        3 => format!("{name} -= {by};"),
                        _ => format!("{name} *= {by};"),
                    });
                }
            }
            Stmt::Push(pick, indexed, value) => self.push(*pick, *indexed, value),
            Stmt::SetElement(pick, at, value) => {
                let value = self.num(value);
                let Some(list) = self.place(Ty::List, *pick).filter(|_| self.write()) else {
                    self.print(&value, Ty::Num);
                    return false;
                };
                let name = self.fresh("v");
                let at = at % 4;
                self.line(&format!("const {name}: number = {value};"));
                self.line(&format!(
                    "if ({at} < {list}.length) {{ {list}[{at}] = {name}; }}"
                ));
                self.declare(&name, Ty::Num, Writers::Nobody, Effects::default());
            }
            Stmt::Reverse(pick) => {
                if let Some(list) = self.place(Ty::List, *pick).filter(|_| self.write()) {
                    self.line(&format!("{list}.reverse();"));
                }
            }
            Stmt::SetField(pick, field) => self.set_field(*pick, field),
            Stmt::Count(pick, key, by) => {
                let by = self.num(by);
                let key = constant(&KEYS, *key);
                match choose(&self.own(Ty::Counts), *pick) {
                    Some(counts) if self.write() => {
                        self.line(&format!("{counts}[{key}] = ({counts}[{key}] ?? 0) + {by};"));
                    }
                    _ => self.print(&by, Ty::Num),
                }
            }
            Stmt::Group(pick, key, seeded, value) => {
                let value = self.num(value);
                let key = constant(&KEYS, *key);
                match choose(&self.own(Ty::Groups), *pick) {
                    Some(groups) if self.grow() => {
                        if *seeded {
                            self.line(&format!(
                                "if (!Object.hasOwn({groups}, {key})) {{ {groups}[{key}] = []; }}"
                            ));
                            self.line(&format!("{groups}[{key}].push({value});"));
                        } else {
                            self.line(&format!("({groups}[{key}] ??= []).push({value});"));
                        }
                    }
                    _ => self.print(&value, Ty::Num),
                }
            }
            Stmt::If(test, then, other) => return self.branch(test, then, other),
            Stmt::IfPresent(pick, body) => return self.if_present(*pick, body),
            Stmt::Loop(labelled, head, body) => return self.looped(*labelled, head, body),
            Stmt::Break(outer) => return self.jump("break", *outer),
            Stmt::Continue(outer) => return self.jump("continue", *outer),
            Stmt::Return(value) => {
                if self.frame.returns {
                    let value = self.num(value);
                    self.line(&format!("return {value};"));
                } else {
                    self.line("return;");
                }
                return true;
            }
            Stmt::Throw(message) => {
                let message = self.text(message);
                self.line(&format!("throw new Error({message});"));
                return true;
            }
            Stmt::Try(body, handler, last) => {
                let before = self.clone();
                self.line("try {");
                // See `crate::known::CATCH_THROWS_FOR_NOTHING`.
                if self.frame.nested {
                    self.indent = self.indent.saturating_add(1);
                    self.line("console.log(\"try\");");
                    self.indent = self.indent.saturating_sub(1);
                }
                let mut left = self.block(body);
                self.line("} catch (error) {");
                self.indent = self.indent.saturating_add(1);
                self.line("console.log(\"caught \" + reason(error));");
                self.indent = self.indent.saturating_sub(1);
                left &= self.block(handler);
                if let Some(last) = last {
                    self.line("} finally {");
                    let last_left = self.block(last);
                    // See `crate::known::FINALLY_RETURNS`.
                    if last_left && self.frame.nested {
                        *self = before;
                        let without = Stmt::Try(body.clone(), handler.clone(), None);
                        return self.statement(&without);
                    }
                    left |= last_left;
                }
                self.line("}");
                return left;
            }
            Stmt::Closure(parameter, body, result) => self.closure(*parameter, body, result),
            Stmt::Run(pick, argument) => {
                let call = self
                    .call(*pick, argument)
                    .unwrap_or_else(|| self.num(argument));
                self.line(&format!("console.log({call});"));
            }
        }
        false
    }

    /// An `if`. When one of two arms leaves, that one is tested alone and the
    /// other follows it: see [`crate::known::ARM_LEAVES_BEFORE_LOOP`].
    fn branch(&mut self, test: &Cond, then: &[Stmt], other: &[Stmt]) -> bool {
        let before = self.clone();
        let text = self.cond(test);
        self.line(&format!("if ({text}) {{"));
        let then_left = self.block(then);
        if other.is_empty() {
            self.line("}");
            return false;
        }
        self.line("} else {");
        let other_left = self.block(other);
        self.line("}");
        if then_left == other_left {
            return then_left;
        }
        *self = before;
        if then_left {
            self.branch(test, then, &[]);
            self.bare_block(other);
        } else {
            self.branch(&Cond::Not(Box::new(test.clone())), other, &[]);
            self.bare_block(then);
        }
        false
    }

    /// An assignment to a variable.
    fn assign(&mut self, pick: Pick, value: &Value) {
        let (text, ty) = self.value(value);
        let replaces_list = matches!(ty, Ty::List | Ty::Item);
        match self.assignable(ty, pick) {
            Some(index) if !replaces_list || self.grow() => {
                let name = self.assigned(index);
                self.line(&format!("{name} = {text};"));
            }
            _ => self.print(&text, ty),
        }
    }

    /// An append to a list.
    fn push(&mut self, pick: Pick, indexed: bool, value: &Num) {
        let value = self.num(value);
        match self.place(Ty::List, pick) {
            Some(list) if self.grow() => {
                if indexed {
                    let name = self.fresh("v");
                    self.line(&format!("const {name}: number = {value};"));
                    self.line(&format!("{list}[{list}.length] = {name};"));
                    self.declare(&name, Ty::Num, Writers::Nobody, Effects::default());
                } else {
                    self.line(&format!("{list}.push({value});"));
                }
            }
            _ => self.print(&value, Ty::Num),
        }
    }

    /// An assignment to a field.
    fn set_field(&mut self, pick: Pick, field: &Field) {
        let (name, text, ty) = match field {
            Field::Number(number) => ("n", self.num(number), Ty::Num),
            Field::Text(text) => ("s", self.text(text), Ty::Text),
            Field::List(list) => ("xs", self.list(list), Ty::List),
            Field::Optional(maybe) => ("o", self.maybe(maybe), Ty::Maybe),
        };
        match choose(&self.names(Ty::Item), pick) {
            Some(item) if self.write() && (ty != Ty::List || self.grow()) => {
                // See `crate::known::FIELD_FROM_ALIAS`.
                let reads = self.names(Ty::Item).iter().any(|item| text.contains(item));
                let text = if reads || text.contains('(') {
                    let value = self.fresh("v");
                    self.line(&format!("const {value}: {} = {text};", ty.annotation()));
                    value
                } else {
                    text
                };
                self.line(&format!("{item}.{name} = {text};"));
            }
            _ => self.print(&text, ty),
        }
    }

    /// `break` or `continue`; nothing outside a loop.
    fn jump(&mut self, keyword: &str, outer: bool) -> bool {
        if self.frame.loops.is_empty() {
            return false;
        }
        let label = self.frame.loops.iter().flatten().next().filter(|_| outer);
        let target = label.map_or_else(String::new, |label| format!(" {label}"));
        self.line(&format!("{keyword}{target};"));
        true
    }

    /// A test that an optional is present, around a block that reads it as a
    /// number. An optional a closure writes stays as it is: TypeScript trusts
    /// the test across a call that undoes it.
    fn if_present(&mut self, pick: Pick, body: &[Stmt]) -> bool {
        let candidates: Vec<usize> = self
            .vars
            .iter()
            .enumerate()
            .filter(|(_, var)| var.ty == Ty::Maybe && !var.closure_written)
            .map(|(index, _)| index)
            .collect();
        let Some((index, var)) = choose(&candidates, pick)
            .and_then(|index| Some((*index, self.vars.get(*index)?.clone())))
        else {
            return self.bare_block(body);
        };
        self.line(&format!("if ({} !== undefined) {{", var.name));
        if let Some(slot) = self.vars.get_mut(index) {
            *slot = Var {
                ty: Ty::Num,
                writers: Writers::Nobody,
                narrowed: var.writers != Writers::Nobody,
                ..var.clone()
            };
        }
        self.block(body);
        if let Some(slot) = self.vars.get_mut(index) {
            *slot = var;
        }
        self.line("}");
        false
    }

    /// A loop, or its body as a plain block when loops are nested enough.
    fn looped(&mut self, labelled: bool, head: &Head, body: &[Stmt]) -> bool {
        let most = if self.frame.nested { 1 } else { 2 };
        if self.frame.loops.len() >= most {
            return self.bare_block(body);
        }
        // See `crate::known::DO_CONTINUES`.
        if let Head::Do(test, fuel) = head
            && continues(body)
        {
            return self.looped(labelled, &Head::While(test.clone(), *fuel), body);
        }
        let depth = self.vars.len();
        let label = labelled.then(|| self.fresh("l"));
        let prefix = label
            .as_ref()
            .map_or_else(String::new, |label| format!("{label}: "));
        let counter = self.fresh("i");
        let mut walks = false;
        let (open, first, close) = match head {
            Head::Up(shape) => {
                let bound = (shape & 3).saturating_add(1);
                let test = if shape & 4 == 0 { "<" } else { "<=" };
                let step = if shape & 8 == 0 { "++" } else { " += 2" };
                let head = format!(
                    "for (let {counter} = 0; {counter} {test} {bound}; {counter}{step}) {{"
                );
                (head, None, "}".to_owned())
            }
            Head::Down(shape) => {
                let start = (shape & 3).saturating_add(1);
                let test = if shape & 4 == 0 { "> 0" } else { ">= 0" };
                let head =
                    format!("for (let {counter} = {start}; {counter} {test}; {counter}--) {{");
                (head, None, "}".to_owned())
            }
            Head::OverLength(pick) => {
                let list = self.place(Ty::List, *pick);
                walks = list.is_some();
                let bound = list.map_or_else(|| "2".to_owned(), |list| format!("{list}.length"));
                let head = format!("for (let {counter} = 0; {counter} < {bound}; {counter}++) {{");
                (head, None, "}".to_owned())
            }
            Head::Of(pick) => {
                let list = self.place(Ty::List, *pick);
                walks = list.is_some();
                let list = list.unwrap_or_else(|| "[1, 2]".to_owned());
                (
                    format!("for (const {counter} of {list}) {{"),
                    None,
                    "}".to_owned(),
                )
            }
            Head::While(test, fuel) | Head::Do(test, fuel) => {
                let calls = self.calls;
                let test = self.cond(test);
                let fuel = (fuel & 3).saturating_add(1);
                self.line(&format!("let {counter}: number = 0;"));
                // See `crate::known::LOOP_TEST_BRANCHES` and `LOOP_TEST_CALLS`.
                let branches =
                    calls != self.calls || test.contains("&&") || test.contains(['|', '?']);
                let mut step = Some(format!("{counter}++;"));
                let test = if branches {
                    step = Some(format!("{counter}++; if (!{test}) {{ break; }}"));
                    format!("while ({counter} < {fuel})")
                } else {
                    format!("while ({test} && {counter} < {fuel})")
                };
                if matches!(head, Head::Do(..)) {
                    ("do {".to_owned(), step, format!("}} {test};"))
                } else {
                    (format!("{test} {{"), step, "}".to_owned())
                }
            }
        };
        self.line(&format!("{prefix}{open}"));
        if let Some(first) = first {
            self.indent = self.indent.saturating_add(1);
            self.line(&first);
            self.indent = self.indent.saturating_sub(1);
        }
        self.declare(&counter, Ty::Num, Writers::Nobody, Effects::default());
        let frozen = self.frame.frozen;
        self.frame.frozen |= walks;
        self.frame.loops.push(label);
        let left = self.block(body);
        self.frame.loops.pop();
        self.frame.frozen = frozen;
        self.vars.truncate(depth);
        self.line(&close);
        left && matches!(head, Head::Do(..))
    }

    /// A closure bound to a `const`.
    fn closure(&mut self, parameter: bool, body: &[Stmt], result: &Num) {
        let name = self.fresh("f");
        let argument = parameter.then(|| self.fresh("a"));
        let signature = argument
            .as_ref()
            .map_or_else(String::new, |argument| format!("{argument}: number"));
        self.line(&format!("const {name} = ({signature}): number => {{"));
        let depth = self.vars.len();
        let ((), effects) = self.nested(true, |renderer| {
            if let Some(argument) = &argument {
                renderer.declare(argument, Ty::Num, Writers::Anyone, Effects::default());
                if let Some(var) = renderer.vars.last_mut() {
                    var.parameter = true;
                }
            }
            renderer.function_body(body, result);
            renderer.vars.truncate(depth);
        });
        self.line("};");
        let ty = if parameter { Ty::Function } else { Ty::Thunk };
        self.declare(&name, ty, Writers::Nobody, effects);
    }
}

/// `left op right`.
fn binary(op: Pick, left: &str, right: &str) -> String {
    const OPS: [&str; 13] = [
        "+", "-", "*", "/", "%", "|", "&", "^", "<<", ">>", ">>>", "Math.min", "Math.max",
    ];
    let op = constant(&OPS, op);
    if op.starts_with("Math") {
        format!("{op}({left}, {right})")
    } else {
        format!("({left} {op} {right})")
    }
}
