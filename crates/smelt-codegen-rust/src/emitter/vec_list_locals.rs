//! Which list locals are emitted as a plain `Vec<T>` instead of a `SmeltList<T>`.
//!
//! `SmeltList<T>` is a JavaScript array: an identity plus a shared
//! `Rc<RefCell<Vec<T>>>`, so every handle observes every write. A list the
//! function's own frame owns needs none of that. `smelt_mir::list_escape`
//! proves which lists those are ([`EmitContext::frame_owned_lists`]): built
//! fresh in this frame, named by one local at a time, and either never seen
//! outside the frame (`LocalImmutable`/`LocalMutated`) or seen only after a
//! *move* of that local hands the buffer out (`HandedOff`) — the move is the
//! local's last use, so nothing in the frame reads the buffer afterwards.
//!
//! A team porting such a function by hand keeps the elements in a `Vec<T>`
//! and builds the shared array only where it leaves:
//!
//! ```text
//! let mut yes: Vec<f64> = Vec::new();   // was SmeltList::from(vec![])
//! yes.push(x);                          // was yes.borrow_mut().push(x)
//! (SmeltList::from(yes), ...)           // the hand-off
//! ```
//!
//! # Behaviour and type preservation
//!
//! The lowering changes where the elements live, never what any reader sees:
//!
//! * up to the hand-off the frame is the buffer's only observer, so reads and
//!   writes through the `Vec` are exactly the reads and writes the shared
//!   buffer would have answered;
//! * at the hand-off `SmeltList::from(vec)` mints the array the source
//!   publishes; the frame never names the buffer again, so no write can be
//!   lost and no identity can be compared across the two representations;
//! * element types are untouched: a `Vec<T>` holds exactly the `T` the
//!   `SmeltList<T>` held, and the published value has the declared type.
//!
//! # The whitelist
//!
//! Soundness comes from the MIR verdict; this module only decides which of
//! those lists the emitter can *spell* as a `Vec`. It is a whitelist in the
//! style of [`super::typeof_str_locals`]: every definition and every read of
//! the local must be a shape listed here, or the local keeps `SmeltList<T>`.
//! A shape that is not listed (a call argument, an index write, a list
//! method) can only ever lower the count, never reach an emitter that does
//! not know the local is a `Vec`.
//!
//! Definitions:
//! * a list literal (`[]`, `[a, b]`), rendered `vec![..]`;
//! * a move from another accepted local (lowering's chain of temporaries);
//! * any other operation that mints a fresh list (`slice`, `map`,
//!   `Array(n)`, ...), and a plain statically resolved call whose summary
//!   returns a fresh list: rendered as for a shared list, then
//!   `Into::<Vec<_>>::into`, which takes the elements of the one handle.
//!
//! A local is only worth a `Vec` when the frame works on it in place (one of
//! the native reads below) or moves it into another accepted local. One that
//! is only built and handed off would be built shared, unwrapped and wrapped
//! again, so it keeps `SmeltList<T>`.
//!
//! Reads:
//! * the receiver of `push` and of a length read (`Vec` has both), and the
//!   base of an element write `xs[i] = v` (grown with `resize`, written
//!   through `IndexMut`);
//! * the base of an element read `xs[i]`, in any position but a callee
//!   (rendered through [`super::list_read_expr`], which reads a `Vec` in place),
//!   and the receiver of one that may find nothing ([`Rvalue::OptionalIndex`]);
//! * a hand-off: the moved operand of a `return`, a tuple/list/struct
//!   literal element, a pushed item, a stored element, or a plain
//!   `let`/assignment. The
//!   operand renders `SmeltList::from(xs)`, or the bare `Vec` when the
//!   destination is itself an accepted local.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Type, TypeId};
use smelt_mir::{
    Callee, FuncId, LocalId, LocalInit, Mir, MirFunction, Operand, Place, Read, Rvalue, Statement,
    Terminator,
};

