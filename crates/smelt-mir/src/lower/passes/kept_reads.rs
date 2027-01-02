//! Reads of a property that may hold a value its type does not have.
//!
//! ```ts
//! interface Mixed { [key: string]: number | string; count: number }
//! m[key] = "five"; // `key` is "count"
//! console.log(m.count);
//! const wide: number | string = m.count;
//! ```
//!
//! Node prints `five`. The object keeps that text beside its typed cell
//! ([`crate::stray_properties`]), and a read of `m.count` as the `number` it is
//! declared to be throws a `TypeError`. A use that asks for no `number` never
//! needed one: it reads the property through an erased view of the object,
//! which answers what is held. A slot that is only wider (`wide`) takes that
//! value at its own type, and throws where it has no place for it either.
//!
//! The erased view is only for an object that keeps something. The code asks that
//! first ([`Rvalue::PropertyKept`]), and an object that does not is read by its
//! field: `m.count === 3` is then a comparison of two numbers.
//!
//! An entry of a `Map` or a dictionary is read by an operation, `m.get(k)`, which
//! answers into a temporary. That one gets the type its uses take, and the code of
//! the operation asks the map itself whether it holds its entries at another type. Where
//! the one use answers a scalar (`m.get(k) === 1`), the lookup and the use are written
//! twice, as for a property ([`Rvalue::EntriesKept`]): no value of an ordinary map is
//! made one of no type only to be looked at.
//!
//! An object is true, so `if (dogs.get(k))` asks only whether there is one. Of another
//! value, which may be `0`, that is another question: such a lookup stays at its type,
//! and throws.
//!
//! What a use takes is the question [`super::wide_reads`] answers for narrowed
//! reads. A temporary that only hands such a value on (`c ? m.count : 1`) is
//! typed by what its own uses take.

use std::collections::{BTreeMap, HashSet};

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Absence, BinOp, PrimitiveCastOp, Span, Symbol, Type, TypeId};

use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, ClosureId, Constant, ExceptionHandler, LocalDecl,
    LocalId, Mir, MirBody, Operand, Place, Rvalue, Statement, Terminator,
};

use super::checked_reads::push_temp;
use super::wide_reads::{
    Arms, Asks, DeclaredTypes, HandedTo, KeptValues, Records, Slot, Uses, accepted_reads, body_mut,
    result_type, tested_operand, yielded_type,
};

/// How a use takes what a property holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Taken {
    /// As it is.
    Whole,
    /// As a value of this type, wider than the property's.
    At(TypeId),
}

/// A statement of a block, or its terminator, for none.
type Position = (usize, Option<usize>);

/// The properties one statement of a block (the terminator, for none) reads as
/// they are held, by the block and the statement.
type KeptReads = BTreeMap<Position, Vec<(Place, Taken)>>;

/// Reads each property and entry `kept` names as it is held, wherever the use takes
/// that (see the module docs).
///
/// Answers whether it changed anything.
///
/// # Errors
///
/// A body has more blocks or locals than an id can name.
pub fn read_kept_values(mir: &mut Mir, kept: KeptValues<'_>) -> Result<bool, String> {
    let erased = mir.types.intern(Type::Unknown);
    answer_missing_texts(mir, kept)?;
    test_answered_values(mir, kept)?;
    widen_closure_answers(mir, kept, erased);
    carry_held_values(mir, kept, erased);
    read_optional_chains(mir, kept, erased)?;
    let entries_moved = read_tested_entries(mir, kept, erased)?;
    let entries_told = tell_entries_twice(mir, kept, erased)?;
    let found = {
        let program = &*mir;
        let records = Records::of(program);
        program
            .bodies()
            .filter_map(|body| {
                let reads = kept_reads(&uses_of(program, &records, body, kept)?, body.blocks);
                (!reads.is_empty()).then(|| (body.owner, reads, Known::of(program, body.locals)))
            })
            .collect::<Vec<_>>()
    };
    let changed = entries_moved || entries_told || !found.is_empty();
    let truth = mir.types.intern(Type::Bool);
    for (owner, reads, known) in found {
        if let Some((locals, blocks)) = body_mut(mir, owner) {
            let mut moved = MovedReads {
                locals,
                blocks,
                erased,
                truth,
                known: &known,
            };
            // The last first: what is put before a statement moves those after it,
            // and the terminator, which a block's own key has first.
            let (ends, statements): (Vec<_>, Vec<_>) =
                reads.into_iter().partition(|((_, at), _)| at.is_none());
            for ((block, at), places) in ends.into_iter().chain(statements.into_iter().rev()) {
                moved.move_reads(block, at, &places)?;
            }
        }
    }
    Ok(changed)
}

/// What the locals of a body are, as far as the way a property is read depends on it.
struct Known {
    /// Those that hold an object of one type, or an absence: it can be asked
    /// whether it keeps something beside its fields.
    objects: HashSet<LocalId>,
    /// Those of a scalar type, or an absence: such a value has nothing of the
    /// property it was computed from.
    scalars: HashSet<LocalId>,
}

impl Known {
    /// What `locals` are.
    fn of(mir: &Mir, locals: &[LocalDecl]) -> Self {
        let mut known = Self {
            objects: HashSet::new(),
            scalars: HashSet::new(),
        };
        for (index, decl) in locals.iter().enumerate() {
            let Ok(local) = u32::try_from(index).map(LocalId) else {
                continue;
            };
            let present = peel_optional(&mir.types, decl.ty).0;
            if let Some(Type::Class { name, .. }) = mir.types.get(present) {
                // An error is the object its erased view is: there is nothing to ask.
                let class = mir.symbols.get(*name);
                if !class.is_some_and(smelt_stdlib::is_error_class_name) || mir.has_class(*name) {
                    known.objects.insert(local);
                }
            } else if matches!(
                mir.types.get(present),
                Some(
                    Type::Bool
                        | Type::String
                        | Type::Variants(_)
                        | Type::Float
                        | Type::Int
                        | Type::FixedInt(_)
                        | Type::BigInt
                )
            ) {
                known.scalars.insert(local);
            }
        }
        known
    }
}

/// What the uses in `body` are judged by.
fn uses_of<'mir>(
    mir: &'mir Mir,
    records: &'mir Records<'mir>,
    body: MirBody<'mir>,
    kept: KeptValues<'mir>,
) -> Option<Uses<'mir>> {
    Some(Uses {
        mir,
        records,
        locals: body.locals,
        result: result_type(mir, body.owner)?,
        yielded: yielded_type(mir, body.owner),
        reads: DeclaredTypes::new(),
        kept,
        constants: kept.constants.held_in(body),
        asks: Asks::Value,
    })
}

