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
//! * a value of the union type is read only at the arms it can be of: the
//!   renderer follows the narrowing of the type checker, and where it does not
//!   know the answer it reads no field;
//! * a write to an element stays within the list or appends exactly at its
//!   length: beyond it Smelt differs from JavaScript by decision;
//! * the values a type checker would call constant (`1 === 2`, `undefined ?? 1`)
//!   are not written where it rejects them.

use std::fmt::Write as _;

use crate::program::{
    Cond, Field, Fields, Head, Held, Helper, Index, Item, List, Looked, Many, Maybe, Num, One,
    Pick, Program, Shape, Stmt, Text, Value, Walked, Writers,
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
    /// The nested record of a union's field.
    Part,
    /// A field of a union whose type differs between the arms.
    Mixed,
    /// The program's union.
    Shape,
    /// A list of elements that are not numbers.
    Many(Elem),
    /// The answer of a test of a union value's literal field, kept in a `const`.
    Flag,
    /// `() => number`.
    Thunk,
    /// `(a: number) => number`.
    Function,
    /// A narrowed `let`, which a closure sees at its declared type.
    Hidden,
}

/// The element type of a list of [`Many`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Elem {
    /// `string`.
    Text,
    /// `Item`.
    Item,
    /// The program's union.
    Shape,
}

impl Elem {
    /// The type of an element.
    const fn ty(self) -> Ty {
        match self {
            Self::Text => Ty::Text,
            Self::Item => Ty::Item,
            Self::Shape => Ty::Shape,
        }
    }
}

/// The type of a union's field in one arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldKind {
    /// `number`.
    Num,
    /// `number[]`.
    List,
    /// `Part`, a nested record.
    Part,
    /// `Inner`, a union itself.
    Inner,
    /// `string`.
    Text,
    /// An optional `number`.
    Maybe,
}

impl FieldKind {
    /// Every kind.
    const ALL: [Self; 6] = [
        Self::Num,
        Self::List,
        Self::Part,
        Self::Inner,
        Self::Text,
        Self::Maybe,
    ];

    /// Its declaration in a record, and the function of the prelude that shows it.
    const fn spelled(self) -> (&'static str, &'static str) {
        match self {
            Self::Num => (": number", "showNumber"),
            Self::List => (": number[]", "showList"),
            Self::Part => (": Part", "showPart"),
            Self::Inner => (": Inner", "showInner"),
            Self::Text => (": string", "showText"),
            Self::Maybe => ("?: number", "showMaybe"),
        }
    }

    /// The type of a read that finds this kind in every arm.
    const fn ty(self) -> Ty {
        match self {
            Self::Num => Ty::Num,
            Self::List => Ty::List,
            Self::Part => Ty::Part,
            Self::Inner => Ty::Mixed,
            Self::Text => Ty::Text,
            Self::Maybe => Ty::Maybe,
        }
    }
}

/// The fields of each arm of a union: the kind of the field at each position,
/// `None` where the arm has none.
type Arms = Vec<Vec<Option<FieldKind>>>;

/// The literals that tell the arms apart.
const ARMS: [&str; 4] = ["a", "b", "c", "d"];

/// The arms `picks` stand for. An arm mostly has the first arm's kind at a
/// position, sometimes another, sometimes no such field.
fn arms(picks: &[Vec<Pick>]) -> Arms {
    let kind = |pick: Pick| choose(&FieldKind::ALL, pick).copied();
    let first = picks.first().map_or(&[][..], Vec::as_slice);
    let mut arms: Arms = vec![first.iter().map(|pick| kind(*pick)).collect()];
    for arm in picks.iter().skip(1).take(ARMS.len().saturating_sub(1)) {
        let fields = arm.iter().enumerate().map(|(at, pick)| match pick % 8 {
            0..=4 => first.get(at).and_then(|pick| kind(*pick)),
            5 | 6 => kind(pick / 8),
            _ => None,
        });
        arms.push(fields.collect());
    }
    arms
}

impl Ty {
    /// The annotation of a variable that is not a closure, nor of the union.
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
            Self::Part => "Part",
            Self::Many(Elem::Text) => "string[]",
            Self::Many(Elem::Item) => "Item[]",
            Self::Many(Elem::Shape)
            | Self::Shape
            | Self::Mixed
            | Self::Flag
            | Self::Thunk
            | Self::Function
            | Self::Hidden => "never",
        }
    }
}

/// What running a function can do, beyond computing its result.
#[derive(Debug, Clone, Copy, Default)]
struct Effects {
    /// It can grow a list, or replace the list a variable or field holds.
    grows: bool,
    /// It calls a closure.
    calls: bool,
}

impl Effects {
    /// Adds what a callee does.
    const fn absorb(&mut self, callee: Self) {
        self.grows |= callee.grows;
        self.calls |= callee.calls;
    }
}

/// Why a variable is known to hold a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Presence {
    /// Its type has no `undefined`.
    Declared,
    /// By a test for `undefined`.
    Tested,
}

/// A variable in scope.
#[derive(Debug, Clone)]
struct Var {
    /// For a union value, the arms the type checker narrowed it to, one bit
    /// each; none when that is not known, and then no field of it is read. For a
    /// [`Ty::Flag`], the arms of `about` for which it is true.
    arms: u8,
    /// The union value a flag is about.
    about: Option<String>,
    /// Who may assign it and its arms, before a way out of the block narrowed it
    /// for the rest of the block.
    before: Option<Writers>,
    /// Whether it counts a loop, so it is a whole number from 0.
    counter: bool,
    /// Its name.
    name: String,
    /// Its type here.
    ty: Ty,
    /// Who may assign it.
    writers: Writers,
    /// Whether a closure assigns it, so a test of it proves nothing later.
    closure_written: bool,
    /// Whether it is a `let` read at a narrowed type.
    narrowed: bool,
    /// Why it is known to hold a value.
    presence: Presence,
    /// For a closure, what calling it can do.
    effects: Effects,
}

