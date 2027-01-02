//! Module tables that never change: looked up by key, never written, never seen whole.
//!
//! ```ts
//! const PRECEDENCE: Record<string, number> = { "||": 1, "&&": 2 };
//! function of(op: string) { return PRECEDENCE[op] ?? 0; }
//! ```
//!
//! A hand port writes a `match` here, not a hash map in a thread-local cell. A global is
//! such a table when both of these hold:
//!
//! - **its initializer only lists constants**: one block that makes a dictionary, a `Map`
//!   or a `Set` of literals and returns it. It cannot throw, print or read anything, so
//!   when it runs cannot be observed, nor whether it does;
//! - **the program only asks it for a key**: every read of the global goes to a local that
//!   holds nothing else, and every use of that local is a lookup or a test for a key. A use
//!   that is not one of those (a write, `===`, an argument, a capture, `any`, a loop) keeps
//!   the container, so nothing has a name for the object that could change it or tell
//!   which object it is.
//!
//! Requirements. Behaviour: a lookup answers what the container did: the last value listed
//! for the key, or nothing. Types: keys are strings or whole numbers, values are strings,
//! numbers or booleans, each of exactly the type the container holds.
//! The rule is `table_answers` in `proofs/src/Constant.antt`.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::int_bools::operand_ty;
use crate::{
    Constant, LocalId, Mir, MirBody, MirFunction, MirGlobal, MirGlobalInit, Operand, Place, Rvalue,
    Statement, Terminator,
};
use smelt_hir::{Language, Type, TypeId};

// The limits below are where a `match` stops being faster than the container. Nanoseconds
// for one lookup that finds its key, `rustc -C opt-level=3`, the least of 25 runs:
//
// | keys | entries | container | `match` |
// | --- | ---: | ---: | ---: |
// | words of 2 to 16 letters | 50 | 20 | 13 |
// | | 200 | 23 | 17 |
// | | 1,000 | 27 | 28 |
// | words of 8 letters | 50 | 18 | 14 |
// | | 200 | 21 | 19 |
// | | 1,000 | 26 | 29 |
// | numbers, one in 2 to 10 of their range | 12 to 1,000 | 9 | 3 to 5 |
// | numbers, one in 12 of their range | 50 | 9 | 16 |
// | numbers far apart | 6 | 9 | 6 to 8 |
// | | 8 | 9 | 8 |
// | | 50 | 9 | 15 |
// | | 1,000 | 9 | 31 |
//
// Numbers that fill a tenth of their range or more become a jump table, others a search by
// halves.

/// The most entries of a table of strings.
const MOST_TEXTS: usize = 200;

/// The most entries of a table of numbers close together; no larger one was measured.
const MOST_NUMBERS: usize = 1000;

/// The most entries of a table of numbers far apart.
const MOST_NUMBERS_APART: usize = 8;

/// Numbers are close together when at least one in this many of their range is a key. The
/// jump table ends at one in ten.
const CLOSE_TOGETHER: u64 = 8;

/// The largest whole number with no neighbour that rounds to it.
const LARGEST_EXACT: f64 = 9_007_199_254_740_991.0;

/// A key of a table.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum TableKey {
    /// A string, as its UTF-16 code units.
    Text(Vec<u16>),
    /// A whole number.
    Whole(i64),
}

/// A table that never changes.
#[derive(Debug, Clone, PartialEq)]
pub struct ConstantTable {
    /// Each key with its value, or none in a `Set`.
    pub entries: BTreeMap<TableKey, Option<Constant>>,
    /// The function that made the container.
    pub initializer: crate::FuncId,
}

/// The constant tables of a program, by their index in [`Mir::globals`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConstantTables(BTreeMap<u32, ConstantTable>);

impl ConstantTables {
    /// No table.
    pub(crate) const NONE: &'static Self = &Self(BTreeMap::new());

    /// The tables of `mir`.
    #[must_use]
    pub fn of(mir: &Mir) -> Self {
        let mut tables: BTreeMap<u32, ConstantTable> = (0..)
            .zip(&mir.globals)
            .filter_map(|(index, global)| Some((index, listed(mir, global)?)))
            .collect();
        // A static field is read where its class is described, outside every body.
        for global in mir
            .classes
            .iter()
            .flat_map(|class| &class.static_fields)
            .filter_map(|field| field.global)
        {
            tables.remove(&global);
        }
        for body in mir.bodies() {
            if tables.is_empty() {
                break;
            }
            keep_looked_up(mir, body, &mut tables);
        }
        Self(tables)
    }

