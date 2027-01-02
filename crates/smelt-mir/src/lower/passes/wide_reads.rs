//! Reads of a place that a test narrowed, used where any arm will do.
//!
//! ```ts
//! function f(o: { v: number | string }, k: { v: number }): string {
//!   o.v = "li";
//!   k.v = 4;
//!   return String(o.v);
//! }
//! ```
//!
//! TypeScript types the last read `string`: the assignment narrowed it, and
//! nothing it sees changed `o.v` since. When `o` and `k` are one object, Node
//! prints `4`. Lowering reads the place at the narrowed type, and that read
//! throws a `TypeError` for a value of another arm, because no Rust `string` is
//! that value. `String(..)` never needed a `string`, though.
//!
//! So a temporary that holds such a read keeps the declared type when every use
//! of it takes any value of the declared type. The value read is the same one,
//! at the same point of the program; only the check of its arm goes. A use that
//! needs the narrow type keeps the check. Such uses are:
//!
//! - a slot whose type admits every arm of the declared one: a parameter, a
//!   result, a variable, a property, an element, an entry. A slot spelled in type
//!   parameters is judged at the arguments of this use ([`Uses::instance`]);
//! - an operation that asks nothing of the type: printing, `typeof`, `===`,
//!   `Object.is`, a test of what the value is (`Array.isArray`), and the conversion
//!   to text where every arm has a text of its own.
//!
//! A temporary that only collects values (`c ? o.v : 1`) is not a use: it is as
//! wide as the reads it collects, if its own uses allow it ([`Carriers`]). So is a
//! list or an object written around what a generic call answered
//! (`console.log({ name: get(o, k) })`), whose items nobody gave a type: where each use
//! of it takes any value, it holds what was answered. A write into it and its `length`
//! are no use of what it holds, and an entry read out of it (`o.name.length`) is one at
//! the narrow type.
//!
//! A use that needs the narrow type is not left to convert the wide value where
//! it takes it. The check belongs to the read: there a `try` around the use
//! catches it, and a record handed on stays the object it is.
//!
//! A variable that a closure writes is such a place, and what a test excluded may be
//! an absence alone: `v = 2; clear(); show(v)`, where `clear` sets `v` to `undefined`.
//!
//! A cast of an erased value (`value as string`) is such a read too: it does nothing at
//! run time, so a use that takes any value reads `value`, an arithmetic operator converts
//! it as JavaScript does, and one that needs the `string` converts it to one.
//!
//! Only reads lowering marked are looked at: those that flow analysis narrowed
//! ([`smelt_hir::Body::push_flow_narrowing`]) and those casts
//! ([`smelt_hir::Body::push_written_cast`]). A property that may hold a value its declared
//! type does not have asks the same question of its uses ([`super::kept_reads`]).

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    Absence, AsyncOp, BinOp, Known, PrimitiveCastOp, Rewrite, Step, Symbol, Type,
    TypeArgumentValue, TypeId, UnaryOp, rewritten,
    type_normalize::{is_checked_at_once, peel_optional},
};
use smelt_stdlib::is_typed_array_class_name;

use crate::{
    BasicBlock, BlockId, BodyOwner, BuiltinFn, Callee, GlobalProjection, LocalDecl, LocalId,
    LocalKind, Mir, MirField, Operand, Place, Rvalue, Statement, Terminator,
};

use super::super::LoweringFacts;
use crate::constant_tables::ConstantTables;
use crate::sharing::Held;

/// Per temporary that holds a narrowed read, a wider type of the place: the
/// declared one, or that without its absences.
pub(super) type DeclaredTypes = HashMap<LocalId, TypeId>;

/// The items a list or an object is written with, and the local it is written to.
type LiteralItems<'mir> = (Vec<&'mir Operand>, LocalId);

/// The reads of a body taken as wide, and those among them that hold a literal.
type TakenReads = (DeclaredTypes, HashSet<LocalId>);

/// A body's locals and its blocks.
type BodyParts<'mir> = (&'mir mut Vec<LocalDecl>, &'mir mut Vec<BasicBlock>);

/// Keeps the declared type of every narrowed read whose uses accept it.
pub(in crate::lower) fn keep_declared_types(mir: &mut Mir, facts: &LoweringFacts) {
    if facts.reads.values().all(|reads| reads.narrowed.is_empty()) {
        return;
    }
    // First at the declared type itself, then, where a test excluded the
    // absence too, at the declared type without it: `wide(o.v)` takes any
    // `number | string`, and `o.v` of a `{ v?: number | string }` is one.
    for whole in [true, false] {
        read_as(mir, facts, (Asks::Value, whole), |uses, _, narrowed| {
            wide_types(uses, narrowed, whole)
        });
    }
    let is_erased = |own: &(LocalId, TypeId)| mir.types.get(own.1) == Some(&Type::Unknown);
    if !facts
        .reads
        .values()
        .any(|reads| reads.narrowed.iter().any(is_erased))
    {
        return;
    }
    // `const x: number | undefined = get(o, k)`, where the checker says `number`, takes
    // the `undefined` of an absent key: an erased value that is still narrow is read at
    // the type of a slot that takes more than the narrow type does.
    let mut tried = true;
    let mut choice = 0_usize;
    while std::mem::take(&mut tried) {
        read_as(
            mir,
            facts,
            (Asks::Value, false),
            |uses, blocks, narrowed| {
                let wide = slot_types(uses, blocks, narrowed, choice);
                tried |= !wide.is_empty();
                wide
            },
        );
        choice = choice.saturating_add(1);
    }
    // `get(o, k) - 1` of an absent key is `NaN`, as JavaScript converts it.
    for asks in [Asks::Number, Asks::Addend] {
        read_as(mir, facts, (asks, false), |uses, _, narrowed| {
            let is_number = |local| uses.is_number(&Operand::Copy(Place::Local(local)));
            let numbers = uses.erased(narrowed).filter(|(local, _)| is_number(*local));
            numbers.collect()
        });
    }
}

/// In each body, reads those of the `candidates` as wide which every use `asks` for so
/// ([`widen`]).
fn read_as(
    mir: &mut Mir,
    facts: &LoweringFacts,
    how: (Asks, bool),
    mut candidates: impl FnMut(&Uses<'_>, &[BasicBlock], &[(LocalId, TypeId)]) -> DeclaredTypes,
) {
    let widened: Vec<(BodyOwner, TakenReads)> = {
        let program = &*mir;
        let records = Records::of(program);
        let bodies = facts.reads.iter().filter_map(|(owner, reads)| {
            let body = program.body(*owner)?;
            let uses = Uses {
                mir: program,
                records: &records,
                locals: body.locals,
                result: result_type(program, *owner)?,
                yielded: yielded_type(program, *owner),
                reads: DeclaredTypes::new(),
                kept: KeptValues::NONE,
                constants: HashSet::new(),
                asks: how.0,
            };
            let wide = candidates(&uses, body.blocks, &reads.narrowed);
            let answers = if how == (Asks::Value, true) {
                answers_claimed(body.blocks)
            } else {
                HashSet::new()
            };
            let kept = taken_reads(
                Uses {
                    reads: wide,
                    ..uses
                },
                body.blocks,
                answers,
            );
            (!kept.0.is_empty()).then_some((*owner, kept))
        });
        bodies.collect()
    };
    for (owner, (mut reads, literals)) in widened {
        type_literals(mir, owner, &literals, &mut reads);
        if let Some(body) = body_mut(mir, owner) {
            widen(body, &reads, how);
        }
    }
}

/// The temporaries that hold what a call answered at the type claimed of it, read in
/// `blocks`.
fn answers_claimed(blocks: &[BasicBlock]) -> HashSet<LocalId> {
    let is_claim = |value: &Rvalue| {
        matches!(
            value,
            Rvalue::UnknownCast { .. }
                | Rvalue::ClaimedRead {
                    missing: Some(_),
                    ..
                }
        )
    };
    blocks
        .iter()
        .flat_map(|block| {
            let guarded = match &block.terminator {
                Some(Terminator::Call {
                    callee: Callee::Op(value, _),
                    dest,
                    ..
                }) if is_claim(value) => Some(*dest),
                _ => None,
            };
            let claims = block.statements.iter().filter_map(move |own| {
                let Statement::Assign { dest, value } = own else {
                    return None;
                };
                is_claim(value).then_some(*dest)
            });
            claims.chain(guarded)
        })
        .collect()
}

/// Gives each of `literals` that is among `reads`, taken as any value, the type of one
/// that holds any value: a list, or a dictionary with the keys it is written with.
fn type_literals(
    mir: &mut Mir,
    owner: BodyOwner,
    literals: &HashSet<LocalId>,
    reads: &mut DeclaredTypes,
) {
    if literals.is_empty() {
        return;
    }
    let string = mir.types.intern(Type::String);
    for (literal, held) in reads {
        if !literals.contains(literal) {
            continue;
        }
        let Some(own) = mir.body(owner).and_then(|body| body.local_decl(*literal)) else {
            continue;
        };
        let ty = match mir.types.get(own.ty) {
            Some(Type::List(_)) => Type::List(*held),
            Some(Type::Dict(key, _)) => Type::Dict(*key, *held),
            Some(Type::Class { .. }) => Type::Dict(string, *held),
            _ => continue,
        };
        *held = mir.types.intern(ty);
    }
}

/// Of the types of slots that take more than an erased value of `narrowed` was read at,
/// the one at `choice`.
fn slot_types(
    uses: &Uses<'_>,
    blocks: &[BasicBlock],
    narrowed: &[(LocalId, TypeId)],
    choice: usize,
) -> DeclaredTypes {
    let mut erased = uses.erased(narrowed).peekable();
    if erased.peek().is_none() {
        return DeclaredTypes::new();
    }
    let handed = HandedTo::of(uses, blocks);
    let types = &uses.mir.types;
    erased
        .filter_map(|(local, _)| {
            let wider = handed.wider_types(local).into_iter();
            let ty = wider
                .filter(|ty| is_checked_at_once(types, *ty))
                .nth(choice)?;
            Some((local, ty))
        })
        .collect()
}

/// The type to try for each of `reads` that is still narrow: the declared one,
/// or the declared one without its absences.
fn wide_types(uses: &Uses<'_>, reads: &[(LocalId, TypeId)], whole: bool) -> DeclaredTypes {
    reads
        .iter()
        .filter_map(|(local, declared)| {
            let held = uses.local_type(*local)?;
            let without = uses.present(*declared);
            let wide = if whole { *declared } else { without };
            let is_narrow = if whole {
                held != *declared
            } else {
                wide != *declared && held != without && uses.present(held) == held
            };
            is_narrow.then_some((*local, wide))
        })
        .collect()
}

/// The locals and blocks of the body `owner`.
pub(super) fn body_mut(mir: &mut Mir, owner: BodyOwner) -> Option<BodyParts<'_>> {
    match owner {
        BodyOwner::Function(id) => mir
            .functions
            .get_mut(id.index())
            .map(|function| (&mut function.locals, &mut function.blocks)),
        BodyOwner::Closure(id) => mir
            .closures
            .get_mut(id.index())
            .map(|closure| (&mut closure.locals, &mut closure.blocks)),
    }
}

