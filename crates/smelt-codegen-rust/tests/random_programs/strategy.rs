//! How random programs are drawn: proptest strategies, built level by level so
//! nesting is bounded and every level is shared rather than rebuilt.

use proptest::{
    collection::vec,
    option,
    prelude::{BoxedStrategy, Just, Strategy, any},
    strategy::Union,
};

use crate::program::{
    Cond, FEATURES, Feature, Field, Fields, Head, Held, Helper, Index, Item, List, Looked, Many,
    Maybe, Num, One, Pick, Program, Shape, Stmt, Text, Value, Walked, Writers,
};

/// How deep an expression nests.
const EXPRESSION_DEPTH: usize = 2;
/// How deep statements nest.
const STATEMENT_DEPTH: usize = 3;

/// The features a program may use.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Profile {
    /// One bit per entry of [`FEATURES`].
    features: u16,
}

impl Profile {
    /// The profile of `seed`: of every 20 consecutive seeds, one is the numeric
    /// core alone, eight add one feature each, seven mix a random half of all
    /// but unions, and two each add held elements and unions to such a half: what
    /// those two are drawn for needs a closure, a loop or a throw beside them.
    /// Unions stay out of the seven because their programs take the longest. A
    /// subset reaches combinations that a program using everything is too busy to
    /// build (swarm testing).
    pub(crate) const fn of_seed(seed: u64) -> Self {
        // Any fixed mixing will do; this is the 64-bit golden ratio.
        let bytes = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15).to_be_bytes();
        let mixed = u16::from_be_bytes([bytes[0], bytes[1]]) >> 7_u32;
        let features = match seed % 20 {
            0 => 0,
            slot @ 1..=8 => 1_u16 << slot.saturating_sub(1),
            16 | 17 => mixed | 1 << 8_u32,
            18 | 19 => mixed | 1 << 9_u32,
            _ => mixed,
        };
        Self { features }
    }

    /// Whether programs of this profile may use `feature`.
    fn has(self, feature: Feature) -> bool {
        FEATURES
            .iter()
            .position(|known| *known == feature)
            .is_some_and(|index| self.features >> index & 1 == 1)
    }

    /// The name reports count it under.
    pub(crate) fn name(self) -> String {
        match self.features.count_ones() {
            0 => "Core".to_owned(),
            1 => FEATURES
                .iter()
                .find(|feature| self.has(**feature))
                .map_or_else(String::new, |feature| format!("{feature:?}")),
            _ => "Mixed".to_owned(),
        }
    }
}

/// One arm of a weighted choice.
type Arm<T> = (u32, BoxedStrategy<T>);

/// A pick.
fn pick() -> BoxedStrategy<Pick> {
    any::<Pick>().boxed()
}

/// A weighted choice; shrinking moves towards the first arm.
fn one_of<T: std::fmt::Debug + 'static>(arms: Vec<Arm<T>>) -> BoxedStrategy<T> {
    Union::new_weighted(arms).boxed()
}

/// The expression strategies of one nesting level.
#[derive(Clone)]
struct Level {
    /// `number`.
    num: BoxedStrategy<Num>,
    /// `boolean`.
    cond: BoxedStrategy<Cond>,
    /// `string`.
    text: BoxedStrategy<Text>,
    /// `number[]`.
    list: BoxedStrategy<List>,
    /// `number | undefined`.
    maybe: BoxedStrategy<Maybe>,
}

