//! The callbacks whose index only a list operation gives.
//!
//! `xs.map((x, i) => ..)` calls its callback with the positions of the list, and
//! nobody else can call it: the closure is constructed into a local that this one
//! operation reads, or that is only moved into such a local. So the index is a
//! whole number from 0 on when the callback starts, below the largest length a
//! list can have. No more than that is known: the callback may shorten the list,
//! or read another one, so a read at the index keeps its bounds check.
//!
//! The parameter belongs to the closure, not to one place that constructs it. A
//! `finally` is copied to each way out of its `try`, with the closures it builds,
//! so a closure that is constructed at two places is left alone.
//!
//! A closure that is stored, called, handed on or captured has another read, and
//! its parameters may be anything (`proofs/src/Turns.antt`).

use std::collections::{HashMap, HashSet};

use smelt_hir::{IntWidth, Language, Type, TypeId, TypeInterner};

use super::arithmetic::Range;
use super::{MAX_LENGTH, Value};
use crate::{
    BasicBlock, BodyOwner, Callee, ClosureId, LocalId, Mir, MirBody, MirClosure, MirClosureCapture,
    MirFunction, Rvalue, Statement, Terminator,
};

/// A closure that one list operation calls, and nothing else.
pub(super) struct Callback {
    /// The body that constructs it.
    owner: BodyOwner,
    /// The locals of that body that hold it, one after the other.
    holders: Vec<LocalId>,
    /// The position of its index parameter.
    position: usize,
    /// The local of its index parameter.
    pub(super) index: LocalId,
}

/// The callbacks of a program.
pub(super) type Callbacks = HashMap<ClosureId, Callback>;

/// The value of an index when its callback starts.
pub(super) const fn index_value() -> Value {
    Value::whole(Range {
        lo: 0,
        hi: MAX_LENGTH - 1,
    })
}

/// The local that holds the callback of a list operation, and the position at
/// which it is given the index.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the operations that hand out an index are listed"
)]
fn called(value: &Rvalue) -> Option<(LocalId, usize)> {
    let (callback, position) = match value {
        Rvalue::ListCallback { callback, .. } | Rvalue::ListFromLengthMap { callback, .. } => {
            (callback, 1)
        }
        // After the accumulator, which may be anything.
        Rvalue::ListReduce { callback, .. } => (callback, 2),
        _ => return None,
    };
    Some((callback.local()?, position))
}

/// How often a body mentions one local.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Mentions {
    /// How often it reads the local.
    reads: usize,
    /// How often it writes the local.
    writes: usize,
}

/// How often a body mentions each of its locals.
fn mentions(body: MirBody<'_>) -> HashMap<LocalId, Mentions> {
    let mut counts: HashMap<LocalId, Mentions> = HashMap::new();
    for block in body.blocks {
        let mut read = |local: LocalId| {
            let own = counts.entry(local).or_default();
            own.reads = own.reads.saturating_add(1);
        };
        for statement in &block.statements {
            statement.read_locals(&mut read);
        }
        if let Some(terminator) = &block.terminator {
            terminator.read_locals(&mut read);
            if let Terminator::Call {
                callee: Callee::Op(op, _),
                ..
            } = terminator
            {
                op.read_locals(&mut read);
            }
        }
        let defined = block.statements.iter().filter_map(Statement::defs);
        for local in defined.chain(block.terminator.iter().filter_map(Terminator::defs)) {
            let own = counts.entry(local).or_default();
            own.writes = own.writes.saturating_add(1);
        }
    }
    counts
}

/// The closures that exactly one statement of the program constructs.
fn built_once(mir: &Mir) -> HashSet<ClosureId> {
    // Whether the statement that was found is the only one.
    let mut built: HashMap<ClosureId, bool> = HashMap::new();
    for value in mir
        .bodies()
        .flat_map(|body| body.blocks)
        .flat_map(BasicBlock::values)
    {
        if let Rvalue::Closure { id, .. } = value {
            built
                .entry(*id)
                .and_modify(|only| *only = false)
                .or_insert(true);
        }
    }
    built.retain(|_, only| *only);
    built.into_keys().collect()
}

/// The callbacks whose index is a `number`.
pub(super) fn callbacks(mir: &Mir, float: TypeId) -> Callbacks {
    let mut found = Callbacks::new();
    let built = built_once(mir);
    for body in mir.bodies() {
        let calls: Vec<(LocalId, usize)> = body
            .blocks
            .iter()
            .flat_map(BasicBlock::values)
            .filter_map(called)
            .collect();
        if calls.is_empty() {
            continue;
        }
        let holders = Holders::of(mir, body, float);
        for (local, position) in calls {
            if let Some(held) = holders.closure(local, position)
                && built.contains(&held.closure)
                && let Some(closure) = mir.closure(held.closure)
                && let Some(index) = number_parameter(closure, position, float)
            {
                found.insert(
                    held.closure,
                    Callback {
                        owner: body.owner,
                        holders: held.locals,
                        position,
                        index,
                    },
                );
            }
        }
    }
    found
}