/// Types what a closure answers by what its caller takes, where it answers with a
/// value of a kept property: `run(() => m.count)`, whose callback answers
/// `unknown`, needs no `number`.
fn widen_closure_answers(mir: &mut Mir, kept: KeptValues<'_>, erased: TypeId) {
    let found = {
        let program = &*mir;
        let records = Records::of(program);
        let mut found = Vec::new();
        for body in program.bodies() {
            let Some(uses) = uses_of(program, &records, body, kept) else {
                continue;
            };
            for statement in body.blocks.iter().flat_map(|own| &own.statements) {
                let Statement::Assign {
                    dest,
                    value: Rvalue::Closure { id, .. },
                } = statement
                else {
                    continue;
                };
                if answers_kept(program, &records, *id, kept)
                    && let Some(wide) = answer_taken(&uses, body.blocks, *dest, erased)
                {
                    found.push((body.owner, *dest, *id, wide));
                }
            }
        }
        found
    };
    for (owner, local, id, wide) in found {
        let own = mir
            .body(owner)
            .and_then(|body| mir.types.get(body.locals.get(local.index())?.ty));
        let Some(Type::Function(signature)) = own else {
            continue;
        };
        let mut signature = signature.clone();
        signature.return_ty = wide;
        let ty = mir.types.intern(Type::Function(signature));
        if let Some((locals, _)) = body_mut(mir, owner)
            && let Some(decl) = locals.get_mut(local.index())
        {
            decl.ty = ty;
        }
        if let Some(closure) = mir.closures.get_mut(id.index()) {
            closure.return_ty = wide;
        }
    }
}

/// Whether some `return` of the closure `id` answers with a value of a kept
/// property.
fn answers_kept(mir: &Mir, records: &Records<'_>, id: ClosureId, kept: KeptValues<'_>) -> bool {
    let owner = BodyOwner::Closure(id);
    let Some((body, uses)) = mir
        .closure(id)
        .filter(|own| !own.is_async)
        .and_then(|_| mir.body(owner))
        .and_then(|body| Some((body, uses_of(mir, records, body, kept)?)))
    else {
        return false;
    };
    let held = carriers(&uses, body.blocks);
    body.blocks.iter().any(|block| {
        matches!(&block.terminator, Some(Terminator::Return(answer))
            if uses.kept_property(answer).is_some()
                || answer.local().is_some_and(|local| held.contains(&local)))
    })
}

/// The type every use of the closure in `local` takes its answers at, when that is
/// one type and takes more than the closure answers.
fn answer_taken(
    uses: &Uses<'_>,
    blocks: &[BasicBlock],
    local: LocalId,
    erased: TypeId,
) -> Option<TypeId> {
    let answers = |ty: TypeId| match uses.mir.types.get(ty) {
        Some(Type::Function(signature)) => Some(signature.return_ty),
        _ => None,
    };
    let own = answers(uses.locals.get(local.index())?.ty)?;
    let mut taken = None;
    let mut fits = |slots: Vec<(&Operand, Slot)>, mut reads: usize| {
        for (operand, slot) in slots {
            if operand.local() != Some(local) {
                continue;
            }
            let at = match slot {
                Slot::Any => Some(erased),
                Slot::Arms(arms) => match arms.present.as_slice() {
                    [one] => answers(*one),
                    _ => None,
                },
                Slot::Number | Slot::Addend => None,
            };
            if at.is_none() || at != *taken.get_or_insert(at) {
                return false;
            }
            reads = reads.saturating_sub(1);
        }
        reads == 0
    };
    for block in blocks {
        for statement in &block.statements {
            let mut reads = 0_usize;
            statement
                .read_locals(&mut |read| reads = reads.saturating_add(usize::from(read == local)));
            if !fits(uses.statement_slots(statement), reads) {
                return None;
            }
        }
        if let Some(terminator) = &block.terminator {
            let mut reads = 0_usize;
            terminator
                .read_locals(&mut |read| reads = reads.saturating_add(usize::from(read == local)));
            if !fits(uses.terminator_slots(terminator), reads) {
                return None;
            }
        }
    }
    taken.flatten().filter(|wide| match uses.slot(*wide, None) {
        Slot::Any => true,
        Slot::Arms(arms) => uses.is_wider(&arms, own),
        Slot::Number | Slot::Addend => false,
    })
}

/// Has a predicate that returns a temporary of another type than `bool`, where it
/// can carry a value of a kept property, answer whether that value is true: the
/// value itself is no `bool` to return.
fn test_answered_values(mir: &mut Mir, kept: KeptValues<'_>) -> Result<(), String> {
    let truth = mir.types.intern(Type::Bool);
    let found = {
        let program = &*mir;
        let records = Records::of(program);
        let mut found = Vec::new();
        for body in program.bodies() {
            let Some(uses) =
                uses_of(program, &records, body, kept).filter(|own| own.result == truth)
            else {
                continue;
            };
            let mut held = carriers(&uses, body.blocks);
            held.retain(|local| {
                uses.locals
                    .get(local.index())
                    .is_some_and(|own| own.ty != truth)
            });
            if !held.is_empty() {
                found.push((body.owner, held));
            }
        }
        found
    };
    for (owner, held) in found {
        let Some((locals, blocks)) = body_mut(mir, owner) else {
            continue;
        };
        for block in blocks {
            let Some(Terminator::Return(answer)) = &mut block.terminator else {
                continue;
            };
            if answer.local().is_none_or(|local| !held.contains(&local)) {
                continue;
            }
            let dest = push_temp(locals, truth, block.span)?;
            let operand = std::mem::replace(answer, Operand::Move(Place::Local(dest)));
            let value = Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                operand,
            };
            block.statements.push(Statement::Assign { dest, value });
        }
    }
    Ok(())
}

/// Types each temporary that hands on a value of a property `kept` names by what
/// its uses take: `erased`, for one whose every use takes any value.
///
/// A temporary handed to another (`o?.v ?? "none"`) is judged again once that one
/// has its type. Each step gives a temporary a type that takes more.
fn carry_held_values(mir: &mut Mir, kept: KeptValues<'_>, erased: TypeId) {
    loop {
        name_tested_types(mir, kept);
        let widened = {
            let program = &*mir;
            let records = Records::of(program);
            let mut widened = Vec::new();
            for body in program.bodies() {
                let Some(uses) = uses_of(program, &records, body, kept) else {
                    continue;
                };
                let carriers = carriers(&uses, body.blocks);
                if carriers.is_empty() {
                    continue;
                }
                let handed = HandedTo::of(&uses, body.blocks);
                for carrier in carriers {
                    if uses
                        .locals
                        .get(carrier.index())
                        .is_none_or(|own| own.ty == erased)
                    {
                        continue;
                    }
                    let taken = std::iter::once(erased)
                        .chain(handed.wider_types(carrier))
                        .map(|wide| {
                            let reads = DeclaredTypes::from([(carrier, wide)]);
                            accepted_reads(program, &records, body.owner, reads, kept)
                        })
                        .find(|own| !own.is_empty());
                    widened.extend(taken.map(|own| (body.owner, own)));
                }
            }
            widened
        };
        if widened.is_empty() {
            return;
        }
        for (owner, types) in widened {
            if let Some((locals, blocks)) = body_mut(mir, owner) {
                retype(locals, blocks, &types);
            }
        }
    }
}