impl Level {
    /// Expressions that hold no other expression.
    fn leaves(profile: Profile) -> Self {
        let num = one_of(vec![
            (2, pick().prop_map(Num::Const).boxed()),
            (4, pick().prop_map(Num::Var).boxed()),
        ]);
        Self {
            cond: one_of(vec![
                (
                    3,
                    (pick(), num.clone(), num.clone())
                        .prop_map(|(op, left, right)| Cond::Compare(op, left, right))
                        .boxed(),
                ),
                (1, pick().prop_map(Cond::Var).boxed()),
            ]),
            text: one_of(vec![
                (1, pick().prop_map(Text::Const).boxed()),
                (2, pick().prop_map(Text::Var).boxed()),
            ]),
            list: if profile.has(Feature::Lists) {
                one_of(vec![
                    (1, vec(num.clone(), 0..4).prop_map(List::Literal).boxed()),
                    (3, pick().prop_map(List::Var).boxed()),
                ])
            } else {
                vec(num.clone(), 0..4).prop_map(List::Literal).boxed()
            },
            maybe: one_of(vec![
                (1, Just(Maybe::Absent).boxed()),
                (3, pick().prop_map(Maybe::Var).boxed()),
            ]),
            num,
        }
    }

    /// Expressions over the expressions of `self`.
    fn deeper(&self, profile: Profile) -> Self {
        Self {
            num: self.deeper_num(profile),
            cond: self.deeper_cond(profile),
            text: self.deeper_text(),
            list: if profile.has(Feature::Lists) {
                self.deeper_list(profile)
            } else {
                self.list.clone()
            },
            maybe: self.deeper_maybe(profile),
        }
    }

    /// `number` expressions over this level.
    fn deeper_num(&self, profile: Profile) -> BoxedStrategy<Num> {
        let boxed = || self.num.clone().prop_map(Box::new);
        let mut arms: Vec<Arm<Num>> = vec![
            (8, self.num.clone()),
            (
                5,
                (pick(), boxed(), boxed())
                    .prop_map(|(op, left, right)| Num::Binary(op, left, right))
                    .boxed(),
            ),
            (
                2,
                (pick(), boxed())
                    .prop_map(|(op, operand)| Num::Unary(op, operand))
                    .boxed(),
            ),
            (
                1,
                (self.cond.clone().prop_map(Box::new), boxed(), boxed())
                    .prop_map(|(test, then, other)| Num::Choose(test, then, other))
                    .boxed(),
            ),
            (
                1,
                (pick(), boxed(), self.list.clone().prop_map(Box::new))
                    .prop_map(|(helper, number, list)| Num::Helper(helper, number, list))
                    .boxed(),
            ),
        ];
        if profile.has(Feature::Closures) {
            let call =
                (pick(), boxed()).prop_map(|(closure, argument)| Num::Call(closure, argument));
            arms.push((3, call.boxed()));
        }
        if profile.has(Feature::Lists) {
            arms.push((1, pick().prop_map(Num::Length).boxed()));
            let index = one_of(vec![
                (2, pick().prop_map(Index::Small).boxed()),
                (2, pick().prop_map(Index::Var).boxed()),
                (1, Just(Index::Last).boxed()),
            ]);
            let element = (pick(), index, pick())
                .prop_map(|(list, at, fallback)| Num::Element(list, at, fallback));
            arms.push((3, element.boxed()));
        }
        if profile.has(Feature::Strings) {
            let length = self
                .text
                .clone()
                .prop_map(|text| Num::TextLength(Box::new(text)));
            arms.push((1, length.boxed()));
        }
        if profile.has(Feature::Optionals) {
            let or = (self.maybe.clone().prop_map(Box::new), boxed())
                .prop_map(|(maybe, fallback)| Num::Or(maybe, fallback));
            arms.push((3, or.boxed()));
        }
        if profile.has(Feature::Records) {
            let count = (pick(), pick(), pick())
                .prop_map(|(record, key, fallback)| Num::Count(record, key, fallback));
            arms.push((2, count.boxed()));
        }
        one_of(arms)
    }

