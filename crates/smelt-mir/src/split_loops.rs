//! Which of the loops marked `@parallel` can run on several cores.
//!
//! ```text
//! // @parallel
//! for (const one of readings) if (score(one.rain) > limit) wet++;
//! ```
//!
//! A piece of such a loop is the ordinary loop over a part of the list, with variables of
//! its own for what the turns add up. The pieces are put together in order, so the program
//! has to give the same as one loop: a turn may read only what no other turn writes, and
//! what it adds to has to be something that can be cut and joined, as a count or a largest
//! value (`docs/design/multi-core.md`; `proofs/src/Split.antt`).
//!
//! Nothing is split that the program does not mark, and a loop that stays on one core is
//! told to the author with the first reason found.

mod folds;
mod piece;
mod shape;
mod turn;

use std::cmp::Reverse;
use std::collections::BTreeSet;

use smelt_hir::marks::MarkedLoop;
use smelt_hir::{Span, Symbol};

pub use folds::{Better, Fold};
pub use piece::Piece;
pub use shape::Counting;

use crate::{BodyOwner, LocalId, Mir, MirBody, ReadOnlyArguments};
use shape::{Region, naturals, steps};
use turn::Reading;

/// What a value is that cannot be used on several threads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    /// A text or a symbol.
    Text,
    /// A value that is one object at each place it goes to.
    Object,
    /// A value of no static type.
    Untyped,
    /// A value of a type parameter, with its name.
    Generic(String),
    /// A value of one of several types.
    Several,
}

/// Why a marked loop stays on one core. The fields hold names of the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// It has no end that it counts to, and no list.
    NoEnd,
    /// It walks a `Map`, a `Set` or an iterator.
    NotAList,
    /// A turn changes the counter, the end or the list.
    ChangesEnd(String),
    /// It puts a list in order.
    Sort,
    /// A value that cannot be on another thread, and whether it is in the one named.
    Value {
        /// The name of the variable, where it has one.
        name: Option<String>,
        /// Whether the variable is a list or a record with such values in it.
        holds: bool,
        /// What the value is.
        kept: Kept,
    },
    /// A list of Python's whole numbers, which have no limit, is read from outside the turn.
    BigNumbers(String),
    /// A list from outside the turn is given to a function.
    HandsList(String, String),
    /// A property whose read runs code.
    Getter(String),
    /// A turn writes what others can see.
    WritesShared(String),
    /// A turn writes a variable of the module.
    WritesGlobal(String),
    /// A variable goes from one turn to the next, and is no fold.
    Carried(String),
    /// A sum whose terms may not be whole.
    Inexact(String),
    /// A turn reads what the turns add to.
    ReadsFold(String),
    /// A variable is changed in two ways.
    SeveralFolds(String),
    /// A list that is added to may have another name.
    Aliased(String),
    /// A turn reads a list that another may write.
    ReadsWritten(String),
    /// A turn gives something that cannot leave its thread.
    Gives(&'static str),
    /// A turn gives a new object.
    NewObject,
    /// A loop in the turn may not end.
    MayNotEnd,
    /// A function calls itself.
    CallsItself(String),
    /// The loop can stop early, and a function that it calls has a loop.
    LoopInCall(String),
    /// An operation that is not known to work on any thread.
    Operation(String),
    /// A function that is not known here is called.
    UnknownCall,
    /// The turn waits.
    Waits,
    /// A variable of the module holds something else than a number or a boolean.
    GlobalValue(String),
    /// Nothing prevents it, but such loops are not split yet.
    NotYet,
}

