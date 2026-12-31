//! A `const` that holds a cast, converted where it is declared.
//!
//! ```ts
//! const name = entry.name as string;
//! console.log(name, typeof name);
//! ```
//!
//! The cast does nothing at run time, so the variable holds what `entry.name` was, and each
//! read casts it: one that takes any value shows a number as the number it is
//! ([`super::wide_reads`]). Where each read left needs the `string`, nothing sees the
//! difference, and a hand port declares a `string`: the declaration converts the value, once,
//! and the variable has the type of the cast, in the closures that capture it too.

use std::collections::HashMap;

use smelt_hir::TypeId;

use super::wide_reads::body_mut;
use crate::closure_sites::SiteLookup;
use crate::{BasicBlock, BodyOwner, Callee, LocalId, Mir, Operand, Rvalue, Statement, Terminator};

use super::super::LoweringFacts;

/// A variable that holds a cast, or one of a closure that captures it.
type Held = (BodyOwner, LocalId);

/// The variables of a body that hold a cast, each with the index of its [`View`].
type Locals = HashMap<LocalId, usize>;

/// What the program does with a variable that holds a cast.
#[derive(Clone, Copy)]
struct View {
    /// The type of the cast.
    target: TypeId,
    /// Whether a read converts it.
    is_converted: bool,
    /// Whether something else reads or writes it.
    is_seen: bool,
}

/// Gives each variable that holds a cast, and is read only at its type, that type.
pub(in crate::lower) fn convert_at_declaration(mir: &mut Mir, facts: &LoweringFacts) {
    let mut views = Vec::new();
    // The index in `views` of the cast that each variable holds.
    let mut held: HashMap<Held, usize> = HashMap::new();
    for (owner, reads) in &facts.reads {
        for (local, target) in &reads.held_casts {
            held.insert((*owner, *local), views.len());
            views.push(View {
                target: *target,
                is_converted: false,
                is_seen: false,
            });
        }
    }
    if views.is_empty() {
        return;
    }
    add_captures(mir, &mut held);
    let mut by_body: HashMap<BodyOwner, Locals> = HashMap::new();
    for ((owner, local), view) in held {
        by_body.entry(owner).or_default().insert(local, view);
    }
    for (owner, locals) in &by_body {
        if let Some(body) = mir.body(*owner) {
            for block in body.blocks {
                note_uses(block, locals, &mut views);
            }
        }
    }
    for (owner, locals) in &mut by_body {
        locals.retain(|_, view| {
            views
                .get(*view)
                .is_some_and(|own| own.is_converted && !own.is_seen)
        });
        convert(mir, *owner, locals, &views);
    }
}

/// Adds to `held` the variables of closures that capture one of them, whatever the depth.
fn add_captures(mir: &Mir, held: &mut HashMap<Held, usize>) {
    let sites = mir.closure_sites();
    let mut grew = true;
    while std::mem::take(&mut grew) {
        for (closure, site) in mir.closures.iter().zip(&sites) {
            let SiteLookup::One(site) = site else {
                continue;
            };
            for (capture, given) in closure.captures.iter().zip(site.captures) {
                if let (Some(source), Some(target)) = (given.local(), capture.target_local)
                    && let Some(view) = held.get(&(site.owner, source)).copied()
                {
                    grew |= held
                        .insert((BodyOwner::Closure(closure.id), target), view)
                        .is_none();
                }
            }
        }
    }
}

/// The variable that `value` converts, and the type it converts it to.
fn converted(value: &Rvalue) -> Option<(LocalId, TypeId)> {
    let Rvalue::UnknownCast { value, target } = value else {
        return None;
    };
    Some((value.local()?, *target))
}

/// Notes what `block` does with the variables `locals`.
fn note_uses(block: &BasicBlock, locals: &Locals, views: &mut [View]) {
    let mut note = |local: LocalId, conversion: Option<(LocalId, TypeId)>| {
        if let Some(view) = locals.get(&local).and_then(|view| views.get_mut(*view)) {
            if conversion == Some((local, view.target)) {
                view.is_converted = true;
            } else {
                view.is_seen = true;
            }
        }
    };
    for statement in &block.statements {
        let value = statement.value();
        // A closure that captures one of them is asked what it does with it.
        if !matches!(value, Some(Rvalue::Closure { .. })) {
            let conversion = value.and_then(converted);
            statement.read_locals(&mut |local| note(local, conversion));
        }
        if let Some(dest) = statement.defs()
            && !matches!(value, Some(Rvalue::Use(_)))
        {
            note(dest, None);
        }
    }
    if let Some(terminator) = &block.terminator {
        let (dest, conversion) = match terminator {
            Terminator::Call {
                callee: Callee::Op(value, _),
                dest,
                ..
            } => (Some(*dest), converted(value)),
            Terminator::Call { dest, .. } | Terminator::Await { dest, .. } => (Some(*dest), None),
            _ => (None, None),
        };
        terminator.read_locals(&mut |local| note(local, conversion));
        if let Some(dest) = dest {
            note(dest, None);
        }
    }
}

/// Declares the variables `locals` of the body `owner` at the types of their casts.
fn convert(mir: &mut Mir, owner: BodyOwner, locals: &Locals, views: &[View]) {
    let target = |local: LocalId| Some(views.get(*locals.get(&local)?)?.target);
    if let BodyOwner::Closure(id) = owner
        && let Some(closure) = mir.closures.get_mut(id.index())
    {
        for capture in &mut closure.captures {
            if let Some(ty) = capture.target_local.and_then(target) {
                capture.ty = ty;
            }
        }
    }
    let Some((decls, blocks)) = body_mut(mir, owner) else {
        return;
    };
    for local in locals.keys() {
        if let (Some(decl), Some(ty)) = (decls.get_mut(local.index()), target(*local)) {
            decl.ty = ty;
        }
    }
    let is_view = |operand: &Operand| operand.local().is_some_and(|own| target(own).is_some());
    for block in blocks {
        for statement in &mut block.statements {
            let Statement::Assign { dest, value } = statement else {
                continue;
            };
            if let Rvalue::UnknownCast { value: read, .. } = value
                && is_view(read)
            {
                *value = Rvalue::Use(read.clone());
            } else if let Rvalue::Use(given) = value
                && let Some(ty) = target(*dest)
            {
                *value = Rvalue::UnknownCast {
                    value: given.clone(),
                    target: ty,
                };
            }
        }
        // Inside a `try` a conversion may be a call, for its throw.
        if let Some(Terminator::Call {
            callee: Callee::Op(value, _),
            dest,
            target: next,
            ..
        }) = &block.terminator
            && let Rvalue::UnknownCast { value: read, .. } = &**value
            && is_view(read)
        {
            let (dest, value, next) = (*dest, Rvalue::Use(read.clone()), *next);
            block.statements.push(Statement::Assign { dest, value });
            block.terminator = Some(Terminator::Goto(next));
        }
    }
}
