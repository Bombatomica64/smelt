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
//! What a use takes is the question [`super::wide_reads`] answers for narrowed
//! reads. A temporary that only hands such a value on (`c ? m.count : 1`) is
//! typed by what its own uses take.

use std::collections::{BTreeMap, HashSet};

use smelt_hir::{Absence, PrimitiveCastOp, Symbol, Type, TypeId};

use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, ClosureId, LocalDecl, LocalId, Mir, MirBody, Operand,
    Place, Rvalue, Statement, Terminator,
};

use super::checked_reads::push_temp;
use super::wide_reads::{
    Arms, DeclaredTypes, KeptProperties, Records, Slot, Uses, accepted_reads, body_mut, result_type,
};

/// How a use takes what a property holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Taken {
    /// As it is.
    Whole,
    /// As a value of this type, wider than the property's.
    At(TypeId),
}

/// The properties one statement of a block (the terminator, for none) reads as
/// they are held, by the block and the statement.
type KeptReads = BTreeMap<(usize, Option<usize>), Vec<(Place, Taken)>>;

/// Reads each property `kept` names as it is held, wherever the use takes that.
///
/// `kept` is asked by the type of the object and the property. The read goes
/// through an erased view of the object (see the module docs).
///
/// Answers whether it changed anything.
///
/// # Errors
///
/// A body has more blocks or locals than an id can name.
pub fn read_kept_values(
    mir: &mut Mir,
    kept: &dyn Fn(TypeId, Symbol) -> bool,
) -> Result<bool, String> {
    let erased = mir.types.intern(Type::Unknown);
    answer_missing_texts(mir, kept)?;
    test_answered_values(mir, kept)?;
    widen_closure_answers(mir, kept, erased);
    carry_held_values(mir, kept, erased);
    read_optional_chains(mir, kept, erased)?;
    let found = {
        let program = &*mir;
        let records = Records::of(program);
        program
            .bodies()
            .filter_map(|body| {
                let reads = kept_reads(&uses_of(program, &records, body, kept)?, body.blocks);
                (!reads.is_empty()).then_some((body.owner, reads))
            })
            .collect::<Vec<_>>()
    };
    let changed = !found.is_empty();
    for (owner, reads) in found {
        if let Some((locals, blocks)) = body_mut(mir, owner) {
            let mut moved = MovedReads {
                locals,
                blocks,
                erased,
            };
            // The last first: a statement put before another moves those after it.
            for ((block, at), places) in reads.into_iter().rev() {
                moved.move_reads(block, at, &places)?;
            }
        }
    }
    Ok(changed)
}

/// What the uses in `body` are judged by.
fn uses_of<'mir>(
    mir: &'mir Mir,
    records: &'mir Records<'mir>,
    body: MirBody<'mir>,
    kept: KeptProperties<'mir>,
) -> Option<Uses<'mir>> {
    Some(Uses {
        mir,
        records,
        locals: body.locals,
        result: result_type(mir, body.owner)?,
        reads: DeclaredTypes::new(),
        kept,
    })
}

/// Types what a closure answers by what its caller takes, where it answers with a
/// value of a kept property: `run(() => m.count)`, whose callback answers
/// `unknown`, needs no `number`.
fn widen_closure_answers(mir: &mut Mir, kept: KeptProperties<'_>, erased: TypeId) {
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
fn answers_kept(mir: &Mir, records: &Records<'_>, id: ClosureId, kept: KeptProperties<'_>) -> bool {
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
    })
}