/// Makes the type at which each `??` and each default over a value of a kept
/// property reads it: that of the answer, with the absences it replaces.
fn name_tested_types(mir: &mut Mir, kept: KeptValues<'_>) {
    let answers = {
        let program = &*mir;
        let records = Records::of(program);
        let mut answers = Vec::new();
        for body in program.bodies() {
            let Some(uses) = uses_of(program, &records, body, kept) else {
                continue;
            };
            let held = carriers(&uses, body.blocks);
            for (dest, value) in body.blocks.iter().flat_map(evaluated) {
                let Some((optional, replaced)) = tested_operand(value) else {
                    continue;
                };
                if let Some(own) = uses.locals.get(dest.index())
                    && (uses.hands_kept(optional, &held) || uses.reads_kept_entry(value))
                {
                    let absences: Vec<_> = uses.tested_absences(own.ty, replaced).collect();
                    answers.push((own.ty, absences));
                }
            }
        }
        answers
    };
    for (answer, absences) in answers {
        let present = peel_optional(&mir.types, answer).0;
        absences.into_iter().fold(present, |inner, own| {
            mir.types.intern(Type::Optional(inner, own))
        });
    }
}

/// What `block` evaluates into a local, by a statement or by an operation with an
/// edge for its throw.
fn evaluated(block: &BasicBlock) -> impl Iterator<Item = (LocalId, &Rvalue)> {
    let called = match &block.terminator {
        Some(Terminator::Call {
            callee: Callee::Op(value, _),
            dest,
            ..
        }) => Some((*dest, value.as_ref())),
        _ => None,
    };
    block
        .statements
        .iter()
        .filter_map(|statement| Some((statement.assigned_local()?, statement.value()?)))
        .chain(called)
}

/// The operands of which `value` answers one, as it is.
const fn handed_operands(value: &Rvalue) -> [Option<&Operand>; 2] {
    if let Rvalue::Use(operand) = value {
        [Some(operand), None]
    } else if let Rvalue::OptionalCoalesce { optional, fallback }
    | Rvalue::OptionalDefault { optional, fallback } = value
    {
        [Some(optional), Some(fallback)]
    } else {
        [None, None]
    }
}

/// Gives each local of `types` its type, in its declaration and in the calls that
/// answer into it.
fn retype(locals: &mut [LocalDecl], blocks: &mut [BasicBlock], types: &DeclaredTypes) {
    for (local, wide) in types {
        if let Some(decl) = locals.get_mut(local.index()) {
            decl.ty = *wide;
        }
    }
    for block in blocks {
        if let Some(Terminator::Call {
            callee: Callee::Op(_, rendered),
            dest,
            ..
        }) = &mut block.terminator
            && let Some(wide) = types.get(dest)
        {
            *rendered = rendered.and(Some(*wide));
        }
    }
}

/// Reads `o?.v` through an erased view of `o` where the property may hold another
/// value and the local it goes to has a type for one.
fn read_optional_chains(mir: &mut Mir, kept: KeptValues<'_>, erased: TypeId) -> Result<(), String> {
    let found = {
        let program = &*mir;
        let records = Records::of(program);
        program
            .bodies()
            .filter_map(|body| {
                let uses = uses_of(program, &records, body, kept)?;
                let chains = optional_chains(&uses, body.blocks);
                (!chains.is_empty()).then(|| (body.owner, chains, Known::of(program, body.locals)))
            })
            .collect::<Vec<_>>()
    };
    let truth = mir.types.intern(Type::Bool);
    for (owner, chains, known) in found {
        let Some((locals, blocks)) = body_mut(mir, owner) else {
            continue;
        };
        let mut moved = MovedReads {
            locals,
            blocks,
            erased,
            truth,
            known: &known,
        };
        for (at, taken) in chains.into_iter().rev() {
            moved.move_chain(at, taken)?;
        }
    }
    Ok(())
}

/// Where a body reads a property through an optional chain, and how the local it
/// goes to takes what is held: the block, and the statement (the terminator, for
/// none).
type OptionalChain = (Position, Taken);

/// The optional chains of `blocks` that [`read_optional_chains`] changes, in
/// program order.
fn optional_chains(uses: &Uses<'_>, blocks: &[BasicBlock]) -> Vec<OptionalChain> {
    let taken = |dest: LocalId, value: &Rvalue| {
        let Rvalue::OptionalField { receiver, field } = value else {
            return None;
        };
        if !uses.is_kept_in(receiver, *field) {
            return None;
        }
        let ty = uses.locals.get(dest.index())?.ty;
        match uses.slot(ty, None) {
            Slot::Any => Some(Taken::Whole),
            Slot::Arms(arms) => {
                let declared = uses.property_type(receiver, *field)?;
                uses.is_wider(&arms, declared).then_some(Taken::At(ty))
            }
            Slot::Number | Slot::Addend => None,
        }
    };
    let mut found = Vec::new();
    for (block, own) in blocks.iter().enumerate() {
        for (at, statement) in own.statements.iter().enumerate() {
            if let Statement::Assign { dest, value } = statement
                && let Some(how) = taken(*dest, value)
            {
                found.push(((block, Some(at)), how));
            }
        }
        if let Some(Terminator::Call {
            callee: Callee::Op(value, _),
            dest,
            ..
        }) = &own.terminator
            && let Some(how) = taken(*dest, value)
        {
            found.push(((block, None), how));
        }
    }
    found
}

/// An entry that a `??` or a default tests where it is: the position, the entry, and the
/// type at which the answer takes it.
type TestedEntry = (Position, Place, TypeId);

/// Looks up each entry that a `??` or a default tests (`d.k ?? 0`) ahead of it, where the
/// container may hold another value and the answer has a type for one.
///
/// Answers whether there is one.
fn read_tested_entries(
    mir: &mut Mir,
    kept: KeptValues<'_>,
    erased: TypeId,
) -> Result<bool, String> {
    let found = {
        let program = &*mir;
        let records = Records::of(program);
        program
            .bodies()
            .filter_map(|body| {
                let uses = uses_of(program, &records, body, kept)?;
                let entries = tested_entries(&uses, body.blocks, erased);
                (!entries.is_empty()).then(|| (body.owner, entries, Known::of(program, &[])))
            })
            .collect::<Vec<_>>()
    };
    let changed = !found.is_empty();
    let truth = mir.types.intern(Type::Bool);
    for (owner, entries, known) in found {
        let Some((locals, blocks)) = body_mut(mir, owner) else {
            continue;
        };
        let mut moved = MovedReads {
            locals,
            blocks,
            erased,
            truth,
            known: &known,
        };
        for entry in entries.into_iter().rev() {
            moved.move_entry(entry)?;
        }
    }
    Ok(changed)
}