    /// `boolean` expressions over this level.
    fn deeper_cond(&self, profile: Profile) -> BoxedStrategy<Cond> {
        let boxed = || self.cond.clone().prop_map(Box::new);
        let compare = (pick(), self.num.clone(), self.num.clone())
            .prop_map(|(op, left, right)| Cond::Compare(op, left, right));
        let both = (any::<bool>(), boxed(), boxed())
            .prop_map(|(and, left, right)| Cond::Both(and, left, right));
        let mut arms: Vec<Arm<Cond>> = vec![
            (4, compare.boxed()),
            // A flag, asked as it is.
            (2, pick().prop_map(Cond::Var).boxed()),
            (1, boxed().prop_map(Cond::Not).boxed()),
            (1, both.boxed()),
        ];
        if profile.has(Feature::Strings) {
            let same = (self.text.clone(), self.text.clone())
                .prop_map(|(left, right)| Cond::SameText(left, right));
            arms.push((1, same.boxed()));
        }
        if profile.has(Feature::Optionals) {
            arms.push((2, self.maybe.clone().prop_map(Cond::Present).boxed()));
        }
        if profile.has(Feature::Records) {
            let has = (pick(), pick()).prop_map(|(record, key)| Cond::HasKey(record, key));
            arms.push((1, has.boxed()));
        }
        one_of(arms)
    }

    /// `string` expressions over this level.
    fn deeper_text(&self) -> BoxedStrategy<Text> {
        let boxed = || self.text.clone().prop_map(Box::new);
        let append = (boxed(), pick()).prop_map(|(text, suffix)| Text::Append(text, suffix));
        let template = (boxed(), self.num.clone().prop_map(Box::new))
            .prop_map(|(text, number)| Text::Template(text, number));
        let slice =
            (boxed(), pick(), pick()).prop_map(|(text, from, to)| Text::Slice(text, from, to));
        let choose = (self.cond.clone().prop_map(Box::new), boxed(), boxed())
            .prop_map(|(test, then, other)| Text::Choose(test, then, other));
        one_of(vec![
            (4, self.text.clone()),
            (3, append.boxed()),
            (2, template.boxed()),
            (1, slice.boxed()),
            (1, choose.boxed()),
        ])
    }

    /// `number[]` expressions over this level.
    fn deeper_list(&self, profile: Profile) -> BoxedStrategy<List> {
        let boxed = || self.num.clone().prop_map(Box::new);
        let extend = (pick(), boxed()).prop_map(|(list, last)| List::Extend(list, last));
        let map =
            (pick(), pick(), boxed()).prop_map(|(list, op, operand)| List::Map(list, op, operand));
        let filter = (pick(), pick(), boxed())
            .prop_map(|(list, op, operand)| List::Filter(list, op, operand));
        let mut arms: Vec<Arm<List>> = vec![
            (5, self.list.clone()),
            (
                2,
                vec(self.num.clone(), 0..4).prop_map(List::Literal).boxed(),
            ),
            (2, extend.boxed()),
            (
                1,
                (pick(), pick())
                    .prop_map(|(list, from)| List::Slice(list, from))
                    .boxed(),
            ),
            (1, map.boxed()),
            (1, filter.boxed()),
        ];
        if profile.has(Feature::Records) {
            let group = (pick(), pick()).prop_map(|(record, key)| List::Group(record, key));
            arms.push((2, group.boxed()));
        }
        one_of(arms)
    }

    /// `number | undefined` expressions over this level.
    fn deeper_maybe(&self, profile: Profile) -> BoxedStrategy<Maybe> {
        let boxed = || self.num.clone().prop_map(Box::new);
        let mut arms: Vec<Arm<Maybe>> = vec![
            (3, self.maybe.clone()),
            (2, boxed().prop_map(Maybe::Of).boxed()),
        ];
        if profile.has(Feature::Lists) {
            let take = (pick(), any::<bool>()).prop_map(|(list, last)| Maybe::Take(list, last));
            arms.push((2, take.boxed()));
            let find = (pick(), boxed()).prop_map(|(list, bound)| Maybe::Find(list, bound));
            arms.push((1, find.boxed()));
        }
        one_of(arms)
    }

    /// `Item` expressions over this level.
    fn item(&self) -> BoxedStrategy<Item> {
        let literal = (self.num.clone(), self.text.clone(), self.list.clone())
            .prop_map(|(number, text, list)| Item::Literal(number, text, list));
        let spread =
            (pick(), self.num.clone()).prop_map(|(item, number)| Item::Spread(item, number));
        one_of(vec![
            (2, pick().prop_map(Item::Var).boxed()),
            (2, literal.boxed()),
            (1, spread.boxed()),
        ])
    }

