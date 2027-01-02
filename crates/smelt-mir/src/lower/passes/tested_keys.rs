//! Calls of a body made for the names of some properties, where the key may be no such name.
//!
//! ```ts
//! function column<T, K extends keyof T>(rows: T[], key: K): T[K][] { .. rows[i][key] .. }
//! const key = JSON.parse(text) as "qty";
//! column(sales, key);
//! ```
//!
//! The body that `column` has for a `Sale` and a number reads the properties of a `Sale`
//! that are numbers, and its key is an enum of their names
//! (`smelt_hir::literal_texts::NotedBody::One`). Text from outside the program may name
//! another property, or none. So the call tests it: a name goes to that body, as the
//! literal it was found to be, and any other text to the body of the declaration, which
//! works on values without a type and answers as JavaScript does.
//!
//! ```text
//! found = match key { "id" => IdOrQty::Id, "qty" => IdOrQty::Qty, _ => undefined };
//! if found is there { column_at_0(sales, found) } else { column(sales, key) }
//! ```
//!
//! Both are bodies of one function, so for a name they answer alike (`tested_keys_sound`
//! in `proofs/src/TestedKeys.antt`).
//!
//! The declaration answers an erased value where the other body answers, say, a `string`.
//! The call was lowered for the `string`, and reads the answer as one
//! ([`Rvalue::ClaimedRead`]): a property that is not there throws a `TypeError`, where its
//! type has no room for `undefined`.
//!
//! # Which calls
//!
//! Those whose argument is not shown to hold only the names
//! ([`crate::literal_variants::NotedPlaces`]). A list of names is not tested item by item,
//! because code that runs later may add another: such a call reaches the body of the
//! declaration. A callback that takes a name is not looked at, because the body gives it
//! that. Where every call is shown to give names, nothing changes. Nor does it
//! where the two bodies take other parameters: the key stays a text there, and the access
//! finds out what it names (`emitter/class_keyed_read.rs`).

use std::collections::HashMap;

use smelt_hir::literal_texts::{LiteralTexts, Notes};
use smelt_hir::type_normalize::is_checked_at_once;
use smelt_hir::{Absence, BinOp, Crate, Span, Type, TypeArguments, TypeId, TypeInterner};

use super::checked_reads::push_temp;
use super::wide_reads::body_mut;
use crate::literal_variants::NotedPlaces;
use crate::places::Slot;
use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, Constant, ExceptionHandler, FuncId, LocalDecl, LocalId,
    LowerError, MatchArm, Mir, MirBody, Operand, Place, Rvalue, Statement, Terminator,
};

/// The declaration a body was made for, and what its type parameters are there.
pub(in crate::lower) type Declared = (FuncId, TypeArguments);

/// The declaration of each body of `krate` that was made for some types.
pub(in crate::lower) fn declarations(
    krate: &Crate,
    functions: &HashMap<smelt_hir::ItemId, FuncId>,
) -> HashMap<FuncId, Declared> {
    let mut found = HashMap::new();
    for (key, body) in krate.instances.bodies() {
        let declared = key.item().and_then(|item| functions.get(&item));
        if let (Some(function), Some(own)) = (declared, functions.get(&body)) {
            found.insert(*own, (*function, TypeArguments::resolved(key.binding())));
        }
    }
    found
}

/// What a call gives for a parameter that is one of some names.
enum Given {
    /// A text, to be tested for each of these.
    Tested(usize, Vec<String>),
    /// A value that is not tested.
    Unknown,
}

/// The position of an argument to test, and the names it is tested for.
type Tested = (usize, Vec<String>);

/// A block whose contents moved, and the one that has them now.
type Moved = (BlockId, BlockId);