/// The list locals of `function` to emit as `Vec<T>`.
///
/// `owned` is the MIR verdict ([`super::EmitContext::frame_owned_lists`]);
/// the result is its subset whose every definition and read the emitter can
/// spell against a `Vec`.
///
/// In a Python program that can put a value of another type in a list
/// (`has_strays`), a list made of another one's items may hold it, which only
/// a `SmeltList` can.
pub(super) fn vec_list_locals(
    mir: &Mir,
    function: &MirFunction,
    owned: &HashSet<LocalId>,
    has_strays: bool,
) -> HashSet<LocalId> {
    let mut candidates: HashSet<LocalId> = owned
        .iter()
        .copied()
        .filter(|local| is_plain_list_local(mir, function, *local))
        .collect();
    if candidates.is_empty() {
        return candidates;
    }
    let uses = ListUses::of(function, &candidates);
    candidates.retain(|local| {
        uses.of_local(*local)
            .is_some_and(|list| list.is_spelled_as_vec() && !(has_strays && list.may_hold_a_stray))
    });
    // A transfer between two locals is only spelled as a bare move when both
    // are `Vec`s, so dropping one can disqualify another: shrink to a fixed
    // point.
    loop {
        let kept: HashSet<LocalId> = candidates
            .iter()
            .copied()
            .filter(|local| {
                uses.of_local(*local).is_some_and(|list| {
                    // A local read only by hand-offs gains nothing from a `Vec`:
                    // its value would be built as a shared list, unwrapped, and
                    // wrapped again where it leaves. One that is moved whole into
                    // another candidate (lowering's chain of temporaries) travels on.
                    let is_worth_a_vec = list.native > 0
                        || list.moved_into.iter().any(|dest| candidates.contains(dest));
                    is_worth_a_vec && list.moved_from.iter().all(|it| candidates.contains(it))
                })
            })
            .collect();
        if kept.len() == candidates.len() {
            return candidates;
        }
        candidates = kept;
    }
}

/// [`vec_list_locals`] for every function of `mir`, from the same MIR verdict
/// the emitter reads; functions with none are left out.
pub(crate) fn by_function(mir: &Mir, has_strays: bool) -> HashMap<FuncId, HashSet<LocalId>> {
    let context_free = smelt_mir::analyze_list_escapes(mir);
    context_free
        .into_iter()
        .filter_map(|body| {
            let smelt_mir::BodyKey::Function(id) = body.key else {
                return None;
            };
            let function = mir.functions.get(usize::try_from(id.0).ok()?)?;
            let owned = body
                .locals
                .iter()
                .filter(|fact| fact.class.is_frame_owned())
                .map(|fact| fact.local)
                .collect::<HashSet<_>>();
            let lowered = vec_list_locals(mir, function, &owned, has_strays);
            (!lowered.is_empty()).then_some((id, lowered))
        })
        .collect()
}

/// Whether `local` is an ordinary definitely-assigned, non-parameter local of
/// a plain list type (not optional, not erased).
fn is_plain_list_local(mir: &Mir, function: &MirFunction, local: LocalId) -> bool {
    if function.params.contains(&local) {
        return false;
    }
    function
        .locals
        .get(usize::try_from(local.0).unwrap_or(usize::MAX))
        .is_some_and(|decl| decl.init == LocalInit::Definite && is_list_ty(mir, decl.ty))
}

/// The declared type of `local`.
fn local_ty(function: &MirFunction, local: LocalId) -> Option<TypeId> {
    function
        .locals
        .get(usize::try_from(local.0).unwrap_or(usize::MAX))
        .map(|decl| decl.ty)
}

/// Whether `ty` is `Type::List`.
fn is_list_ty(mir: &Mir, ty: TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::List(_)))
}

/// What a body does with one of its lists.
#[derive(Debug, Default)]
struct ListUse {
    /// Every read of the local.
    total: usize,
    /// Reads a `Vec` answers in place: an element read or write, a `push`, a
    /// length read.
    native: usize,
    /// Moves that hand the buffer out.
    hand_offs: usize,
    /// Whether some write gives it a value the emitter does not spell as a `Vec`.
    is_given_another_value: bool,
    /// The locals of its type that are moved whole into it.
    moved_from: Vec<LocalId>,
    /// The other locals it is moved whole into.
    moved_into: Vec<LocalId>,
    /// Whether it is given the items of another list, or a list that a call
    /// answers.
    may_hold_a_stray: bool,
}

impl ListUse {
    /// Whether every read sits in a position the emitter spells against a
    /// `Vec`, and so does every write, if the lists moved into it are `Vec`s.
    const fn is_spelled_as_vec(&self) -> bool {
        self.total == self.native.saturating_add(self.hand_offs) && !self.is_given_another_value
    }
}