    /// Expressions of the union over this level.
    fn shape(&self) -> BoxedStrategy<Shape> {
        let fields = (
            self.num.clone(),
            self.text.clone(),
            self.list.clone(),
            self.maybe.clone(),
            pick(),
        )
            .prop_map(|(number, text, list, maybe, inner)| Fields {
                number,
                text,
                list,
                maybe,
                inner,
            });
        let literal = (pick(), fields.prop_map(Box::new))
            .prop_map(|(arm, fields)| Shape::Literal(arm, fields));
        let one = one_of(vec![
            (3, literal.boxed()),
            (1, pick().prop_map(Shape::Var).boxed()),
        ]);
        // Nested on either side: `c ? a : d ? b : e`.
        (0..2).fold(one.clone(), |level, _| {
            let boxed = || level.clone().prop_map(Box::new);
            let choose = (self.cond.clone().prop_map(Box::new), boxed(), boxed())
                .prop_map(|(test, then, other)| Shape::Choose(test, then, other));
            one_of(vec![(6, one.clone()), (1, choose.boxed())])
        })
    }

    /// An element for a list of any element type.
    fn one(&self) -> BoxedStrategy<One> {
        (self.text.clone(), self.item(), self.shape())
            .prop_map(|(text, item, shape)| One { text, item, shape })
            .boxed()
    }

    /// Lists of strings, items and unions.
    fn many(&self) -> BoxedStrategy<Many> {
        let literal =
            (pick(), vec(self.one(), 1..4)).prop_map(|(kind, items)| Many::Literal(kind, items));
        one_of(vec![
            (2, literal.boxed()),
            (2, pick().prop_map(Many::Var).boxed()),
            (1, pick().prop_map(Many::Copy).boxed()),
        ])
    }

    /// Expressions of every type `profile` has; `fresh` adds the values only a
    /// declaration makes.
    fn value(&self, profile: Profile, fresh: bool) -> BoxedStrategy<Value> {
        let mut arms: Vec<Arm<Value>> = vec![
            (5, self.num.clone().prop_map(Value::Num).boxed()),
            (1, self.cond.clone().prop_map(Value::Cond).boxed()),
        ];
        if profile.has(Feature::Strings) {
            arms.push((3, self.text.clone().prop_map(Value::Text).boxed()));
        }
        if profile.has(Feature::Lists) {
            arms.push((4, self.list.clone().prop_map(Value::List).boxed()));
        }
        if profile.has(Feature::Items) {
            arms.push((3, self.item().prop_map(Value::Item).boxed()));
        }
        if profile.has(Feature::Optionals) {
            arms.push((3, self.maybe.clone().prop_map(Value::Maybe).boxed()));
        }
        if profile.has(Feature::Elements) {
            arms.push((3, self.many().prop_map(Value::Many).boxed()));
        }
        if profile.has(Feature::Unions) {
            arms.push((3, self.shape().prop_map(Value::Shape).boxed()));
            arms.push((3, pick().prop_map(Value::Field).boxed()));
        }
        if profile.has(Feature::Records) && fresh {
            arms.push((2, Just(Value::Counts).boxed()));
            arms.push((2, Just(Value::Groups).boxed()));
        }
        one_of(arms)
    }
}

/// Who may assign a variable.
fn writers() -> BoxedStrategy<Writers> {
    one_of(vec![
        (4, Just(Writers::Nobody).boxed()),
        (3, Just(Writers::Anyone).boxed()),
        (2, Just(Writers::Closures).boxed()),
    ])
}

