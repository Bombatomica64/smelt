//! The shape of a random program, before names exist.
//!
//! A tree never names a variable: it holds a [`Pick`], a number the renderer
//! resolves among the variables of the right type in scope at that point. Every
//! tree therefore renders to a well-typed program, whatever shrinking removed
//! from it, and a smaller pick is an earlier choice.

/// An index into whatever candidates the renderer finds, taken modulo their count.
pub(crate) type Pick = u8;

/// The language features a program may use beyond numbers, conditionals and
/// top-level functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Feature {
    /// String values.
    Strings,
    /// `number[]`: aliases, copies, mutation, element reads.
    Lists,
    /// Objects with a number, a string, a list and an optional field.
    Items,
    /// Arrow functions that read and write their environment.
    Closures,
    /// `for`, `for..of`, `while`, `do`, labels, `break` and `continue`.
    Loops,
    /// `try`, `catch`, `finally`, `throw`.
    Exceptions,
    /// `number | undefined`.
    Optionals,
    /// `Record<string, number>` and `Record<string, number[]>`.
    Records,
    /// Lists of strings, items and unions, and an element of one held in a `const`.
    Elements,
    /// A union of records told apart by a literal field.
    Unions,
}

/// Every [`Feature`], in the order the profiles take them.
pub(crate) const FEATURES: [Feature; 10] = [
    Feature::Strings,
    Feature::Lists,
    Feature::Items,
    Feature::Closures,
    Feature::Loops,
    Feature::Exceptions,
    Feature::Optionals,
    Feature::Records,
    Feature::Elements,
    Feature::Unions,
];

/// A `number` expression.
#[derive(Debug, Clone)]
pub(crate) enum Num {
    /// A constant of the renderer's pool of edge values.
    Const(Pick),
    /// A number in scope.
    Var(Pick),
    /// `a op b`.
    Binary(Pick, Box<Self>, Box<Self>),
    /// `-a`, `Math.floor(a)`, ...
    Unary(Pick, Box<Self>),
    /// `c ? a : b`.
    Choose(Box<Cond>, Box<Self>, Box<Self>),
    /// A closure call.
    Call(Pick, Box<Self>),
    /// A call of a top-level function with a number and a list.
    Helper(Pick, Box<Self>, Box<List>),
    /// `xs.length`.
    Length(Pick),
    /// `xs[i] ?? constant`.
    Element(Pick, Index, Pick),
    /// `s.length`.
    TextLength(Box<Text>),
    /// `optional ?? a`.
    Or(Box<Maybe>, Box<Self>),
    /// `counts[key] ?? constant`.
    Count(Pick, Pick, Pick),
}

/// Where a list is read.
#[derive(Debug, Clone)]
pub(crate) enum Index {
    /// A small constant.
    Small(Pick),
    /// A number in scope, whatever its value.
    Var(Pick),
    /// The last element.
    Last,
}

/// A `boolean` expression.
#[derive(Debug, Clone)]
pub(crate) enum Cond {
    /// A comparison of two numbers.
    Compare(Pick, Num, Num),
    /// A boolean in scope.
    Var(Pick),
    /// `!c`.
    Not(Box<Self>),
    /// `a && b` or `a || b`.
    Both(bool, Box<Self>, Box<Self>),
    /// `a === b` over strings.
    SameText(Text, Text),
    /// `optional !== undefined`.
    Present(Maybe),
    /// `Object.hasOwn(counts, key)`.
    HasKey(Pick, Pick),
}

/// A `string` expression. Its length grows at most linearly in the statements
/// run, so a loop cannot blow it up.
#[derive(Debug, Clone)]
pub(crate) enum Text {
    /// A constant.
    Const(Pick),
    /// A string in scope.
    Var(Pick),
    /// `a + constant`.
    Append(Box<Self>, Pick),
    /// `` `${a}:${n}` ``.
    Template(Box<Self>, Box<Num>),
    /// `a.slice(from, to)`.
    Slice(Box<Self>, Pick, Pick),
    /// `c ? a : b`.
    Choose(Box<Cond>, Box<Self>, Box<Self>),
}

/// A `number[]` expression.
#[derive(Debug, Clone)]
pub(crate) enum List {
    /// `[a, b, ..]`.
    Literal(Vec<Num>),
    /// A list in scope: an alias of it.
    Var(Pick),
    /// `[...xs, a]`.
    Extend(Pick, Box<Num>),
    /// `xs.slice(from)`.
    Slice(Pick, Pick),
    /// `xs.map((x) => x op a)`.
    Map(Pick, Pick, Box<Num>),
    /// `xs.filter((x) => x < a)`.
    Filter(Pick, Pick, Box<Num>),
    /// `groups[key] ?? []`: an alias of the group.
    Group(Pick, Pick),
}