/// A call to change.
struct Call {
    /// The body it is in.
    owner: BodyOwner,
    /// The block it ends.
    block: BlockId,
    /// The body of the declaration.
    declared: Declared,
    /// The arguments to test, by their positions. None where the call is of the
    /// declaration, whatever they are.
    tested: Option<Vec<Tested>>,
    /// Whether what the declaration answers is read as the type the call was lowered for.
    is_claimed: bool,
}

/// Tests the key of each call of `mir` that may give no name to a body that takes only
/// names. `declared` has the declaration of each body.
///
/// # Errors
///
/// A body has more blocks or locals than an id can name.
pub(in crate::lower) fn test_keys(
    mir: &mut Mir,
    declared: &HashMap<FuncId, Declared>,
) -> Result<(), LowerError> {
    let calls = untold_calls(mir, declared);
    if calls.is_empty() {
        return Ok(());
    }
    let text = mir.types.intern(Type::String);
    let kinds = Kinds {
        text,
        found: mir.types.intern(Type::Optional(text, Absence::Undefined)),
        erased: mir.types.intern(Type::Unknown),
        flag: mir.types.intern(Type::Bool),
    };
    // Where the end of a block is now that changing a call moved it: the next call, perhaps.
    let mut moved = HashMap::new();
    for mut call in calls {
        let Some((locals, blocks)) = body_mut(mir, call.owner) else {
            continue;
        };
        if let Some(now) = moved.get(&(call.owner, call.block)) {
            call.block = *now;
        }
        let own = change_call(locals, blocks, &call, kinds).map_err(|message| LowerError {
            message: format!("{:?}: {message}", call.owner),
            span: None,
        })?;
        if let Some((from, to)) = own {
            moved.insert((call.owner, from), to);
        }
    }
    Ok(())
}

/// The parameters of a body that take only names, with those.
type Named<'mir> = Vec<(usize, LocalId, &'mir LiteralTexts)>;

/// The calls of `mir` that may give something else than a name where a body takes one.
fn untold_calls(mir: &Mir, declared: &HashMap<FuncId, Declared>) -> Vec<Call> {
    let notes = Notes::of(&mir.literal_texts);
    let mut named: HashMap<FuncId, Named<'_>> = HashMap::new();
    for function in &mir.functions {
        // One that is called otherwise takes no call of this one.
        let takes_its_calls = declared.get(&function.id).is_some_and(|(declaration, _)| {
            mir.function(*declaration).is_some_and(|own| {
                own.params.len() == function.params.len() && own.rest == function.rest
            })
        });
        if !takes_its_calls {
            continue;
        }
        let own: Named<'_> = function
            .params
            .iter()
            .enumerate()
            .filter_map(|(at, local)| {
                let decl = function.locals.get(local.index())?;
                let noted = notes.only_in(function.origin.body(), decl.span)?;
                takes_names(&mir.types, decl.ty, noted).then_some((at, *local, noted))
            })
            .collect();
        if !own.is_empty() {
            named.insert(function.id, own);
        }
    }
    if named.is_empty() {
        return Vec::new();
    }
    let places = NotedPlaces::of(mir);
    named.retain(|function, own| {
        own.retain(|(_, local, noted)| {
            !places.holds_only(Slot::Local(BodyOwner::Function(*function), *local), noted)
        });
        !own.is_empty()
    });
    let mut found = Vec::new();
    for body in mir.bodies() {
        for block in body.blocks {
            let Some(Terminator::Call {
                callee: Callee::Static(function, _),
                args,
                dest,
                ..
            }) = &block.terminator
            else {
                continue;
            };
            let (Some(own), Some(declaration)) = (named.get(function), declared.get(function))
            else {
                continue;
            };
            let given: Vec<Given> = own
                .iter()
                .filter_map(|(at, _, noted)| {
                    given(mir, &places, body, (*at, args.get(*at)?), noted)
                })
                .collect();
            if given.is_empty() {
                continue;
            }
            let tested = given.into_iter().map(|argument| match argument {
                Given::Tested(at, names) => Some((at, names)),
                Given::Unknown => None,
            });
            let answered = mir.function(declaration.0).map(|called| called.return_ty);
            let asked = body.locals.get(dest.index()).map(|local| local.ty);
            found.push(Call {
                is_claimed: answered.and_then(|ty| mir.types.get(ty)) == Some(&Type::Unknown)
                    && asked.is_some_and(|ty| is_checked_at_once(&mir.types, ty)),
                owner: body.owner,
                block: block.id,
                declared: declaration.clone(),
                tested: tested.collect(),
            });
        }
    }
    found
}