/// A closure that only the operation at the end of `locals` can call.
struct Held {
    /// The closure.
    closure: ClosureId,
    /// The locals it goes through, the last one first.
    locals: Vec<LocalId>,
}

/// What tells which closure a local of one body holds, and whether nobody else
/// has it.
struct Holders<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body.
    body: MirBody<'mir>,
    /// The type `number`.
    float: TypeId,
    /// How often the body mentions each local.
    mentions: HashMap<LocalId, Mentions>,
    /// What each local is assigned.
    values: HashMap<LocalId, &'mir Rvalue>,
}

impl<'mir> Holders<'mir> {
    /// Reads `body`.
    fn of(mir: &'mir Mir, body: MirBody<'mir>, float: TypeId) -> Self {
        let values = body
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(|statement| match statement {
                Statement::Assign { dest, value } => Some((*dest, value)),
                Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => None,
            })
            .collect();
        Self {
            mir,
            body,
            float,
            mentions: mentions(body),
            values,
        }
    }

    /// The closure that `local`, read by the operation that calls it, holds, and
    /// the locals it went through, if none of them has another use.
    fn closure(&self, local: LocalId, position: usize) -> Option<Held> {
        let mut locals = Vec::new();
        let mut current = local;
        // Each local is read once, by the one before it, so none comes twice.
        while self.is_handed_on_once(current) && self.takes_number(current, position) {
            locals.push(current);
            #[expect(
                clippy::wildcard_enum_match_arm,
                reason = "any other value may be a function that others have"
            )]
            match self.values.get(&current)? {
                Rvalue::Closure { id, .. } => {
                    return Some(Held {
                        closure: *id,
                        locals,
                    });
                }
                Rvalue::Use(operand) => current = operand.local()?,
                _ => return None,
            }
        }
        None
    }

    /// Whether `local` is written once and read once, both in this body.
    fn is_handed_on_once(&self, local: LocalId) -> bool {
        let is_captured = |capture: &MirClosureCapture| capture.target_local == Some(local);
        self.mentions.get(&local)
            == Some(&Mentions {
                reads: 1,
                writes: 1,
            })
            && !self.body.params.contains(&local)
            && !self.body.captures.iter().any(is_captured)
    }

    /// Whether the functions `local` holds take a `number` at `position`.
    fn takes_number(&self, local: LocalId, position: usize) -> bool {
        let ty = self.body.local_decl(local).map(|decl| decl.ty);
        matches!(ty.and_then(|held| self.mir.types.get(held)), Some(Type::Function(function))
            if function.rest.is_none() && function.params.get(position) == Some(&self.float))
    }
}

/// The parameter of a TypeScript closure at `position`, if it is one `number`.
fn number_parameter(closure: &MirClosure, position: usize, float: TypeId) -> Option<LocalId> {
    let local = *closure.params.get(position)?;
    let ty = closure.locals.get(local.index())?.ty;
    (closure.language == Language::TypeScript && closure.rest.is_none() && ty == float)
        .then_some(local)
}

/// The integer that the index of a callback became.
pub(super) struct IndexWidth {
    /// The callback.
    pub(super) closure: ClosureId,
    /// The width of its index.
    pub(super) width: IntWidth,
}

