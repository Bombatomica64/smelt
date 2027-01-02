//! The new objects of a program that hold nothing, and that one variable hands over.
//!
//! ```ts
//! const empty = () => Object.create(null);
//! const sizes: Record<string, number> = empty();
//! ```
//!
//! `Object.create(null)` has no type, yet `sizes` is no dictionary with an entry of
//! another type: the object has no entry, and the value without a type is gone once
//! `sizes` has it. So all that is ever put in it goes through names that come after.

use std::collections::{HashMap, HashSet};

use smelt_mir::{
    BodyOwner, Callee, Constant, FuncId, LocalId, LocalKind, Mir, MirBody, Operand, Rvalue,
    Terminator,
};

/// The variables that hold such an object when they are read, which is once.
#[derive(Debug, Default)]
pub(crate) struct NewObjects(HashSet<(BodyOwner, LocalId)>);

/// What the one definition of a variable gives it.
enum Given<'mir> {
    /// What an operation answers.
    Value(&'mir Rvalue),
    /// What a function returns.
    Returned(FuncId),
}

impl NewObjects {
    /// Those of `mir`.
    pub(crate) fn of(mir: &Mir) -> Self {
        let bodies: Vec<_> = mir
            .bodies()
            .map(|body| (body, given_once(body), reads(body)))
            .collect();
        let mut found = Self::default();
        let mut known = None;
        while known != Some(found.0.len()) {
            known = Some(found.0.len());
            for (body, given, reads) in &bodies {
                for (local, value) in given {
                    let is_new = match value {
                        Given::Returned(function) => found.is_returned(mir, *function),
                        Given::Value(Rvalue::Dict(entries)) => entries.is_empty(),
                        Given::Value(Rvalue::ObjectFromPrototype { prototype }) => {
                            is_null(prototype, given)
                        }
                        Given::Value(value) => {
                            moved(value).is_some_and(|from| found.has(body.owner, from))
                        }
                    };
                    if is_new && reads.get(local) == Some(&1) {
                        found.0.insert((body.owner, *local));
                    }
                }
            }
        }
        found
    }

    /// Whether `operand`, read in the body `owner`, is one.
    pub(crate) fn has(&self, owner: BodyOwner, operand: &Operand) -> bool {
        operand
            .local()
            .is_some_and(|local| self.0.contains(&(owner, local)))
    }

    /// Whether `function` returns nothing else.
    fn is_returned(&self, mir: &Mir, function: FuncId) -> bool {
        mir.function(function).is_some_and(|own| {
            let mut returned = own
                .blocks
                .iter()
                .filter_map(|block| match &block.terminator {
                    Some(Terminator::Return(value)) => Some(value),
                    _ => None,
                });
            let owner = own.as_mir_body().owner;
            !own.is_async
                && !own.is_generator
                && returned.clone().next().is_some()
                && returned.all(|value| self.has(owner, value))
        })
    }
}

/// The value that `value` only hands on.
const fn moved(value: &Rvalue) -> Option<&Operand> {
    match value {
        Rvalue::Use(from) | Rvalue::UnknownCast { value: from, .. } => Some(from),
        _ => None,
    }
}

/// Whether `operand` is `null`, as far as `given` says what its variable holds.
fn is_null(operand: &Operand, given: &HashMap<LocalId, Given<'_>>) -> bool {
    if let Operand::Const(constant) = operand {
        return *constant == Constant::None;
    }
    operand
        .local()
        .and_then(|local| given.get(&local))
        .is_some_and(|value| {
            matches!(value, Given::Value(value)
                if matches!(moved(value), Some(Operand::Const(Constant::None))))
        })
}

/// What each temporary of `body` is given, for those that are given something once.
fn given_once<'mir>(body: MirBody<'mir>) -> HashMap<LocalId, Given<'mir>> {
    let mut given: HashMap<LocalId, Option<Given<'mir>>> = HashMap::new();
    let mut give = |local: LocalId, value: Option<Given<'mir>>| {
        given
            .entry(local)
            .and_modify(|own| *own = None)
            .or_insert(value);
    };
    for block in body.blocks {
        for statement in &block.statements {
            if let Some(local) = statement.defs() {
                let value = statement.assigned_local().and(statement.value());
                give(local, value.map(Given::Value));
            }
        }
        if let Some(terminator) = &block.terminator
            && let Some(local) = terminator.defs()
        {
            let value = match terminator {
                Terminator::Call {
                    callee: Callee::Static(function, _),
                    ..
                } => Some(Given::Returned(*function)),
                Terminator::Call {
                    callee: Callee::Op(value, _),
                    ..
                } => Some(Given::Value(value)),
                _ => None,
            };
            give(local, value);
        }
    }
    given
        .into_iter()
        // A parameter and a name of the source may hold something before.
        .filter(|(local, _)| {
            let decl = body.local_decl(*local);
            decl.is_some_and(|own| own.kind == LocalKind::Temp)
        })
        .filter_map(|(local, value)| Some((local, value?)))
        .collect()
}

/// How many times `body` reads each variable.
fn reads(body: MirBody<'_>) -> HashMap<LocalId, usize> {
    let mut reads: HashMap<LocalId, usize> = HashMap::new();
    let mut count = |local: LocalId| {
        let own = reads.entry(local).or_default();
        *own = own.saturating_add(1);
    };
    for block in body.blocks {
        for statement in &block.statements {
            statement.read_locals(&mut count);
        }
        if let Some(terminator) = &block.terminator {
            terminator.read_locals(&mut count);
        }
    }
    reads
}