/// Whether an argument of type `ty` that `noted` is of can bring a name into the body: as
/// itself, as something it holds, or as what it answers. A callback that only takes a name
/// gets it from the body.
fn takes_names(types: &TypeInterner, ty: TypeId, noted: &LiteralTexts) -> bool {
    let Some(own) = types.get(ty) else {
        return true;
    };
    let callback = if let Type::Function(function) = own {
        Some(function)
    } else {
        None
    };
    let parts: Vec<TypeId> = own.children().collect();
    noted.own.is_some()
        || noted.inside.iter().any(|(at, inside)| {
            callback.is_none_or(|function| *at >= function.params.len())
                && parts
                    .get(*at)
                    .is_none_or(|part| takes_names(types, *part, inside))
        })
}

/// What the argument `value` at the position `at` gives, where that may be something else
/// than `noted` has.
fn given(
    mir: &Mir,
    places: &NotedPlaces<'_>,
    body: MirBody<'_>,
    (at, value): (usize, &Operand),
    noted: &LiteralTexts,
) -> Option<Given> {
    let names = noted.own.as_ref().filter(|_| noted.inside.is_empty());
    if let Operand::Const(constant) = value {
        let is_name = names.is_some_and(
            |own| matches!(constant, Constant::String(text) if own.texts().contains(text)),
        );
        return (!is_name).then_some(Given::Unknown);
    }
    let ty: Option<TypeId> = match value.place() {
        Some(Place::Local(local)) => {
            if places.holds_only(Slot::Local(body.owner, *local), noted) {
                return None;
            }
            body.locals.get(local.index()).map(|decl| decl.ty)
        }
        Some(place) => crate::int_bools::place_ty(mir, body, place),
        None => None,
    };
    let is_text = ty.and_then(|own| mir.types.get(own)) == Some(&Type::String);
    Some(match names {
        Some(own) if is_text => Given::Tested(at, own.texts().to_vec()),
        _ => Given::Unknown,
    })
}

/// The types of the locals that a test needs.
#[derive(Clone, Copy)]
struct Kinds {
    /// A text.
    text: TypeId,
    /// A text, or `undefined`.
    found: TypeId,
    /// A value without a type.
    erased: TypeId,
    /// A `boolean`.
    flag: TypeId,
}