impl Why {
    /// The reason in words, for the author of the program.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::NoEnd => "it does not count to an end, and walks no list".to_owned(),
            Self::NotAList => "it walks something other than a list".to_owned(),
            Self::ChangesEnd(name) => {
                format!("a turn changes `{name}`, which says how long the loop goes on")
            }
            Self::Sort => "a sort gains nothing on several cores".to_owned(),
            Self::Value { name, holds, kept } => value_text(name.as_deref(), *holds, kept),
            Self::BigNumbers(name) => format!(
                "`{name}` holds whole numbers of any size, which cannot be used on several threads yet"
            ),
            Self::HandsList(name, callee) => {
                format!("a turn gives the list `{name}` to `{callee}`, which cannot be split yet")
            }
            Self::Getter(name) => format!("`{name}` is a getter, which runs code"),
            Self::WritesShared(name) => format!("a turn writes `{name}`, which others can see"),
            Self::WritesGlobal(name) => {
                format!("a turn writes `{name}`, a variable of the module")
            }
            Self::Carried(name) => format!("`{name}` goes from one turn to the next"),
            Self::Inexact(name) => format!(
                "`{name}` adds numbers that may not be whole, and such a sum depends on the order; a count or a largest value can be split"
            ),
            Self::ReadsFold(name) => format!("a turn reads `{name}`, which the turns add to"),
            Self::SeveralFolds(name) => format!("`{name}` is changed in more than one way"),
            Self::Aliased(name) => format!("`{name}` may be a list that is used elsewhere"),
            Self::ReadsWritten(name) => {
                format!("a turn reads `{name}`, which another turn may write")
            }
            Self::Gives(what) => format!("a turn gives {what}, which cannot leave its thread"),
            Self::NewObject => "a turn gives a new object, which cannot be split yet".to_owned(),
            Self::MayNotEnd => "a loop in it may not end".to_owned(),
            Self::CallsItself(name) => format!("`{name}` calls itself"),
            Self::LoopInCall(name) => format!(
                "the loop can stop early, and `{name}` has a loop that could not be told to stop"
            ),
            Self::Operation(name) => format!("`{name}` is not known to work on several threads"),
            Self::UnknownCall => "it calls a function that is not known here".to_owned(),
            Self::NotYet => "such a loop cannot be split yet".to_owned(),
            Self::Waits => "it waits for something".to_owned(),
            Self::GlobalValue(name) => format!(
                "`{name}` is a variable of the module that holds more than a number or a boolean"
            ),
        }
    }
}

/// What to say of a value that cannot be used on several threads.
fn value_text(name: Option<&str>, holds: bool, kept: &Kept) -> String {
    let subject = name.map_or_else(|| "a value in it".to_owned(), |name| format!("`{name}`"));
    let verb = if holds { "holds" } else { "is" };
    let what = match (kept, holds) {
        (Kept::Text, _) => "text",
        (Kept::Object, false) => "an object",
        (Kept::Object, true) => "objects",
        (Kept::Untyped, false) => return format!("{subject} has no type"),
        (Kept::Untyped, true) => return format!("{subject} holds values without a type"),
        (Kept::Generic(param), _) => {
            return format!("{subject} {verb} of type `{param}`, which may be an object");
        }
        (Kept::Several, false) => return format!("{subject} is of one of several types"),
        (Kept::Several, true) => return format!("{subject} holds values of several types"),
    };
    format!("{subject} {verb} {what}, which cannot be used on several threads")
}

/// A mark that has no effect, or a loop of it that stays on one core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The mark.
    pub mark: Span,
    /// The loop, and why it stays on one core. Without one there is no loop below the mark.
    pub stays: Option<Stays>,
}

/// A loop that stays on one core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stays {
    /// The loop.
    pub at: Span,
    /// The reason.
    pub why: Why,
    /// The function that the loop calls and that the reason is in.
    pub callee: Option<String>,
    /// What prevents it, where that is one place.
    pub place: Option<Span>,
}

/// What repeats its turns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    /// A loop of blocks, by the position of its first block and of all of them.
    Blocks {
        /// The block that asks whether there is another turn.
        head: usize,
        /// All blocks of the loop.
        blocks: BTreeSet<usize>,
        /// What it counts.
        counting: Counting,
    },
    /// A method of a list that calls a closure for each element, by the local that gets
    /// the result.
    Method(LocalId),
}

/// A marked loop that can run on several cores.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitLoop {
    /// The body it is in.
    pub owner: BodyOwner,
    /// What repeats its turns.
    pub shape: Shape,
    /// What the turns add to.
    pub folds: Vec<Fold>,
    /// The variables of the module that a turn reads.
    pub globals: BTreeSet<u32>,
    /// Whether a turn can end the loop, by leaving it or by throwing.
    pub can_stop: bool,
    /// What to write a piece from, for the loops that are split already.
    pub piece: Option<Piece>,
}

/// The answer for every loop that the program marks `@parallel`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SplitLoops {
    /// Those that can be split.
    pub split: Vec<SplitLoop>,
    /// The marks and loops that have no effect.
    pub refused: Vec<Refused>,
    /// Of `split`, those that the back end cannot write yet.
    pub unbuilt: Vec<Refused>,
}

/// Why a loop is not split, before it is known which mark asks.
#[derive(Debug)]
struct Stop {
    /// The reason.
    why: Why,
    /// Where it is.
    at: Option<Span>,
    /// The function that it is in, if the loop calls it.
    callee: Option<String>,
}

impl Stop {
    /// `why`, at `at` in the loop itself.
    const fn new(why: Why, at: Span) -> Self {
        Self {
            why,
            at: Some(at),
            callee: None,
        }
    }
}