/// Those of `reads` (a temporary and the wide type to give it) each use of which
/// accepts the wide type, with the temporaries that collect them.
pub(super) fn accepted_reads(
    mir: &Mir,
    records: &Records<'_>,
    owner: BodyOwner,
    reads: DeclaredTypes,
    kept: KeptValues<'_>,
) -> DeclaredTypes {
    let (Some(body), Some(result)) = (mir.body(owner), result_type(mir, owner)) else {
        return HashMap::new();
    };
    let uses = Uses {
        mir,
        records,
        locals: body.locals,
        result,
        yielded: yielded_type(mir, owner),
        reads,
        kept,
        constants: kept.constants.held_in(body),
        asks: Asks::Value,
    };
    taken_reads(uses, body.blocks, HashSet::new()).0
}

/// The reads of `uses` each use of which asks for the value so, with the temporaries
/// that collect them, and the literals around `answers`.
fn taken_reads(mut uses: Uses<'_>, blocks: &[BasicBlock], answers: HashSet<LocalId>) -> TakenReads {
    if uses.reads.is_empty() {
        return (uses.reads, HashSet::new());
    }
    let carriers = Carriers::collect(&mut uses, blocks, answers);
    let mut refused = HashSet::new();
    for block in blocks {
        for statement in &block.statements {
            if !carriers.is_step(statement, &uses) {
                uses.refuse_in_statement(statement, carriers.no_use_of(statement), &mut refused);
            }
        }
        if let Some(terminator) = &block.terminator {
            uses.refuse_in_terminator(terminator, &mut refused);
        }
    }
    carriers.settle(&mut refused);
    uses.reads.retain(|local, _| !refused.contains(local));
    (uses.reads, carriers.literals)
}

/// The type a `return` of the body `owner` fills: what its promise settles to,
/// when it answers one, and what a generator completes with.
pub(super) fn result_type(mir: &Mir, owner: BodyOwner) -> Option<TypeId> {
    let declared = DeclaredResult::of(mir, owner)?;
    match mir.types.get(declared.ty) {
        Some(Type::Generator { return_ty, .. }) if declared.is_generator => Some(*return_ty),
        Some(Type::Future(settled)) if declared.is_async => Some(*settled),
        _ => Some(declared.ty),
    }
}

/// The type a `yield` of the body `owner` fills, when it is a generator's.
pub(super) fn yielded_type(mir: &Mir, owner: BodyOwner) -> Option<TypeId> {
    let declared = DeclaredResult::of(mir, owner)?;
    match mir.types.get(declared.ty) {
        Some(Type::Generator { yield_ty, .. }) if declared.is_generator => Some(*yield_ty),
        _ => None,
    }
}

/// The result a body is declared with.
struct DeclaredResult {
    /// Its type.
    ty: TypeId,
    /// Whether the body is `async`.
    is_async: bool,
    /// Whether the body is a generator's.
    is_generator: bool,
}

impl DeclaredResult {
    /// The declared result of the body `owner`.
    fn of(mir: &Mir, owner: BodyOwner) -> Option<Self> {
        match owner {
            BodyOwner::Function(id) => mir.function(id).map(|function| Self {
                ty: function.return_ty,
                is_async: function.is_async,
                is_generator: function.is_generator,
            }),
            BodyOwner::Closure(id) => mir.closure(id).map(|closure| Self {
                ty: closure.return_ty,
                is_async: closure.is_async,
                is_generator: closure.is_generator,
            }),
        }
    }
}

/// The temporaries that collect narrowed reads and nothing else is asked of,
/// each at the declared type of the reads it collects.
///
/// `console.log(c ? o.v : 1)` assigns `o.v` on one path and `1` on the other to
/// one temporary, typed by the narrowed read.
struct Carriers {
    /// By temporary, the narrowed reads and carriers assigned to it, or written as
    /// items of the literal it holds.
    sources: HashMap<LocalId, Vec<LocalId>>,
    /// Those that hold such a literal, and the variables it is assigned to.
    literals: HashSet<LocalId>,
}

impl Carriers {
    /// The carriers of one body, which join `uses.reads`: a literal is one where it
    /// holds one of `answers`, or what carries one.
    fn collect(uses: &mut Uses<'_>, blocks: &[BasicBlock], mut answers: HashSet<LocalId>) -> Self {
        let mut literals: HashMap<LocalId, Vec<LocalId>> = HashMap::new();
        let mut copies: HashMap<LocalId, Vec<LocalId>> = HashMap::new();
        let mut computed = HashSet::new();
        // What is assigned a literal, and how often each is assigned anything else.
        let mut written = HashSet::new();
        let mut assigned: HashMap<LocalId, usize> = HashMap::new();
        let mut assign = |dest| {
            let times = assigned.entry(dest).or_default();
            *times = times.saturating_add(1);
        };
        for block in blocks {
            for statement in &block.statements {
                if let Some((operand, dest)) = handed_on(statement) {
                    assign(dest);
                    if let Some(source) = operand.local() {
                        copies.entry(source).or_default().push(dest);
                    }
                    continue;
                }
                if !answers.is_empty()
                    && let Some((items, literal)) = literal_items(statement)
                {
                    written.insert(literal);
                    for item in items.iter().filter_map(|item| item.local()) {
                        literals.entry(item).or_default().push(literal);
                    }
                } else if let Statement::Assign { dest, .. } = statement {
                    assign(*dest);
                }
                computed.extend(statement.defs());
            }
            if let Some(Terminator::Call { dest, .. } | Terminator::Await { dest, .. }) =
                &block.terminator
            {
                computed.insert(*dest);
                assign(*dest);
            }
        }
        // The variables that hold nothing but one literal, or one of several
        // (`c ? [get(o, k)] : [1]`).
        let is_fresh = |own: &LocalId| written.contains(own) && !assigned.contains_key(own);
        let mut fresh: HashMap<LocalId, usize> = HashMap::new();
        for dest in copies
            .iter()
            .filter(|(own, _)| is_fresh(own))
            .flat_map(|(_, to)| to)
        {
            let times = fresh.entry(*dest).or_default();
            *times = times.saturating_add(1);
        }
        let mut sources: HashMap<LocalId, Vec<LocalId>> = HashMap::new();
        let mut held = HashSet::new();
        let mut pending: Vec<LocalId> = uses.reads.keys().copied().collect();
        pending.sort_unstable_by_key(|local| local.0);
        while let Some(source) = pending.pop() {
            let Some(declared) = uses.reads.get(&source).copied() else {
                continue;
            };
            let copied = copies.get(&source).into_iter().flatten();
            // `const o = { name: get(o, k) }`: the variable holds the literal itself.
            let holders: Vec<LocalId> = if held.contains(&source) {
                let is_same = |dest: &&LocalId| {
                    let times = assigned.get(dest);
                    (times == Some(&1) || times == fresh.get(dest))
                        && !computed.contains(dest)
                        && uses.local_type(**dest) == uses.local_type(source)
                };
                copied.filter(is_same).copied().collect()
            } else {
                for dest in copied {
                    match uses.reads.get(dest) {
                        // A narrowed read inside a `try` is an operation of its own.
                        Some(own) if *own != declared || !sources.contains_key(dest) => continue,
                        Some(_) => {}
                        None if computed.contains(dest) || !uses.may_carry(*dest, declared) => {
                            continue;
                        }
                        None => {
                            uses.reads.insert(*dest, declared);
                            pending.push(*dest);
                        }
                    }
                    sources.entry(*dest).or_default().push(source);
                    if answers.contains(&source) {
                        answers.insert(*dest);
                    }
                }
                Vec::new()
            };
            let written_with = literals.get(&source).filter(|_| answers.contains(&source));
            let around: Vec<LocalId> = written_with
                .into_iter()
                .flatten()
                .filter(|literal| !assigned.contains_key(literal))
                .copied()
                .collect();
            for holder in holders.into_iter().chain(around) {
                if !uses.may_hold_any(holder) {
                    continue;
                }
                if uses.reads.insert(holder, declared).is_none() {
                    pending.push(holder);
                }
                sources.entry(holder).or_default().push(source);
                answers.insert(holder);
                held.insert(holder);
            }
        }
        Self {
            sources,
            literals: held,
        }
    }