    /// The table that `global` is, if it is one.
    #[must_use]
    pub fn get(&self, global: u32) -> Option<&ConstantTable> {
        self.0.get(&global)
    }

    /// The locals of `body` that hold one of these.
    pub(crate) fn held_in(&self, body: MirBody<'_>) -> HashSet<LocalId> {
        if self.0.is_empty() {
            return HashSet::new();
        }
        let statements = body.blocks.iter().flat_map(|block| &block.statements);
        statements
            .filter_map(|statement| match statement {
                Statement::Assign {
                    dest,
                    value: Rvalue::GlobalGet { global },
                } => self.get(*global).map(|_| *dest),
                Statement::Assign { .. }
                | Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => None,
            })
            .collect()
    }

    /// Whether `function` made the container of a table, which nothing calls now.
    #[must_use]
    pub fn replaces(&self, function: crate::FuncId) -> bool {
        self.0.values().any(|table| table.initializer == function)
    }
}

/// The table `global` starts as, if its initializer only lists constants.
fn listed(mir: &Mir, global: &MirGlobal) -> Option<ConstantTable> {
    let MirGlobalInit::Call(initializer) = global.init else {
        return None;
    };
    let function = mir.function(initializer)?;
    let literal = returned_literal(function)?;
    let types = &mir.types;
    let ty = types.get(global.ty)?;
    let (key_ty, entry_ty) = if let Type::Dict(key, value) | Type::JsMap(key, value) = ty {
        (*key, Some(*value))
    } else if let Type::Set(key) = ty {
        (*key, None)
    } else {
        return None;
    };
    let constant = |operand: &Operand| match operand {
        Operand::Const(constant) => Some(constant.clone()),
        Operand::Copy(_) | Operand::Move(_) => literal.named.get(&operand.local()?).cloned(),
    };
    let key_of = |operand: &Operand| table_key(types.get(key_ty)?, &constant(operand)?);
    let mut entries = BTreeMap::new();
    match (literal.value, entry_ty) {
        (Rvalue::Dict(items), Some(value_ty)) => {
            for (key, item) in items {
                // The last value of a key is the one it has.
                entries.insert(
                    key_of(key)?,
                    Some(table_value(mir, value_ty, constant(item)?)?),
                );
            }
        }
        (Rvalue::Set(items), None) => {
            for item in items {
                entries.insert(key_of(item)?, None);
            }
        }
        _ => return None,
    }
    is_faster_as_match(&entries).then_some(ConstantTable {
        entries,
        initializer,
    })
}

/// Whether a `match` finds a key of `entries` at least as fast as a container would.
fn is_faster_as_match(entries: &BTreeMap<TableKey, Option<Constant>>) -> bool {
    let count = entries.len();
    let ends = (entries.first_key_value(), entries.last_key_value());
    if let (Some((TableKey::Whole(first), _)), Some((TableKey::Whole(last), _))) = ends {
        let is_close = u64::try_from(count)
            .is_ok_and(|all| last.abs_diff(*first) < all.saturating_mul(CLOSE_TOGETHER));
        count <= MOST_NUMBERS_APART || (is_close && count <= MOST_NUMBERS)
    } else {
        (1..=MOST_TEXTS).contains(&count)
    }
}

/// What an initializer makes, when that is all it does.
struct Literal<'a> {
    /// The value it returns.
    value: &'a Rvalue,
    /// The constants it first gives a name (`%0 = -1`).
    named: HashMap<LocalId, Constant>,
}

/// The value that `function` makes and returns, when it does nothing else.
fn returned_literal(function: &MirFunction) -> Option<Literal<'_>> {
    let [block] = function.blocks.as_slice() else {
        return None;
    };
    let (last, before) = block.statements.split_last()?;
    let (Statement::Assign { dest: made, value }, Some(Terminator::Return(returned))) =
        (last, &block.terminator)
    else {
        return None;
    };
    let mut named = HashMap::new();
    for statement in before {
        let (dest, constant) = named_constant(statement)?;
        if named.insert(dest, constant).is_some() {
            return None;
        }
    }
    (function.language == Language::TypeScript
        && !function.can_throw
        && !function.is_async
        && returned.local() == Some(*made))
    .then_some(Literal { value, named })
}