/// The entries of `blocks` that [`read_tested_entries`] changes, in program order.
fn tested_entries(uses: &Uses<'_>, blocks: &[BasicBlock], erased: TypeId) -> Vec<TestedEntry> {
    let taken = |(dest, value): (LocalId, &Rvalue)| {
        let (tested, replaced) = tested_operand(value).filter(|_| uses.reads_kept_entry(value))?;
        let place = tested.place()?;
        let answer = uses.locals.get(dest.index())?.ty;
        let ty = match uses.slot(answer, None) {
            Slot::Any => erased,
            Slot::Arms(arms) => {
                let declared = uses.place_type(place)?;
                uses.is_wider(&arms, declared)
                    .then(|| uses.tested_type(answer, replaced))??
            }
            Slot::Number | Slot::Addend => return None,
        };
        Some((place.clone(), ty))
    };
    let mut found = Vec::new();
    for (block, own) in blocks.iter().enumerate() {
        for (at, statement) in own.statements.iter().enumerate() {
            let value = statement.assigned_local().zip(statement.value());
            found.extend(
                value
                    .and_then(taken)
                    .map(|(place, ty)| ((block, Some(at)), place, ty)),
            );
        }
        if let Some(Terminator::Call {
            callee: Callee::Op(value, _),
            dest,
            ..
        }) = &own.terminator
        {
            found.extend(taken((*dest, value)).map(|(place, ty)| ((block, None), place, ty)));
        }
    }
    found
}

/// A lookup of an entry that only answers a scalar.
#[derive(Clone, Copy)]
struct ToldEntry {
    /// Where the body has it.
    at: Position,
    /// The type of the entry, or its absence.
    ty: TypeId,
    /// That of the container.
    container: TypeId,
}

/// Writes each lookup whose entry goes to one statement that answers a scalar
/// (`m.get(k) === 1`) twice, with that statement: for a container that holds its entries
/// at another type, and for one that does not, where both have the types of the source.
///
/// Answers whether there is one.
fn tell_entries_twice(mir: &mut Mir, kept: KeptValues<'_>, erased: TypeId) -> Result<bool, String> {
    let found = {
        let program = &*mir;
        let records = Records::of(program);
        program
            .bodies()
            .filter_map(|body| {
                let uses = uses_of(program, &records, body, kept)?;
                let known = Known::of(program, body.locals);
                let entries = told_entries(&uses, body.blocks, &known, erased);
                (!entries.is_empty()).then_some((body.owner, entries, known))
            })
            .collect::<Vec<_>>()
    };
    let changed = !found.is_empty();
    let truth = mir.types.intern(Type::Bool);
    for (owner, entries, known) in found {
        let Some((locals, blocks)) = body_mut(mir, owner) else {
            continue;
        };
        let mut moved = MovedReads {
            locals,
            blocks,
            erased,
            truth,
            known: &known,
        };
        for entry in entries.into_iter().rev() {
            moved.tell_entry_twice(entry)?;
        }
    }
    Ok(changed)
}

/// The lookups of `blocks` that [`tell_entries_twice`] changes, in program order.
fn told_entries(
    uses: &Uses<'_>,
    blocks: &[BasicBlock],
    known: &Known,
    erased: TypeId,
) -> Vec<ToldEntry> {
    let mut reads: BTreeMap<LocalId, usize> = BTreeMap::new();
    let mut entered: BTreeMap<BlockId, usize> = BTreeMap::new();
    for block in blocks {
        let mut count = |local: LocalId| {
            let own = reads.entry(local).or_default();
            *own = own.saturating_add(1);
        };
        for statement in &block.statements {
            statement.read_locals(&mut count);
        }
        if let Some(terminator) = &block.terminator {
            terminator.read_locals(&mut count);
            for next in terminator.successors() {
                let own = entered.entry(next).or_default();
                *own = own.saturating_add(1);
            }
        }
    }
    // What `value` looks up, if the next statement is the one use of it.
    let told = |at: Position, dest: LocalId, value: &Rvalue, next: Option<&Statement>| {
        let statement = next?;
        let answer = statement.assigned_local()?;
        let mut is_read = false;
        statement.read_locals(&mut |local| is_read |= local == dest);
        let is_told = is_read
            && tested_operand(value).is_none()
            && uses.locals.get(dest.index())?.ty == erased
            && reads.get(&dest) == Some(&1)
            && known.scalars.contains(&answer);
        let ty = is_told.then(|| uses.entry_type(value)).flatten()?;
        let container = uses.operand_type(looked_up_in(value)?)?;
        Some(ToldEntry { at, ty, container })
    };
    let mut found = Vec::new();
    for (block, own) in blocks.iter().enumerate() {
        for (at, statement) in own.statements.iter().enumerate() {
            if let Statement::Assign { dest, value } = statement {
                let next = own.statements.get(at.saturating_add(1));
                found.extend(told((block, Some(at)), *dest, value, next));
            }
        }
        if let Some(Terminator::Call {
            callee: Callee::Op(value, _),
            dest,
            target,
            ..
        }) = &own.terminator
            && entered.get(target) == Some(&1)
        {
            let next = blocks
                .get(target.index())
                .and_then(|after| after.statements.first());
            found.extend(told((block, None), *dest, value, next));
        }
    }
    found
}

/// Types the text `JSON.stringify` makes of a property `kept` names as one that
/// may be missing: `undefined`, a function and a symbol have none. Where the
/// program uses it as a `string`, a missing one throws.
fn answer_missing_texts(mir: &mut Mir, kept: KeptValues<'_>) -> Result<(), String> {
    let string = mir.types.intern(Type::String);
    let found = {
        let program = &*mir;
        let records = Records::of(program);
        let mut found = Vec::new();
        for body in program.bodies() {
            let Some(uses) = uses_of(program, &records, body, kept) else {
                continue;
            };
            let texts: Vec<_> = json_texts(&uses, body.blocks, string).collect();
            if !texts.is_empty() {
                found.push((body.owner, texts));
            }
        }
        found
    };
    if found.is_empty() {
        return Ok(());
    }
    let missing = mir.types.intern(Type::Optional(string, Absence::Undefined));
    for (owner, texts) in found {
        for (block, at, dest) in texts.into_iter().rev() {
            let accepted = {
                let program = &*mir;
                let reads = DeclaredTypes::from([(dest, missing)]);
                accepted_reads(program, &Records::of(program), owner, reads, kept)
            };
            let Some((locals, blocks)) = body_mut(mir, owner) else {
                continue;
            };
            if accepted.contains_key(&dest) {
                retype(locals, blocks, &accepted);
            } else {
                let span = locals
                    .get(dest.index())
                    .ok_or_else(|| format!("local {} is out of range", dest.0))?
                    .span;
                let text = push_temp(locals, missing, span)?;
                let present = Rvalue::PresentValue {
                    value: Operand::Copy(Place::Local(text)),
                    message: "JSON.stringify answered undefined where a string is needed"
                        .to_owned()
                        .into(),
                };
                answer_through(blocks, (block, at), (text, missing), (present, string))?;
            }
        }
    }
    Ok(())
}

/// Where a body makes a JSON text typed `string` of a kept property: the block,
/// the statement (the terminator, for none), and the local that takes it.
fn json_texts<'body>(
    uses: &'body Uses<'_>,
    blocks: &'body [BasicBlock],
    string: TypeId,
) -> impl Iterator<Item = (usize, Option<usize>, LocalId)> + 'body {
    let is_text = move |value: &Rvalue, dest: LocalId| {
        matches!(value, Rvalue::JsonStringify { value: held, .. } if uses.kept_property(held).is_some())
            && uses
                .locals
                .get(dest.index())
                .is_some_and(|own| own.ty == string)
    };
    blocks.iter().enumerate().flat_map(move |(block, own)| {
        let statements = own.statements.iter().enumerate();
        let called = match &own.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(value, _),
                dest,
                ..
            }) if is_text(value, *dest) => Some((block, None, *dest)),
            _ => None,
        };
        statements
            .filter_map(move |(at, statement)| {
                let Statement::Assign { dest, value } = statement else {
                    return None;
                };
                is_text(value, *dest).then_some((block, Some(at), *dest))
            })
            .chain(called)
    })
}