    /// Whether `statement` does nothing with the reads of `uses` but hand them to their
    /// carrier.
    fn is_step(&self, statement: &Statement, uses: &Uses<'_>) -> bool {
        if let Some((_, literal)) = literal_items(statement)
            && let Some(own) = self.sources.get(&literal)
        {
            // A key that is a narrowed read is asked for its text.
            let is_item = |read: &LocalId| own.contains(read);
            return uses
                .visited(|visit| statement.read_locals(visit))
                .iter()
                .all(is_item);
        }
        matches!(
            statement,
            Statement::Assign { dest, value: Rvalue::Use(operand) }
                if operand.local().is_some_and(|source| {
                    self.sources.get(dest).is_some_and(|own| own.contains(&source))
                })
        )
    }

    /// The literal of these that `statement` writes an entry of, or counts the entries of.
    fn no_use_of(&self, statement: &Statement) -> Option<LocalId> {
        let literal = if let Statement::AssignPlace {
            place: Place::Field { base, .. } | Place::Index { base, .. },
            ..
        } = statement
        {
            *base
        } else if let Statement::Assign {
            value: Rvalue::Len { operand },
            ..
        } = statement
        {
            operand.local()?
        } else {
            return None;
        };
        self.literals.contains(&literal).then_some(literal)
    }

    /// Refuses the reads whose carrier is refused, and the carriers left with
    /// no read.
    fn settle(&self, refused: &mut HashSet<LocalId>) {
        let mut pending: Vec<LocalId> = refused.iter().copied().collect();
        while let Some(carrier) = pending.pop() {
            for source in self.sources.get(&carrier).into_iter().flatten() {
                if refused.insert(*source) {
                    pending.push(*source);
                }
            }
        }
        let mut feeds: HashMap<LocalId, Vec<LocalId>> = HashMap::new();
        let mut live: HashMap<LocalId, usize> = HashMap::new();
        for (carrier, own) in &self.sources {
            live.insert(*carrier, own.len());
            for source in own {
                feeds.entry(*source).or_default().push(*carrier);
            }
        }
        let mut dead: Vec<LocalId> = refused.iter().copied().collect();
        while let Some(source) = dead.pop() {
            for carrier in feeds.get(&source).into_iter().flatten() {
                let Some(left) = live.get_mut(carrier) else {
                    continue;
                };
                *left = left.saturating_sub(1);
                if *left == 0 && refused.insert(*carrier) {
                    dead.push(*carrier);
                }
            }
        }
    }
}

/// How a position converts an erased value to a type without `null`.
#[derive(Debug, Clone, Copy)]
pub(super) enum Conversion {
    /// The operation the position assigns does.
    Operation,
    /// The position stores or returns the value at this type.
    Stored(TypeId),
}

/// A conversion, and the block and statement index it is at.
pub(super) type ConversionAt = (BlockId, usize, Conversion);

/// The positions of the body `owner` that convert an erased value to a type
/// without `null`, in order, except those that are calls.
pub(super) fn conversions(mir: &Mir, records: &Records<'_>, owner: BodyOwner) -> Vec<ConversionAt> {
    let (Some(body), Some(result)) = (mir.body(owner), result_type(mir, owner)) else {
        return Vec::new();
    };
    let uses = Uses {
        mir,
        records,
        locals: body.locals,
        result,
        yielded: yielded_type(mir, owner),
        reads: DeclaredTypes::new(),
        kept: KeptValues::NONE,
        constants: HashSet::new(),
        asks: Asks::Value,
    };
    let mut found = Vec::new();
    for block in body.blocks {
        for (position, statement) in block.statements.iter().enumerate() {
            let conversion = if let Statement::Assign { dest, value } = statement {
                let slots = uses.slots(value, uses.local_type(*dest));
                (uses.refuses_null(&slots) || uses.converts_key(value))
                    .then_some(Conversion::Operation)
            } else if let Statement::AssignPlace {
                place,
                value: Rvalue::Use(stored),
            } = statement
            {
                uses.place_type(place)
                    .filter(|ty| uses.refuses_null(&[(stored, uses.slot(*ty, None))]))
                    .map(Conversion::Stored)
            } else {
                None
            };
            found.extend(conversion.map(|how| (block.id, position, how)));
        }
        if let Some(terminator @ Terminator::Return(_)) = &block.terminator
            && uses.refuses_null(&uses.terminator_slots(terminator))
        {
            found.push((block.id, block.statements.len(), Conversion::Stored(result)));
        }
    }
    found
}

/// The operand `statement` evaluates to, and the local it assigns it to: a copy,
/// or a write of a module variable, which answers what it wrote.
const fn handed_on(statement: &Statement) -> Option<(&Operand, LocalId)> {
    let Statement::Assign {
        dest,
        value: Rvalue::Use(operand) | Rvalue::GlobalSet { value: operand, .. },
    } = statement
    else {
        return None;
    };
    Some((operand, *dest))
}

/// The items of the list or the object that `statement` writes, and where.
fn literal_items(statement: &Statement) -> Option<LiteralItems<'_>> {
    let Statement::Assign { dest, value } = statement else {
        return None;
    };
    let items = if let Rvalue::List(items) = value {
        items.iter().collect()
    } else if let Rvalue::Dict(entries) = value {
        entries.iter().map(|(_, item)| item).collect()
    } else {
        return None;
    };
    Some((items, *dest))
}

/// The absences of a value that may be either, the inner one first.
pub(super) const ABSENCES: [Absence; 2] = [Absence::Null, Absence::Undefined];

/// What a use takes.
pub(super) enum Slot {
    /// Any value: the operation asks nothing of the type.
    Any,
    /// A value of one of these types.
    Arms(Arms),
    /// The number JavaScript converts the value to.
    Number,
    /// The same, except that a text is joined: an operand of `+`.
    Addend,
}

/// How the uses of a read ask for its value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Asks {
    /// As it is ([`Slot::Any`], [`Slot::Arms`]).
    Value,
    /// Converted to a number ([`Slot::Number`]).
    Number,
    /// Converted to a number, by a `+` too ([`Slot::Addend`]).
    Addend,
}

/// The types a slot admits, one by one.
#[derive(Default)]
pub(super) struct Arms {
    /// The type itself, where the program names it.
    pub(super) ty: Option<TypeId>,
    /// The members of the slot's union, or its one type.
    pub(super) present: Vec<TypeId>,
    /// Whether it admits `undefined`.
    undefined: bool,
    /// Whether it admits `null`.
    null: bool,
}

/// What each type parameter in scope of a slot stands for at one use. A
/// parameter that is not here stands for a type nobody stated.
type Binding = HashMap<Symbol, TypeId>;

/// A read of a kept property: the object, and the type the property is declared at
/// where one record type says it.
type KeptProperty = (LocalId, Option<TypeId>);

/// An operand that is tested for being there, and the absences that count as not.
pub(super) type Tested<'mir> = (&'mir Operand, &'static [Absence]);

/// What a `??` or a default tests, and the absences it replaces.
pub(super) const fn tested_operand(operation: &Rvalue) -> Option<Tested<'_>> {
    if let Rvalue::OptionalCoalesce { optional, .. } = operation {
        Some((optional, &ABSENCES))
    } else if let Rvalue::OptionalDefault { optional, .. } = operation {
        Some((optional, &[Absence::Undefined]))
    } else {
        None
    }
}

/// What may hold a value that its type does not have ([`super::kept_reads`]).
#[derive(Clone, Copy)]
pub struct KeptValues<'mir> {
    /// Asked by the type of an object and one of its properties.
    pub properties: &'mir dyn Fn(TypeId, Symbol) -> bool,
    /// Asked by the type of a `Map` or a dictionary, about its entries.
    pub entries: &'mir dyn Fn(TypeId) -> bool,
    /// The containers that nothing writes to, whatever their type says.
    pub constants: &'mir ConstantTables,
}

impl KeptValues<'_> {
    /// Nothing holds such a value.
    pub(super) const NONE: Self = Self {
        properties: &|_, _| false,
        entries: &|_| false,
        constants: ConstantTables::NONE,
    };
}

/// The classes and record types of a program by name.
pub(super) struct Records<'mir>(HashMap<Symbol, Record<'mir>>);

/// A class another one extends, with the type arguments it gives it.
type Base<'mir> = (Symbol, &'mir [TypeId]);