/// The local that `statement` gives a constant.
fn named_constant(statement: &Statement) -> Option<(LocalId, Constant)> {
    let Statement::Assign { dest, value } = statement else {
        return None;
    };
    if let Rvalue::Use(Operand::Const(constant)) = value {
        Some((*dest, constant.clone()))
    } else {
        None
    }
}

/// `constant` as a key of the type `ty`.
fn table_key(ty: &Type, constant: &Constant) -> Option<TableKey> {
    match (ty, constant) {
        (Type::String, Constant::String(text)) => {
            Some(TableKey::Text(text.encode_utf16().collect()))
        }
        (Type::String, Constant::StringUnits(units)) => Some(TableKey::Text(units.clone())),
        (Type::Float, Constant::Float(number))
            if number.fract() == 0.0 && number.abs() <= LARGEST_EXACT =>
        {
            #[expect(
                clippy::as_conversions,
                clippy::cast_possible_truncation,
                reason = "a whole number that an i64 holds exactly"
            )]
            Some(TableKey::Whole(*number as i64))
        }
        _ => None,
    }
}

/// `constant` as a value of the type `ty`.
fn table_value(mir: &Mir, ty: TypeId, constant: Constant) -> Option<Constant> {
    matches!(
        (mir.types.get(ty)?, &constant),
        (Type::String, Constant::String(_) | Constant::StringUnits(_))
            | (Type::Float, Constant::Float(_))
            | (Type::Bool, Constant::Bool(_))
    )
    .then_some(constant)
}

/// Takes out of `tables` every global that `body` uses for more than a lookup.
fn keep_looked_up(mir: &Mir, body: MirBody<'_>, tables: &mut BTreeMap<u32, ConstantTable>) {
    // The locals given a table, each with its global.
    let mut holders: HashMap<LocalId, u32> = HashMap::new();
    for statement in body.blocks.iter().flat_map(|block| &block.statements) {
        if let Some(Rvalue::GlobalGet { global }) = statement.value()
            && tables.contains_key(global)
        {
            let held = if let Statement::Assign { dest, .. } = statement {
                is_touch(mir, body, *dest)
                    || (holds_global(mir, body, *dest, *global)
                        && holders.entry(*dest).or_insert(*global) == global)
            } else {
                false
            };
            if !held {
                tables.remove(global);
            }
        }
        if let Some(Rvalue::GlobalSet { global, .. } | Rvalue::GlobalTextPush { global, .. }) =
            statement.value()
        {
            tables.remove(global);
        }
        if let Statement::AssignPlace {
            place: Place::Global { base, .. },
            ..
        } = statement
        {
            tables.remove(base);
        }
    }
    // An operation that can throw ends its block.
    for value in body.blocks.iter().flat_map(crate::BasicBlock::values) {
        value.reads(|operand| {
            if let Some(Place::Global { base, .. }) = operand.place() {
                tables.remove(base);
            }
        });
    }
    for block in body.blocks {
        if let Some(Terminator::Call {
            callee: crate::Callee::Op(value, _),
            ..
        }) = &block.terminator
            && let Rvalue::GlobalGet { global }
            | Rvalue::GlobalSet { global, .. }
            | Rvalue::GlobalTextPush { global, .. } = value.as_ref()
        {
            tables.remove(global);
        }
    }
    if holders.is_empty() {
        return;
    }
    // A holder that is ever given another value, another global among them, is no name of
    // the table alone.
    for block in body.blocks {
        for statement in &block.statements {
            if let Some(dest) = statement.defs()
                && let Some(held) = holders.get(&dest)
                && !matches!(statement.value(), Some(Rvalue::GlobalGet { global }) if global == held)
            {
                tables.remove(held);
            }
        }
        if let Some(held) = block
            .terminator
            .as_ref()
            .and_then(Terminator::defs)
            .and_then(|dest| holders.get(&dest))
        {
            tables.remove(held);
        }
    }
    let mut drop_holder = |local: LocalId| {
        if let Some(global) = holders.get(&local) {
            tables.remove(global);
        }
    };
    // Every read that is no lookup.
    for block in body.blocks {
        for statement in &block.statements {
            statement.target_reads(|read| read.read_locals(&mut drop_holder));
        }
        for value in block.values() {
            reads_past_lookups(mir, body, value, &mut drop_holder);
            if let Rvalue::Closure { id, .. } = value
                && let Some(closure) = mir
                    .closures
                    .get(usize::try_from(id.0).unwrap_or(usize::MAX))
            {
                for capture in &closure.captures {
                    drop_holder(capture.source_local);
                }
            }
        }
        // A call's operation is among the values above.
        if let Some(terminator) = &block.terminator
            && !matches!(
                terminator,
                Terminator::Call {
                    callee: crate::Callee::Op(..),
                    ..
                }
            )
        {
            terminator.reads(|operand| past_index(mir, body, operand, &mut drop_holder));
        }
    }
}