/// Says in the type of each callback that its index is the integer it became.
pub(super) fn retype_holders(
    callbacks: &Callbacks,
    widths: &[IndexWidth],
    functions: &mut [MirFunction],
    closures: &mut [MirClosure],
    types: &mut TypeInterner,
) {
    for IndexWidth { closure, width } in widths {
        let Some(callback) = callbacks.get(closure) else {
            continue;
        };
        let owned = match callback.owner {
            BodyOwner::Function(id) => functions.get_mut(id.index()).map(|owner| &mut owner.locals),
            BodyOwner::Closure(id) => closures.get_mut(id.index()).map(|owner| &mut owner.locals),
        };
        let index_ty = types.intern(Type::FixedInt(*width));
        let Some(locals) = owned else {
            continue;
        };
        for local in &callback.holders {
            let Some(holder) = locals.get_mut(local.index()) else {
                continue;
            };
            let Some(Type::Function(function)) = types.get(holder.ty) else {
                continue;
            };
            let mut retyped = function.clone();
            if let Some(param) = retyped.params.get_mut(callback.position) {
                *param = index_ty;
                holder.ty = types.intern(Type::Function(retyped));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! The shared cases of `proofs/cases/turns.json`, which `AnTT` runs on its
    //! model of the decision.

    use std::collections::HashMap;

    use serde_json::Value;
    use smelt_hir::{Type, TypeId};

    use super::callbacks;
    use crate::test_programs::lowered;
    use crate::{LocalId, Mir, Operand, Place, Rvalue, Statement};

    /// The cases, as `AnTT` reads them.
    const CASES: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/cases/turns.json"
    ));

    /// A program that makes a callback and gives it to a list operation.
    const PROGRAM: &str = "export function f(xs: number[]): number[] { \
        return xs.map((x: number, i: number): number => i); }";

    /// The text at `key` of a case.
    fn text<'case>(case: &'case Value, key: &str) -> Result<&'case str, String> {
        case.get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{case} has no text `{key}`"))
    }

    /// The items of an array of a case.
    fn items(value: &Value) -> Result<&[Value], String> {
        value
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| format!("{value} is not an array"))
    }

    /// The program of a case.
    struct Program {
        /// Its MIR.
        mir: Mir,
        /// The type `number`.
        float: TypeId,
    }

    /// [`PROGRAM`] with the statements of `case` in place of its own, and one new
    /// local for each name.
    fn program(case: &Value) -> Result<Program, String> {
        let mut mir = lowered(PROGRAM)?;
        let float = (0_u32..)
            .zip(mir.types.all())
            .find_map(|(id, ty)| (*ty == Type::Float).then_some(TypeId(id)))
            .ok_or("no number")?;
        let body = mir
            .functions
            .iter_mut()
            .find(|function| !function.params.is_empty())
            .ok_or("no function")?;
        let block = body.blocks.first_mut().ok_or("no block")?;
        let own = |wanted: fn(&Rvalue) -> bool| {
            let mut found = block.statements.iter();
            let statement = found.find(|one| one.value().is_some_and(wanted));
            statement.cloned().ok_or("the program changed")
        };
        let made = own(|value| matches!(value, Rvalue::Closure { .. }))?;
        let walked = own(|value| matches!(value, Rvalue::ListCallback { .. }))?;
        let holder = made.defs().ok_or("the closure is held")?;
        let held = body.locals.get(holder.index()).ok_or("no local")?.clone();
        let result = walked.defs().ok_or("the list is held")?;
        let mut locals: HashMap<&str, LocalId> = HashMap::new();
        let mut statements = Vec::new();
        for entry in items(case.get("body").ok_or("no body")?)? {
            let mut words = items(entry)?.iter().filter_map(Value::as_str);
            let kind = words.next().ok_or("no statement")?;
            let mut names = Vec::new();
            for name in words {
                let next = LocalId(u32::try_from(body.locals.len()).map_err(|e| e.to_string())?);
                names.push(*locals.entry(name).or_insert_with(|| {
                    body.locals.push(held.clone());
                    next
                }));
            }
            let read = |local: LocalId| Operand::Copy(Place::Local(local));
            let (dest, value) = match (kind, names.as_slice(), &made, &walked) {
                ("makes", &[local], Statement::Assign { value, .. }, _) => (local, value.clone()),
                ("moves", &[to, from], ..) => (to, Rvalue::Use(read(from))),
                (
                    "walks",
                    &[local],
                    _,
                    Statement::Assign {
                        value: Rvalue::ListCallback { op, walk, list, .. },
                        ..
                    },
                ) => (
                    result,
                    Rvalue::ListCallback {
                        op: *op,
                        walk: *walk,
                        list: list.clone(),
                        callback: read(local),
                    },
                ),
                ("uses", &[local], ..) => (result, Rvalue::List(vec![read(local)])),
                _ => return Err(format!("{entry} is not a statement")),
            };
            statements.push(Statement::Assign { dest, value });
        }
        block.statements = statements;
        Ok(Program { mir, float })
    }

    #[test]
    fn callbacks_answer_the_shared_cases() -> Result<(), String> {
        let file: Value = serde_json::from_str(CASES).map_err(|error| error.to_string())?;
        let mut wrong = Vec::new();
        for case in items(file.get("cases").ok_or("no cases")?)? {
            let Program { mir, float } = program(case)?;
            let answer = if callbacks(&mir, float).is_empty() {
                "any"
            } else {
                "position"
            };
            if answer != text(case, "answer")? {
                wrong.push(format!("{}: {answer}", text(case, "name")?));
            }
        }
        if wrong.is_empty() {
            Ok(())
        } else {
            Err(wrong.join("\n"))
        }
    }
}