/// A class or a record type.
#[derive(Clone, Copy)]
struct Record<'mir> {
    /// The type parameters.
    params: &'mir [smelt_hir::TypeParamDef],
    /// The properties it declares itself.
    fields: &'mir [MirField],
    /// The class it extends. A record type declares what it inherits.
    base: Option<Base<'mir>>,
}

impl<'mir> Records<'mir> {
    /// Those of `mir`.
    pub(super) fn of(mir: &'mir Mir) -> Self {
        let shapes = mir.interfaces.iter().map(|own| {
            let record = Record {
                params: &own.type_params,
                fields: &own.fields,
                base: None,
            };
            (own.name, record)
        });
        let classes = mir.classes.iter().map(|own| {
            let record = Record {
                params: &own.type_params,
                fields: &own.fields,
                base: own.base.map(|base| (base, own.base_args.as_slice())),
            };
            (own.name, record)
        });
        // A class and a record type of one name are the class.
        Self(shapes.chain(classes).collect())
    }
}

/// The narrowed reads of one body, and what their uses are judged by.
pub(super) struct Uses<'mir> {
    /// The program.
    pub(super) mir: &'mir Mir,
    /// Its classes and record types.
    pub(super) records: &'mir Records<'mir>,
    /// The body's locals.
    pub(super) locals: &'mir [LocalDecl],
    /// The type a `return` of the body fills.
    pub(super) result: TypeId,
    /// The type a `yield` of it fills, in a generator.
    pub(super) yielded: Option<TypeId>,
    /// By temporary, the declared type of the place it reads.
    pub(super) reads: DeclaredTypes,
    /// What may hold another value than one of its type.
    pub(super) kept: KeptValues<'mir>,
    /// The locals that hold one of the constant tables it names.
    pub(super) constants: HashSet<LocalId>,
    /// What the uses of `reads` are to ask for.
    pub(super) asks: Asks,
}