/// The function being rendered.
#[derive(Debug, Clone, Default)]
struct Frame {
    /// The labels of the enclosing loops, outermost first.
    loops: Vec<Option<String>>,
    /// How many loops enclosed the innermost `switch`: a `break` with no label
    /// and no loop further in would leave the `switch`.
    switched: Option<usize>,
    /// Whether an enclosing loop walks a list, so none may grow.
    frozen: bool,
    /// Whether `return` carries a number.
    returns: bool,
    /// Whether this is a closure's body rather than a top-level function's.
    nested: bool,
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
    let mut out = String::new();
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
    with_prelude(out)
}

/// `text` after the declarations of [`PRELUDE`] it needs: each one names only
/// those above it.
fn with_prelude(mut text: String) -> String {
    let mut lines: Vec<&str> = PRELUDE.split_inclusive('\n').collect();
    while let Some(start) = lines.iter().rposition(|line| !line.starts_with([' ', '}'])) {
        let declaration = lines.split_off(start).concat();
        let mut words = declaration.split(|ch: char| !ch.is_ascii_alphanumeric());
        if words.nth(1).is_some_and(|name| text.contains(name)) {
            text.insert_str(0, &declaration);
        }
    }
    text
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
        frame: Frame::default(),
        union: if program.union.is_empty() {
            Vec::new()
        } else {
            arms(&program.union)
        },
        jumped: false,
    };
    renderer.union_type();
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

/// The statement that writes `map`, the one of `looked`: in place, by a function
/// that is given it, by a callback or by a closure.
fn map_write(map: &str, looked: &Looked, how: Pick) -> String {
    let key = looked_key(looked);
    let write = match how.div_euclid(5) % 3 {
        0 => format!("{map}.delete({key})"),
        1 => format!("{map}.clear()"),
        // A value that is there, since an empty `Map` has none to give.
        _ => format!("for (const other of [...{map}.values()]) {{ {map}.set({key}, other); }}"),
    };
    match how % 5 {
        0 | 1 => format!("cutKey({map}, {key});"),
        2 => format!("[1].forEach(() => {{ {write}; }});"),
        3 => format!("(() => {{ {write}; }})();"),
        _ => format!("{write};"),
    }
}

/// The key that `looked` looks up: one with no value once in eight.
fn looked_key(looked: &Looked) -> &'static str {
    let keys = looked.values.len();
    let known = KEYS.get(..keys).filter(|_| looked.key % 8 != 7);
    let beyond = KEYS.get(keys..).unwrap_or_default();
    constant(known.unwrap_or(beyond), looked.key)
}

/// Whether `text` is a variable or a field of one.
fn is_place(text: &str) -> bool {
    text.starts_with(|ch: char| ch.is_ascii_lowercase())
        && text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '.')
}

/// `left`, a `number` compared with `right`, at type `number`: TypeScript
/// refuses `===` between constants it knows to differ, and takes a variable
/// found equal to a constant for that constant. Zero changes no comparison.
fn widened(left: &str, right: &str) -> String {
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
    /// The function being rendered.
    frame: Frame,
    /// The arms of the program's union; empty when it has none.
    union: Arms,
    /// Whether the last block that left did so by a `return`, `throw`, `break` or
    /// `continue` at its own end.
    jumped: bool,
}

impl Renderer {
    /// The union type, and the functions that take one: one that shows it, one
    /// that gives it back at its declared type, and one that writes into it.
    fn union_type(&mut self) {
        if self.union.is_empty() {
            return;
        }
        let entry = self.entry.clone();
        let (mut types, mut names, mut show, mut write) =
            (String::new(), Vec::new(), String::new(), String::new());
        for (tag, arm) in ARMS.iter().zip(&self.union) {
            let name = format!("{entry}{}", tag.to_uppercase());
            let _ = write!(types, "interface {name} {{ kind: \"{tag}\"");
            let _ = write!(show, "  if (value.kind === \"{tag}\") {{ return \"{tag}\"");
            let _ = write!(write, "  if (value.kind === \"{tag}\") {{");
            for (at, kind) in arm.iter().enumerate() {
                let Some(kind) = kind else { continue };
                let (declared, shown) = kind.spelled();
                let _ = write!(types, "; f{at}{declared}");
                let _ = write!(show, " + {shown}(value.f{at})");
                match kind {
                    FieldKind::Num => {
                        let _ = write!(write, " value.f{at} = by;");
                    }
                    FieldKind::Part => {
                        let _ = write!(write, " value.f{at}.n += by;");
                    }
                    FieldKind::Maybe => {
                        let _ = write!(write, " value.f{at} = undefined;");
                    }
                    FieldKind::List | FieldKind::Inner | FieldKind::Text => {}
                }
            }
            types.push_str(" }\n");
            show.push_str("; }\n");
            write.push_str(" }\n");
            names.push(name);
        }
        let union = self.union_name();
        let _ = write!(
            self.out,
            "{types}type {union} = {};\n\
             function {entry}show(value: {union}): string {{\n{show}  return \"none\";\n}}\n\
             function {entry}same(value: {union}): {union} {{ return value; }}\n\
             function {entry}write(value: {union}, by: number): void {{\n{write}}}\n\
             function {entry}cut(values: {union}[]): void {{ values.splice(0, 1); }}\n\
             function {entry}all(values: {union}[]): string {{ \
             return values.map((value) => {entry}show(value)).join(\"|\"); }}\n",
            names.join(" | ")
        );
    }

    /// The name of the program's union type.
    fn union_name(&self) -> String {
        format!("{}U", self.entry)
    }

    /// The annotation of a variable of type `ty`.
    fn annotation(&self, ty: Ty) -> String {
        match ty {
            Ty::Shape => self.union_name(),
            Ty::Many(Elem::Shape) => format!("{}[]", self.union_name()),
            _ => ty.annotation().to_owned(),
        }
    }

    /// Every arm of the union, one bit each.
    fn every_arm(&self) -> u8 {
        (0..self.union.len()).fold(0, |all, at| all | 1 << at)
    }

