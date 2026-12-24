//! Removal of the values a module body builds and nothing reads.
//!
//! A top-level `const TABLE = { .. }` that functions read is a global with its
//! own initializer, or is inlined where it is read. The module body still
//! evaluates the declaration into a local of its own, which no statement reads
//! once every use is resolved elsewhere; a hand port has the global alone.
//!
//! # Correctness
//!
//! The assignments to a local of a module body are removed only when both hold:
//!
//! * Nothing reads the local: no statement or terminator of the body, a
//!   closure's captures and the check of a binding's dead zone included. A
//!   module body has no parameters and returns nothing, and no other body can
//!   name its locals.
//! * Every write to it is an assignment whose value is *inert*
//!   ([`Values::is_inert`]): evaluating it cannot throw, run source code or
//!   change state. A local that a call also writes keeps all its assignments,
//!   because one of them brings the local into being.
//!
//! A read by an assignment that is itself removed does not count, so a table
//! goes with the parts it was built from. What stays runs as often as before
//! and in the same order.
//!
//! One assignment stays although nothing reads it: the one that names a value
//! that is computed anyway. `const server = start()` is a call into a temporary
//! and its copy into `server`; without the copy the program would do the same
//! and lose the name the source gave the result.

use std::collections::HashSet;

use smelt_hir::{Language, SymbolInterner, Type, TypeInterner};
use smelt_stdlib::classes::{StdlibClass, typescript_stdlib_class};

use crate::{
    Constant, FuncId, LocalId, LocalKind, Mir, MirFunction, Operand, Place, Rvalue, Statement,
};

/// Removes the unread values of every module body (see the module docs).
pub(in crate::lower) fn remove_unread_module_values(
    mir: &mut Mir,
    module_bodies: &HashSet<FuncId>,
) {
    for function in &mut mir.functions {
        if !module_bodies.contains(&function.id) {
            continue;
        }
        let unread = unread_values(function, &mir.types, &mir.symbols);
        if unread.is_empty() {
            continue;
        }
        for block in &mut function.blocks {
            block
                .statements
                .retain(|statement| statement.defs().is_none_or(|dest| !unread.contains(&dest)));
        }
    }
}

/// The largest set of locals of `function` that can go together: every write to
/// one is an inert assignment, and what stays reads none of them.
fn unread_values(
    function: &MirFunction,
    types: &TypeInterner,
    symbols: &SymbolInterner,
) -> HashSet<LocalId> {
    let values = Values {
        function,
        types,
        symbols,
    };
    let mut unread = values.inertly_assigned();
    loop {
        let before = unread.len();
        for block in &function.blocks {
            for statement in &block.statements {
                match statement.defs() {
                    Some(dest) if unread.contains(&dest) => {
                        if let Some(named) = values.named_temp(statement)
                            && !unread.contains(&named)
                        {
                            unread.remove(&dest);
                        }
                    }
                    _ => statement.read_locals(|local| {
                        unread.remove(&local);
                    }),
                }
            }
            if let Some(terminator) = &block.terminator {
                terminator.read_locals(|local| {
                    unread.remove(&local);
                });
            }
        }
        if unread.len() == before {
            return unread;
        }
    }
}

/// What the values of one body are made of.
struct Values<'m> {
    /// The body the values are in.
    function: &'m MirFunction,
    /// The program's types.
    types: &'m TypeInterner,
    /// The program's names.
    symbols: &'m SymbolInterner,
}