/// Statements that hold no other statement.
fn simple_statements(profile: Profile, level: &Level) -> Vec<Arm<Stmt>> {
    let num = || level.num.clone();
    // A copy of a variable is what most passes forward, move or merge.
    let mut copies: Vec<Arm<Value>> = vec![(
        3,
        pick().prop_map(|from| Value::Num(Num::Var(from))).boxed(),
    )];
    if profile.has(Feature::Lists) {
        copies.push((
            1,
            pick().prop_map(|from| Value::List(List::Var(from))).boxed(),
        ));
    }
    if profile.has(Feature::Items) {
        copies.push((
            1,
            pick().prop_map(|from| Value::Item(Item::Var(from))).boxed(),
        ));
    }
    if profile.has(Feature::Strings) {
        copies.push((
            1,
            pick().prop_map(|from| Value::Text(Text::Var(from))).boxed(),
        ));
    }
    let mut arms: Vec<Arm<Stmt>> = vec![
        (5, level.value(profile, false).prop_map(Stmt::Log).boxed()),
        (
            9,
            (writers(), level.value(profile, true))
                .prop_map(|(writers, value)| Stmt::Let(writers, value))
                .boxed(),
        ),
        (
            4,
            (writers(), one_of(copies))
                .prop_map(|(writers, value)| Stmt::Let(writers, value))
                .boxed(),
        ),
        (
            4,
            (pick(), level.value(profile, false))
                .prop_map(|(target, value)| Stmt::Assign(target, value))
                .boxed(),
        ),
        (
            2,
            (pick(), pick())
                .prop_map(|(target, step)| Stmt::Step(target, step))
                .boxed(),
        ),
    ];
    if profile.has(Feature::Lists) {
        let push = (pick(), any::<bool>(), num())
            .prop_map(|(list, indexed, value)| Stmt::Push(list, indexed, value));
        let set =
            (pick(), pick(), num()).prop_map(|(list, at, value)| Stmt::SetElement(list, at, value));
        arms.push((3, push.boxed()));
        arms.push((2, set.boxed()));
        arms.push((1, pick().prop_map(Stmt::Reverse).boxed()));
    }
    if profile.has(Feature::Items) {
        let field = one_of(vec![
            (2, num().prop_map(Field::Number).boxed()),
            (1, level.text.clone().prop_map(Field::Text).boxed()),
            (1, level.list.clone().prop_map(Field::List).boxed()),
            (1, level.maybe.clone().prop_map(Field::Optional).boxed()),
        ]);
        let set = (pick(), field).prop_map(|(item, field)| Stmt::SetField(item, field));
        arms.push((3, set.boxed()));
    }
    if profile.has(Feature::Records) {
        let count =
            (pick(), pick(), num()).prop_map(|(record, key, by)| Stmt::Count(record, key, by));
        let group = (pick(), pick(), any::<bool>(), num())
            .prop_map(|(record, key, seeded, value)| Stmt::Group(record, key, seeded, value));
        arms.push((3, count.boxed()));
        arms.push((3, group.boxed()));
    }
    if profile.has(Feature::Elements) {
        arms.extend(element_writes(level));
    }
    if profile.has(Feature::Unions) {
        let give = (pick(), num()).prop_map(|(shape, by)| Stmt::Give(shape, by));
        arms.push((1, give.boxed()));
    }
    if profile.has(Feature::Closures) {
        let run = (pick(), num()).prop_map(|(closure, argument)| Stmt::Run(closure, argument));
        arms.push((8, run.boxed()));
    }
    arms
}

/// Statements that write a list of strings, items or unions.
fn element_writes(level: &Level) -> Vec<Arm<Stmt>> {
    let set =
        (pick(), pick(), level.one()).prop_map(|(list, at, value)| Stmt::SetOne(list, at, value));
    let add = (pick(), level.one()).prop_map(|(list, value)| Stmt::AddOne(list, value));
    let cut = (pick(), pick()).prop_map(|(list, how)| Stmt::Cut(list, how));
    vec![(2, set.boxed()), (2, add.boxed()), (2, cut.boxed())]
}