/// Makes `call` one of the declaration, or one that tests its keys first. Gives the block
/// whose contents that moved, if it did, and the one that has them now.
fn change_call(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut Vec<BasicBlock>,
    call: &Call,
    kinds: Kinds,
) -> Result<Option<Moved>, String> {
    let (function, type_args) = &call.declared;
    let declaration = Callee::Static(*function, type_args.clone());
    let block = blocks
        .get_mut(call.block.index())
        .ok_or_else(|| format!("block {} is out of range", call.block.0))?;
    if call.tested.is_none() && !call.is_claimed {
        if let Some(Terminator::Call { callee, .. }) = &mut block.terminator {
            *callee = declaration;
        }
        return Ok(None);
    }
    let Some(Terminator::Call {
        callee,
        mut args,
        dest,
        target,
        unwind,
    }) = block.terminator.take()
    else {
        return Err("a call to test is none".to_owned());
    };
    let mut split = Split {
        span: block.span,
        locals,
        blocks,
        current: call.block,
        kinds,
    };
    let mut named = args.clone();
    let mut names = Vec::new();
    for (at, texts) in call.tested.iter().flatten() {
        let given = args.get_mut(*at).ok_or("a call lacks its key")?;
        let key = split.hold(kinds.text, Rvalue::Use(given.clone()))?;
        *given = copy(key);
        let found = split.find(key, texts)?;
        let name = split.local(kinds.text)?;
        if let Some(own) = named.get_mut(*at) {
            *own = copy(name);
        }
        names.push((name, found));
    }
    // Every jump goes to a later block, and both calls to the last one.
    let mut tests = Vec::new();
    for (_, found) in &names {
        let absent = Operand::Const(Constant::None);
        let (op, lhs) = (BinOp::NotEq, copy(*found));
        let present = split.hold(
            kinds.flag,
            Rvalue::Binary {
                op,
                lhs,
                rhs: absent,
            },
        )?;
        let holder = split.current;
        split.current = split.block()?;
        tests.push((holder, present, split.current));
    }
    for (name, found) in names {
        split.assign(name, Rvalue::Use(copy(found)))?;
    }
    let ty = split.decl(dest)?.ty;
    let answer = split.local(ty)?;
    let mut ends = Vec::new();
    let typed = call.tested.is_some().then_some((false, callee, named));
    for (is_untyped, called, given) in typed.into_iter().chain([(true, declaration, args)]) {
        if is_untyped && !tests.is_empty() {
            split.current = split.block()?;
            for (holder, present, then_block) in &tests {
                let choice = Terminator::Switch {
                    cond: copy(*present),
                    then_block: *then_block,
                    else_block: split.current,
                };
                split.end(*holder, choice)?;
            }
        }
        let is_claimed = is_untyped && call.is_claimed;
        let own = split.local(if is_claimed { kinds.erased } else { ty })?;
        let after = split.block()?;
        let made = Terminator::Call {
            callee: called,
            args: given,
            dest: own,
            target: after,
            unwind,
        };
        split.end(split.current, made)?;
        split.current = after;
        let result = Operand::Move(Place::Local(own));
        if is_claimed {
            split.claim(answer, result, unwind)?;
        } else {
            split.assign(answer, Rvalue::Use(result))?;
        }
        ends.push(split.current);
    }
    let join = split.block()?;
    for end in ends {
        split.end(end, Terminator::Goto(join))?;
    }
    let moved = split.continue_at(join, target)?;
    let given = Statement::Assign {
        dest,
        value: Rvalue::Use(Operand::Move(Place::Local(answer))),
    };
    split.block_mut(join)?.statements.insert(0, given);
    Ok(moved.then_some((target, join)))
}

/// A read of `local`.
const fn copy(local: LocalId) -> Operand {
    Operand::Copy(Place::Local(local))
}

/// A body whose call is being changed.
struct Split<'mir> {
    /// Where the call is written.
    span: Span,
    /// The locals of the body.
    locals: &'mir mut Vec<LocalDecl>,
    /// Its blocks.
    blocks: &'mir mut Vec<BasicBlock>,
    /// The block that is being written.
    current: BlockId,
    /// The types of new locals.
    kinds: Kinds,
}