/// The uses of some lists of a body, found in one walk: a walk for each list
/// makes a long function slow to emit.
///
/// Counts every read and the supported ones through the same walk, so an
/// rvalue or terminator shape this module has not considered can only lower
/// the supported tally, never pass unnoticed.
struct ListUses<'mir> {
    /// The body.
    function: &'mir MirFunction,
    /// The use of each list asked for.
    lists: HashMap<LocalId, ListUse>,
}

impl<'mir> ListUses<'mir> {
    /// The uses of `lists` in `function`.
    fn of(function: &'mir MirFunction, lists: &HashSet<LocalId>) -> Self {
        let unused = lists.iter().map(|it| (*it, ListUse::default()));
        let mut uses = Self {
            function,
            lists: unused.collect(),
        };
        for block in &function.blocks {
            for statement in &block.statements {
                uses.add_statement(statement);
            }
            if let Some(terminator) = &block.terminator {
                uses.add_terminator(terminator);
            }
        }
        uses
    }

    /// The use of `local`, one of the lists asked for.
    fn of_local(&self, local: LocalId) -> Option<&ListUse> {
        self.lists.get(&local)
    }

    /// Notes something about `local`, if it is one of the lists asked for.
    fn note(&mut self, local: LocalId, add: impl FnOnce(&mut ListUse)) {
        if let Some(list) = self.lists.get_mut(&local) {
            add(list);
        }
    }

    /// Counts a read of `local`, of any kind.
    fn add_read(&mut self, local: LocalId) {
        self.note(local, |it| it.total = it.total.saturating_add(1));
    }

    /// Counts a read of `local` that a `Vec` answers in place.
    fn add_native(&mut self, local: LocalId) {
        self.note(local, |it| it.native = it.native.saturating_add(1));
    }

    /// Counts `operand`, which is read: once for each local it reads, however
    /// often it names it.
    fn add_operand(&mut self, operand: &Operand) {
        let mut read = Vec::new();
        operand.read_locals(&mut |local| {
            if !read.contains(&local) {
                read.push(local);
            }
        });
        for local in read {
            self.add_read(local);
        }
        if let Some(list) = element_read(operand) {
            self.add_native(list);
        }
    }

    /// Calling an element (`handlers[0]()`) also passes the list as `this`, which
    /// is the shared array: a second read, in no supported position.
    fn add_called(&mut self, callee: Option<&Operand>) {
        if let Some(list) = callee.and_then(element_read) {
            self.add_read(list);
        }
    }

    /// Counts `operand` as a hand-off, if it moves a local whole.
    fn add_hand_off(&mut self, operand: &Operand) {
        if let Operand::Move(Place::Local(local)) = operand {
            self.note(*local, |it| it.hand_offs = it.hand_offs.saturating_add(1));
        }
    }