/// Has the operation at the position answer into `answer`, a new local of the type
/// given, and what it answered into take `taken`, which can throw and answers a
/// value of the type given.
fn answer_through(
    blocks: &mut Vec<BasicBlock>,
    (block, at): Position,
    (answer, answered): (LocalId, TypeId),
    (taken, ty): (Rvalue, TypeId),
) -> Result<(), String> {
    let next =
        BlockId(u32::try_from(blocks.len()).map_err(|error| format!("too many blocks: {error}"))?);
    let own = blocks
        .get_mut(block)
        .ok_or_else(|| format!("block {block} is out of range"))?;
    if let Some(position) = at {
        if let Some(Statement::Assign { dest, .. }) = own.statements.get_mut(position) {
            let required = Statement::Assign {
                dest: std::mem::replace(dest, answer),
                value: taken,
            };
            own.statements.insert(position.saturating_add(1), required);
        }
        return Ok(());
    }
    let span = own.span;
    if let Some(Terminator::Call {
        callee: Callee::Op(_, rendered),
        dest,
        target,
        unwind,
        ..
    }) = &mut own.terminator
    {
        let required = Terminator::Call {
            callee: Callee::Op(Box::new(taken), Some(ty)),
            args: Vec::new(),
            dest: std::mem::replace(dest, answer),
            target: std::mem::replace(target, next),
            unwind: *unwind,
        };
        *rendered = rendered.and(Some(answered));
        blocks.push(BasicBlock {
            id: next,
            statements: Vec::new(),
            terminator: Some(required),
            method_walk: false,
            span,
        });
    }
    Ok(())
}

/// The temporaries of a body that only ever hold a value handed to them, some
/// time that of a kept property.
fn carriers(uses: &Uses<'_>, blocks: &[BasicBlock]) -> Vec<LocalId> {
    let mut held = Vec::new();
    let mut handed: Vec<(LocalId, &Operand)> = Vec::new();
    let mut computed = HashSet::new();
    let asked_presence = asked_presence(uses, blocks);
    for block in blocks {
        for statement in &block.statements {
            if statement.assigned_local().is_none() {
                computed.extend(statement.defs());
            }
        }
        if let Some(terminator) = &block.terminator
            && !matches!(
                terminator,
                Terminator::Call {
                    callee: Callee::Op(..),
                    ..
                }
            )
        {
            computed.extend(terminator.defs());
        }
        for (dest, value) in evaluated(block) {
            let mut operands = handed_operands(value).into_iter().flatten().peekable();
            if uses.reads_kept_entry(value) {
                if !asked_presence.contains(&dest) {
                    held.push(dest);
                }
            } else if operands.peek().is_some() {
                handed.extend(operands.map(|operand| (dest, operand)));
            } else if matches!(value, Rvalue::OptionalField { receiver, field }
                if uses.is_kept_in(receiver, *field))
            {
                held.push(dest);
            } else {
                computed.insert(dest);
            }
        }
    }
    let carries = |local: LocalId| {
        !computed.contains(&local)
            && uses
                .locals
                .get(local.index())
                .is_some_and(|own| uses.is_made_up(own))
    };
    held.retain(|local| carries(*local));
    loop {
        let before = held.len();
        for (dest, operand) in &handed {
            if !held.contains(dest) && carries(*dest) && uses.hands_kept(operand, &held) {
                held.push(*dest);
            }
        }
        if held.len() == before {
            return held;
        }
    }
}

/// The locals of `blocks` for an entry that is an object, if any, of which the program
/// may ask by its presence whether it is true: `a.get(k) && b` and `if (a.get(k))` test
/// it against `null`, and `a.get(k) || b` is a `??`.
fn asked_presence(uses: &Uses<'_>, blocks: &[BasicBlock]) -> HashSet<LocalId> {
    let is_object = |ty: TypeId| {
        matches!(
            uses.mir.types.get(peel_optional(&uses.mir.types, ty).0),
            Some(
                Type::Class { .. }
                    | Type::List(_)
                    | Type::Tuple(_)
                    | Type::Dict(..)
                    | Type::Set(_)
                    | Type::JsMap(..)
                    | Type::Function(_)
            )
        )
    };
    let mut asked = HashSet::new();
    for (dest, value) in blocks.iter().flat_map(evaluated) {
        let tested = if let Some((tested, _)) = tested_operand(value) {
            tested
        } else if let Rvalue::Binary {
            op: BinOp::Eq | BinOp::NotEq,
            lhs,
            rhs: Operand::Const(Constant::None),
        } = value
        {
            lhs
        } else {
            continue;
        };
        if let Some(Place::Index { .. }) = tested.place() {
            let entry = tested.place().and_then(|place| uses.place_type(place));
            asked.extend(entry.filter(|ty| is_object(*ty)).map(|_| dest));
        } else if let Some(local) = tested.local()
            && uses
                .locals
                .get(local.index())
                .is_some_and(|own| is_object(own.ty))
        {
            asked.insert(local);
        }
    }
    asked
}

/// The reads of `blocks` that [`read_kept_values`] moves.
fn kept_reads(uses: &Uses<'_>, blocks: &[BasicBlock]) -> KeptReads {
    let mut found = KeptReads::new();
    let mut note = |at, read: &[Operand], slots: &[(&Operand, Slot)]| {
        let taken = taken_whole(uses, read, slots);
        if !taken.is_empty() {
            found.insert(at, taken);
        }
    };
    for (block, own) in blocks.iter().enumerate() {
        for (at, statement) in own.statements.iter().enumerate() {
            let mut operands = Vec::new();
            statement.reads(|one| {
                if let crate::Read::Operand(operand) = one {
                    operands.push(operand.clone());
                }
            });
            note(
                (block, Some(at)),
                &operands,
                &uses.statement_slots(statement),
            );
        }
        if let Some(terminator) = &own.terminator {
            let mut operands = Vec::new();
            terminator.reads(|operand| operands.push(operand.clone()));
            // A `switch` compares strictly, so it takes any value, as `===` does.
            let slots = if let Terminator::Match { scrutinee, .. } = terminator {
                vec![(scrutinee, Slot::Any)]
            } else {
                uses.terminator_slots(terminator)
            };
            note((block, None), &operands, &slots);
        }
    }
    found
}