/// Statements that write a variable or what one holds. A closure starts with
/// some: one that writes nothing it captures tests little.
fn writes(profile: Profile, level: &Level) -> BoxedStrategy<Stmt> {
    let num = || level.num.clone();
    let assign = (pick(), level.value(profile, false))
        .prop_map(|(target, value)| Stmt::Assign(target, value));
    let mut arms: Vec<Arm<Stmt>> = vec![
        (
            3,
            (pick(), pick())
                .prop_map(|(target, step)| Stmt::Step(target, step))
                .boxed(),
        ),
        (2, assign.boxed()),
    ];
    if profile.has(Feature::Lists) {
        let push = (pick(), any::<bool>(), num())
            .prop_map(|(list, indexed, value)| Stmt::Push(list, indexed, value));
        arms.push((2, push.boxed()));
    }
    if profile.has(Feature::Items) {
        let set =
            (pick(), num()).prop_map(|(item, value)| Stmt::SetField(item, Field::Number(value)));
        arms.push((1, set.boxed()));
    }
    if profile.has(Feature::Elements) {
        arms.extend(element_writes(level));
    }
    one_of(arms)
}

/// Statements that leave the block they are in.
fn jumps(profile: Profile, level: &Level) -> Vec<Arm<Stmt>> {
    let mut arms: Vec<Arm<Stmt>> = vec![(1, level.num.clone().prop_map(Stmt::Return).boxed())];
    if profile.has(Feature::Loops) {
        arms.push((2, any::<bool>().prop_map(Stmt::Break).boxed()));
        arms.push((2, any::<bool>().prop_map(Stmt::Continue).boxed()));
    }
    if profile.has(Feature::Exceptions) {
        arms.push((2, level.text.clone().prop_map(Stmt::Throw).boxed()));
    }
    arms
}

/// Statements over blocks of `inner`.
fn compound_statements(
    profile: Profile,
    level: &Level,
    inner: &BoxedStrategy<Vec<Stmt>>,
) -> Vec<Arm<Stmt>> {
    let block = || inner.clone();
    let mut arms: Vec<Arm<Stmt>> = vec![(
        3,
        (level.cond.clone(), block(), block())
            .prop_map(|(test, then, other)| Stmt::If(test, then, other))
            .boxed(),
    )];
    if profile.has(Feature::Loops) {
        let mut heads: Vec<Arm<Head>> = vec![
            (3, pick().prop_map(Head::Up).boxed()),
            (1, pick().prop_map(Head::Down).boxed()),
            (
                1,
                (level.cond.clone(), pick())
                    .prop_map(|(test, fuel)| Head::While(test, fuel))
                    .boxed(),
            ),
            (
                1,
                (level.cond.clone(), pick())
                    .prop_map(|(test, fuel)| Head::Do(test, fuel))
                    .boxed(),
            ),
        ];
        if profile.has(Feature::Lists) {
            heads.push((2, pick().prop_map(Head::OverLength).boxed()));
            heads.push((2, pick().prop_map(Head::Of).boxed()));
        }
        if profile.has(Feature::Elements) {
            heads.push((1, pick().prop_map(Head::OverLength).boxed()));
            heads.push((2, pick().prop_map(Head::Each).boxed()));
        }
        let looped = (any::<bool>(), one_of(heads), block())
            .prop_map(|(labelled, head, body)| Stmt::Loop(labelled, head, body));
        arms.push((5, looped.boxed()));
    }
    if profile.has(Feature::Exceptions) {
        let guarded = (block(), block(), option::of(block()))
            .prop_map(|(body, handler, last)| Stmt::Try(body, handler, last));
        arms.push((4, guarded.boxed()));
    }
    if profile.has(Feature::Closures) {
        let first = vec(writes(profile, level), 0..3);
        let closure = (any::<bool>(), first, block(), level.num.clone()).prop_map(
            |(parameter, mut body, rest, result)| {
                body.extend(rest);
                Stmt::Closure(parameter, body, result)
            },
        );
        arms.push((8, closure.boxed()));
    }
    if profile.has(Feature::Optionals) {
        let present =
            (pick(), block()).prop_map(|(optional, body)| Stmt::IfPresent(optional, body));
        arms.push((3, present.boxed()));
    }
    if profile.has(Feature::Elements) {
        let at = one_of(vec![
            (2, pick().prop_map(Index::Small).boxed()),
            (2, pick().prop_map(Index::Var).boxed()),
            (1, Just(Index::Last).boxed()),
        ]);
        let written = option::weighted(0.4_f64, (pick(), level.cond.clone()));
        let held = (pick(), at, written).prop_map(|(list, at, written)| Held { list, at, written });
        let hold =
            (held.prop_map(Box::new), block()).prop_map(|(held, body)| Stmt::Hold(held, body));
        arms.push((8, hold.boxed()));
        let walked =
            (pick(), pick(), level.one(), pick()).prop_map(|(list, first, new, how)| Walked {
                list,
                first,
                new,
                how,
            });
        let last = (walked.prop_map(Box::new), block())
            .prop_map(|(walked, body)| Stmt::Last(walked, body));
        arms.push((3, last.boxed()));
        let written = option::weighted(0.7_f64, (pick(), 0..3_u8, level.cond.clone()));
        let values = vec(level.one(), 1..4);
        let looked = (pick(), values, pick(), pick(), written, pick()).prop_map(
            |(kind, values, key, test, written, how)| Looked {
                kind,
                values,
                key,
                test,
                written,
                how,
            },
        );
        let look = (looked.prop_map(Box::new), block())
            .prop_map(|(looked, body)| Stmt::Look(looked, body));
        arms.push((6, look.boxed()));
    }
    if profile.has(Feature::Unions) {
        let narrow = (pick(), pick(), pick(), block(), block()).prop_map(
            |(value, form, let_through, then, other)| {
                Stmt::Narrow(value, form, let_through, then, other)
            },
        );
        arms.push((8, narrow.boxed()));
    }
    arms
}