    /// Adds what `statement` does.
    fn add_statement(&mut self, statement: &Statement) {
        statement.reads(|read| match read {
            Read::Base(base) => self.add_read(base),
            Read::Operand(operand) => self.add_operand(operand),
        });
        match statement {
            Statement::Assign { dest, value }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } => {
                self.add_supported_reads(value);
                self.add_called(called_value(value));
                self.add_definition(*dest, value);
            }
            Statement::AssignPlace { place, value } => {
                // `xs[i] = v` grows and writes the `Vec` in place; the base is the
                // one read of the list the place itself makes. A field write through
                // the list and a write into a global are not spelled against a `Vec`.
                if let Place::Index { base, index, .. } = place {
                    if !index.reads_local(*base) {
                        self.add_native(*base);
                    }
                    if let Rvalue::Use(operand) = value {
                        self.add_hand_off(operand);
                    }
                }
                self.add_called(called_value(value));
            }
            Statement::DictEntryUpdate { current, .. } => {
                self.note(*current, |it| it.is_given_another_value = true);
            }
            Statement::StorageLive(_) => {}
        }
    }

    /// Counts the operands of `value`, given to a local, that read the whole of a
    /// list in a supported position: a `push` or length receiver (native), or a
    /// hand-off. Element reads are counted wherever they sit
    /// ([`Self::add_operand`]).
    fn add_supported_reads(&mut self, value: &Rvalue) {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "a whitelist: every rvalue not listed reads the list in an unsupported position"
        )]
        match value {
            Rvalue::ListPush { list, item } => {
                self.add_receiver(list);
                self.add_hand_off(item);
            }
            Rvalue::Len { operand } | Rvalue::IsEmpty { operand, .. } => self.add_receiver(operand),
            // `xs[i]` as an `Option`: `Vec::get` in place.
            Rvalue::OptionalIndex {
                receiver, index, ..
            } if !receiver.local().is_some_and(|it| index.reads_local(it)) => {
                self.add_receiver(receiver);
            }
            Rvalue::Use(operand) => self.add_hand_off(operand),
            Rvalue::List(items) | Rvalue::Tuple(items) => {
                for item in items {
                    self.add_hand_off(item);
                }
            }
            Rvalue::Struct { fields, .. } => {
                for (_, field) in fields {
                    self.add_hand_off(field);
                }
            }
            _ => {}
        }
    }

    /// Counts `receiver`, whose list an operation reads or writes in place.
    fn add_receiver(&mut self, receiver: &Operand) {
        if let Some(list) = receiver.local() {
            self.add_native(list);
        }
    }

    /// Adds that `dest` is given `value`.
    ///
    /// A list literal and a move from another candidate are spelled directly;
    /// every other operation that mints a fresh list is rendered as for a shared
    /// list and its elements taken (`Into::<Vec<_>>::into`), which is free for
    /// the bare `Vec` most of them build and unwraps the uniquely held buffer of
    /// the rest.
    ///
    /// A move passes the `Vec` itself, so both locals must hold the same list
    /// type; a move that converts the elements (`string[]` into `unknown[]`) is
    /// not a bare move.
    fn add_definition(&mut self, dest: LocalId, value: &Rvalue) {
        let source = if let Rvalue::Use(Operand::Move(Place::Local(moved))) = value {
            Some(*moved)
        } else {
            None
        };
        let is_bare_move =
            source.is_some_and(|it| local_ty(self.function, it) == local_ty(self.function, dest));
        self.note(dest, |it| {
            it.may_hold_a_stray |= super::wide_operation::copies_items(value);
            if is_bare_move {
                it.moved_from.extend(source);
            } else {
                it.is_given_another_value |=
                    source.is_some() || !smelt_mir::rvalue_mints_fresh_list(value);
            }
        });
        if let Some(list) = source.filter(|it| *it != dest) {
            self.note(list, |it| it.moved_into.push(dest));
        }
    }

    /// Adds what `terminator` does.
    fn add_terminator(&mut self, terminator: &Terminator) {
        terminator.reads(|operand| self.add_operand(operand));
        if let Terminator::Return(operand) = terminator {
            self.add_hand_off(operand);
        }
        if let Terminator::Call { callee, .. } = terminator {
            self.add_called(match callee {
                Callee::Indirect(operand) => Some(operand),
                Callee::Op(value, _) => called_value(value),
                Callee::Static(..) | Callee::Builtin(_) | Callee::BaseInit(_) => None,
            });
        }
        if let Terminator::Call { dest, .. } | Terminator::Await { dest, .. } = terminator {
            // A statically resolved call with no unwind edge binds its result
            // in one plain statement. The MIR verdict already says the callee
            // hands back a list nothing else holds (its summary's
            // `returns_fresh_list`), so the binding takes its elements.
            let is_plain_answer = matches!(
                terminator,
                Terminator::Call {
                    callee: Callee::Static(..),
                    unwind: None,
                    ..
                }
            );
            let is_call = matches!(terminator, Terminator::Call { .. });
            self.note(*dest, |it| {
                it.is_given_another_value |= !is_plain_answer;
                it.may_hold_a_stray |= is_call;
            });
        }
    }
}

/// The function value `value` calls, for a call of one.
fn called_value(value: &Rvalue) -> Option<&Operand> {
    if let Rvalue::ClosureCall { callee, .. } | Rvalue::ClosureCallSpread { callee, .. } = value {
        Some(callee)
    } else {
        None
    }
}

/// The list that `operand` reads one element of (`xs[i]`) and nothing else: an
/// index that itself reads the list would need a second spelling.
///
/// Every operand read of a `Place::Index` renders through
/// `FunctionEmitter::place_expr`, whose list arms read the base through
/// [`super::list_read_expr`], so this is supported in any position.
fn element_read(operand: &Operand) -> Option<LocalId> {
    if let Place::Index { base, index, .. } = operand.place()? {
        (!index.reads_local(*base)).then_some(*base)
    } else {
        None
    }
}