/// The kept properties among `read` whose every read is in a slot of `slots`
/// that takes more than the property's type, all in the same way.
fn taken_whole(
    uses: &Uses<'_>,
    read: &[Operand],
    slots: &[(&Operand, Slot)],
) -> Vec<(Place, Taken)> {
    let mut found: Vec<(Place, Taken)> = Vec::new();
    for operand in read {
        let (Some(place), Some((_, declared))) = (operand.place(), uses.kept_property(operand))
        else {
            continue;
        };
        let how = |slot: &Slot| match slot {
            Slot::Any => Some(Taken::Whole),
            Slot::Arms(arms @ Arms { ty: Some(ty), .. }) => declared
                .filter(|own| uses.is_wider(arms, *own))
                .map(|_| Taken::At(*ty)),
            Slot::Arms(_) | Slot::Number | Slot::Addend => None,
        };
        let mut taken = slots
            .iter()
            .filter(|(own, _)| own.place() == Some(place))
            .map(|(_, slot)| how(slot));
        let Some(Some(first)) = taken.next() else {
            continue;
        };
        let others = taken.filter(|own| *own == Some(first)).count();
        let all = read.iter().filter(|own| own.place() == Some(place)).count();
        if others.checked_add(1) == Some(all) && found.iter().all(|(own, _)| own != place) {
            found.push((place.clone(), first));
        }
    }
    found
}

/// A body whose kept properties are read as they are held.
struct MovedReads<'own> {
    /// Its locals.
    locals: &'own mut Vec<LocalDecl>,
    /// Its blocks.
    blocks: &'own mut Vec<BasicBlock>,
    /// The type of a value of no static type.
    erased: TypeId,
    /// The type of a truth value.
    truth: TypeId,
    /// What the locals are.
    known: &'own Known,
}

/// A read of a property that may be kept.
struct HeldRead<'own> {
    /// The property read.
    place: &'own Place,
    /// The local with the object.
    base: LocalId,
    /// The property's name.
    field: Symbol,
    /// How the use takes it.
    taken: Taken,
    /// Where a conversion of it throws to.
    edge: Option<ExceptionHandler>,
}

/// A property read through an erased view.
struct ViewRead {
    /// The statement that makes the view.
    object: Statement,
    /// The property, read from it.
    held: Operand,
}

/// The blocks a position is split into.
#[derive(Clone, Copy)]
struct Branches {
    /// Where the object keeps something.
    kept: usize,
    /// Where it does not.
    plain: usize,
    /// What comes after both, the position itself first.
    join: usize,
}