impl Values<'_> {
    /// The locals whose every write is an assignment of an inert value.
    fn inertly_assigned(&self) -> HashSet<LocalId> {
        let mut assigned = HashSet::new();
        let mut otherwise = HashSet::new();
        for block in &self.function.blocks {
            for statement in &block.statements {
                let Some(dest) = statement.defs() else {
                    continue;
                };
                let inert = match statement {
                    Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } => {
                        self.is_inert(value)
                    }
                    Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => false,
                };
                if inert {
                    assigned.insert(dest);
                } else {
                    otherwise.insert(dest);
                }
            }
            if let Some(terminator) = &block.terminator {
                otherwise.extend(terminator.edges().iter().filter_map(|edge| edge.defines));
            }
        }
        assigned.retain(|local| !otherwise.contains(local));
        assigned
    }

    /// The temporary whose value `statement` only gives a name to:
    /// `total = %3`, for `const total = add(1, 2)`.
    fn named_temp(&self, statement: &Statement) -> Option<LocalId> {
        let Some(Rvalue::Use(
            Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source)),
        )) = statement.value()
        else {
            return None;
        };
        let decl = self.function.locals.get(source.index())?;
        matches!(decl.kind, LocalKind::Temp).then_some(*source)
    }

    /// Whether evaluating `value` only makes a value: it cannot throw, run
    /// source code or change state. Every form not named here may do one of
    /// them, or has not been looked at, and is not inert.
    fn is_inert(&self, value: &Rvalue) -> bool {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "an allow-list: a form that is not named keeps its assignment"
        )]
        match value {
            Rvalue::Use(operand) => is_direct(operand),
            Rvalue::List(items) | Rvalue::Tuple(items) => items.iter().all(is_direct),
            Rvalue::Closure { captures, .. } => captures.iter().all(is_direct),
            Rvalue::Set(items) => items
                .iter()
                .all(|item| is_direct(item) && self.is_hashable(item)),
            Rvalue::Dict(entries) => entries
                .iter()
                .all(|(key, item)| is_direct(key) && self.is_hashable(key) && is_direct(item)),
            Rvalue::ListCopy { list } => self.is_list(list),
            Rvalue::ListConcat { left, right } => self.is_list(left) && self.is_list(right),
            Rvalue::ListToSet { list } => {
                self.function.language == Language::TypeScript && self.is_list(list)
            }
            Rvalue::SymbolUnique { base } => is_direct(base),
            Rvalue::DateFromValue { value: time } => self.is_js_scalar(time),
            Rvalue::Unary { operand, .. } => self.is_js_scalar(operand),
            Rvalue::Binary { lhs, rhs, .. } => self.is_js_scalar(lhs) && self.is_js_scalar(rhs),
            Rvalue::ExternalClassInstance { class, args } => {
                self.symbols.get(*class).and_then(typescript_stdlib_class)
                    == Some(StdlibClass::RegExp)
                    && is_valid_regexp(args)
            }
            _ => false,
        }
    }

    /// Whether `operand` is a whole local of a list type. Spreading any other
    /// value can throw (it may not be iterable) or run its iterator.
    fn is_list(&self, operand: &Operand) -> bool {
        matches!(self.type_of(operand), Some(Type::List(_)))
    }

    /// Whether `operand` can be a set item or a dict key without a throw. Any
    /// JavaScript value can; Python hashes it, which a list refuses and a class
    /// answers with its own `__hash__`.
    fn is_hashable(&self, operand: &Operand) -> bool {
        self.function.language == Language::TypeScript
            || match operand {
                Operand::Const(_) => true,
                Operand::Copy(_) | Operand::Move(_) => matches!(
                    self.type_of(operand),
                    Some(
                        Type::Bool
                            | Type::Int
                            | Type::PyInt
                            | Type::Float
                            | Type::String
                            | Type::PyStr
                    )
                ),
            }
    }

    /// Whether `operand` is a JavaScript number, string or boolean, on which
    /// no operator throws or runs source code. A bigint is not one (`1n / 0n`
    /// throws), nor is a symbol (`"" + symbol` throws), an object (`valueOf`
    /// runs) or any Python value (`1 / 0` raises).
    fn is_js_scalar(&self, operand: &Operand) -> bool {
        self.function.language == Language::TypeScript
            && match operand {
                Operand::Const(constant) => match constant {
                    Constant::Bool(_)
                    | Constant::Int(_)
                    | Constant::Float(_)
                    | Constant::String(_)
                    | Constant::StringUnits(_)
                    | Constant::Undefined
                    | Constant::None => true,
                    Constant::BigInt(_) | Constant::PyInt(_) | Constant::Symbol(_) => false,
                },
                Operand::Copy(_) | Operand::Move(_) => matches!(
                    self.type_of(operand),
                    Some(Type::Bool | Type::Int | Type::Float | Type::FixedInt(_) | Type::String)
                ),
            }
    }

    /// The type of the local `operand` names directly.
    fn type_of(&self, operand: &Operand) -> Option<&Type> {
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand
        else {
            return None;
        };
        let decl = self.function.locals.get(local.index())?;
        self.types.get(decl.ty)
    }
}

/// Whether `operand` is a constant or a whole local. Reading a field or an
/// element can run a getter or throw.
const fn is_direct(operand: &Operand) -> bool {
    matches!(
        operand,
        Operand::Const(_) | Operand::Copy(Place::Local(_)) | Operand::Move(Place::Local(_))
    )
}

/// Whether `new RegExp(..args)` is known not to throw a `SyntaxError`: its
/// pattern and flags are constants the runtime's own engine compiles. A regex
/// literal has the same form, and the parser has already checked it.
fn is_valid_regexp(args: &[Operand]) -> bool {
    let [Operand::Const(Constant::String(pattern)), rest @ ..] = args else {
        return false;
    };
    let flags = match rest {
        [] => "",
        [Operand::Const(Constant::String(flags))] => flags.as_str(),
        _ => return false,
    };
    are_valid_flags(flags) && regress::Regex::with_flags(pattern, flags).is_ok()
}

/// Whether `flags` is a flag string `RegExp` accepts: known flags, each at most
/// once, and not both `u` and `v`.
fn are_valid_flags(flags: &str) -> bool {
    let distinct: HashSet<char> = flags.chars().collect();
    distinct.len() == flags.chars().count()
        && distinct.iter().all(|flag| "dgimsuvy".contains(*flag))
        && !(distinct.contains(&'u') && distinct.contains(&'v'))
}

#[cfg(test)]
mod tests;
