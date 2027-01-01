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
//! match key {
//!   "id" => column_at_0(sales, IdOrQty::Id),
//!   "qty" => column_at_0(sales, IdOrQty::Qty),
//!   _ => column(sales, key),
//! }
//! ```
//!
//! Both are bodies of one function, so for a name they answer alike (`tested_keys_sound`
//! in `proofs/src/TestedKeys.antt`).
//!
//! # Which calls
//!
//! Those whose argument is not shown to hold only the names
//! ([`crate::literal_variants::NotedPlaces`]). A list of names is not tested item by item,
//! because code that runs later may add another: such a call reaches the body of the
//! declaration. Where every call is shown to give names, nothing changes.

use std::collections::HashMap;

use smelt_hir::literal_texts::{LiteralTexts, Notes};
use smelt_hir::{Crate, TypeArguments, TypeId};

use super::checked_reads::push_temp;
use super::wide_reads::body_mut;
use crate::literal_variants::NotedPlaces;
use crate::places::Slot;
use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, Constant, FuncId, LocalDecl, LocalId, LowerError,
    MatchArm, Mir, MirBody, Operand, Place, Rvalue, Statement, Terminator,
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
        if let (Some(declared), Some(own)) = (declared, functions.get(&body)) {
            found.insert(*own, (*declared, TypeArguments::resolved(key.binding())));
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
    tested: Option<Vec<(usize, Vec<String>)>>,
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
    for call in untold_calls(mir, declared) {
        let text = mir.types.intern(smelt_hir::Type::String);
        let Some((locals, blocks)) = body_mut(mir, call.owner) else {
            continue;
        };
        split_call(locals, blocks, &call, text).map_err(|message| LowerError {
            message: format!("{:?}: {message}", call.owner),
            span: None,
        })?;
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
        if !declared.contains_key(&function.id) {
            continue;
        }
        let own: Named<'_> = function
            .params
            .iter()
            .enumerate()
            .filter_map(|(at, local)| {
                let span = function.locals.get(local.index())?.span;
                let noted = notes.only_in(function.origin.body(), span)?;
                Some((at, *local, noted))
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
            let tested = given.into_iter().map(|own| match own {
                Given::Tested(at, names) => Some((at, names)),
                Given::Unknown => None,
            });
            found.push(Call {
                owner: body.owner,
                block: block.id,
                declared: declaration.clone(),
                tested: tested.collect(),
            });
        }
    }
    found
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
    let is_text = ty.and_then(|own| mir.types.get(own)) == Some(&smelt_hir::Type::String);
    Some(match names {
        Some(own) if is_text => Given::Tested(at, own.texts().to_vec()),
        _ => Given::Unknown,
    })
}

/// Makes `call` one of the declaration, or one that tests its keys first. `text` is the
/// type of those.
fn split_call(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut Vec<BasicBlock>,
    call: &Call,
    text: TypeId,
) -> Result<(), String> {
    let (function, type_args) = &call.declared;
    let declaration = Callee::Static(*function, type_args.clone());
    let out_of_range = || format!("block {} is out of range", call.block.0);
    let block = blocks
        .get_mut(call.block.index())
        .ok_or_else(out_of_range)?;
    let span = block.span;
    let Some(tested) = &call.tested else {
        if let Some(Terminator::Call { callee, .. }) = &mut block.terminator {
            *callee = declaration;
        }
        return Ok(());
    };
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
    // Every new block comes after this one, and a jump between them goes forward.
    let mut made = Vec::new();
    for (at, names) in tested {
        let (key, name) = (
            push_temp(locals, text, span)?,
            push_temp(locals, text, span)?,
        );
        let given = args.get_mut(*at).ok_or("a call lacks its key")?;
        let value = std::mem::replace(given, Operand::Copy(Place::Local(key)));
        blocks
            .get_mut(call.block.index())
            .ok_or_else(out_of_range)?
            .statements
            .push(Statement::Assign {
                dest: key,
                value: Rvalue::Use(value),
            });
        made.push((*at, key, name, names));
    }
    let arms: usize = made.iter().map(|(.., names)| names.len()).sum();
    let number = |index: usize| {
        u32::try_from(index)
            .map(BlockId)
            .map_err(|error| format!("too many blocks: {error}"))
    };
    let first = blocks.len();
    // The arms of each key and, but for the last, the test of the next one; then the two
    // calls.
    let tests_between = made.len().saturating_sub(1);
    let untyped = number(first.saturating_add(arms).saturating_add(tests_between))?;
    let typed = number(untyped.index().saturating_add(1))?;
    let mut push = |statements, terminator| -> Result<(), String> {
        let id = number(blocks.len())?;
        blocks.push(BasicBlock {
            id,
            statements,
            terminator,
            method_walk: false,
            span,
        });
        Ok(())
    };
    let mut names_given = args.clone();
    let mut tests = Vec::new();
    let mut next = first;
    for (index, (at, key, name, names)) in made.iter().enumerate() {
        let after = next.saturating_add(names.len());
        let is_last = index.saturating_add(1) == made.len();
        let goes_on = if is_last { typed } else { number(after)? };
        let mut labels = Vec::new();
        for (text_of_name, offset) in names.iter().zip(next..) {
            let constant = Constant::String(text_of_name.clone());
            labels.push(MatchArm {
                label: constant.clone(),
                target: number(offset)?,
            });
            let found = Statement::Assign {
                dest: *name,
                value: Rvalue::Use(Operand::Const(constant)),
            };
            push(vec![found], Some(Terminator::Goto(goes_on)))?;
        }
        if !is_last {
            push(Vec::new(), None)?;
        }
        tests.push(Terminator::Match {
            scrutinee: Operand::Copy(Place::Local(*key)),
            arms: labels,
            default: Some(untyped),
        });
        if let Some(given) = names_given.get_mut(*at) {
            *given = Operand::Copy(Place::Local(*name));
        }
        next = after.saturating_add(usize::from(!is_last));
    }
    let mut call_of = |callee, args| {
        push(
            Vec::new(),
            Some(Terminator::Call {
                callee,
                args,
                dest,
                target,
                unwind,
            }),
        )
    };
    call_of(declaration, args)?;
    call_of(callee, names_given)?;
    let mut holder = call.block.index();
    let mut arms_end = first;
    for (test, (.., names)) in tests.into_iter().zip(&made) {
        blocks.get_mut(holder).ok_or_else(out_of_range)?.terminator = Some(test);
        arms_end = arms_end.saturating_add(names.len());
        holder = arms_end;
        arms_end = arms_end.saturating_add(1);
    }
    Ok(())
}