/// Whether `local` only makes a slot run its initializer.
fn is_touch(mir: &Mir, body: MirBody<'_>, local: LocalId) -> bool {
    body.local_decl(local)
        .is_some_and(|decl| matches!(mir.types.get(decl.ty), Some(Type::None(_))))
}

/// Whether `local` is of the type of `global`.
fn holds_global(mir: &Mir, body: MirBody<'_>, local: LocalId, global: u32) -> bool {
    let slot = usize::try_from(global)
        .ok()
        .and_then(|index| mir.globals.get(index));
    body.local_decl(local).map(|decl| decl.ty) == slot.map(|held| held.ty)
}

/// Visits every local that `value` reads other than as the table of a lookup.
fn reads_past_lookups(
    mir: &Mir,
    body: MirBody<'_>,
    value: &Rvalue,
    visit: &mut impl FnMut(LocalId),
) {
    let lookup = if let Rvalue::DictGet { dict, key, .. }
    | Rvalue::DictContainsKey { dict, key, .. } = value
    {
        Some((dict, key))
    } else if let Rvalue::SetContains { set, item } = value {
        Some((set, item))
    } else if let Rvalue::OptionalIndex {
        receiver, index, ..
    } = value
    {
        Some((receiver, index))
    } else {
        None
    };
    let looked_in = lookup
        .filter(|(table, key)| is_looked_up_by(mir, body, table, key))
        .map(|(table, _)| std::ptr::from_ref(table));
    value.reads(|operand| {
        if looked_in != Some(std::ptr::from_ref(operand)) {
            past_index(mir, body, operand, visit);
        }
    });
}

/// Visits every local that `operand` reads other than as the table of `table[key]`.
fn past_index(mir: &Mir, body: MirBody<'_>, operand: &Operand, visit: &mut impl FnMut(LocalId)) {
    match operand.place() {
        Some(Place::Index { base, index, .. }) => {
            if !is_key(mir, body, *base, index) {
                visit(*base);
            }
            past_index(mir, body, index, visit);
        }
        _ => operand.read_locals(&mut |local| visit(local)),
    }
}

/// Whether `table` is a local looked up by `key`.
fn is_looked_up_by(mir: &Mir, body: MirBody<'_>, table: &Operand, key: &Operand) -> bool {
    table
        .local()
        .is_some_and(|local| is_key(mir, body, local, key))
}

/// Whether `key` is of the key type of `table`, or a number that names a property by its
/// text.
fn is_key(mir: &Mir, body: MirBody<'_>, table: LocalId, key: &Operand) -> bool {
    let Some(decl) = body.local_decl(table) else {
        return false;
    };
    let (wanted, is_property) = match mir.types.get(decl.ty) {
        Some(Type::Dict(wanted, _)) => (*wanted, true),
        Some(Type::JsMap(wanted, _) | Type::Set(wanted)) => (*wanted, false),
        _ => return false,
    };
    let wanted_ty = mir.types.get(wanted);
    if let Operand::Const(constant) = key {
        return wanted_ty.is_some_and(|ty| table_key(ty, constant).is_some());
    }
    operand_ty(mir, body, key).is_some_and(|ty| {
        ty == wanted
            || (is_property
                && wanted_ty == Some(&Type::String)
                && matches!(mir.types.get(ty), Some(Type::Float | Type::Int)))
    })
}

#[cfg(test)]
mod tests;