/// The declarations a program starts with: something for the statements of its
/// features to work on.
fn first_statements(profile: Profile, level: &Level) -> BoxedStrategy<Vec<Stmt>> {
    let mut first = Vec::new();
    if profile.has(Feature::Elements) {
        let items = (pick(), vec(level.one(), 2..5));
        let list = items.prop_map(|(kind, items)| Value::Many(Many::Literal(kind, items)));
        first.push(list.boxed());
    }
    if profile.has(Feature::Unions) {
        first.push(level.shape().prop_map(Value::Shape).boxed());
    }
    let declared: Vec<_> = first
        .into_iter()
        .map(|value| (writers(), value).prop_map(|(writers, value)| Stmt::Let(writers, value)))
        .collect();
    declared.boxed()
}

/// The arms of a union type.
fn union(profile: Profile) -> BoxedStrategy<Vec<Vec<Pick>>> {
    if profile.has(Feature::Unions) {
        vec(vec(pick(), 1..5), 2..5).boxed()
    } else {
        Just(Vec::new()).boxed()
    }
}

/// Programs of `profile`.
pub(crate) fn programs(profile: Profile) -> BoxedStrategy<Program> {
    let leaves = Level::leaves(profile);
    let level = (0..EXPRESSION_DEPTH).fold(leaves, |level, _| level.deeper(profile));
    let simple = simple_statements(profile, &level);
    let mut nested = simple.clone();
    nested.extend(jumps(profile, &level));
    let mut block = vec(one_of(nested.clone()), 0..4).boxed();
    for _ in 1..STATEMENT_DEPTH {
        let mut arms = nested.clone();
        arms.extend(compound_statements(profile, &level, &block));
        block = vec(one_of(arms), 0..5).boxed();
    }
    let mut top = simple;
    top.extend(compound_statements(profile, &level, &block));
    let first = first_statements(profile, &level);
    let helper = (block, level.num).prop_map(|(body, result)| Helper { body, result });
    let body = (first, vec(one_of(top), 4..18)).prop_map(|(mut first, rest)| {
        first.extend(rest);
        first
    });
    (union(profile), vec(helper, 0..2), body, any::<u32>())
        .prop_map(|(union, helpers, body, tail)| Program {
            union,
            helpers,
            body,
            tail,
        })
        .boxed()
}