impl Uses<'_> {
    /// The narrowed read `operand` is, with its declared type.
    fn read(&self, operand: &Operand) -> Option<(LocalId, TypeId)> {
        let local = operand.local()?;
        self.reads.get(&local).map(|declared| (local, *declared))
    }

    /// Whether one of `slots` takes an erased value at a type without `null`.
    ///
    /// A union with a generic arm (`R | Error`) holds any value, and a `boolean`
    /// reads a `null` as `false`.
    fn refuses_null(&self, slots: &[(&Operand, Slot)]) -> bool {
        let any_value = |arm: &TypeId| {
            matches!(
                self.mir.types.get(*arm),
                None | Some(
                    Type::TypeParam { .. }
                        | Type::Unknown
                        | Type::IndexedAccess { .. }
                        | Type::None(_)
                        | Type::Never
                )
            )
        };
        slots.iter().any(|(operand, slot)| {
            matches!(slot, Slot::Arms(arms) if !arms.null
                && !arms.present.is_empty()
                && !arms.present.iter().any(any_value)
                && !matches!(*arms.present, [arm] if self.mir.types.get(arm) == Some(&Type::Bool)))
                && self.is_erased(operand)
        })
    }

    /// Whether `computed` stores an entry of a `Map` with typed keys under an
    /// erased one. A record takes the text of any key.
    fn converts_key(&self, computed: &Rvalue) -> bool {
        let Rvalue::DictSet { dict, key, .. } = computed else {
            return false;
        };
        let Some(Type::JsMap(named_by, _)) = self
            .operand_type(dict)
            .and_then(|ty| self.mir.types.get(self.present(ty)))
        else {
            return false;
        };
        self.refuses_null(&[(key, self.slot(*named_by, None))])
    }

    /// Whether `operand` reads an erased value, or a member of one.
    fn is_erased(&self, operand: &Operand) -> bool {
        let erased = |ty: Option<TypeId>| {
            ty.is_some_and(|own| {
                matches!(
                    self.mir.types.get(self.present(own)),
                    Some(Type::Unknown | Type::TypeParam { .. })
                )
            })
        };
        erased(self.operand_type(operand))
            || matches!(
                operand.place(),
                Some(Place::Field { base, .. } | Place::Index { base, .. })
                    if erased(self.local_type(*base))
            )
    }

    /// The type of the slot `place` is, where the program names it.
    pub(super) fn place_type(&self, place: &Place) -> Option<TypeId> {
        let element = |collection: TypeId, index: &Operand| match (
            self.mir.types.get(self.present(collection))?,
            index,
        ) {
            (
                Type::List(item) | Type::Set(item) | Type::Dict(_, item) | Type::JsMap(_, item),
                _,
            ) => Some(*item),
            (Type::Tuple(items), Operand::Const(crate::Constant::Int(at))) => {
                items.get(usize::try_from(*at).ok()?).copied()
            }
            _ => None,
        };
        let property = |record: TypeId, name: Symbol| {
            if let Some(Type::Dict(_, item)) = self.mir.types.get(self.present(record)) {
                return Some(*item);
            }
            let (ty, binding) = self.field_type(record, |own| own == name)?;
            self.instance(ty, Some(&binding))
        };
        match place {
            Place::Local(local) => self.local_type(*local),
            Place::Field { base, field } => property(self.local_type(*base)?, *field),
            Place::Index { base, index, .. } => element(self.local_type(*base)?, index),
            Place::Global { base, projection } => {
                let held = self.mir.global(*base)?.ty;
                match projection {
                    GlobalProjection::Field(field) => property(held, *field),
                    GlobalProjection::Index { index, .. } => element(held, index),
                }
            }
        }
    }

    /// Whether the temporary `local` can hold every value of `declared`: it is
    /// typed by some arms of it, and not by all.
    fn may_carry(&self, local: LocalId, declared: TypeId) -> bool {
        let Some(own) = self
            .locals
            .get(local.index())
            .filter(|own| own.kind == LocalKind::Temp)
        else {
            return false;
        };
        let Slot::Arms(wide) = self.slot(declared, None) else {
            return true;
        };
        self.admits(&wide, own.ty, None)
            && matches!(self.slot(own.ty, None), Slot::Arms(held) if held.present.len() < wide.present.len())
    }

    /// Whether the literal `local` holds can be one that holds any value
    /// ([`type_literals`]), and is none yet. An object with a function in it is not:
    /// the function may ask for the object at its type.
    fn may_hold_any(&self, local: LocalId) -> bool {
        let types = &self.mir.types;
        let is_erased = |ty| types.get(ty) == Some(&Type::Unknown);
        let Some(own) = self.locals.get(local.index()) else {
            return false;
        };
        let is_open = match types.get(own.ty) {
            Some(Type::List(item) | Type::Dict(_, item)) => !is_erased(*item),
            Some(Type::Class { name, .. }) => {
                self.mir.interface_named(*name).is_some_and(|record| {
                    let is_function =
                        |field: &MirField| matches!(types.get(field.ty), Some(Type::Function(_)));
                    record.methods.is_empty()
                        && record.extends.is_empty()
                        && !record.fields.iter().any(is_function)
                })
            }
            _ => false,
        };
        is_open && !matches!(own.kind, LocalKind::Param { .. })
    }

    /// Whether the compiler made the local `own`: its type is nobody's word.
    pub(super) fn is_made_up(&self, own: &LocalDecl) -> bool {
        match own.kind {
            LocalKind::Temp => true,
            LocalKind::UserBinding(name) => {
                self.mir.symbols.origin(name) == smelt_hir::SymbolOrigin::Synthesized
            }
            LocalKind::Param { .. } => false,
        }
    }

    /// The narrowed reads that `walk` visits, once per time it visits one.
    fn visited(&self, walk: impl FnOnce(&mut dyn FnMut(LocalId))) -> Vec<LocalId> {
        let mut found = Vec::new();
        walk(&mut |local| {
            if self.reads.contains_key(&local) {
                found.push(local);
            }
        });
        found
    }

    /// Adds to `refused` the reads of `needed` that no slot of `slots` takes at
    /// their declared type.
    ///
    /// A read that finds another value counts as one no slot takes: the index
    /// `xs[t]` reads is converted to a number, whatever takes the element.
    fn refuse_but(
        &self,
        mut needed: Vec<LocalId>,
        slots: &[(&Operand, Slot)],
        refused: &mut HashSet<LocalId>,
    ) {
        let indexes = slots.iter().filter_map(|(own, _)| {
            let Place::Index { base, index, .. } = own.place()? else {
                return None;
            };
            let named = self.names_a_property(self.local_type(*base)?);
            Some((&**index, if named { &Slot::Any } else { &Slot::Number }))
        });
        for (operand, slot) in slots.iter().map(|(own, slot)| (*own, slot)).chain(indexes) {
            if let Some((local, declared)) = self.read(operand)
                && match slot {
                    Slot::Any => self.asks == Asks::Value,
                    Slot::Arms(arms) => {
                        self.asks == Asks::Value
                            && self.admits(arms, declared, self.local_type(local))
                    }
                    Slot::Number => self.asks != Asks::Value,
                    Slot::Addend => self.asks == Asks::Addend,
                }
                && let Some(at) = needed.iter().position(|own| *own == local)
            {
                needed.swap_remove(at);
            }
        }
        refused.extend(needed);
    }

    /// Adds to `refused` the reads `statement` needs at their narrow type, which is not
    /// what it needs `written` for, the literal it writes an entry of.
    fn refuse_in_statement(
        &self,
        statement: &Statement,
        written: Option<LocalId>,
        refused: &mut HashSet<LocalId>,
    ) {
        let mut needed = self.visited(|visit| statement.read_locals(visit));
        if let Some(at) = needed.iter().position(|own| Some(*own) == written) {
            needed.swap_remove(at);
        }
        if needed.is_empty() {
            return;
        }
        self.refuse_but(needed, &self.statement_slots(statement), refused);
    }

    /// The slots `statement` hands its operands to.
    pub(super) fn statement_slots<'use_>(
        &self,
        statement: &'use_ Statement,
    ) -> Vec<(&'use_ Operand, Slot)> {
        match statement {
            Statement::Assign { dest, value } => self.slots(value, self.local_type(*dest)),
            Statement::AssignPlace {
                place,
                value: Rvalue::Use(operand),
            } => self
                .place_slot(place)
                .map(|slot| (operand, slot))
                .into_iter()
                .collect(),
            Statement::AssignPlace { value, .. } => self.slots(value, None),
            Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => Vec::new(),
        }
    }

    /// Adds to `refused` the reads `terminator` needs at their narrow type.
    fn refuse_in_terminator(&self, terminator: &Terminator, refused: &mut HashSet<LocalId>) {
        let needed = self.visited(|visit| terminator.read_locals(visit));
        if needed.is_empty() {
            return;
        }
        self.refuse_but(needed, &self.terminator_slots(terminator), refused);
    }

    /// The slots `terminator` hands its operands to.
    pub(super) fn terminator_slots<'use_>(
        &self,
        terminator: &'use_ Terminator,
    ) -> Vec<(&'use_ Operand, Slot)> {
        match terminator {
            Terminator::Return(operand) => vec![(operand, self.slot(self.result, None))],
            Terminator::Call {
                callee, args, dest, ..
            } => self.call_slots(callee, args, *dest),
            Terminator::Goto(_)
            | Terminator::Await { .. }
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Throw(_) => Vec::new(),
        }
    }

    /// The slots a call of `callee` hands `args` to.
    fn call_slots<'use_>(
        &self,
        callee: &'use_ Callee,
        args: &'use_ [Operand],
        dest: LocalId,
    ) -> Vec<(&'use_ Operand, Slot)> {
        match callee {
            Callee::Builtin(BuiltinFn::ConsoleLog { .. }) => {
                args.iter().map(|argument| (argument, Slot::Any)).collect()
            }
            Callee::Builtin(_) => Vec::new(),
            // An operation that can throw, inside a `try`.
            Callee::Op(value, _) => self.slots(value, self.local_type(dest)),
            Callee::Static(function, type_args) => {
                let Some(target) = self.mir.function(*function) else {
                    return Vec::new();
                };
                let param_type = |index: usize| {
                    let param = target.params.get(index)?;
                    target.locals.get(param.index()).map(|own| own.ty)
                };
                let mut binding = self.receiver_binding(args.first(), param_type(0));
                // A call states them as the source names them until it is aligned.
                let declared = self.mir.own_type_params(target);
                let aligned = type_args.for_params(declared, &self.mir.types, &self.mir.symbols);
                if let smelt_hir::TypeArguments::Each(own) = aligned {
                    binding.extend(own.iter().filter_map(|argument| match argument.value {
                        TypeArgumentValue::Resolved(ty) => Some((argument.param, ty)),
                        TypeArgumentValue::Unresolved(_) => None,
                    }));
                }
                args.iter()
                    .enumerate()
                    .filter_map(|(index, argument)| {
                        Some((argument, self.slot(param_type(index)?, Some(&binding))))
                    })
                    .collect()
            }
            Callee::Indirect(function) => self.signature_slots(function, args),
            // The receiver, then the arguments of the base constructor.
            Callee::BaseInit(function) => {
                let Some(target) = self.mir.function(*function) else {
                    return Vec::new();
                };
                args.iter()
                    .skip(1)
                    .zip(&target.params)
                    .filter_map(|(argument, param)| {
                        let ty = target.locals.get(param.index())?.ty;
                        Some((argument, self.slot(ty, Some(&Binding::new()))))
                    })
                    .collect()
            }
        }
    }

    /// The slots a call of the function value `function` hands `args` to.
    fn signature_slots<'use_>(
        &self,
        function: &Operand,
        args: &'use_ [Operand],
    ) -> Vec<(&'use_ Operand, Slot)> {
        let Some(Type::Function(signature)) = self
            .operand_type(function)
            .and_then(|ty| self.mir.types.get(self.present(ty)))
        else {
            return Vec::new();
        };
        args.iter()
            .zip(&signature.params)
            .map(|(argument, param)| (argument, self.slot(*param, None)))
            .collect()
    }

    /// What the type parameters of a method's class stand for, by the type of
    /// the `receiver` it is called on.
    fn receiver_binding(&self, receiver: Option<&Operand>, param: Option<TypeId>) -> Binding {
        let class_of = |ty: TypeId| match self.mir.types.get(self.present(ty)) {
            Some(Type::Class { name, args }) => Some((*name, args)),
            _ => None,
        };
        let called_on = receiver
            .and_then(|own| self.operand_type(own))
            .and_then(class_of);
        match (called_on, param.and_then(class_of)) {
            (Some((held, args)), Some((declared, _))) if held == declared => {
                self.class_binding(held, args)
            }
            _ => Binding::new(),
        }
    }

    /// What the type parameters of the class or record `name` stand for at `args`.
    fn class_binding(&self, name: Symbol, args: &[TypeId]) -> Binding {
        self.records
            .0
            .get(&name)
            .into_iter()
            .flat_map(|record| record.params)
            .map(|param| param.name)
            .zip(args.iter().copied())
            .collect()
    }

    /// The slots `computed` hands its operands to, when it is assigned to a local
    /// of type `dest`. An operand that is not here is one the operation needs at
    /// the type it has; it takes one of [`Slot::Number`] as a number.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an operation that is not here computes with its operands"
    )]
    fn slots<'use_>(
        &self,
        computed: &'use_ Rvalue,
        dest: Option<TypeId>,
    ) -> Vec<(&'use_ Operand, Slot)> {
        let held = dest.map(|ty| self.present(ty));
        match computed {
            Rvalue::Use(operand) => dest
                .map(|ty| (operand, self.slot(ty, None)))
                .into_iter()
                .collect(),
            Rvalue::UnknownCast { value, target } => vec![(value, self.slot(*target, None))],
            Rvalue::List(items) | Rvalue::Set(items) => {
                self.element_slots(held, items.iter().collect())
            }
            Rvalue::Tuple(items) => match held.and_then(|ty| self.mir.types.get(ty)) {
                Some(Type::Tuple(types)) => items
                    .iter()
                    .zip(types)
                    .map(|(item, ty)| (item, self.slot(*ty, None)))
                    .collect(),
                _ => Vec::new(),
            },
            Rvalue::Dict(entries) => entries
                .iter()
                .filter_map(|(key, item)| {
                    let named = match key {
                        Operand::Const(crate::Constant::String(name)) => {
                            let is_named =
                                |own: Symbol| self.mir.symbols.source(own) == Some(name.as_str());
                            self.field_slot(held?, is_named)
                        }
                        _ => None,
                    };
                    let slot = named.or_else(|| self.element_slot(held?))?;
                    Some((item, slot))
                })
                .collect(),
            Rvalue::Struct { fields, .. } => fields
                .iter()
                .filter_map(|(field, item)| {
                    Some((item, self.field_slot(held?, |own| own == *field)?))
                })
                .collect(),
            Rvalue::ListPush { list, item }
            | Rvalue::ListInsert { list, item, .. }
            | Rvalue::ListWith {
                list, value: item, ..
            }
            | Rvalue::ListFill {
                list, value: item, ..
            }
            | Rvalue::SetAdd { set: list, item }
            | Rvalue::DictSet {
                dict: list,
                value: item,
                ..
            } => Self::and_converted(
                computed,
                self.element_slots(self.operand_type(list), vec![item]),
            ),
            Rvalue::ListContains { list, item }
            | Rvalue::ListSearch { list, item, .. }
            | Rvalue::SetContains { set: list, item }
            | Rvalue::SetRemove {
                set: list, item, ..
            }
            | Rvalue::DictContainsKey {
                dict: list,
                key: item,
                ..
            }
            | Rvalue::DictRemoveKey {
                dict: list,
                key: item,
                ..
            }
            | Rvalue::DictGet {
                dict: list,
                key: item,
                default: None,
            } => {
                let sought = self.sought_slot(list, item).map(|slot| (item, slot));
                Self::and_converted(computed, sought.into_iter().collect())
            }
            Rvalue::OptionalIndex {
                receiver, index, ..
            } if self.is_held(index)
                && self
                    .operand_type(receiver)
                    .is_some_and(|ty| self.names_a_property(ty)) =>
            {
                vec![(index, Slot::Any)]
            }
            Rvalue::ListUnshift { list, items } | Rvalue::ListSplice { list, items, .. } => {
                let single = items.iter().filter(|item| !item.spread);
                let stored = single.map(|item| &item.value).collect();
                Self::and_converted(
                    computed,
                    self.element_slots(self.operand_type(list), stored),
                )
            }
            Rvalue::GlobalSet { global, value } => self
                .mir
                .global(*global)
                .map(|own| (value, self.slot(own.ty, None)))
                .into_iter()
                .collect(),
            Rvalue::ClosureCall { callee, args } => self.signature_slots(callee, args),
            Rvalue::GeneratorYield { value, .. } => self
                .yielded
                .map(|ty| (value, self.slot(ty, None)))
                .into_iter()
                .collect(),
            Rvalue::TypeofValue { value } | Rvalue::UnknownIs { value, .. } => {
                vec![(value, Slot::Any)]
            }
            // It asks which arm of its union a value is, and an `Any` has none.
            Rvalue::UnionArmTest { value, .. } if !self.is_dynamic(value) => {
                vec![(value, Slot::Any)]
            }
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToString,
                operand,
            } if self.converts_to_text(operand) => vec![(operand, Slot::Any)],
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                operand,
            }
            | Rvalue::Unary {
                op: UnaryOp::Not,
                operand,
            } if self.is_held(operand) || self.read(operand).is_some() => {
                vec![(operand, Slot::Any)]
            }
            Rvalue::JsonStringify { value, .. }
            | Rvalue::InstanceOf { value, .. }
            | Rvalue::InstanceOfValue { value, .. }
                if self.is_held(value) =>
            {
                vec![(value, Slot::Any)]
            }
            // `Number(v)`, and what the source's arithmetic computes with, is the number
            // that any value converts to. Of a temporary the other is also how a number
            // that may be absent fills a slot for one, which asks for a number.
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::NumberOfAny,
                operand: value,
            } if self.is_held(value) => vec![(value, Slot::Any)],
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToJsNumber,
                operand: value,
            } if self.kept_property(value).is_some() => vec![(value, Slot::Any)],
            Rvalue::OptionalCoalesce { optional, fallback } => {
                dest.map_or_default(|ty| self.fallback_slots(optional, fallback, (ty, &ABSENCES)))
            }
            Rvalue::OptionalDefault { optional, fallback } => dest.map_or_default(|ty| {
                self.fallback_slots(optional, fallback, (ty, &[Absence::Undefined]))
            }),
            // Whether a value is there is asked of any value.
            Rvalue::Binary {
                op: BinOp::Eq | BinOp::NotEq,
                lhs: value,
                rhs:
                    Operand::Const(
                        crate::Constant::None
                        | crate::Constant::Undefined
                        | crate::Constant::Declined,
                    ),
            } if self.is_held(value) => vec![(value, Slot::Any)],
            Rvalue::Binary {
                op:
                    BinOp::JsStrictEq
                    | BinOp::JsStrictNotEq
                    | BinOp::JsLooseEq
                    | BinOp::JsLooseNotEq
                    | BinOp::StrictEq
                    | BinOp::StrictNotEq,
                lhs,
                rhs,
            } => vec![(lhs, Slot::Any), (rhs, Slot::Any)],
            // Python's text and `==` of a value, whatever it is.
            Rvalue::PyStr { value } | Rvalue::PyRepr { value } if self.is_dynamic(value) => {
                vec![(value, Slot::Any)]
            }
            Rvalue::Binary {
                op: BinOp::Eq | BinOp::NotEq,
                lhs,
                rhs,
            } => [lhs, rhs]
                .into_iter()
                .filter(|side| self.is_dynamic(side))
                .map(|side| (side, Slot::Any))
                .collect(),
            Rvalue::Binary {
                op: BinOp::Add,
                lhs,
                rhs,
            } => [(lhs, rhs), (rhs, lhs)]
                .into_iter()
                .filter_map(|(own, other)| {
                    if self.is_text(own) {
                        self.converts_to_text(other).then_some((other, Slot::Any))
                    } else {
                        self.is_number(own).then_some((other, Slot::Addend))
                    }
                })
                .collect(),
            // `n.toFixed(d)` runs on the number itself, and converts `d`.
            Rvalue::NumericFormat { digits, .. } => {
                digits.iter().map(|own| (own, Slot::Number)).collect()
            }
            Rvalue::NumericToStringRadix { radix, .. } => vec![(radix, Slot::Number)],
            Rvalue::NumberToLocaleString { .. } => Vec::new(),
            _ => Self::and_converted(computed, Vec::new()),
        }
    }

    /// `slots`, and one of [`Slot::Number`] for each other operand that `computed`
    /// computes with. One that it holds on to ([`Held`]) is not converted: it is
    /// needed at the type it has, except where the operation makes a number of it first.
    fn and_converted<'use_>(
        computed: &'use_ Rvalue,
        mut slots: Vec<(&'use_ Operand, Slot)>,
    ) -> Vec<(&'use_ Operand, Slot)> {
        let held = Held::by(computed);
        let makes_numbers = matches!(
            computed,
            Rvalue::TypedArrayNew { .. }
                | Rvalue::ByteArrayOp { .. }
                | Rvalue::AsyncOp {
                    op: AsyncOp::Sleep | AsyncOp::SetTimeout | AsyncOp::SetInterval,
                    ..
                }
        );
        computed.reads(|operand| {
            let is_named = slots.iter().any(|(own, _)| std::ptr::eq(*own, operand));
            if !is_named && (makes_numbers || !held.holds(operand)) {
                slots.push((operand, Slot::Number));
            }
        });
        slots
    }

    /// Whether the text of any value names an entry of the collection type `collection`.
    fn names_a_property(&self, collection: TypeId) -> bool {
        let types = &self.mir.types;
        matches!(types.get(self.present(collection)), Some(Type::Dict(key, _))
            if types.get(*key) == Some(&Type::String))
    }

    /// The slot of `sought`, which an operation looks for among the items or the keys of
    /// `collection`. Like `===`, it takes any value: one of no type they have is not found.
    fn sought_slot(&self, collection: &Operand, sought: &Operand) -> Option<Slot> {
        let held = self.present(self.operand_type(collection)?);
        let (Type::List(own) | Type::Set(own) | Type::Dict(own, _) | Type::JsMap(own, _)) =
            self.mir.types.get(held)?
        else {
            // The text of any value names a property.
            return self.is_held(sought).then_some(Slot::Any);
        };
        Some(
            if self.is_held(sought) && is_checked_at_once(&self.mir.types, *own) {
                Slot::Any
            } else {
                self.slot(*own, None)
            },
        )
    }

    /// The slots of `optional ?? fallback`, which answers a `dest`: either is the
    /// answer, and an `optional` that is one of the `replaced` absences never is.
    ///
    /// Where the answer is a `T | string` no slot has a type to read a value at: the
    /// running program cannot tell whether one is a `T`.
    fn fallback_slots<'use_>(
        &self,
        optional: &'use_ Operand,
        fallback: &'use_ Operand,
        (dest, replaced): (TypeId, &[Absence]),
    ) -> Vec<(&'use_ Operand, Slot)> {
        let Slot::Arms(mut answer) = self.slot(dest, None) else {
            return [optional, fallback]
                .into_iter()
                .filter(|operand| self.is_held(operand))
                .map(|operand| (operand, Slot::Any))
                .collect();
        };
        answer.ty = answer
            .ty
            .filter(|ty| !self.mir.types.mentions_type_param(*ty));
        let tested = Arms {
            ty: answer.ty.and_then(|_| self.tested_type(dest, replaced)),
            present: answer.present.clone(),
            undefined: true,
            null: answer.null || replaced.contains(&Absence::Null),
        };
        vec![
            (optional, Slot::Arms(tested)),
            (fallback, Slot::Arms(answer)),
        ]
    }

    /// The type at which a `??` or a default that answers a `dest` reads what it tests,
    /// if the program has it: `dest` with the absences it replaces.
    pub(super) fn tested_type(&self, dest: TypeId, replaced: &[Absence]) -> Option<TypeId> {
        self.tested_absences(dest, replaced)
            .try_fold(self.present(dest), |inner, own| {
                self.mir.types.lookup(&Type::Optional(inner, own))
            })
    }

    /// The absences of the value a `??` or a default tests, the inner one first:
    /// those it replaces, and those of its answer, a `dest`.
    pub(super) fn tested_absences(
        &self,
        dest: TypeId,
        replaced: &[Absence],
    ) -> impl Iterator<Item = Absence> + use<> {
        let (_, _, null) = peel_optional(&self.mir.types, dest);
        let has_null = null || replaced.contains(&Absence::Null);
        ABSENCES
            .into_iter()
            .filter(move |own| has_null || *own != Absence::Null)
    }

    /// Each of `items` with the element slot of the collection type `collection`.
    fn element_slots<'use_>(
        &self,
        collection: Option<TypeId>,
        items: Vec<&'use_ Operand>,
    ) -> Vec<(&'use_ Operand, Slot)> {
        items
            .into_iter()
            .filter_map(|item| Some((item, self.element_slot(self.present(collection?))?)))
            .collect()
    }

    /// Those of `narrowed` that read an erased value at another type.
    fn erased(&self, narrowed: &[(LocalId, TypeId)]) -> impl Iterator<Item = (LocalId, TypeId)> {
        let is_erased = |ty| self.mir.types.get(ty) == Some(&Type::Unknown);
        narrowed.iter().copied().filter(move |(local, declared)| {
            is_erased(*declared) && self.local_type(*local).is_some_and(|own| !is_erased(own))
        })
    }

    /// Whether `operand` has the type of a JavaScript number.
    fn is_number(&self, operand: &Operand) -> bool {
        let held = self.operand_type(operand);
        matches!(operand, Operand::Const(crate::Constant::Float(_)))
            || held.is_some_and(|ty| self.mir.types.get(ty) == Some(&Type::Float))
    }

    /// Whether `operand` is a read to give the type of a Python value of no
    /// static type.
    fn is_dynamic(&self, operand: &Operand) -> bool {
        self.read(operand)
            .is_some_and(|(_, wide)| self.mir.types.get(wide) == Some(&Type::PyValue))
    }

    /// Whether `operand` is what an object holds under a property, whatever the
    /// property's type: read from it, or in a temporary to give no type.
    fn is_held(&self, operand: &Operand) -> bool {
        self.kept_property(operand).is_some()
            || self
                .read(operand)
                .is_some_and(|(_, wide)| self.mir.types.get(wide) == Some(&Type::Unknown))
    }

    /// Whether `operand` is text whatever the narrowed reads are typed.
    fn is_text(&self, operand: &Operand) -> bool {
        match operand {
            Operand::Const(crate::Constant::String(_) | crate::Constant::StringUnits(_)) => true,
            Operand::Const(_) => false,
            Operand::Copy(_) | Operand::Move(_) => operand.local().is_some_and(|local| {
                !self.reads.contains_key(&local)
                    && self
                        .local_type(local)
                        .is_some_and(|ty| self.mir.types.get(ty) == Some(&Type::String))
            }),
        }
    }

    /// Whether `operand` is a narrowed read every arm of whose declared type has
    /// a text of its own, as an absence and a Python value have. An object's text can run its
    /// `toString`, which lowering resolves from the narrowed type.
    fn converts_to_text(&self, operand: &Operand) -> bool {
        let narrow = self
            .kept_property(operand)
            .and_then(|(_, ty)| ty)
            .or_else(|| self.local_type(operand.local().filter(|_| self.is_held(operand))?));
        narrow.is_some_and(|ty| self.has_own_text(ty))
            || self.is_dynamic(operand)
            || self
                .read(operand)
                .is_some_and(|(_, declared)| self.has_own_text(declared))
    }

    /// Whether `ty` is a primitive with a text that `+` gives it too.
    fn is_plain_text(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::String | Type::Float | Type::FixedInt(_) | Type::Bool | Type::BigInt)
        )
    }

    /// Whether the text of a value of `ty` is the same whatever type it is read
    /// at: that of a primitive, or the joined texts of an array of them. A value of a
    /// type parameter is asked for its text as one without a type is.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn has_own_text(&self, ty: TypeId) -> bool {
        !self.mir.types.search(ty, |part, kind| match kind {
            Type::Symbol | Type::TypeParam { .. } => Step::Past,
            Type::Optional(..) | Type::List(_) | Type::Tuple(_) | Type::Union(_) => Step::Into,
            _ => Step::found(!self.is_plain_text(part)),
        })
    }

    /// The object `operand` reads a kept property of, with the type the property
    /// is declared at where one record type says it.
    pub(super) fn kept_property(&self, operand: &Operand) -> Option<KeptProperty> {
        let Some(Place::Field { base, field }) = operand.place() else {
            return None;
        };
        (self.kept.properties)(self.local_type(*base)?, *field)
            .then(|| (*base, self.operand_type(operand)))
    }

    /// Whether `operand` is a value of a kept property: read from it, or in one of
    /// the temporaries `held`.
    pub(super) fn hands_kept(&self, operand: &Operand, held: &[LocalId]) -> bool {
        self.kept_property(operand).is_some()
            || operand.local().is_some_and(|local| held.contains(&local))
    }

    /// Whether the property `field` of the object `receiver`, which may be absent,
    /// is a kept one.
    pub(super) fn is_kept_in(&self, receiver: &Operand, field: Symbol) -> bool {
        self.operand_type(receiver)
            .is_some_and(|ty| (self.kept.properties)(ty, field))
    }

    /// Whether `operation` reads one entry of a `Map` or a dictionary that may hold it at
    /// another type than its own, be it to put a default in its place (`d.k ?? 0`).
    pub(super) fn reads_kept_entry(&self, operation: &Rvalue) -> bool {
        let written = |local: &LocalId| !self.constants.contains(local);
        let type_of = |own: &Operand| {
            self.operand_type(own)
                .filter(|_| own.local().is_none_or(|local| written(&local)))
        };
        let container = if let Rvalue::OptionalIndex { receiver, .. } = operation {
            type_of(receiver)
        } else if let Some(Place::Index { base, .. }) =
            tested_operand(operation).and_then(|(tested, _)| tested.place())
        {
            self.local_type(*base).filter(|_| written(base))
        } else {
            super::map_entries::entry_read(self.mir, operation).and_then(type_of)
        };
        container.is_some_and(|ty| (self.kept.entries)(self.present(ty)))
    }

    /// The type of what `lookup`, one of [`Self::reads_kept_entry`], finds or does not
    /// find, if the program has it.
    pub(super) fn entry_type(&self, lookup: &Rvalue) -> Option<TypeId> {
        if !self.reads_kept_entry(lookup) {
            return None;
        }
        let container = if let Rvalue::OptionalIndex { receiver, .. } = lookup {
            receiver
        } else {
            super::map_entries::entry_read(self.mir, lookup)?
        };
        let (Type::Dict(_, value) | Type::JsMap(_, value)) = self
            .mir
            .types
            .get(self.present(self.operand_type(container)?))?
        else {
            return None;
        };
        if peel_optional(&self.mir.types, *value).1 {
            return Some(*value);
        }
        self.mir
            .types
            .lookup(&Type::Optional(*value, Absence::Undefined))
    }

    /// The type the property `field` of the object `receiver` is declared at.
    pub(super) fn property_type(&self, receiver: &Operand, field: Symbol) -> Option<TypeId> {
        let (ty, binding) = self.field_type(self.operand_type(receiver)?, |own| own == field)?;
        self.instance(ty, Some(&binding))
    }

    /// Whether the slot of `arms` takes every value of the type `declared` and
    /// some other one. An absence of `declared` that it does not take is one a test
    /// before the read ruled out.
    pub(super) fn is_wider(&self, arms: &Arms, declared: TypeId) -> bool {
        let Slot::Arms(own) = self.slot(declared, None) else {
            return false;
        };
        self.admits(arms, declared, Some(declared))
            && (arms.present.iter().any(|arm| !own.present.contains(arm))
                || (arms.undefined && !own.undefined)
                || (arms.null && !own.null))
    }

    /// `ty` without the absences around it.
    fn present(&self, ty: TypeId) -> TypeId {
        peel_optional(&self.mir.types, ty).0
    }

    /// The type of `local`: the declared one of the reads, for a temporary that
    /// holds one.
    fn local_type(&self, local: LocalId) -> Option<TypeId> {
        self.locals.get(local.index()).map(|decl| decl.ty)
    }

    /// The type `operand` is declared with, when it is a local or a property.
    pub(super) fn operand_type(&self, operand: &Operand) -> Option<TypeId> {
        match operand.place()? {
            Place::Local(local) => self.local_type(*local),
            Place::Field { base, field } => {
                let object = self.local_type(*base)?;
                let Some((ty, binding)) = self.field_type(object, |own| own == *field) else {
                    let (types, symbols) = (&self.mir.types, &self.mir.symbols);
                    return super::erased_reads::is_error_text(types, symbols, object, *field)
                        .then(|| types.lookup(&Type::String))?;
                };
                self.instance(ty, Some(&binding))
            }
            Place::Index { .. } | Place::Global { .. } => None,
        }
    }

    /// The slot `place` is.
    fn place_slot(&self, place: &Place) -> Option<Slot> {
        match place {
            Place::Local(local) => Some(self.slot(self.local_type(*local)?, None)),
            Place::Field { base, field } => {
                self.field_slot(self.local_type(*base)?, |own| own == *field)
            }
            Place::Index { base, index, .. } => self.index_slot(self.local_type(*base)?, index),
            Place::Global { base, projection } => {
                let held = self.mir.global(*base)?.ty;
                match projection {
                    GlobalProjection::Field(field) => self.field_slot(held, |own| own == *field),
                    GlobalProjection::Index { index, .. } => self.index_slot(held, index),
                }
            }
        }
    }

    /// The slot `collection[index]` is.
    fn index_slot(&self, collection: TypeId, index: &Operand) -> Option<Slot> {
        let held = self.present(collection);
        // An item of a typed array is a number of its kind, whatever is stored.
        if let Some(Type::Class { name, .. }) = self.mir.types.get(held)
            && !self.records.0.contains_key(name)
            && self
                .mir
                .symbols
                .source(*name)
                .is_some_and(is_typed_array_class_name)
        {
            return Some(Slot::Number);
        }
        let Some(Type::Tuple(items)) = self.mir.types.get(held) else {
            return self.element_slot(held);
        };
        let Operand::Const(crate::Constant::Int(at)) = index else {
            return None;
        };
        items
            .get(usize::try_from(*at).ok()?)
            .map(|ty| self.slot(*ty, None))
    }

    /// The slot each element of the collection type `held` is.
    fn element_slot(&self, held: TypeId) -> Option<Slot> {
        let (Type::List(item) | Type::Set(item) | Type::Dict(_, item) | Type::JsMap(_, item)) =
            self.mir.types.get(held)?
        else {
            return None;
        };
        Some(self.slot(*item, None))
    }

    /// The slot the property `is_named` finds in the record type `record` is.
    fn field_slot(&self, record: TypeId, is_named: impl Fn(Symbol) -> bool) -> Option<Slot> {
        let (ty, binding) = self.field_type(record, is_named)?;
        Some(self.slot(ty, Some(&binding)))
    }

    /// The type the class or record that `record` names declares the property
    /// `is_named` finds with, and what its type parameters stand for there.
    fn field_type(
        &self,
        record: TypeId,
        is_named: impl Fn(Symbol) -> bool,
    ) -> Option<(TypeId, Binding)> {
        let Some(Type::Class { name, args }) = self.mir.types.get(self.present(record)) else {
            return None;
        };
        let mut declaring = *self.records.0.get(name)?;
        let mut binding = self.class_binding(*name, args);
        // An inherited property is spelled in the parameters of its own class.
        loop {
            if let Some(found) = declaring.fields.iter().find(|own| is_named(own.name)) {
                return Some((found.ty, binding));
            }
            let (base, base_args) = declaring.base?;
            declaring = *self.records.0.get(&base)?;
            binding = declaring
                .params
                .iter()
                .zip(base_args)
                .filter_map(|(param, own)| Some((param.name, self.instance(*own, Some(&binding))?)))
                .collect();
        }
    }

    /// What a slot declared `ty` takes. With a `binding`, `ty` is spelled in the
    /// type parameters of another declaration.
    pub(super) fn slot(&self, ty: TypeId, binding: Option<&Binding>) -> Slot {
        let mut arms = Arms {
            ty: self.instance(ty, binding),
            ..Arms::default()
        };
        let mut pending = vec![(ty, binding)];
        while let Some((next, scope)) = pending.pop() {
            match (self.mir.types.get(next), scope) {
                (Some(Type::Unknown), _) => return Slot::Any,
                (Some(Type::Optional(inner, absence)), _) => {
                    match absence {
                        Absence::Undefined => arms.undefined = true,
                        Absence::Null | Absence::Declined => arms.null = true,
                    }
                    pending.push((*inner, scope));
                }
                (Some(Type::Union(members)), _) => {
                    pending.extend(members.iter().map(|member| (*member, scope)));
                }
                (Some(Type::TypeParam { name }), Some(bound)) => {
                    // Only the argument may name the type: the program can spell
                    // it too, under an id of its own.
                    let argument = bound.get(name).map(|own| self.mir.types.settled(*own));
                    pending.extend(argument.map(|own| (own, None)));
                }
                _ => arms.present.extend(self.instance(next, scope)),
            }
        }
        Slot::Arms(arms)
    }

    /// `ty` with its type parameters replaced by what `binding` says they stand
    /// for; `None` when the program names no such type, or nobody stated one.
    fn instance(&self, ty: TypeId, binding: Option<&Binding>) -> Option<TypeId> {
        let Some(bound) = binding else {
            return Some(ty);
        };
        let types = &self.mir.types;
        rewritten(&mut Known(types), ty, |_, _, kind| {
            let Some(name) = kind.param() else {
                return Rewrite::Parts;
            };
            bound
                .get(&name)
                .map_or(Rewrite::Fail, |own| Rewrite::To(types.settled(*own)))
        })
    }

    /// Whether `arms` admits every value that `wide` has and `narrow` has not: an
    /// absence the use meets already is no reason to refuse the read.
    fn admits(&self, arms: &Arms, wide: TypeId, narrow: Option<TypeId>) -> bool {
        let Slot::Arms(own) = self.slot(wide, None) else {
            return false;
        };
        let (met_undefined, met_null) = narrow.map_or((false, false), |ty| {
            let (_, undefined, null) = peel_optional(&self.mir.types, ty);
            (undefined, null)
        });
        own.present.iter().all(|arm| arms.present.contains(arm))
            && (arms.undefined || met_undefined || !own.undefined)
            && (arms.null || met_null || !own.null)
    }
}