/// An `Item` expression.
#[derive(Debug, Clone)]
pub(crate) enum Item {
    /// An item in scope: an alias of it.
    Var(Pick),
    /// `{ n, s, xs }`.
    Literal(Num, Text, List),
    /// `{ ...item, n }`.
    Spread(Pick, Num),
}

/// An expression of the program's union type.
#[derive(Debug, Clone)]
pub(crate) enum Shape {
    /// A value in scope: an alias of it.
    Var(Pick),
    /// A record of one arm.
    Literal(Pick, Box<Fields>),
    /// `c ? a : b`.
    Choose(Box<Cond>, Box<Self>, Box<Self>),
}

/// What the fields of a union's record are given, each taking the value of its
/// type.
#[derive(Debug, Clone)]
pub(crate) struct Fields {
    /// For a number, also inside a nested record.
    pub(crate) number: Num,
    /// For a string.
    pub(crate) text: Text,
    /// For a list, also inside a nested record.
    pub(crate) list: List,
    /// For an optional.
    pub(crate) maybe: Maybe,
    /// The arm of a field that is a union itself.
    pub(crate) inner: Pick,
}

/// An element for a list of [`Many`]: the renderer takes the value of the list's
/// element type.
#[derive(Debug, Clone)]
pub(crate) struct One {
    /// For a `string[]`.
    pub(crate) text: Text,
    /// For an `Item[]`.
    pub(crate) item: Item,
    /// For a list of the union.
    pub(crate) shape: Shape,
}

/// A list of strings, items or unions.
#[derive(Debug, Clone)]
pub(crate) enum Many {
    /// A list in scope: an alias of it.
    Var(Pick),
    /// `[a, b, ..]`, the pick choosing the element type.
    Literal(Pick, Vec<One>),
    /// `list.slice()`: other list, same elements.
    Copy(Pick),
}

/// A `number | undefined` expression.
#[derive(Debug, Clone)]
pub(crate) enum Maybe {
    /// `undefined`.
    Absent,
    /// A present value.
    Of(Box<Num>),
    /// An optional in scope, or an item's optional field.
    Var(Pick),
    /// `xs.pop()` or `xs.shift()`.
    Take(Pick, bool),
    /// `xs.find((x) => x < a)`.
    Find(Pick, Box<Num>),
}

/// An expression of any type.
#[derive(Debug, Clone)]
pub(crate) enum Value {
    /// `number`.
    Num(Num),
    /// `boolean`.
    Cond(Cond),
    /// `string`.
    Text(Text),
    /// `number[]`.
    List(List),
    /// `Item`.
    Item(Item),
    /// `number | undefined`.
    Maybe(Maybe),
    /// The program's union.
    Shape(Shape),
    /// A field that every arm a union value may be of has, whatever its type.
    Field(Pick),
    /// A list of strings, items or unions.
    Many(Many),
    /// A new `Record<string, number>`.
    Counts,
    /// A new `Record<string, number[]>`.
    Groups,
}

/// How a counted loop is spelled.
#[derive(Debug, Clone)]
pub(crate) enum Head {
    /// `for (let i = 0; i < n; i++)`.
    Up(Pick),
    /// `for (let i = n; i > 0; i--)`.
    Down(Pick),
    /// `for (let i = 0; i < xs.length; i++)`.
    OverLength(Pick),
    /// `for (const x of xs)`.
    Of(Pick),
    /// `for (const x of list)`, the element a string, an item or a union.
    Each(Pick),
    /// `while (c && fuel < n)`.
    While(Cond, Pick),
    /// `do { .. } while (c && fuel < n)`.
    Do(Cond, Pick),
}

/// Who may assign a variable after its declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Writers {
    /// Nobody: it is a `const`.
    Nobody,
    /// Every function that sees it.
    Anyone,
    /// Only closures, so its own function assigns it once although it changes.
    Closures,
}