impl MovedReads<'_> {
    /// Moves the reads of `places` in the statement `at` of `block` (the
    /// terminator, for none) to views of their objects, where those keep something.
    ///
    /// A statement that answers a scalar is written twice, once for each way to
    /// read. Any other takes the value from a temporary, which either way fills.
    ///
    /// Inside a `try` a check comes before a statement that reads such a property
    /// ([`Rvalue::PropertyReadCheck`]), or the statement is itself a call with the
    /// handler's edge. A read that cannot throw needs no check; the conversion to
    /// a wider type can, and takes the edge.
    fn move_reads(
        &mut self,
        block: usize,
        at: Option<usize>,
        places: &[(Place, Taken)],
    ) -> Result<(), String> {
        let own_edge = match self
            .blocks
            .get(block)
            .and_then(|own| own.terminator.as_ref())
        {
            Some(Terminator::Call { unwind, .. }) if at.is_none() => *unwind,
            _ => None,
        };
        let mut checks = Vec::new();
        let mut reads = Vec::new();
        for (place, taken) in places {
            let Place::Field { base, field } = place else {
                continue;
            };
            let check = self.check_of(block, at, place);
            reads.push(HeldRead {
                place,
                base: *base,
                field: *field,
                taken: *taken,
                edge: check.map_or(own_edge, |found| self.edge_of(found)),
            });
            checks.extend(check);
        }
        for check in checks {
            self.drop_check(check);
        }
        if let Some(position) = at
            && self.is_told_twice(block, position, &reads)
        {
            return self.tell_twice(block, position, &reads);
        }
        let mut position = (block, at);
        for read in &reads {
            position = self.read_ahead(position, read)?;
        }
        Ok(())
    }

    /// Whether the statement answers a scalar, from properties it takes as they are
    /// held of objects that can be asked whether they keep something.
    fn is_told_twice(&self, block: usize, position: usize, reads: &[HeldRead<'_>]) -> bool {
        let statement = self
            .blocks
            .get(block)
            .and_then(|own| own.statements.get(position));
        matches!(statement, Some(Statement::Assign { dest, .. }) if self.known.scalars.contains(dest))
            && reads
                .iter()
                .all(|read| read.taken == Taken::Whole && self.known.objects.contains(&read.base))
    }

    /// Writes the statement as it is for objects that keep nothing, and with the
    /// `reads` through views for the others.
    fn tell_twice(
        &mut self,
        block: usize,
        position: usize,
        reads: &[HeldRead<'_>],
    ) -> Result<(), String> {
        let own = self.block(block)?;
        let span = own.span;
        let typed = own.statements.remove(position);
        let mut asked = Vec::new();
        let mut answer = None;
        for read in reads {
            let one = push_temp(self.locals, self.truth, span)?;
            asked.push(asks(read, one));
            answer = Some(match answer {
                None => one,
                Some(before) => {
                    let both = push_temp(self.locals, self.truth, span)?;
                    asked.push(Statement::Assign {
                        dest: both,
                        value: Rvalue::Binary {
                            op: BinOp::Or,
                            lhs: Operand::Copy(Place::Local(before)),
                            rhs: Operand::Copy(Place::Local(one)),
                        },
                    });
                    both
                }
            });
        }
        let Some(cond) = answer else {
            return Ok(());
        };
        let branches = self.split((block, Some(position)), asked, cond)?;
        let mut held = typed.clone();
        self.block(branches.plain)?.statements.push(typed);
        for read in reads {
            let ViewRead {
                object,
                held: value,
            } = self.view_of(read)?;
            self.block(branches.kept)?.statements.push(object);
            read_as(&mut held, read.place, &value);
        }
        self.block(branches.kept)?.statements.push(held);
        Ok(())
    }

    /// Reads the property ahead of the statement or terminator at the position,
    /// which then takes the value. Answers where that is now.
    fn read_ahead(
        &mut self,
        (block, at): Position,
        read: &HeldRead<'_>,
    ) -> Result<Position, String> {
        let span = self.block(block)?.span;
        let ty = match read.taken {
            Taken::Whole => self.erased,
            Taken::At(ty) => ty,
        };
        let dest = push_temp(self.locals, ty, span)?;
        let branches = if self.known.objects.contains(&read.base) {
            let cond = push_temp(self.locals, self.truth, span)?;
            let branches = self.split((block, at), vec![asks(read, cond)], cond)?;
            let field = Operand::Copy(read.place.clone());
            self.block(branches.plain)?
                .statements
                .push(Statement::Assign {
                    dest,
                    value: Rvalue::Use(field),
                });
            branches
        } else {
            self.part((block, at))?
        };
        let ViewRead { object, held } = self.view_of(read)?;
        let value = match read.taken {
            Taken::Whole => Rvalue::Use(held),
            Taken::At(target) => Rvalue::PropertyReadAt {
                read: held,
                field: read.field,
                target,
            },
        };
        self.block(branches.kept)?.statements.push(object);
        let edge = read.edge.filter(|_| matches!(read.taken, Taken::At(_)));
        self.answer_kept(branches, (dest, ty), value, edge)?;
        let next = (branches.join, at.map(|_| 0));
        self.replace(
            next.0,
            next.1,
            read.place,
            &Operand::Copy(Place::Local(dest)),
        );
        Ok(next)
    }

    /// Moves the optional chain at the position to a view of its receiver, where that
    /// keeps something.
    fn move_chain(&mut self, at: Position, taken: Taken) -> Result<(), String> {
        let own = self.block(at.0)?;
        let span = own.span;
        let chain = match at.1 {
            Some(position) => match own.statements.get(position) {
                Some(Statement::Assign { dest, value }) => Some((*dest, value.clone(), None)),
                _ => None,
            },
            None => match &own.terminator {
                Some(Terminator::Call {
                    callee: Callee::Op(value, _),
                    dest,
                    unwind,
                    ..
                }) => Some((*dest, value.as_ref().clone(), *unwind)),
                _ => None,
            },
        };
        let Some((dest, typed, edge)) = chain else {
            return Ok(());
        };
        let Rvalue::OptionalField { receiver, field } = typed.clone() else {
            return Ok(());
        };
        let asked = receiver
            .local()
            .filter(|local| self.known.objects.contains(local));
        let branches = if let Some(object) = asked {
            let cond = push_temp(self.locals, self.truth, span)?;
            let question = Statement::Assign {
                dest: cond,
                value: Rvalue::PropertyKept {
                    object: Operand::Copy(Place::Local(object)),
                    field,
                },
            };
            let branches = self.split(at, vec![question], cond)?;
            self.block(branches.plain)?
                .statements
                .push(Statement::Assign { dest, value: typed });
            branches
        } else {
            self.part(at)?
        };
        // Both branches answer: nothing is left to do after them.
        let join = self.block(branches.join)?;
        if at.1.is_some() {
            join.statements.remove(0);
        } else if let Some(Terminator::Call { target, .. }) = &join.terminator {
            join.terminator = Some(Terminator::Goto(*target));
        }
        let view = push_temp(self.locals, self.erased, span)?;
        self.block(branches.kept)?
            .statements
            .push(Statement::Assign {
                dest: view,
                value: Rvalue::Use(receiver),
            });
        let read = Rvalue::OptionalField {
            receiver: Operand::Copy(Place::Local(view)),
            field,
        };
        match taken {
            Taken::Whole => {
                let ty = self
                    .locals
                    .get(dest.index())
                    .map_or(self.erased, |decl| decl.ty);
                self.answer_kept(branches, (dest, ty), read, edge)
            }
            Taken::At(target) => {
                let answer = push_temp(self.locals, self.erased, span)?;
                let kept = self.answer_kept(branches, (answer, self.erased), read, edge)?;
                let converted = Rvalue::PropertyReadAt {
                    read: Operand::Copy(Place::Local(answer)),
                    field,
                    target,
                };
                self.answer_kept(kept, (dest, target), converted, edge)
            }
        }
        .map(|_| ())
    }

    /// Asks at the position, a lookup, whether the container holds its entries at another
    /// type, and writes the lookup and the statement after it once for each answer.
    ///
    /// A container in a property is read from it once, ahead of the question.
    fn tell_entry_twice(&mut self, entry: ToldEntry) -> Result<(), String> {
        let ToldEntry { at, ty, container } = entry;
        let own = self.block(at.0)?;
        let span = own.span;
        let (found, mut lookup, edge, after) = match (at.1, &own.terminator) {
            (Some(position), _) => match own.statements.get(position) {
                Some(Statement::Assign { dest, value }) => (*dest, value.clone(), None, None),
                _ => return Ok(()),
            },
            (
                None,
                Some(Terminator::Call {
                    callee: Callee::Op(value, _),
                    dest,
                    target,
                    unwind,
                    ..
                }),
            ) => (*dest, value.as_ref().clone(), *unwind, Some(*target)),
            _ => return Ok(()),
        };
        let Some(mut place) = looked_up_in(&lookup).and_then(Operand::place).cloned() else {
            return Ok(());
        };
        let mut asked = Vec::new();
        if !matches!(place, Place::Local(_)) {
            let dest = push_temp(self.locals, container, span)?;
            let held = Operand::Copy(Place::Local(dest));
            lookup.reads_mut(|operand| {
                if operand.place() == Some(&place) {
                    operand.clone_from(&held);
                }
            });
            let read = std::mem::replace(&mut place, Place::Local(dest));
            asked.push(Statement::Assign {
                dest,
                value: Rvalue::Use(Operand::Copy(read)),
            });
        }
        let cond = push_temp(self.locals, self.truth, span)?;
        asked.push(Statement::Assign {
            dest: cond,
            value: Rvalue::EntriesKept {
                container: Operand::Copy(place),
            },
        });
        let branches = self.split(at, asked, cond)?;
        // Both branches look it up and use it: what comes after them has neither.
        let join = self.block(branches.join)?;
        let taken = if let Some(target) = after {
            join.terminator = Some(Terminator::Goto(target));
            self.block(target.index())?.statements.remove(0)
        } else {
            join.statements.remove(0);
            join.statements.remove(0)
        };
        let typed = push_temp(self.locals, ty, span)?;
        let mut plainly_taken = taken.clone();
        let typed_entry = Operand::Move(Place::Local(typed));
        read_as(&mut plainly_taken, &Place::Local(found), &typed_entry);
        let plain = Branches {
            kept: branches.plain,
            ..branches
        };
        let told = self.answer_kept(branches, (found, self.erased), lookup.clone(), edge)?;
        self.block(told.kept)?.statements.push(taken);
        let plainly_told = self.answer_kept(plain, (typed, ty), lookup, edge)?;
        self.block(plainly_told.kept)?
            .statements
            .push(plainly_taken);
        Ok(())
    }

    /// Looks up the entry ahead of the position, which then takes what was found.
    fn move_entry(&mut self, (at, place, ty): TestedEntry) -> Result<(), String> {
        let Place::Index { base, index, .. } = &place else {
            return Ok(());
        };
        let own = self.block(at.0)?;
        let span = own.span;
        let edge = match &own.terminator {
            Some(Terminator::Call { unwind, .. }) if at.1.is_none() => *unwind,
            _ => None,
        };
        let lookup = Rvalue::OptionalIndex {
            receiver: Operand::Copy(Place::Local(*base)),
            index: index.as_ref().clone(),
            from_end: false,
        };
        let dest = push_temp(self.locals, ty, span)?;
        let branches = self.part(at)?;
        self.answer_kept(branches, (dest, ty), lookup, edge)?;
        let found = Operand::Copy(Place::Local(dest));
        self.replace(branches.join, at.1.map(|_| 0), &place, &found);
        Ok(())
    }

    /// Has the branch for a kept value compute `value`, which throws to `edge`, into
    /// `dest`, of the type given. Answers the branches with the block that comes next
    /// there.
    fn answer_kept(
        &mut self,
        branches: Branches,
        (dest, ty): (LocalId, TypeId),
        value: Rvalue,
        edge: Option<ExceptionHandler>,
    ) -> Result<Branches, String> {
        let own = self.block(branches.kept)?;
        if edge.is_none() {
            own.statements.push(Statement::Assign { dest, value });
            return Ok(branches);
        }
        let span = own.span;
        let ending = own.terminator.take();
        // A local a call answers into is written by nothing else.
        let made = push_temp(self.locals, ty, span)?;
        let handed_on = Statement::Assign {
            dest,
            value: Rvalue::Use(Operand::Move(Place::Local(made))),
        };
        let kept = self.add_block(vec![handed_on], ending, span)?;
        self.block(branches.kept)?.terminator = Some(Terminator::Call {
            callee: Callee::Op(Box::new(value), Some(ty)),
            args: Vec::new(),
            dest: made,
            target: block_id(kept)?,
            unwind: edge,
        });
        Ok(Branches { kept, ..branches })
    }

    /// The statement that makes an erased view of the object `read` is of, and the
    /// property read from it.
    fn view_of(&mut self, read: &HeldRead<'_>) -> Result<ViewRead, String> {
        let span = self
            .locals
            .get(read.base.index())
            .ok_or_else(|| format!("local {} is out of range", read.base.0))?
            .span;
        let view = push_temp(self.locals, self.erased, span)?;
        let object = Statement::Assign {
            dest: view,
            value: Rvalue::Use(Operand::Copy(Place::Local(read.base))),
        };
        let held = Operand::Copy(Place::Field {
            base: view,
            field: read.field,
        });
        Ok(ViewRead { object, held })
    }

    /// The block at `index`.
    fn block(&mut self, index: usize) -> Result<&mut BasicBlock, String> {
        self.blocks
            .get_mut(index)
            .ok_or_else(|| format!("block {index} is out of range"))
    }

    /// Adds a block that ends in `terminator`.
    fn add_block(
        &mut self,
        statements: Vec<Statement>,
        terminator: Option<Terminator>,
        span: Span,
    ) -> Result<usize, String> {
        let index = self.blocks.len();
        self.blocks.push(BasicBlock {
            id: block_id(index)?,
            statements,
            terminator,
            method_walk: false,
            span,
        });
        Ok(index)
    }

    /// Cuts `block` before the statement `at` (the terminator, for none), which
    /// starts a block of its own. Both branches are what comes before it.
    fn part(&mut self, (block, at): Position) -> Result<Branches, String> {
        let own = self.block(block)?;
        let span = own.span;
        let position = at.unwrap_or(own.statements.len());
        let rest = own.statements.split_off(position.min(own.statements.len()));
        let ending = own.terminator.take();
        let join = self.add_block(rest, ending, span)?;
        self.block(block)?.terminator = Some(Terminator::Goto(block_id(join)?));
        Ok(Branches {
            kept: block,
            plain: block,
            join,
        })
    }

    /// Cuts `block` as [`Self::part`] does and puts a branch between: `asked`
    /// computes `cond`, whether the object keeps something.
    fn split(
        &mut self,
        at: Position,
        asked: Vec<Statement>,
        cond: LocalId,
    ) -> Result<Branches, String> {
        let join = self.part(at)?.join;
        let own = self.block(at.0)?;
        let span = own.span;
        let after = Terminator::Goto(block_id(join)?);
        let kept = self.add_block(Vec::new(), Some(after.clone()), span)?;
        let plain = self.add_block(Vec::new(), Some(after), span)?;
        let head = self.block(at.0)?;
        head.statements.extend(asked);
        head.terminator = Some(Terminator::Switch {
            cond: Operand::Copy(Place::Local(cond)),
            then_block: block_id(kept)?,
            else_block: block_id(plain)?,
        });
        Ok(Branches { kept, plain, join })
    }

    /// The block whose call checks the read of `place` for the statement `at` of
    /// `block`: the checks of a statement come right before it, one per block.
    fn check_of(&self, block: usize, at: Option<usize>, place: &Place) -> Option<usize> {
        let starts = |own: usize, position: Option<usize>| {
            self.blocks
                .get(own)
                .is_some_and(|found| position.unwrap_or(found.statements.len()) == 0)
        };
        let mut current = block;
        let mut position = at;
        while starts(current, position) {
            let (check, read) =
                self.blocks
                    .iter()
                    .enumerate()
                    .find_map(|(index, own)| match &own.terminator {
                        Some(Terminator::Call {
                            callee: Callee::Op(value, _),
                            target,
                            ..
                        }) if target.index() == current => {
                            let Rvalue::PropertyReadCheck { read } = value.as_ref() else {
                                return None;
                            };
                            Some((index, read))
                        }
                        _ => None,
                    })?;
            if read.place() == Some(place) {
                return Some(check);
            }
            current = check;
            position = None;
        }
        None
    }

    /// Where the check at the end of `block` throws to.
    fn edge_of(&self, block: usize) -> Option<ExceptionHandler> {
        if let Terminator::Call { unwind, .. } = self.blocks.get(block)?.terminator.as_ref()? {
            *unwind
        } else {
            None
        }
    }

    /// Makes the check at the end of `block` go on without checking.
    fn drop_check(&mut self, block: usize) {
        if let Some(own) = self.blocks.get_mut(block)
            && let Some(Terminator::Call { target, .. }) = &own.terminator
        {
            own.terminator = Some(Terminator::Goto(*target));
        }
    }

    /// Reads `read` for each read of `place` in the statement `at` of `block`.
    fn replace(&mut self, block: usize, at: Option<usize>, place: &Place, read: &Operand) {
        let Some(own) = self.blocks.get_mut(block) else {
            return;
        };
        if let Some(position) = at {
            if let Some(statement) = own.statements.get_mut(position) {
                read_as(statement, place, read);
            }
        } else if let Some(terminator) = &mut own.terminator {
            terminator.reads_mut(|operand| {
                if operand.place() == Some(place) {
                    operand.clone_from(read);
                }
            });
        }
    }
}

/// Reads `read` for each read of `place` in `statement`.
fn read_as(statement: &mut Statement, place: &Place, read: &Operand) {
    statement.reads_mut(|one| {
        if let crate::ReadMut::Operand(operand) = one
            && operand.place() == Some(place)
        {
            operand.clone_from(read);
        }
    });
}

/// The statement that asks whether the object of `read` keeps the property.
const fn asks(read: &HeldRead<'_>, dest: LocalId) -> Statement {
    Statement::Assign {
        dest,
        value: Rvalue::PropertyKept {
            object: Operand::Copy(Place::Local(read.base)),
            field: read.field,
        },
    }
}

/// The container that `lookup` reads an entry of.
const fn looked_up_in(lookup: &Rvalue) -> Option<&Operand> {
    if let Rvalue::DictGet { dict: receiver, .. }
    | Rvalue::OptionalMethod { receiver, .. }
    | Rvalue::OptionalIndex { receiver, .. } = lookup
    {
        Some(receiver)
    } else {
        None
    }
}

/// The id of the block at `index`.
fn block_id(index: usize) -> Result<BlockId, String> {
    u32::try_from(index)
        .map(BlockId)
        .map_err(|error| format!("too many blocks: {error}"))
}