/// Has each of `reads` take the value its uses ask for: at its wide type, in its
/// declaration too, which is `whole` when it is the declared one; or as a number.
fn widen((locals, blocks): BodyParts<'_>, reads: &DeclaredTypes, (asks, whole): (Asks, bool)) {
    if asks == Asks::Value {
        for (local, wide) in reads {
            if let Some(decl) = locals.get_mut(local.index()) {
                decl.ty = *wide;
            }
        }
    }
    let read_wide = |read: &mut Rvalue, dest: LocalId, wide: TypeId| {
        let (Rvalue::UnknownCast { value: held, .. } | Rvalue::ClaimedRead { value: held, .. }) =
            &*read
        else {
            return;
        };
        let value = held.clone();
        if whole {
            *read = Rvalue::Use(value);
        } else if asks == Asks::Number {
            *read = Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToJsNumber,
                operand: value,
            };
        } else if asks == Asks::Addend {
            if let Some(number) = locals.get(dest.index()) {
                *read = Rvalue::ClaimedRead {
                    value,
                    target: number.ty,
                    missing: None,
                    adds: true,
                };
            }
        } else if let Rvalue::UnknownCast { target, .. } | Rvalue::ClaimedRead { target, .. } = read
        {
            *target = wide;
        }
    };
    for block in blocks {
        for statement in &mut block.statements {
            if let Statement::Assign { dest, value } = statement
                && let Some(wide) = reads.get(dest)
            {
                read_wide(value, *dest, *wide);
            }
        }
        // Inside a `try` the narrowing is a call of its own, for its throw. One
        // that only an absence can still make throw stays one.
        if let Some(Terminator::Call {
            callee: Callee::Op(op, rendered),
            dest,
            target,
            ..
        }) = &mut block.terminator
            && matches!(
                **op,
                Rvalue::UnknownCast { .. } | Rvalue::ClaimedRead { .. }
            )
            && let Some(wide) = reads.get(dest)
        {
            read_wide(op, *dest, *wide);
            if whole {
                let next = Terminator::Goto(*target);
                let answer = Statement::Assign {
                    dest: *dest,
                    value: (**op).clone(),
                };
                block.statements.push(answer);
                block.terminator = Some(next);
            } else if asks == Asks::Value {
                *rendered = rendered.and(Some(*wide));
            }
        }
    }
}