/// Has a predicate that returns a temporary of another type than `bool`, where it
/// can carry a value of a kept property, answer whether that value is true: the
/// value itself is no `bool` to return.
fn test_answered_values(mir: &mut Mir, kept: KeptProperties<'_>) -> Result<(), String> {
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
fn carry_held_values(mir: &mut Mir, kept: KeptProperties<'_>, erased: TypeId) {
    let widened = {
        let program = &*mir;
        let records = Records::of(program);
        let mut widened = Vec::new();
        for body in program.bodies() {
            let Some(uses) = uses_of(program, &records, body, kept) else {
                continue;
            };
            for carrier in carriers(&uses, body.blocks) {
                let taken = std::iter::once(erased)
                    .chain(slot_types(&uses, body.blocks, carrier))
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
    for (owner, types) in widened {
        if let Some((locals, blocks)) = body_mut(mir, owner) {
            retype(locals, blocks, &types);
        }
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
fn read_optional_chains(
    mir: &mut Mir,
    kept: KeptProperties<'_>,
    erased: TypeId,
) -> Result<(), String> {
    let found = {
        let program = &*mir;
        let records = Records::of(program);
        program
            .bodies()
            .filter_map(|body| {
                let uses = uses_of(program, &records, body, kept)?;
                let chains = optional_chains(&uses, body.blocks);
                (!chains.is_empty()).then_some((body.owner, chains))
            })
            .collect::<Vec<_>>()
    };
    for (owner, chains) in found {
        let Some((locals, blocks)) = body_mut(mir, owner) else {
            continue;
        };
        for ((block, at), field, taken) in chains.into_iter().rev() {
            let span = blocks
                .get(block)
                .ok_or_else(|| format!("block {block} is out of range"))?
                .span;
            if let Taken::At(target) = taken {
                let answer = push_temp(locals, erased, span)?;
                let converted = Rvalue::PropertyReadAt {
                    read: Operand::Copy(Place::Local(answer)),
                    field,
                    target,
                };
                answer_through(blocks, (block, at), (answer, erased), (converted, target))?;
            }
            let view = push_temp(locals, erased, span)?;
            let Some(own) = blocks.get_mut(block) else {
                continue;
            };
            let read = match at {
                Some(index) => own.statements.get_mut(index).and_then(|statement| {
                    if let Statement::Assign { value, .. } = statement {
                        Some(value)
                    } else {
                        None
                    }
                }),
                None => match &mut own.terminator {
                    Some(Terminator::Call {
                        callee: Callee::Op(value, _),
                        ..
                    }) => Some(value.as_mut()),
                    _ => None,
                },
            };
            let Some(Rvalue::OptionalField { receiver, .. }) = read else {
                continue;
            };
            let object = std::mem::replace(receiver, Operand::Copy(Place::Local(view)));
            let position = at.unwrap_or(own.statements.len());
            own.statements.insert(
                position,
                Statement::Assign {
                    dest: view,
                    value: Rvalue::Use(object),
                },
            );
        }
    }
    Ok(())
}

/// Where a body reads a property through an optional chain, and how the local it
/// goes to takes what is held: the block, and the statement (the terminator, for
/// none).
type OptionalChain = ((usize, Option<usize>), Symbol, Taken);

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
            Slot::Any => Some((*field, Taken::Whole)),
            Slot::Arms(arms) => {
                let declared = uses.property_type(receiver, *field)?;
                uses.is_wider(&arms, declared)
                    .then_some((*field, Taken::At(ty)))
            }
        }
    };
    let mut found = Vec::new();
    for (block, own) in blocks.iter().enumerate() {
        for (at, statement) in own.statements.iter().enumerate() {
            if let Statement::Assign { dest, value } = statement
                && let Some((field, how)) = taken(*dest, value)
            {
                found.push(((block, Some(at)), field, how));
            }
        }
        if let Some(Terminator::Call {
            callee: Callee::Op(value, _),
            dest,
            ..
        }) = &own.terminator
            && let Some((field, how)) = taken(*dest, value)
        {
            found.push(((block, None), field, how));
        }
    }
    found
}

/// Types the text `JSON.stringify` makes of a property `kept` names as one that
/// may be missing: `undefined`, a function and a symbol have none. Where the
/// program uses it as a `string`, a missing one throws.
fn answer_missing_texts(mir: &mut Mir, kept: KeptProperties<'_>) -> Result<(), String> {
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
    (block, at): (usize, Option<usize>),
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
    let mut computed = HashSet::new();
    let mut define = |dest: LocalId, value: Option<&Rvalue>| {
        let of_kept = |operand: &Operand| uses.kept_property(operand).is_some();
        let reads_kept = match value {
            Some(Rvalue::Use(operand)) => Some(of_kept(operand)),
            Some(
                Rvalue::OptionalCoalesce { optional, .. }
                | Rvalue::OptionalDefault { optional, .. },
            ) => of_kept(optional).then_some(true),
            Some(Rvalue::OptionalField { receiver, field }) => {
                uses.is_kept_in(receiver, *field).then_some(true)
            }
            _ => None,
        };
        match reads_kept {
            None => {
                computed.insert(dest);
            }
            Some(true) if !held.contains(&dest) => held.push(dest),
            Some(_) => {}
        }
    };
    for block in blocks {
        for statement in &block.statements {
            if let Some(dest) = statement.defs() {
                define(dest, statement.value());
            }
        }
        match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(value, _),
                dest,
                ..
            }) => define(*dest, Some(value)),
            Some(terminator) => {
                if let Some(dest) = terminator.defs() {
                    define(dest, None);
                }
            }
            None => {}
        }
    }
    held.retain(|local| {
        !computed.contains(local)
            && uses
                .locals
                .get(local.index())
                .is_some_and(|own| uses.is_made_up(own))
    });
    held
}