impl Split<'_> {
    /// Adds a temporary of type `ty`.
    fn local(&mut self, ty: TypeId) -> Result<LocalId, String> {
        push_temp(self.locals, ty, self.span)
    }

    /// The local `local`.
    fn decl(&self, local: LocalId) -> Result<&LocalDecl, String> {
        let found = self.locals.get(local.index());
        found.ok_or_else(|| format!("local {} is out of range", local.0))
    }

    /// Adds an empty block.
    fn block(&mut self) -> Result<BlockId, String> {
        let number = u32::try_from(self.blocks.len());
        let id = BlockId(number.map_err(|error| format!("too many blocks: {error}"))?);
        self.blocks.push(BasicBlock {
            id,
            statements: Vec::new(),
            terminator: None,
            method_walk: false,
            span: self.span,
        });
        Ok(id)
    }

    /// The block `id`.
    fn block_mut(&mut self, id: BlockId) -> Result<&mut BasicBlock, String> {
        let found = self.blocks.get_mut(id.index());
        found.ok_or_else(|| format!("block {} is out of range", id.0))
    }

    /// Ends the block `id`.
    fn end(&mut self, id: BlockId, terminator: Terminator) -> Result<(), String> {
        self.block_mut(id)?.terminator = Some(terminator);
        Ok(())
    }

    /// Adds `dest = value` to the block being written.
    fn assign(&mut self, dest: LocalId, value: Rvalue) -> Result<(), String> {
        let written = Statement::Assign { dest, value };
        self.block_mut(self.current)?.statements.push(written);
        Ok(())
    }

    /// Puts `value`, which has no type, in `dest` as the type of that. Any other value
    /// throws, which `unwind` handles.
    fn claim(
        &mut self,
        dest: LocalId,
        value: Operand,
        unwind: Option<ExceptionHandler>,
    ) -> Result<(), String> {
        let ty = self.decl(dest)?.ty;
        let read = Rvalue::ClaimedRead {
            value,
            target: ty,
            missing: None,
            adds: false,
        };
        if unwind.is_none() {
            return self.assign(dest, read);
        }
        let held = self.local(ty)?;
        let after = self.block()?;
        let checked = Terminator::Call {
            callee: Callee::Op(Box::new(read), Some(ty)),
            args: Vec::new(),
            dest: held,
            target: after,
            unwind,
        };
        self.end(self.current, checked)?;
        self.current = after;
        self.assign(dest, Rvalue::Use(Operand::Move(Place::Local(held))))
    }

    /// Puts `value` in a new temporary of type `ty`.
    fn hold(&mut self, ty: TypeId, value: Rvalue) -> Result<LocalId, String> {
        let held = self.local(ty)?;
        self.assign(held, value)?;
        Ok(held)
    }

    /// The one of `texts` that `key` is, or `undefined`.
    fn find(&mut self, key: LocalId, texts: &[String]) -> Result<LocalId, String> {
        let found = self.local(self.kinds.found)?;
        let test = self.current;
        let mut ends = Vec::new();
        let mut arms = Vec::new();
        for text in texts {
            let label = Constant::String(text.clone());
            self.current = self.block()?;
            self.assign(found, Rvalue::Use(Operand::Const(label.clone())))?;
            ends.push(self.current);
            arms.push(MatchArm {
                label,
                target: self.current,
            });
        }
        self.current = self.block()?;
        self.assign(found, Rvalue::Use(Operand::Const(Constant::Undefined)))?;
        ends.push(self.current);
        let choice = Terminator::Match {
            scrutinee: copy(key),
            arms,
            default: Some(self.current),
        };
        self.end(test, choice)?;
        self.current = self.block()?;
        for end in ends {
            self.end(end, Terminator::Goto(self.current))?;
        }
        Ok(found)
    }

    /// Goes on from `join` at `target`. What only this call reached moves into `join`, so
    /// that the jumps to it go forward; gives whether it did.
    fn continue_at(&mut self, join: BlockId, target: BlockId) -> Result<bool, String> {
        let is_reached = self.blocks.iter().any(|block| {
            let next = block.terminator.as_ref().map(Terminator::successors);
            next.is_some_and(|blocks| blocks.contains(&target))
        });
        if is_reached {
            self.end(join, Terminator::Goto(target))?;
            return Ok(false);
        }
        let moved = self.block_mut(target)?;
        let statements = std::mem::take(&mut moved.statements);
        // Nothing reaches the block any more.
        let terminator = moved.terminator.replace(Terminator::Goto(join));
        let last = self.block_mut(join)?;
        last.statements = statements;
        last.terminator = terminator;
        Ok(true)
    }
}