/// The slots each temporary of a body is handed to, and the temporaries it is
/// copied to.
pub(super) struct HandedTo<'uses> {
    /// What the uses of the body are judged by.
    uses: &'uses Uses<'uses>,
    /// By temporary, the slots with types of their own, in order.
    slots: HashMap<LocalId, Vec<Arms>>,
    /// By temporary, the made-up ones it is copied to.
    copies: HashMap<LocalId, Vec<LocalId>>,
}

impl<'uses> HandedTo<'uses> {
    /// Those of the body with `blocks`.
    pub(super) fn of(uses: &'uses Uses<'uses>, blocks: &[BasicBlock]) -> Self {
        let mut slots: HashMap<LocalId, Vec<Arms>> = HashMap::new();
        let mut copies: HashMap<LocalId, Vec<LocalId>> = HashMap::new();
        let mut note = |found: Vec<(&Operand, Slot)>| {
            for (operand, slot) in found {
                if let (Some(source), Slot::Arms(arms)) = (operand.local(), slot) {
                    slots.entry(source).or_default().push(arms);
                }
            }
        };
        for block in blocks {
            for statement in &block.statements {
                note(uses.statement_slots(statement));
                if let Statement::Assign {
                    dest,
                    value: Rvalue::Use(operand),
                } = statement
                    && let Some(source) = operand.local()
                    && uses
                        .locals
                        .get(dest.index())
                        .is_some_and(|decl| uses.is_made_up(decl))
                {
                    copies.entry(source).or_default().push(*dest);
                }
            }
            if let Some(terminator) = &block.terminator {
                note(uses.terminator_slots(terminator));
            }
        }
        Self {
            uses,
            slots,
            copies,
        }
    }

    /// The types of the slots the temporary `carrier` is handed to, by itself or by
    /// the temporaries it is copied to, that take more than it does: the last ones
    /// first.
    pub(super) fn wider_types(&self, carrier: LocalId) -> Vec<TypeId> {
        let Some(own) = self.uses.local_type(carrier) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut held = vec![carrier];
        let mut at = 0_usize;
        while let Some(source) = held.get(at).copied() {
            at = at.saturating_add(1);
            for arms in self.slots.get(&source).into_iter().flatten() {
                if self.uses.is_wider(arms, own)
                    && let Some(ty) = arms.ty
                    && !found.contains(&ty)
                {
                    found.push(ty);
                }
            }
            for copy in self.copies.get(&source).into_iter().flatten() {
                if !held.contains(copy) {
                    held.push(*copy);
                }
            }
        }
        found.reverse();
        found
    }
}