    /// The fields every arm in `arms` has: the name, and the type of a read.
    fn common_fields(&self, arms: u8) -> Vec<(String, Ty)> {
        let mut possible = self
            .union
            .iter()
            .enumerate()
            .filter(|(at, _)| arms >> at & 1 == 1)
            .map(|(_, arm)| arm);
        let Some(first) = possible.next() else {
            return Vec::new();
        };
        let others: Vec<_> = possible.collect();
        let mut fields = Vec::new();
        for (at, kind) in first.iter().enumerate() {
            let Some(kind) = *kind else { continue };
            let elsewhere: Option<Vec<FieldKind>> = others
                .iter()
                .map(|arm| arm.get(at).copied().flatten())
                .collect();
            let Some(elsewhere) = elsewhere else { continue };
            let ty = if elsewhere.iter().all(|other| *other == kind) {
                kind.ty()
            } else {
                Ty::Mixed
            };
            fields.push((format!("f{at}"), ty));
        }
        fields
    }

    /// The readable places of type `ty` inside another value: a field of an item,
    /// of a union value whose arms all have it, or of a nested record.
    fn field_places(&self, ty: Ty) -> Vec<String> {
        let field = match ty {
            Ty::Num => Some("n"),
            Ty::Text => Some("s"),
            Ty::List => Some("xs"),
            Ty::Maybe => Some("o"),
            _ => None,
        };
        let mut places: Vec<String> = field
            .iter()
            .flat_map(|field| {
                let items = self.names(Ty::Item).into_iter();
                items.map(move |item| format!("{item}.{field}"))
            })
            .collect();
        let mut parts = self.names(Ty::Part);
        for var in self.vars.iter().filter(|var| var.ty == Ty::Shape) {
            for (field, kind) in self.common_fields(var.arms) {
                let place = format!("{}.{field}", var.name);
                if kind == Ty::Part {
                    parts.push(place.clone());
                }
                if kind == ty {
                    places.push(place);
                }
            }
        }
        if let Some(field) = field.filter(|_| matches!(ty, Ty::Num | Ty::List)) {
            places.extend(parts.iter().map(|part| format!("{part}.{field}")));
        }
        places
    }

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
            narrowed: false,
            presence: Presence::Declared,
            effects,
            arms: if ty == Ty::Shape { self.every_arm() } else { 0 },
            about: None,
            before: None,
            counter: false,
        });
    }

    /// The variable declared last.
    fn latest(&mut self, change: impl FnOnce(&mut Var)) {
        if let Some(var) = self.vars.last_mut() {
            change(var);
        }
    }

    /// The names in scope at type `ty`. One a closure writes counts several
    /// times: it can change at any call, which is what passes must notice.
    fn names(&self, ty: Ty) -> Vec<String> {
        self.vars
            .iter()
            .filter(|var| var.ty == ty)
            .flat_map(|var| {
                let times = if var.closure_written { 4 } else { 1 };
                std::iter::repeat_n(var.name.clone(), times)
            })
            .collect()
    }

    /// A readable place of type `ty`: a variable, or that field of an item.
    fn place(&self, ty: Ty, pick: Pick) -> Option<String> {
        let mut places = self.names(ty);
        places.extend(self.field_places(ty));
        choose(&places, pick).cloned()
    }

    /// Notes that the current function grows a list; `false` when it may not
    /// here.
    const fn grow(&mut self) -> bool {
        if self.frame.frozen {
            return false;
        }
        self.frame.effects.grows = true;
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
            .cloned()
            .collect();
        let callee = choose(&callable, pick)?.clone();
        self.frame.effects.absorb(callee.effects);
        self.frame.effects.calls = true;
        if callee.ty == Ty::Thunk {
            return Some(format!("{}()", callee.name));
        }
        let argument = self.num(argument);
        Some(format!("{}({argument})", callee.name))
    }

    /// Runs `render` as the body of a function nested here: it sees every
    /// variable, but no loop to break out of. Returns what the body does.
    fn nested<T>(&mut self, returns: bool, render: impl FnOnce(&mut Self) -> T) -> (T, Effects) {
        let saved_vars = self.vars.clone();
        for var in &mut self.vars {
            // The checker may or may not still narrow a `let` in there.
            if var.ty == Ty::Shape && (var.narrowed || var.before.is_some()) {
                var.arms = 0;
            } else if var.narrowed {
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
            *var = Var {
                closure_written: var.closure_written,
                ..saved
            };
        }
        (result, effects)
    }

    /// `xs.method((x) => body)`: `body` is given the parameter's name. The
    /// callback runs here and now, so its effects are this function's. It grows
    /// a list only where it runs once: each walk can multiply the list's length.
    fn callback(&mut self, body: impl FnOnce(&mut Self, &str) -> String) -> String {
        let parameter = self.fresh("x");
        let once = !self.frame.nested && !self.frame.returns && self.frame.loops.is_empty();
        let frozen = self.frame.frozen || !once;
        let depth = self.vars.len();
        let (text, effects) = self.nested(true, |renderer| {
            renderer.frame.frozen = frozen;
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
                format!("({})", infix(&left, op, &right))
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
                    infix(item, constant(&OPS, *op), &renderer.num(operand))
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
                let list = self.place(Ty::List, *pick)?;
                Some(format!("{list}.{}()", if *last { "pop" } else { "shift" }))
            }
            Maybe::Find(pick, bound) => {
                let list = self.place(Ty::List, *pick)?;
                let body = self.callback(|renderer, item| infix(item, "<", &renderer.num(bound)));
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
            Value::Shape(shape) => {
                let (text, arms) = self.shape(shape);
                (self.at_declared_type(text, arms), Ty::Shape)
            }
            Value::Field(pick) => {
                let fields: Vec<(String, Ty)> = self
                    .vars
                    .iter()
                    .filter(|var| var.ty == Ty::Shape)
                    .flat_map(|var| {
                        let fields = self.common_fields(var.arms).into_iter();
                        fields.map(|(field, ty)| (format!("{}.{field}", var.name), ty))
                    })
                    .collect();
                choose(&fields, *pick)
                    .cloned()
                    .unwrap_or_else(|| (constant(&NUMBERS, *pick).to_owned(), Ty::Num))
            }
            Value::Many(many) => self.many(many),
            Value::Counts => ("{}".to_owned(), Ty::Counts),
            Value::Groups => ("{}".to_owned(), Ty::Groups),
        }
    }

    /// `text`, a union value the checker knows to be of `arms`, at its declared
    /// type: assigned as it is, it would narrow the variable.
    fn at_declared_type(&self, text: String, arms: u8) -> String {
        if arms == self.every_arm() {
            text
        } else {
            format!("{}same({text})", self.entry)
        }
    }

    /// An expression of the union, and the arms the checker knows it to be of.
    fn shape(&mut self, shape: &Shape) -> (String, u8) {
        match shape {
            Shape::Var(pick) => {
                let shapes: Vec<(String, u8)> = self
                    .vars
                    .iter()
                    .filter(|var| var.ty == Ty::Shape)
                    .map(|var| (var.name.clone(), var.arms))
                    .collect();
                choose(&shapes, *pick).cloned().unwrap_or_else(|| {
                    let simplest = Fields {
                        number: Num::Const(1),
                        text: Text::Const(1),
                        list: List::Literal(vec![Num::Const(1)]),
                        maybe: Maybe::Absent,
                        inner: 0,
                    };
                    self.shape(&Shape::Literal(0, Box::new(simplest)))
                })
            }
            Shape::Literal(pick, fields) => {
                let at = usize::from(*pick)
                    .checked_rem(self.union.len())
                    .unwrap_or_default();
                let tag = ARMS.get(at).copied().unwrap_or_default();
                let mut text = format!("{{ kind: \"{tag}\"");
                for (field, kind) in self.union.get(at).cloned().iter().flatten().enumerate() {
                    let Some(kind) = kind else { continue };
                    let value = match kind {
                        FieldKind::Num => self.num(&fields.number),
                        FieldKind::List => self.list(&fields.list),
                        FieldKind::Part => format!(
                            "{{ n: {}, xs: {} }}",
                            self.num(&fields.number),
                            self.list(&fields.list)
                        ),
                        FieldKind::Inner if fields.inner % 2 == 0 => {
                            format!("{{ tag: \"x\", n: {} }}", self.num(&fields.number))
                        }
                        FieldKind::Inner => {
                            format!("{{ tag: \"y\", xs: {} }}", self.list(&fields.list))
                        }
                        FieldKind::Text => self.text(&fields.text),
                        FieldKind::Maybe => self.maybe(&fields.maybe),
                    };
                    let _ = write!(text, ", f{field}: {value}");
                }
                text.push_str(" }");
                (text, 1 << at)
            }
            Shape::Choose(test, then, other) => {
                let test = self.cond(test);
                let (then, left) = self.shape(then);
                let (other, right) = self.shape(other);
                let arms = if left == 0 || right == 0 {
                    0
                } else {
                    left | right
                };
                (format!("({test} ? {then} : {other})"), arms)
            }
        }
    }

    /// An element for a list of `elem`.
    fn one(&mut self, one: &One, elem: Elem) -> String {
        match elem {
            Elem::Text => self.text(&one.text),
            Elem::Item => self.item(&one.item),
            Elem::Shape => self.shape(&one.shape).0,
        }
    }

    /// The element type that `pick` stands for.
    fn elem(&self, pick: Pick) -> Elem {
        const ELEMS: [Elem; 3] = [Elem::Item, Elem::Shape, Elem::Text];
        choose(&ELEMS, pick)
            .copied()
            .filter(|elem| *elem != Elem::Shape || !self.union.is_empty())
            .unwrap_or(Elem::Item)
    }

    /// The lists in scope whose elements are not numbers.
    fn lists_of_many(&self) -> Vec<(String, Elem)> {
        let listed = |var: &Var| match var.ty {
            Ty::Many(elem) => Some((var.name.clone(), elem)),
            _ => None,
        };
        self.vars.iter().filter_map(listed).collect()
    }

    /// A list whose elements are not numbers, and its type.
    fn many(&mut self, many: &Many) -> (String, Ty) {
        match many {
            Many::Literal(pick, items) => {
                let elem = self.elem(*pick);
                let items: Vec<String> = items.iter().map(|one| self.one(one, elem)).collect();
                (format!("[{}]", items.join(", ")), Ty::Many(elem))
            }
            Many::Var(pick) | Many::Copy(pick) => {
                let Some((list, elem)) = choose(&self.lists_of_many(), *pick).cloned() else {
                    return ("[\"a\", \"b\"]".to_owned(), Ty::Many(Elem::Text));
                };
                let copied = matches!(many, Many::Copy(_));
                let copy = if copied { ".slice()" } else { "" };
                (format!("{list}{copy}"), Ty::Many(elem))
            }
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
            Ty::Part => format!("showPart({text})"),
            Ty::Mixed => format!("showAny({text})"),
            Ty::Shape => format!("{}show({text})", self.entry),
            Ty::Many(Elem::Text) => format!("showTexts({text})"),
            Ty::Many(Elem::Item) => format!("showItems({text})"),
            Ty::Many(Elem::Shape) => format!("{}all({text})", self.entry),
            Ty::Flag | Ty::Thunk | Ty::Function | Ty::Hidden => return,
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
        let left = statements
            .iter()
            .find(|statement| self.statement(statement));
        if let Some(left) = left {
            self.jumped = matches!(
                left,
                Stmt::Return(_) | Stmt::Throw(_) | Stmt::Break(_) | Stmt::Continue(_)
            );
        }
        left.is_some()
    }

    /// An indented block and its scope; `true` when nothing after it can run.
    fn block(&mut self, statements: &[Stmt]) -> bool {
        self.scope(|renderer| renderer.statements(statements))
    }

    /// Runs `inside` in a scope of its own.
    fn scope(&mut self, inside: impl FnOnce(&mut Self) -> bool) -> bool {
        let depth = self.vars.len();
        let narrowed: Vec<Option<u8>> = self
            .vars
            .iter()
            .map(|var| var.before.map(|_| var.arms))
            .collect();
        self.indent = self.indent.saturating_add(1);
        let left = inside(self);
        self.indent = self.indent.saturating_sub(1);
        self.vars.truncate(depth);
        for (var, narrowed) in self.vars.iter_mut().zip(narrowed) {
            // What a way out in there proved holds on some ways out of here.
            if narrowed.is_some_and(|arms| arms != var.arms) {
                var.arms = 0;
            } else if narrowed.is_none()
                && let Some(writers) = var.before.take()
            {
                var.writers = writers;
                var.arms = 0;
            }
        }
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
        self.declare(&list, Ty::List, Writers::Anyone, Effects::default());
        self.function_body(&helper.body, &helper.result);
        self.vars.clear();
        let frame = std::mem::take(&mut self.frame);
        self.line("}");
        self.helpers.push((name, frame.effects));
    }

    /// The statements of a function returning `result`.
    fn function_body(&mut self, body: &[Stmt], result: &Num) {
        self.indent = self.indent.saturating_add(1);
        let left = self.statements(body);
        // Also after a statement that always leaves: `statement` says so of
        // some that TypeScript wants a `return` after.
        if !matches!(body.last(), Some(Stmt::Return(_))) {
            if left {
                self.forget_arms();
            }
            let result = self.num(result);
            self.line(&format!("return {result};"));
        }
        self.indent = self.indent.saturating_sub(1);
    }

    /// Reads no field of a union value from here on in this function, and no value that
    /// a test showed to be there: the checker narrows nothing where no way leads.
    fn forget_arms(&mut self) {
        for var in self
            .vars
            .iter_mut()
            .filter(|var| var.presence == Presence::Tested)
        {
            var.ty = Ty::Hidden;
        }
        for var in self.vars.iter_mut().filter(|var| var.ty == Ty::Shape) {
            var.arms = 0;
        }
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
            })
            .map(|(index, _)| index)
            .collect();
        choose(&candidates, pick).copied()
    }

    /// The name of the variable at `index`, about to be assigned.
    fn assigned(&mut self, index: usize) -> String {
        let captured = index < self.frame.outer;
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
            Stmt::Let(writers, value) => self.declaration(*writers, value),
            Stmt::SetOne(pick, at, one) => {
                if let Some((list, elem)) = choose(&self.lists_of_many(), *pick).cloned() {
                    let value = self.one(one, elem);
                    let name = self.fresh("v");
                    let at = at % 4;
                    self.line(&format!(
                        "const {name}: {} = {value};",
                        self.annotation(elem.ty())
                    ));
                    self.line(&format!(
                        "if ({at} < {list}.length) {{ {list}[{at}] = {name}; }}"
                    ));
                }
            }
            Stmt::AddOne(pick, one) => {
                if let Some((list, elem)) = choose(&self.lists_of_many(), *pick).cloned() {
                    let value = self.one(one, elem);
                    if self.grow() {
                        self.line(&format!("{list}.push({value});"));
                    }
                }
            }
            Stmt::Cut(pick, how) => {
                if let Some((list, elem)) = choose(&self.lists_of_many(), *pick).cloned() {
                    let cut = self.cut(&list, elem, *how);
                    self.line(&cut);
                }
            }
            Stmt::Give(pick, by) => {
                let by = self.num(by);
                match choose(&self.names(Ty::Shape), *pick) {
                    Some(shape) => self.line(&format!("{}write({shape}, {by});", self.entry)),
                    None => self.print(&by, Ty::Num),
                }
            }
            Stmt::Hold(held, body) => return self.hold(held, body),
            Stmt::Last(walked, body) => return self.last(walked, body),
            Stmt::Look(looked, body) => return self.look(looked, body),
            Stmt::Narrow(pick, form, through, then, other) => {
                return self.narrow(*pick, *form, *through, [then, other]);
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
                let Some(list) = self.place(Ty::List, *pick) else {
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
                if let Some(list) = self.place(Ty::List, *pick) {
                    self.line(&format!("{list}.reverse();"));
                }
            }
            Stmt::SetField(pick, field) => self.set_field(*pick, field),
            Stmt::Count(pick, key, by) => {
                let by = self.num(by);
                let key = constant(&KEYS, *key);
                match choose(&self.names(Ty::Counts), *pick) {
                    Some(counts) => {
                        self.line(&format!("{counts}[{key}] = ({counts}[{key}] ?? 0) + {by};"));
                    }
                    None => self.print(&by, Ty::Num),
                }
            }
            Stmt::Group(pick, key, seeded, value) => {
                let value = self.num(value);
                let key = constant(&KEYS, *key);
                match choose(&self.names(Ty::Groups), *pick) {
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
                self.line("try {");
                let mut left = self.block(body);
                self.line("} catch (error) {");
                self.indent = self.indent.saturating_add(1);
                self.line("console.log(\"caught \" + reason(error));");
                self.indent = self.indent.saturating_sub(1);
                left &= self.block(handler);
                if let Some(last) = last {
                    self.line("} finally {");
                    let last_left = self.block(last);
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

    /// A variable declared with a value.
    fn declaration(&mut self, writers: Writers, value: &Value) {
        // A `const` takes the arms the checker knows of its value; three in four
        // records go through the declared type, or no test of them would be left.
        let (text, ty, arms) = match value {
            Value::Shape(shape) if writers == Writers::Nobody => match self.shape(shape) {
                (text, arms)
                    if arms == 0
                        || matches!(shape, Shape::Literal(_, fields) if fields.inner % 8 < 6) =>
                {
                    let text = self.at_declared_type(text, arms);
                    (text, Ty::Shape, self.every_arm())
                }
                (text, arms) => (text, Ty::Shape, arms),
            },
            _ => {
                let (text, ty) = self.value(value);
                (text, ty, self.every_arm())
            }
        };
        let name = self.fresh("v");
        if ty == Ty::Mixed {
            self.line(&format!("const {name} = {text};"));
            self.declare(&name, ty, Writers::Nobody, Effects::default());
            return;
        }
        let keyword = if writers == Writers::Nobody {
            "const"
        } else {
            "let"
        };
        self.line(&format!(
            "{keyword} {name}: {} = {text};",
            self.annotation(ty)
        ));
        self.declare(&name, ty, writers, Effects::default());
        if ty == Ty::Shape {
            self.latest(|var| var.arms = arms);
        }
    }

    /// An element of a list read into a variable that a block uses, and prints at
    /// its end: whatever the block does to the list, the element is the same.
    fn hold(&mut self, held: &Held, body: &[Stmt]) -> bool {
        let Some((list, elem)) = choose(&self.lists_of_many(), held.list).cloned() else {
            return self.bare_block(body);
        };
        let write = held.written.as_ref().map(|(how, test)| {
            let write = self.second_name(&list, elem, *how, test);
            if how >> 6_u32 == 0 {
                format!("if (1 < {list}.length) {{ {write} }}")
            } else {
                write
            }
        });
        let counters: Vec<String> = self
            .vars
            .iter()
            .filter(|var| var.counter)
            .map(|var| var.name.clone())
            .collect();
        let (test, at) = match &held.at {
            Index::Small(at) => (format!("{} < {list}.length", at % 3), (at % 3).to_string()),
            Index::Var(at) => {
                let at = choose(&counters, *at).cloned();
                let at = at.unwrap_or_else(|| "0".to_owned());
                (format!("{at} < {list}.length"), at)
            }
            Index::Last => (format!("{list}.length > 0"), format!("{list}.length - 1")),
        };
        self.line(&format!("if ({test}) {{"));
        self.scope(|renderer| {
            let name = renderer.fresh("e");
            let annotation = renderer.annotation(elem.ty());
            renderer.line(&format!("const {name}: {annotation} = {list}[{at}];"));
            renderer.declare(&name, elem.ty(), Writers::Nobody, Effects::default());
            if let Some(write) = write {
                renderer.line(&write);
            }
            let left = renderer.statements(body);
            if !left {
                renderer.print(&name, elem.ty());
            }
            left
        });
        self.line("}");
        false
    }

    /// A variable that a loop over a list gives each element, and a write of the
    /// list after its last use.
    fn last(&mut self, walked: &Walked, body: &[Stmt]) -> bool {
        let Some((list, elem)) = choose(&self.lists_of_many(), walked.list).cloned() else {
            return self.bare_block(body);
        };
        self.line("{");
        let left = self.scope(|renderer| {
            let annotation = renderer.annotation(elem.ty());
            let first = choose(&renderer.names(elem.ty()), walked.first).cloned();
            let first = first.unwrap_or_else(|| {
                let value = renderer.one(&walked.new, elem);
                let first = renderer.fresh("v");
                renderer.line(&format!("const {first}: {annotation} = {value};"));
                first
            });
            let name = renderer.fresh("e");
            let each = renderer.fresh("e");
            renderer.line(&format!("let {name}: {annotation} = {first};"));
            renderer.line(&format!(
                "for (const {each} of {list}) {{ {name} = {each}; }}"
            ));
            renderer.declare(&name, elem.ty(), Writers::Anyone, Effects::default());
            let left = renderer.statements(body);
            if !left {
                renderer.print(&name, elem.ty());
                let cut = renderer.cut(&list, elem, walked.how);
                renderer.line(&cut);
            }
            left
        });
        self.line("}");
        left
    }

    /// The value a `Map` has for a key read into a variable that a block uses, and
    /// prints at its end: whatever the block does to the `Map`, the value is the same.
    /// After that the `Map` is written.
    fn look(&mut self, looked: &Looked, body: &[Stmt]) -> bool {
        let elem = self.elem(looked.kind);
        let annotation = self.annotation(elem.ty());
        self.line("{");
        let left = self.scope(|renderer| {
            let map = renderer.fresh("m");
            renderer.line(&format!("const {map} = new Map<string, {annotation}>();"));
            for (value, key) in looked.values.iter().zip(KEYS) {
                let value = renderer.one(value, elem);
                renderer.line(&format!("{map}.set({key}, {value});"));
            }
            let write = looked.written.as_ref().map(|(how, after, test)| {
                let other = renderer.fresh("m");
                let test = renderer.cond(test);
                renderer.line(&format!("let {other} = new Map<string, {annotation}>();"));
                renderer.line(&format!("if ({test}) {{ {other} = {map}; }}"));
                (map_write(&other, looked, *how), usize::from(*after))
            });
            let key = looked_key(looked);
            let name = renderer.fresh("e");
            renderer.line(&format!("const {name} = {map}.get({key});"));
            let test = match looked.test % 3 {
                0 if elem != Elem::Text => name.clone(),
                1 => format!("undefined !== {name}"),
                _ => format!("{name} !== undefined"),
            };
            renderer.line(&format!("if ({test}) {{"));
            renderer.scope(|renderer| {
                renderer.declare(&name, elem.ty(), Writers::Nobody, Effects::default());
                renderer.latest(|var| var.presence = Presence::Tested);
                let after = write.as_ref().map_or(0, |(_, after)| *after);
                let (before, rest) = body.split_at(after.min(body.len()));
                if renderer.statements(before) {
                    return true;
                }
                if let Some((write, _)) = write {
                    renderer.line(&write);
                }
                let left = renderer.statements(rest);
                if !left {
                    renderer.print(&name, elem.ty());
                    let write = map_write(&map, looked, looked.how);
                    renderer.line(&write);
                }
                left
            });
            renderer.line("}");
            renderer.line(&format!("console.log([...{map}.keys()].join());"));
            false
        });
        self.line("}");
        left
    }

    /// Gives `list` a second name where `test` holds, and answers the statement
    /// that makes it shorter or turns it around through that.
    fn second_name(&mut self, list: &str, elem: Elem, how: Pick, test: &Cond) -> String {
        let test = self.cond(test);
        let name = self.fresh("v");
        let annotation = self.annotation(Ty::Many(elem));
        self.line(&format!("let {name}: {annotation} = [];"));
        self.line(&format!("if ({test}) {{ {name} = {list}; }}"));
        self.declare(&name, Ty::Many(elem), Writers::Anyone, Effects::default());
        let cut = self.cut(&name, elem, how);
        if how & 3 != 3 {
            return cut;
        }
        let closure = self.fresh("f");
        self.line(&format!("const {closure} = (): void => {{ {cut} }};"));
        format!("{closure}();")
    }

    /// The statement that makes a list shorter or turns it around: in place, by a
    /// function that is given it, or by a callback.
    fn cut(&self, list: &str, elem: Elem, how: Pick) -> String {
        const CUTS: [&str; 5] = [
            "pop()",
            "shift()",
            "length = 0",
            "reverse()",
            "splice(0, 1)",
        ];
        let cut = constant(&CUTS, how >> 2_u32);
        match how & 3 {
            0 => match elem {
                Elem::Text => format!("cutTexts({list});"),
                Elem::Item => format!("cutItems({list});"),
                Elem::Shape => format!("{}cut({list});", self.entry),
            },
            1 => format!("[1, 2].forEach(() => {{ {list}.{cut}; }});"),
            _ => format!("{list}.{cut};"),
        }
    }

    /// A test of which arm a union value is of, and the block of each answer;
    /// `true` when both leave.
    ///
    /// When one leaves, the checker narrows the value for the rest of the block.
    fn narrow(
        &mut self,
        pick: Pick,
        form: Pick,
        through: Pick,
        [then, other]: [&Vec<Stmt>; 2],
    ) -> bool {
        let candidates: Vec<usize> = self
            .vars
            .iter()
            .enumerate()
            .filter(|(_, var)| var.ty == Ty::Shape && var.arms.count_ones() > 1)
            .filter(|(_, var)| !var.closure_written)
            .map(|(index, _)| index)
            .collect();
        let Some((index, var)) = choose(&candidates, pick)
            .and_then(|index| Some((*index, self.vars.get(*index)?.clone())))
        else {
            return self.numbered_switch(pick, form, [then, other]);
        };
        // The checker follows a test kept in a `const` only for a `const`.
        let constant = var.writers == Writers::Nobody && !var.narrowed && var.before.is_none();
        let flags: Vec<(String, u8)> = self
            .vars
            .iter()
            .filter(|flag| constant && flag.about.as_ref() == Some(&var.name))
            .filter(|flag| flag.arms & var.arms != 0 && !flag.arms & var.arms != 0)
            .map(|flag| (flag.name.clone(), flag.arms & var.arms))
            .collect();
        let let_through = part_of(var.arms, through);
        let (open, middle, arms) = match form % 8 {
            0 | 1 => {
                let test = tag_test(&var.name, let_through, true);
                (format!("if ({test}) {{"), "} else {", let_through)
            }
            2 => {
                let test = tag_test(&var.name, var.arms & !let_through, false);
                (format!("if ({test}) {{"), "} else {", let_through)
            }
            3 => {
                let cases: Vec<String> = tags(let_through)
                    .map(|tag| format!("case \"{tag}\":"))
                    .collect();
                let open = format!("switch ({}.kind) {{ {} {{", var.name, cases.join(" "));
                (open, "break; } default: {", let_through)
            }
            shape => match choose(&flags, through) {
                Some((flag, arms)) if shape % 2 == 0 => {
                    (format!("if ({flag}) {{"), "} else {", *arms)
                }
                Some((flag, arms)) => {
                    let others = var.arms & !arms;
                    (format!("if (!{flag}) {{"), "} else {", others)
                }
                None if constant => {
                    let flag = self.fresh("g");
                    let test = tag_test(&var.name, let_through, true);
                    self.line(&format!("const {flag} = {test};"));
                    self.declare(&flag, Ty::Flag, Writers::Nobody, Effects::default());
                    self.latest(|slot| {
                        slot.arms = let_through;
                        slot.about = Some(var.name.clone());
                    });
                    (format!("if ({flag}) {{"), "} else {", let_through)
                }
                None => {
                    let test = tag_test(&var.name, let_through, true);
                    (format!("if ({test}) {{"), "} else {", let_through)
                }
            },
        };
        let switch = open.starts_with("switch");
        let switched = self.frame.switched;
        if switch {
            self.frame.switched = Some(self.frame.loops.len());
        }
        self.line(&open);
        let unpacked = (form >> 3_u32).is_multiple_of(3);
        let (then_left, then_known) = self.narrowed_block((index, &var), arms, unpacked, then);
        let then_jumped = self.jumped;
        let (other_left, other_known) = if other.is_empty() && !switch {
            (false, true)
        } else {
            self.line(middle);
            self.narrowed_block((index, &var), var.arms & !arms, false, other)
        };
        let other_jumped = self.jumped;
        self.frame.switched = switched;
        self.line(if switch { "} }" } else { "}" });
        let (known, rest) = match (then_left, other_left) {
            (true, true) => return true,
            (false, false) if then_known && other_known => return false,
            (false, false) => (false, 0),
            (true, false) => (then_jumped && other_known, var.arms & !arms),
            (false, true) => (other_jumped && then_known, arms),
        };
        if let Some(slot) = self.vars.get_mut(index) {
            slot.before.get_or_insert(var.writers);
            slot.writers = Writers::Nobody;
            slot.arms = if known { rest } else { 0 };
        }
        false
    }

    /// A `switch` over a number, two blocks with several labels each: the first
    /// may run into the second, and either may be the `default` too. `true`
    /// when it leaves whatever the number is.
    fn numbered_switch(&mut self, pick: Pick, form: Pick, [then, other]: [&Vec<Stmt>; 2]) -> bool {
        let Some(number) = self.place(Ty::Num, pick) else {
            return self.bare_block(then);
        };
        let falls = form & 1 == 0;
        let (then_labels, other_labels, takes_rest) = match (form >> 1_i32) % 4 {
            0 => ("case 0: case 1: case 2:", "case 3: case 4:", false),
            1 => ("case 0: case 1: case 2:", "case 3: default:", true),
            2 => ("case 0: default: case 2:", "case 3: case 4:", true),
            _ => ("default:", "case 3: case 4:", true),
        };
        let switched = self.frame.switched.replace(self.frame.loops.len());
        self.line(&format!("switch ({number} % 5) {{ {then_labels} {{"));
        let then_left = self.block(then);
        self.line(if falls { "}" } else { "break; }" });
        self.line(&format!("{other_labels} {{"));
        let other_left = self.block(other);
        self.line("} }");
        self.frame.switched = switched;
        takes_rest && other_left && (then_left || falls)
    }

    /// A block in which the variable at `index`, `var` outside, is of `arms`:
    /// whether it leaves, and whether that is all the checker knows at its end.
    fn narrowed_block(
        &mut self,
        (index, var): (usize, &Var),
        arms: u8,
        unpacked: bool,
        body: &[Stmt],
    ) -> (bool, bool) {
        if let Some(slot) = self.vars.get_mut(index) {
            *slot = Var {
                writers: Writers::Nobody,
                narrowed: var.narrowed || var.writers != Writers::Nobody,
                arms,
                ..var.clone()
            };
        }
        let left = self.scope(|renderer| {
            let fields = if unpacked {
                renderer.unpack(&var.name, arms)
            } else {
                Vec::new()
            };
            let left = renderer.statements(body);
            if !left {
                for (field, ty) in &fields {
                    renderer.print(field, *ty);
                }
            }
            left
        });
        let known = self.vars.get_mut(index).is_some_and(|slot| {
            let inside = std::mem::replace(slot, var.clone());
            inside.arms == arms
        });
        (left, known)
    }

    /// Takes the fields that every one of `arms` has out of the union `value`, by
    /// destructuring, and answers their names and types.
    fn unpack(&mut self, value: &str, arms: u8) -> Vec<(String, Ty)> {
        let fields: Vec<(String, Ty, String)> = self
            .common_fields(arms)
            .into_iter()
            .map(|(field, ty)| (self.fresh("d"), ty, field))
            .collect();
        if fields.is_empty() {
            return Vec::new();
        }
        let names: Vec<String> = fields
            .iter()
            .map(|(name, _, field)| format!("{field}: {name}"))
            .collect();
        self.line(&format!("const {{ {} }} = {value};", names.join(", ")));
        fields
            .into_iter()
            .map(|(name, ty, _)| {
                self.declare(&name, ty, Writers::Nobody, Effects::default());
                (name, ty)
            })
            .collect()
    }

    /// An `if`; `true` when both of its arms leave.
    fn branch(&mut self, test: &Cond, then: &[Stmt], other: &[Stmt]) -> bool {
        let test = self.cond(test);
        self.line(&format!("if ({test}) {{"));
        let then_left = self.block(then);
        let other_left = if other.is_empty() {
            false
        } else {
            self.line("} else {");
            self.block(other)
        };
        self.line("}");
        then_left && other_left
    }

    /// An assignment to a variable.
    fn assign(&mut self, pick: Pick, value: &Value) {
        let (text, ty) = self.value(value);
        let replaces_list = matches!(ty, Ty::List | Ty::Item | Ty::Part | Ty::Shape | Ty::Many(_));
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
        let (text, ty) = match field {
            Field::Number(number) => (self.num(number), Ty::Num),
            Field::Text(text) => (self.text(text), Ty::Text),
            Field::List(list) => (self.list(list), Ty::List),
            Field::Optional(maybe) => (self.maybe(maybe), Ty::Maybe),
        };
        match choose(&self.field_places(ty), pick) {
            Some(place) if ty != Ty::List || self.grow() => {
                self.line(&format!("{place} = {text};"));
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
        // It would leave the `switch`, not the loop.
        let of_switch = self.frame.switched == Some(self.frame.loops.len());
        if keyword == "break" && label.is_none() && of_switch {
            return false;
        }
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
                presence: Presence::Tested,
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
        let depth = self.vars.len();
        let label = labelled.then(|| self.fresh("l"));
        let prefix = label
            .as_ref()
            .map_or_else(String::new, |label| format!("{label}: "));
        let counter = self.fresh("i");
        let mut counted = Ty::Num;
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
                let mut lists = self.names(Ty::List);
                lists.extend(self.field_places(Ty::List));
                lists.extend(self.lists_of_many().into_iter().map(|(list, _)| list));
                let list = choose(&lists, *pick).cloned();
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
            Head::Each(pick) => {
                walks = true;
                let (list, elem) = choose(&self.lists_of_many(), *pick)
                    .cloned()
                    .unwrap_or_else(|| ("[\"a\"]".to_owned(), Elem::Text));
                counted = elem.ty();
                let head = format!("for (const {counter} of {list}) {{");
                (head, None, "}".to_owned())
            }
            Head::While(test, fuel) | Head::Do(test, fuel) => {
                // No way leads to the test of a `do` whose body always jumps.
                let vars = self.vars.clone();
                if matches!(head, Head::Do(..)) {
                    self.forget_arms();
                }
                let test = self.cond(test);
                self.vars = vars;
                let fuel = (fuel & 3).saturating_add(1);
                self.line(&format!("let {counter}: number = 0;"));
                let step = Some(format!("{counter}++;"));
                let test = format!("while ({test} && {counter} < {fuel})");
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
        self.declare(&counter, counted, Writers::Nobody, Effects::default());
        let counts = !matches!(head, Head::Of(_) | Head::Each(_));
        self.latest(|var| var.counter = counts);
        let frozen = self.frame.frozen;
        self.frame.frozen |= walks;
        self.frame.loops.push(label);
        let left = self.block(body);
        self.frame.loops.pop();
        self.frame.frozen = frozen;
        self.vars.truncate(depth);
        self.line(&close);
        self.jumped = false;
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
            }
            renderer.function_body(body, result);
            renderer.vars.truncate(depth);
        });
        self.line("};");
        let ty = if parameter { Ty::Function } else { Ty::Thunk };
        self.declare(&name, ty, Writers::Nobody, effects);
    }
}

/// The literals of `arms`.
fn tags(arms: u8) -> impl Iterator<Item = &'static str> {
    let tags = ARMS.iter().enumerate();
    tags.filter(move |(at, _)| arms >> at & 1 == 1)
        .map(|(_, tag)| *tag)
}

/// The test that the union value `name` is one of `arms`, or none of them.
fn tag_test(name: &str, arms: u8, one_of: bool) -> String {
    let (op, join) = if one_of {
        ("===", " || ")
    } else {
        ("!==", " && ")
    };
    let tests: Vec<String> = tags(arms)
        .map(|tag| format!("{name}.kind {op} \"{tag}\""))
        .collect();
    tests.join(join)
}

/// Some of `arms`, not all of them: every choice is reached.
fn part_of(arms: u8, pick: Pick) -> u8 {
    let parts: Vec<u8> = (1..arms).filter(|part| part & !arms == 0).collect();
    choose(&parts, pick).copied().unwrap_or(arms)
}

/// `left op right`, unparenthesized. TypeScript tries `<` and `<<` before a
/// parenthesis as the start of type arguments, and takes a later `>` for their
/// end; adding zero keeps it from that and changes no comparison or shift.
fn infix(left: &str, op: &str, right: &str) -> String {
    if matches!(op, "<" | "<<") && right.starts_with("((") {
        format!("{left} {op} (0 + {right})")
    } else {
        format!("{left} {op} {right}")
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
        format!("({})", infix(left, op, right))
    }
}