/// A statement. One whose target does not exist in scope renders as a log of
/// its value.
#[derive(Debug, Clone)]
pub(crate) enum Stmt {
    /// Print a value.
    Log(Value),
    /// A variable declared with a value.
    Let(Writers, Value),
    /// Assign to a `let` of the value's type.
    Assign(Pick, Value),
    /// `v += constant`, `v++`, ...
    Step(Pick, Pick),
    /// `xs.push(a)` or `xs[xs.length] = a`.
    Push(Pick, bool, Num),
    /// `if (k < xs.length) { xs[k] = a; }`.
    SetElement(Pick, Pick, Num),
    /// `xs.reverse()`.
    Reverse(Pick),
    /// Assign one field of an item.
    SetField(Pick, Field),
    /// `counts[key] = (counts[key] ?? 0) + a`.
    Count(Pick, Pick, Num),
    /// Append to a group, creating it when absent.
    Group(Pick, Pick, bool, Num),
    /// `if (k < list.length) { list[k] = a; }`, the list one of [`Many`].
    SetOne(Pick, Pick, One),
    /// `list.push(a)`.
    AddOne(Pick, One),
    /// A list of [`Many`] made shorter, emptied or turned around in place.
    Cut(Pick, Pick),
    /// A union value given to a function that writes into it.
    Give(Pick, Num),
    /// `if (k < list.length) { const x = list[k]; .. }`: the element is held while
    /// the block runs.
    Hold(Box<Held>, Vec<Self>),
    /// `let x = first; for (const y of list) { x = y; }`, the list one of
    /// [`Many`] that may be empty. The block uses `x`, and after its last use the
    /// list is written.
    Last(Box<Walked>, Vec<Self>),
    /// `const x = map.get(key); if (x !== undefined) { .. }`: what a new `Map` has for
    /// the key is held while the block runs, and after its last use the `Map` is
    /// written.
    Look(Box<Looked>, Vec<Self>),
    /// A test of a union value's literal field: the value, how the test is
    /// spelled, the arms it lets through, and the two ways on.
    Narrow(Pick, Pick, Pick, Vec<Self>, Vec<Self>),
    /// `if (c) {..} else {..}`.
    If(Cond, Vec<Self>, Vec<Self>),
    /// `if (optional !== undefined) {..}`, the optional a number inside.
    IfPresent(Pick, Vec<Self>),
    /// A loop, with a label when the flag is set.
    Loop(bool, Head, Vec<Self>),
    /// `break`, to the enclosing label when the flag is set.
    Break(bool),
    /// `continue`, to the enclosing label when the flag is set.
    Continue(bool),
    /// `return`.
    Return(Num),
    /// `throw new Error(..)`.
    Throw(Text),
    /// `try {..} catch {..} finally {..}`.
    Try(Vec<Self>, Vec<Self>, Option<Vec<Self>>),
    /// `const f = (a) => {..}`, taking a number when the flag is set.
    Closure(bool, Vec<Self>, Num),
    /// A closure called for its effects.
    Run(Pick, Num),
}

/// An element of a list that a variable holds.
#[derive(Debug, Clone)]
pub(crate) struct Held {
    /// The list.
    pub(crate) list: Pick,
    /// Where in it the element is.
    pub(crate) at: Index,
    /// The list gets a second name when the condition holds, and is made shorter
    /// or turned around through that while the element is held; the pick says how.
    pub(crate) written: Option<(Pick, Cond)>,
}

/// A list whose last element a variable takes from a loop.
#[derive(Debug, Clone)]
pub(crate) struct Walked {
    /// The list.
    pub(crate) list: Pick,
    /// What the variable holds first: a variable in scope.
    pub(crate) first: Pick,
    /// The value of that when there is none.
    pub(crate) new: One,
    /// How the list is made shorter or turned around at the end.
    pub(crate) how: Pick,
}

/// A `Map` whose value for a key a variable holds.
#[derive(Debug, Clone)]
pub(crate) struct Looked {
    /// The element type of the values, as [`Many::Literal`] takes it.
    pub(crate) kind: Pick,
    /// The values of the first keys.
    pub(crate) values: Vec<One>,
    /// The key that is looked up: one of the first, or sometimes one with no value.
    pub(crate) key: Pick,
    /// How the test whether there is a value is spelled.
    pub(crate) test: Pick,
    /// The `Map` gets a second name when the condition holds, and is written through
    /// that while the value is held, after this many statements of the block; the
    /// first pick says how.
    pub(crate) written: Option<(Pick, Pick, Cond)>,
    /// How the `Map` is written at the end.
    pub(crate) how: Pick,
}

/// The field an assignment writes.
#[derive(Debug, Clone)]
pub(crate) enum Field {
    /// `item.n`.
    Number(Num),
    /// `item.s`.
    Text(Text),
    /// `item.xs`.
    List(List),
    /// `item.o`.
    Optional(Maybe),
}

/// A top-level `(a: number, xs: number[]) => number`.
#[derive(Debug, Clone)]
pub(crate) struct Helper {
    /// Its statements.
    pub(crate) body: Vec<Stmt>,
    /// What it returns at the end.
    pub(crate) result: Num,
}

/// A whole program.
#[derive(Debug, Clone)]
pub(crate) struct Program {
    /// The arms of its union type, each a pick per field for the field's type;
    /// empty for a program without one.
    pub(crate) union: Vec<Vec<Pick>>,
    /// Its top-level functions.
    pub(crate) helpers: Vec<Helper>,
    /// Its statements.
    pub(crate) body: Vec<Stmt>,
    /// Which variables in scope at the end are printed, one bit each.
    pub(crate) tail: u32,
}