/// The types of the slots the temporary `carrier` is handed to, by itself or by the
/// temporaries it is copied to, that take more than it does: the last ones first.
fn slot_types(uses: &Uses<'_>, blocks: &[BasicBlock], carrier: LocalId) -> Vec<TypeId> {
    let Some(own) = uses.locals.get(carrier.index()) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut held = vec![carrier];
    let mut at = 0_usize;
    while let Some(source) = held.get(at).copied() {
        at = at.saturating_add(1);
        let mut note = |slots: Vec<(&Operand, Slot)>| {
            for (operand, slot) in slots {
                if operand.local() == Some(source)
                    && let Slot::Arms(arms) = &slot
                    && uses.is_wider(arms, own.ty)
                    && let Some(ty) = arms.ty
                    && !found.contains(&ty)
                {
                    found.push(ty);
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
                    && operand.local() == Some(source)
                    && !held.contains(dest)
                    && uses
                        .locals
                        .get(dest.index())
                        .is_some_and(|decl| uses.is_made_up(decl))
                {
                    held.push(*dest);
                }
            }
            if let Some(terminator) = &block.terminator {
                note(uses.terminator_slots(terminator));
            }
        }
    }
    found.reverse();
    found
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
            note((block, None), &operands, &uses.terminator_slots(terminator));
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
            Slot::Arms(_) => None,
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
}

impl MovedReads<'_> {
    /// Moves the reads of `places` in the statement `at` of `block` (the
    /// terminator, for none) to views of their objects.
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
        let mut before = Vec::new();
        for (place, taken) in places {
            let Place::Field { base, field } = place else {
                continue;
            };
            let span = self
                .locals
                .get(base.index())
                .ok_or_else(|| format!("local {} is out of range", base.0))?
                .span;
            let view = push_temp(self.locals, self.erased, span)?;
            let object = Statement::Assign {
                dest: view,
                value: Rvalue::Use(Operand::Copy(Place::Local(*base))),
            };
            let held = Operand::Copy(Place::Field {
                base: view,
                field: *field,
            });
            let check = self.check_of(block, at, place);
            let read = match *taken {
                Taken::Whole => {
                    before.push(object);
                    if let Some(own) = check {
                        self.drop_check(own);
                    }
                    held
                }
                Taken::At(ty) => {
                    let cast = Rvalue::PropertyReadAt {
                        read: held,
                        field: *field,
                        target: ty,
                    };
                    let dest = push_temp(self.locals, ty, span)?;
                    if let Some(own) = check {
                        self.convert_in_check(own, object, cast, dest);
                    } else {
                        before.push(object);
                        before.push(Statement::Assign { dest, value: cast });
                    }
                    Operand::Copy(Place::Local(dest))
                }
            };
            self.replace(block, at, place, &read);
        }
        self.insert(block, at, before)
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

    /// Makes the check at the end of `block` go on without checking.
    fn drop_check(&mut self, block: usize) {
        if let Some(own) = self.blocks.get_mut(block)
            && let Some(Terminator::Call { target, .. }) = &own.terminator
        {
            own.terminator = Some(Terminator::Goto(*target));
        }
    }

    /// Makes the check at the end of `block` compute `cast` into `converted`,
    /// from the view `object` takes.
    fn convert_in_check(
        &mut self,
        block: usize,
        object: Statement,
        cast: Rvalue,
        converted: LocalId,
    ) {
        if let Some(own) = self.blocks.get_mut(block)
            && let Some(Terminator::Call { callee, dest, .. }) = &mut own.terminator
        {
            *callee = conversion(cast);
            *dest = converted;
            own.statements.push(object);
        }
    }

    /// Reads `read` for each read of `place` in the statement `at` of `block`.
    fn replace(&mut self, block: usize, at: Option<usize>, place: &Place, read: &Operand) {
        let Some(own) = self.blocks.get_mut(block) else {
            return;
        };
        let moved = |operand: &mut Operand| {
            if operand.place() == Some(place) {
                operand.clone_from(read);
            }
        };
        if let Some(position) = at {
            if let Some(statement) = own.statements.get_mut(position) {
                statement.reads_mut(|one| {
                    if let crate::ReadMut::Operand(operand) = one {
                        moved(operand);
                    }
                });
            }
        } else if let Some(terminator) = &mut own.terminator {
            terminator.reads_mut(moved);
        }
    }

    /// Puts `before` right before the statement `at` of `block`. Where that is a
    /// call with a handler's edge, a conversion among them takes the edge too.
    fn insert(
        &mut self,
        block: usize,
        at: Option<usize>,
        before: Vec<Statement>,
    ) -> Result<(), String> {
        let mut free = self.blocks.len();
        let own = self
            .blocks
            .get_mut(block)
            .ok_or_else(|| format!("block {block} is out of range"))?;
        if let Some(position) = at {
            let position = position.min(own.statements.len());
            own.statements.splice(position..position, before);
            return Ok(());
        }
        let edge = match &own.terminator {
            Some(Terminator::Call { unwind, .. }) => *unwind,
            _ => None,
        };
        if edge.is_none() {
            own.statements.extend(before);
            return Ok(());
        }
        let span = own.span;
        let last = own.terminator.take();
        let mut current = own;
        let mut added = Vec::new();
        for statement in before {
            let Statement::Assign {
                dest,
                value: value @ Rvalue::PropertyReadAt { .. },
            } = statement
            else {
                current.statements.push(statement);
                continue;
            };
            let next =
                BlockId(u32::try_from(free).map_err(|error| format!("too many blocks: {error}"))?);
            free = free.saturating_add(1);
            current.terminator = Some(Terminator::Call {
                callee: conversion(value),
                args: Vec::new(),
                dest,
                target: next,
                unwind: edge,
            });
            added.push(BasicBlock {
                id: next,
                statements: Vec::new(),
                terminator: None,
                method_walk: false,
                span,
            });
            current = added
                .last_mut()
                .ok_or_else(|| "no block was added".to_owned())?;
        }
        current.terminator = last;
        self.blocks.extend(added);
        Ok(())
    }
}

/// The call of `cast`, a conversion that can throw, which answers its type.
fn conversion(cast: Rvalue) -> Callee {
    let converted = if let Rvalue::PropertyReadAt { target, .. } = cast {
        Some(target)
    } else {
        None
    };
    Callee::Op(Box::new(cast), converted)
}