/// A place in the program that repeats what a mark speaks of.
struct Candidate<'mir> {
    /// The body it is in.
    body: MirBody<'mir>,
    /// What it repeats, in the source.
    turn: Span,
    /// The loop, or the result of the method.
    found: Result<shape::Natural, LocalId>,
}

impl SplitLoops {
    /// Decide for the marks of `mir`. `is_direct` says whether the records of a type are
    /// stored where they are used, without a handle, and `read_only` which arguments a function
    /// only reads.
    #[must_use]
    pub fn of(
        mir: &Mir,
        is_direct: &dyn Fn(Symbol) -> bool,
        read_only: &ReadOnlyArguments,
    ) -> Self {
        let mut answer = Self::default();
        for mark in &mir.parallel_marks {
            if mark.loops.is_empty() {
                answer.refused.push(Refused {
                    mark: mark.at,
                    stays: None,
                });
            }
            for marked in &mark.loops {
                match decide(mir, is_direct, read_only, marked) {
                    Ok(found) => {
                        if found.iter().any(|one| one.piece.is_none()) {
                            answer.unbuilt.push(Refused {
                                mark: mark.at,
                                stays: Some(Stays {
                                    at: marked.at,
                                    why: Why::NotYet,
                                    callee: None,
                                    place: None,
                                }),
                            });
                        }
                        answer.split.extend(found);
                    }
                    Err(stop) => answer.refused.push(Refused {
                        mark: mark.at,
                        stays: Some(Stays {
                            at: marked.at,
                            why: stop.why,
                            callee: stop.callee,
                            place: stop.at,
                        }),
                    }),
                }
            }
        }
        answer
    }
}

/// The loops that `marked` became, one for each instance of the function it is in.
fn decide(
    mir: &Mir,
    is_direct: &dyn Fn(Symbol) -> bool,
    read_only: &ReadOnlyArguments,
    marked: &MarkedLoop,
) -> Result<Vec<SplitLoop>, Stop> {
    if marked.is_sort {
        return Err(Stop {
            why: Why::Sort,
            at: None,
            callee: None,
        });
    }
    let found = outermost(mir, marked.body);
    if found.is_empty() {
        return Err(Stop {
            why: Why::NotAList,
            at: None,
            callee: None,
        });
    }
    found
        .into_iter()
        .map(|candidate| {
            let reading = Reading::new(mir, is_direct, read_only);
            match candidate.found {
                Ok(natural) => reading.blocks(&Region::of(candidate.body, natural)),
                Err(result) => reading.method(candidate.body, result),
            }
        })
        .collect()
}

/// What repeats the code at `turn`, and is in nothing else there that repeats.
fn outermost(mir: &Mir, turn: Span) -> Vec<Candidate<'_>> {
    let inside =
        |span: Span| span.file == turn.file && turn.start <= span.start && span.end <= turn.end;
    let mut found = Vec::new();
    for body in mir.bodies() {
        let spans = || body.blocks.iter().map(|block| block.span);
        if spans().any(inside) {
            for natural in naturals(body) {
                let first = body.blocks.get(natural.head).into_iter();
                let next = first.clone().filter_map(|head| head.terminator.as_ref());
                let entered = next
                    .flat_map(crate::Terminator::successors)
                    .map(crate::BlockId::index)
                    .filter(|block| natural.blocks.contains(block));
                let starts = entered
                    .chain([natural.head])
                    .filter_map(|block| body.blocks.get(block));
                if let Some(start) = starts.map(|block| block.span).find(|span| inside(*span)) {
                    found.push(Candidate {
                        body,
                        turn: start,
                        found: Ok(natural),
                    });
                }
            }
        }
        for step in (0..body.blocks.len()).flat_map(|block| steps(body, block)) {
            if let Some(closure) = step
                .value()
                .and_then(|value| turn::callback(mir, body, value))
                && inside(closure.span)
                && let Some(result) = step.dest
            {
                found.push(Candidate {
                    body,
                    turn: closure.span,
                    found: Err(result),
                });
            }
        }
    }
    let widest = found
        .iter()
        .map(|one| (one.turn.start, Reverse(one.turn.end)))
        .min();
    found.retain(|one| Some((one.turn.start, Reverse(one.turn.end))) == widest);
    // Two loops that begin with the same statement: the outer one has more blocks.
    let size = |one: &Candidate<'_>| one.found.as_ref().map_or(0, |natural| natural.blocks.len());
    let largest: Vec<(BodyOwner, usize)> = found
        .iter()
        .map(|one| (one.body.owner, size(one)))
        .collect();
    found.retain(|one| {
        largest
            .iter()
            .all(|(owner, count)| *owner != one.body.owner || *count <= size(one))
    });
    found
}

#[cfg(test)]
mod tests;
