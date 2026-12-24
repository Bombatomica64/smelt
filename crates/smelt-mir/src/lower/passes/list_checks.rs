//! Reads of a typed list, inside a `try`, that can find a foreign value.
//!
//! A typed list handed to erased code shares its elements with the erased view
//! (codegen's `list_links`). When the erased side writes a value the typed
//! element cannot hold (`"s"` into a `number[]` through `unknown[]`), the typed
//! side's next use of the list throws a `TypeError`. Outside a `try` that throw
//! unwinds to the call a `try` surrounds, which catches it. A read written
//! directly in a `try` has no call around it, so its throw needs the handler's
//! unwind edge: this pass puts an [`Rvalue::ListCheck`] before it.
//!
//! # Which reads
//!
//! Those of a list another name of the array can give a foreign value
//! ([`ForeignWriters`]): any typed list, in a program with lists of erased
//! elements (`unknown[]`, a generic's `T[]`), and one whose element type meets
//! another at some slot (`Dog[]` at `Animal[]`). A program with neither has no
//! check. A read of one element finds only what is there, so it is checked at
//! its index, and leaves the rest of the list unsettled; the length is right
//! whatever the elements are.
//!
//! A use needs a check when the list may hold a write its typed side has not
//! taken. Typed code cannot write a foreign value, so a list stays *settled*
//! after a check until something else runs that could: any call, `await` or
//! `yield`, any operation that runs source code, and any write to an erased
//! list. The facts are solved over the body's blocks, meeting at every join, so
//! a loop's back edge brings the calls of its body to the reads at its top. A
//! list the body has just built is settled too, and one it hands to nothing
//! cannot be linked and is never checked.
//!
//! A block that starts by using a list some of its edges bring settled (the
//! header of `while (i < xs.length)`, whose body calls nothing) gets the check
//! on the other edges instead ([`checks_on_edges`]): once before the loop, not
//! once per iteration.
//!
//! A use inside a call needs nothing: the attempt around the call catches it.
//! An operation that hands the elements to code one at a time (`xs.find(..)`,
//! `xs.slice(0, 1)`) throws only where it reaches the foreign value, so it is
//! made such a call as well, and one that hands none over (`xs.reverse()`, a
//! search for a value of the list's own element type) needs nothing.
//! An operation that looks inside a value (`rows.join()`, `JSON.stringify(box)`)
//! can meet a foreign value in a list no place names, so inside a `try` it is
//! made such a call itself.

use std::collections::{HashMap, HashSet};

use smelt_hir::{BinOp, Symbol, Type, TypeId, TypeInterner, UnaryOp};

use crate::definite_assignment::yield_edges;
use crate::list_escape::{
    ValueUse, rvalue_mints_fresh_list, rvalue_passed_through_operands, rvalue_runs_source_code,
    rvalue_value_uses,
};
use crate::{
    BasicBlock, BlockId, BodyOwner, Constant, ExceptionHandler, IndexBounds, LocalDecl, LocalId,
    LocalKind, Mir, NegativeIndex, Operand, Place, Read, Rvalue, Statement, Terminator,
};

use crate::value_flow::{ListElementPairs, RecordTypes, for_each_typed_flow};

use super::super::scope::HandlerMarks;
use super::super::{LowerError, LoweringFacts};
use super::checked_reads::{Check, call_destinations, guard_statement, insert_checks, push_temp};

/// A list as a body names it. A place base is always a local, so a list
/// further in is read through a temporary of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ListPlace {
    /// A local holding the list.
    Local(LocalId),
    /// A field of a local holding it.
    Field(LocalId, Symbol),
}

impl ListPlace {
    /// The list `place` names, when it names one without an index.
    const fn of(place: &Place) -> Option<Self> {
        match place {
            Place::Local(local) => Some(Self::Local(*local)),
            Place::Field { base, field } => Some(Self::Field(*base, *field)),
            Place::Index { .. } | Place::Global { .. } => None,
        }
    }

    /// The operand reading the list.
    const fn operand(self) -> Operand {
        Operand::Copy(match self {
            Self::Local(local) => Place::Local(local),
            Self::Field(base, field) => Place::Field { base, field },
        })
    }
}

/// What a use reads of a list: a place of its own for one element, which finds
/// a foreign value only there, or the whole list.
#[derive(Debug, Clone, PartialEq)]
struct ListUse {
    /// The list.
    list: ListPlace,
    /// The element, as the place `list[index]`; the whole list without it.
    element: Option<Place>,
}

impl ListUse {
    /// The use of all of `list`.
    const fn whole(list: ListPlace) -> Self {
        Self {
            list,
            element: None,
        }
    }

    /// The operand its check reads.
    fn operand(&self) -> Operand {
        self.element
            .clone()
            .map_or_else(|| self.list.operand(), Operand::Copy)
    }
}

/// The lists known to hold no write their typed side has not taken.
type Settled = HashSet<ListPlace>;

/// Puts a check before every use of a list, inside a `try`, that may find a
/// foreign value (see the module docs), and keeps `facts` true of the blocks it
/// splits.
///
/// # Errors
///
/// A body has more blocks or locals than an id can name.
pub(in crate::lower) fn check_list_reads(
    mir: &mut Mir,
    facts: &mut LoweringFacts,
) -> Result<(), LowerError> {
    if facts.handler_marks.values().all(HandlerMarks::is_empty) {
        return Ok(());
    }
    let fields = record_fields(mir);
    let writers = ForeignWriters::of(mir, &fields);
    if !writers.erased && writers.pairs.is_empty() {
        return Ok(());
    }
    let none_ty = mir.types.intern(Type::UNDEFINED);
    let Mir {
        functions,
        closures,
        types,
        ..
    } = mir;
    let bodies = functions
        .iter_mut()
        .map(|function| {
            (
                BodyOwner::Function(function.id),
                &mut function.locals,
                &mut function.blocks,
                function.entry,
            )
        })
        .chain(closures.iter_mut().map(|closure| {
            (
                BodyOwner::Closure(closure.id),
                &mut closure.locals,
                &mut closure.blocks,
                closure.entry,
            )
        }));
    for (owner, locals, blocks, entry) in bodies {
        let Some(marks) = facts
            .handler_marks
            .get_mut(&owner)
            .filter(|marks| !marks.is_empty())
        else {
            continue;
        };
        let body = ListUses {
            types,
            locals,
            private: private_lists(locals, blocks),
            fields: &fields,
            writers: &writers,
        };
        let sites = check_sites(&body, blocks, entry, marks);
        insert_sites(locals, blocks, marks, sites, none_ty).map_err(|message| LowerError {
            message: format!("{owner:?}: {message}"),
            span: None,
        })?;
    }
    Ok(())
}

/// The lists through which a write can leave a value that another name of the
/// same array, of another element type, cannot hold.
struct ForeignWriters {
    /// Whether the program has lists of erased elements ([`has_erased_lists`]):
    /// every typed list may then be seen as one.
    erased: bool,
    /// The typed element types an array is seen at together: the one it is made
    /// at, and the slot's.
    pairs: HashSet<(TypeId, TypeId)>,
}

impl ForeignWriters {
    /// Read them off the value flows of `mir`.
    fn of(mir: &Mir, fields: &RecordFields) -> Self {
        let records = NamedFields { mir, fields };
        let mut followed = ListElementPairs::default();
        for_each_typed_flow(mir, &records, true, |_, _, source, slot| {
            followed.follow(mir, &records, (source, slot));
        });
        let mut pairs = followed.into_found();
        pairs.retain(|(from, to)| {
            [from, to].into_iter().all(|item| {
                is_typed_element(&mir.types, *item)
                    && !matches!(mir.types.get(*item), Some(Type::TypeParam { .. }))
            })
        });
        Self {
            erased: has_erased_lists(mir),
            pairs,
        }
    }

    /// Whether a list of `item`s may be given a value it cannot hold.
    fn reach(&self, item: TypeId) -> bool {
        self.erased || self.is_paired(item)
    }

    /// Whether a list of `item`s is also seen at another typed element.
    fn is_paired(&self, item: TypeId) -> bool {
        self.pairs
            .iter()
            .any(|(from, to)| *from == item || *to == item)
    }
}

/// [`RecordFields`] as the value flows read them.
struct NamedFields<'a> {
    /// The program.
    mir: &'a Mir,
    /// Its records' fields.
    fields: &'a RecordFields,
}

impl RecordTypes for NamedFields<'_> {
    fn field(&self, record: Symbol, field: Symbol) -> Option<TypeId> {
        self.fields.get(&record)?.get(&field).copied()
    }

    fn property(&self, record: Symbol, key: &str) -> Option<TypeId> {
        let fields = self.fields.get(&record)?;
        fields
            .iter()
            .find(|(name, _)| {
                let spelled = self.mir.names.get(**name);
                spelled.or_else(|| self.mir.symbols.get(**name)) == Some(key)
            })
            .map(|(_, ty)| *ty)
    }

    fn fields(&self, record: Symbol) -> Vec<(Symbol, TypeId)> {
        self.fields.get(&record).map_or_else(Vec::new, |fields| {
            fields.iter().map(|(name, ty)| (*name, *ty)).collect()
        })
    }
}

/// Whether some value of the program is, or holds, a list whose elements may be
/// stored erased: of `unknown`, of a type parameter (which stays erased when a
/// call cannot pin it), or of a union (erased when it has no enum). Codegen
/// links a typed list only to such a list, so without one no check can fail.
fn has_erased_lists(mir: &Mir) -> bool {
    let bodies = mir
        .functions
        .iter()
        .map(|function| (&function.locals, function.return_ty))
        .chain(
            mir.closures
                .iter()
                .map(|closure| (&closure.locals, closure.return_ty)),
        );
    let mut pending: Vec<TypeId> = bodies
        .flat_map(|(locals, return_ty)| locals.iter().map(|local| local.ty).chain([return_ty]))
        .chain(mir.globals.iter().map(|global| global.ty))
        .chain(
            mir.classes
                .iter()
                .flat_map(|class| class.fields.iter().map(|field| field.ty)),
        )
        .chain(
            mir.interfaces
                .iter()
                .flat_map(|interface| interface.fields.iter().map(|field| field.ty)),
        )
        .collect();
    let mut seen: HashSet<TypeId> = HashSet::new();
    while let Some(ty) = pending.pop() {
        if !seen.insert(ty) {
            continue;
        }
        let Some(found) = mir.types.get(ty) else {
            continue;
        };
        if let Type::List(item) = found
            && matches!(
                mir.types.get(*item),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            )
        {
            return true;
        }
        pending.extend(found.children());
    }
    false
}

/// The list locals no other code can write: the body builds the list, and only
/// ever reads its elements, changes them or returns it. (An escape analysis asks
/// less: a callee that keeps no handle can still write the list it is handed.)
fn private_lists(locals: &[LocalDecl], blocks: &[BasicBlock]) -> HashSet<LocalId> {
    let mut defined: HashSet<LocalId> = HashSet::new();
    let mut shared: HashSet<LocalId> = HashSet::new();
    // `b = a` names one list twice: what is true of either is true of both.
    let mut aliases: Vec<(LocalId, LocalId)> = Vec::new();
    for block in blocks {
        for statement in &block.statements {
            let value = statement.value();
            if let Some(dest) = statement.defs() {
                defined.insert(dest);
                match value {
                    Some(Rvalue::Use(operand)) if operand.local().is_some() => {}
                    Some(built) if rvalue_mints_fresh_list(built) => {}
                    _ => {
                        shared.insert(dest);
                    }
                }
            }
            match (statement, value) {
                (Statement::Assign { dest, .. }, Some(Rvalue::Use(operand)))
                    if operand.local().is_some() =>
                {
                    aliases.extend(operand.local().map(|source| (source, *dest)));
                }
                (_, Some(used)) => shared.extend(handed_on(used)),
                (_, None) => {}
            }
        }
        if let Some(terminator @ (Terminator::Call { dest, .. } | Terminator::Await { dest, .. })) =
            &block.terminator
        {
            shared.insert(*dest);
            terminator.read_locals(|local| {
                shared.insert(local);
            });
        }
    }
    loop {
        let before = shared.len();
        for (source, dest) in &aliases {
            if !defined.contains(source) || shared.contains(source) || shared.contains(dest) {
                shared.extend([*source, *dest]);
            }
        }
        if shared.len() == before {
            break;
        }
    }
    (0..locals.len())
        .filter_map(|index| u32::try_from(index).ok().map(LocalId))
        .filter(|local| defined.contains(local) && !shared.contains(local))
        .collect()
}

/// The locals whose own value `value` hands on: every operand but one it only
/// looks at, or changes without answering it.
fn handed_on(value: &Rvalue) -> Vec<LocalId> {
    let uses = rvalue_value_uses(value);
    let answers_operand = !rvalue_passed_through_operands(value).is_empty();
    let mut handed = Vec::new();
    value.reads(|operand| {
        let kept = uses.iter().any(|(used, usage)| {
            std::ptr::eq(*used, operand)
                && match usage {
                    ValueUse::Looked => true,
                    ValueUse::Mutated => !answers_operand,
                    ValueUse::Called | ValueUse::Copied | ValueUse::Kept(_) => false,
                }
        });
        if !kept {
            handed.extend(operand.local());
        }
    });
    handed
}

/// The declared type of every field of each record, inherited ones included.
type RecordFields = HashMap<Symbol, HashMap<Symbol, TypeId>>;

/// The [`RecordFields`] of the program's classes and interfaces.
fn record_fields(mir: &Mir) -> RecordFields {
    let mut parents: Vec<(Symbol, Symbol)> = Vec::new();
    let mut fields: RecordFields = HashMap::new();
    for class in &mir.classes {
        parents.extend(
            class
                .base
                .iter()
                .chain(&class.extra_bases)
                .map(|base| (class.name, *base)),
        );
        fields
            .entry(class.name)
            .or_default()
            .extend(class.fields.iter().map(|field| (field.name, field.ty)));
    }
    for interface in &mir.interfaces {
        parents.extend(
            interface
                .extends
                .iter()
                .map(|base| (interface.name, base.parent)),
        );
        fields
            .entry(interface.name)
            .or_default()
            .extend(interface.fields.iter().map(|field| (field.name, field.ty)));
    }
    loop {
        let mut grew = false;
        for (record, base) in &parents {
            let inherited = fields.get(base).cloned().unwrap_or_default();
            let own = fields.entry(*record).or_default();
            for (field, ty) in inherited {
                grew |= !own.contains_key(&field);
                own.entry(field).or_insert(ty);
            }
        }
        if !grew {
            return fields;
        }
    }
}

/// Whether elements of type `item` are stored typed.
fn is_typed_element(types: &TypeInterner, item: TypeId) -> bool {
    !matches!(types.get(item), Some(Type::Unknown | Type::None(_)) | None)
}

/// What one body's statements do with its lists.
struct ListUses<'a> {
    /// The program's types.
    types: &'a TypeInterner,
    /// The body's locals.
    locals: &'a [LocalDecl],
    /// The lists no other code can write ([`private_lists`]).
    private: HashSet<LocalId>,
    /// The fields of the program's records.
    fields: &'a RecordFields,
    /// Who can leave a foreign value in a list.
    writers: &'a ForeignWriters,
}

impl ListUses<'_> {
    /// `ty` without its optional wrappers.
    fn present(&self, mut ty: TypeId) -> TypeId {
        while let Some(Type::Optional(inner, _)) = self.types.get(ty) {
            ty = *inner;
        }
        ty
    }

    /// The type of the value `place` names, without its optional wrappers.
    fn place_ty(&self, place: ListPlace) -> Option<TypeId> {
        let (ListPlace::Local(base) | ListPlace::Field(base, _)) = place;
        let base_ty = self.present(self.locals.get(base.index())?.ty);
        let ListPlace::Field(_, field) = place else {
            return Some(base_ty);
        };
        let Some(Type::Class { name, .. }) = self.types.get(base_ty) else {
            return None;
        };
        Some(self.present(*self.fields.get(name)?.get(&field)?))
    }

    /// Whether `place` names a list a check settles: a typed one other code can
    /// reach.
    fn is_checked(&self, place: ListPlace) -> bool {
        let typed = matches!(
            self.place_ty(place).and_then(|ty| self.types.get(ty)),
            Some(Type::List(item))
                if is_typed_element(self.types, *item) && self.writers.reach(*item)
        );
        typed && !matches!(place, ListPlace::Local(local) if self.private.contains(&local))
    }

    /// Whether `statement` looks inside a value that holds a typed list below
    /// the value itself.
    fn looks_inside(&self, statement: &Statement) -> bool {
        let Statement::Assign { value, .. } = statement else {
            return false;
        };
        let operands = if let Rvalue::Binary {
            op: BinOp::Add | BinOp::Eq | BinOp::NotEq | BinOp::JsLooseEq | BinOp::JsLooseNotEq,
            lhs,
            rhs,
        } = value
        {
            vec![lhs, rhs]
        } else if let Rvalue::StringJoin { items: operand, .. }
        | Rvalue::ListFlat { list: operand, .. }
        | Rvalue::PrimitiveCast { operand, .. }
        | Rvalue::StructuredClone { operand, .. }
        | Rvalue::JsonStringify { value: operand, .. } = value
        {
            vec![operand]
        } else {
            return false;
        };
        operands
            .into_iter()
            .filter_map(Operand::place)
            .filter_map(ListPlace::of)
            .filter_map(|place| self.place_ty(place))
            .any(|ty| match self.types.get(ty) {
                Some(Type::List(item)) => self.holds_typed_list(*item, &mut HashSet::new()),
                _ => self.holds_typed_list(ty, &mut HashSet::new()),
            })
    }

    /// Whether a value of type `ty` is or holds a typed list.
    fn holds_typed_list(&self, ty: TypeId, seen: &mut HashSet<TypeId>) -> bool {
        if !seen.insert(ty) {
            return false;
        }
        match self.types.get(ty) {
            Some(Type::List(item))
                if is_typed_element(self.types, *item) && self.writers.reach(*item) =>
            {
                true
            }
            Some(Type::Function(_)) | None => false,
            Some(Type::Class { name, .. }) => self.fields.get(name).is_some_and(|fields| {
                fields
                    .values()
                    .any(|field| self.holds_typed_list(*field, seen))
            }),
            Some(other) => other
                .children()
                .any(|child| self.holds_typed_list(child, seen)),
        }
    }

    /// Whether `statement` hands code single elements of a list that may hold
    /// a foreign value, which throws only where it is reached: one taken out
    /// and handed on (`xs.pop()`, `xs.shift()`, `xs.splice(..)`), which `read`
    /// says of a local, the ones a callback is called with, or a range. The
    /// statement itself then gets the unwind edge.
    fn meets_foreign(
        &self,
        statement: &Statement,
        settled: &Settled,
        read: &impl Fn(LocalId) -> bool,
    ) -> bool {
        let Statement::Assign { dest, value } = statement else {
            return false;
        };
        let (list, taken) = if let Rvalue::ListPop { list, .. }
        | Rvalue::ListShift { list }
        | Rvalue::ListSplice {
            list, mutate: true, ..
        } = value
        {
            (list, true)
        } else if let Some(list) = walked_list(value) {
            (list, false)
        } else {
            return false;
        };
        list.place()
            .and_then(ListPlace::of)
            .is_some_and(|place| self.is_checked(place) && !settled.contains(&place))
            && (!taken || read(*dest))
    }

    /// What `statement` reads of lists, in reading order. The length alone is
    /// no read: it is right whatever the elements are.
    fn used_by_statement(&self, statement: &Statement) -> Vec<ListUse> {
        let mut used = Vec::new();
        statement.reads(|read| {
            if let Read::Operand(operand) = read {
                indexed_lists(operand, &mut used);
            }
        });
        if let Some(value) = statement.value() {
            used.extend(optional_element(value));
            used.extend(
                element_operands(value)
                    .into_iter()
                    .filter(|operand| !self.searches_own_kind(value, operand))
                    .filter_map(Operand::place)
                    .filter_map(ListPlace::of)
                    .map(ListUse::whole),
            );
        }
        used.retain(|found| self.is_checked(found.list));
        used
    }

    /// Whether `value` searches the list `list` for a value of its own element
    /// type, which no foreign value is.
    fn searches_own_kind(&self, value: &Rvalue, list: &Operand) -> bool {
        let (Rvalue::ListContains {
            list: searched,
            item,
        }
        | Rvalue::ListSearch {
            list: searched,
            item,
            ..
        }) = value
        else {
            return false;
        };
        let element_of = |place: ListPlace| match self.types.get(self.place_ty(place)?) {
            Some(Type::List(element)) => Some(self.present(*element)),
            _ => None,
        };
        let needle = match item.place() {
            None => return true,
            Some(Place::Index { base, .. }) => element_of(ListPlace::Local(*base)),
            Some(place) => ListPlace::of(place).and_then(|place| self.place_ty(place)),
        };
        std::ptr::eq(searched, list)
            && needle.is_some()
            && needle
                == searched
                    .place()
                    .and_then(ListPlace::of)
                    .and_then(element_of)
    }

    /// The lists `block` uses whole whenever it runs, before it does anything a
    /// `catch` could tell from the use having thrown first.
    fn used_first(&self, block: &BasicBlock) -> Vec<ListPlace> {
        let mut used: Vec<ListPlace> = Vec::new();
        let mut defined: HashSet<LocalId> = HashSet::new();
        let mut add = |uses: Vec<ListUse>, written: &HashSet<LocalId>| {
            for place in whole_lists(uses) {
                let (ListPlace::Local(base) | ListPlace::Field(base, _)) = place;
                if !written.contains(&base) && !used.contains(&place) {
                    used.push(place);
                }
            }
        };
        for statement in &block.statements {
            add(self.used_by_statement(statement), &defined);
            let only_computes = statement.defs().is_some_and(|dest| {
                self.locals
                    .get(dest.index())
                    .is_some_and(|local| matches!(local.kind, LocalKind::Temp))
            }) && !self.looks_inside(statement)
                && statement.value().and_then(walked_list).is_none()
                && !self.may_unsettle(statement)
                && statement.value().is_some_and(|value| {
                    rvalue_value_uses(value)
                        .iter()
                        .all(|(_, usage)| *usage != ValueUse::Mutated)
                });
            if !only_computes {
                return used;
            }
            defined.extend(statement.defs());
        }
        if let Some(terminator) = &block.terminator {
            add(self.used_by_terminator(terminator), &defined);
        }
        used
    }

    /// What `terminator` reads of lists, outside a call.
    fn used_by_terminator(&self, terminator: &Terminator) -> Vec<ListUse> {
        let mut used = Vec::new();
        match terminator {
            Terminator::Switch { cond: operand, .. }
            | Terminator::Match {
                scrutinee: operand, ..
            }
            | Terminator::Return(operand)
            | Terminator::Throw(operand) => indexed_lists(operand, &mut used),
            Terminator::Goto(_) | Terminator::Call { .. } | Terminator::Await { .. } => {}
        }
        used.retain(|found| self.is_checked(found.list));
        used
    }

    /// Whether `statement` may leave a foreign value in a typed list: it runs
    /// source code, or writes a list that is not a typed one.
    fn may_unsettle(&self, statement: &Statement) -> bool {
        let erased_target = matches!(statement, Statement::AssignPlace {
            place: Place::Index { base, .. },
            ..
        } if self.may_name_erased_list(*base));
        erased_target
            || statement.value().is_some_and(|value| {
                rvalue_runs_source_code(value)
                    || rvalue_value_uses(value).iter().any(|(operand, usage)| {
                        *usage == ValueUse::Mutated
                            && operand
                                .local()
                                .is_none_or(|local| self.may_name_erased_list(local))
                    })
            })
    }

    /// Whether a write through `local` can put any value in a list.
    fn may_name_erased_list(&self, local: LocalId) -> bool {
        match self
            .place_ty(ListPlace::Local(local))
            .and_then(|ty| self.types.get(ty))
        {
            Some(Type::List(item)) => {
                !is_typed_element(self.types, *item) || self.writers.is_paired(*item)
            }
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. }) | None => true,
            Some(_) => false,
        }
    }

    /// Runs `statement` over the settled lists.
    fn step(&self, statement: &Statement, settled: &mut Settled) {
        settled.extend(whole_lists(self.used_by_statement(statement)));
        if self.may_unsettle(statement) {
            settled.clear();
        }
        if let Statement::AssignPlace {
            place: Place::Field { field, .. },
            ..
        } = statement
        {
            // Any local may name the same record.
            settled.retain(|place| !matches!(place, ListPlace::Field(_, held) if held == field));
        }
        let Some(dest) = statement.defs() else {
            return;
        };
        let holds_settled = if let Some(Rvalue::Use(operand)) = statement.value() {
            operand
                .place()
                .and_then(ListPlace::of)
                .is_some_and(|source| settled.contains(&source))
        } else {
            statement.value().is_some_and(rvalue_mints_fresh_list)
        };
        settled.retain(|place| match place {
            ListPlace::Local(local) | ListPlace::Field(local, _) => *local != dest,
        });
        if holds_settled {
            settled.insert(ListPlace::Local(dest));
        }
    }
}

/// The lists of `uses` that are read whole.
fn whole_lists(uses: Vec<ListUse>) -> impl Iterator<Item = ListPlace> {
    uses.into_iter()
        .filter(|found| found.element.is_none())
        .map(|found| found.list)
}

/// Adds the elements the index of `operand` reads, then the one it reads.
fn indexed_lists(operand: &Operand, used: &mut Vec<ListUse>) {
    if let Some(place @ Place::Index { base, index, .. }) = operand.place() {
        indexed_lists(index, used);
        used.push(ListUse {
            list: ListPlace::Local(*base),
            element: Some(place.clone()),
        });
    }
}

/// The element `xs?.[index]` reads, when `xs` is a local.
fn optional_element(value: &Rvalue) -> Option<ListUse> {
    let Rvalue::OptionalIndex {
        receiver,
        index,
        from_end,
    } = value
    else {
        return None;
    };
    let base = receiver.local()?;
    Some(ListUse {
        list: ListPlace::Local(base),
        element: Some(Place::Index {
            base,
            index: Box::new(index.clone()),
            negative: if *from_end {
                NegativeIndex::FromEnd
            } else {
                NegativeIndex::OutOfRange
            },
            bounds: IndexBounds::default(),
        }),
    })
}

/// The operands whose elements `value` looks at. One it only compares by
/// identity, tests the kind of, stores or hands on keeps its elements unread,
/// and so does one it adds to or shortens. An element taken out is
/// [`ListUses::meets_foreign`]'s.
fn element_operands(value: &Rvalue) -> Vec<&Operand> {
    if matches!(
        value,
        Rvalue::Binary {
            op: BinOp::JsStrictEq | BinOp::JsStrictNotEq | BinOp::StrictEq | BinOp::StrictNotEq,
            ..
        } | Rvalue::Unary {
            op: UnaryOp::Not,
            ..
        } | Rvalue::TypeofValue { .. }
            | Rvalue::UnknownIs { .. }
            | Rvalue::UnionArmTest { .. }
            | Rvalue::InstanceOf { .. }
            | Rvalue::Len { .. }
            | Rvalue::ListPush { .. }
            | Rvalue::ListUnshift { .. }
            | Rvalue::ListInsert { .. }
            | Rvalue::ListResize { .. }
            | Rvalue::ListClear { .. }
            | Rvalue::ListPop { .. }
            | Rvalue::ListShift { .. }
            | Rvalue::ListSplice { mutate: true, .. }
            | Rvalue::ListReverse { .. }
            | Rvalue::ListFill { .. }
            | Rvalue::ListCopyWithin { .. }
            | Rvalue::ListCallback { .. }
            | Rvalue::ListReduce { .. }
            | Rvalue::ListSlice { .. }
    ) {
        return Vec::new();
    }
    // `xs == null` asks whether there is a list.
    if let Rvalue::Binary { lhs, rhs, .. } = value
        && [lhs, rhs]
            .iter()
            .any(|side| matches!(side, Operand::Const(Constant::None | Constant::Undefined)))
    {
        return Vec::new();
    }
    if let Rvalue::ListContains { list: read, .. }
    | Rvalue::ListCount { list: read, .. }
    | Rvalue::ListIndex { list: read, .. }
    | Rvalue::ListSearch { list: read, .. }
    | Rvalue::ListRemove { list: read, .. }
    | Rvalue::ListIterator { list: read, .. }
    | Rvalue::SetUpdate { other: read, .. }
    | Rvalue::DictUpdate { other: read, .. }
    | Rvalue::PrimitiveCast { operand: read, .. } = value
    {
        return vec![read];
    }
    rvalue_value_uses(value)
        .into_iter()
        .filter(|(_, usage)| {
            matches!(
                usage,
                ValueUse::Looked | ValueUse::Mutated | ValueUse::Called
            )
        })
        .map(|(operand, _)| operand)
        .collect()
}

/// The list whose elements `value` hands to code one at a time, each when it
/// is reached: a callback's, a range's.
const fn walked_list(value: &Rvalue) -> Option<&Operand> {
    if let Rvalue::ListCallback { list, .. }
    | Rvalue::ListReduce { list, .. }
    | Rvalue::ListSlice { list, .. } = value
    {
        Some(list)
    } else {
        None
    }
}

/// One use to check: before which statement of which block, and which lists.
struct CheckSite {
    /// The block.
    block: BlockId,
    /// The statement's index, or the statement count for the terminator.
    position: usize,
    /// What the use needs.
    need: CheckNeed,
    /// Where its throw goes: the handler of the use.
    handler: ExceptionHandler,
}

/// What a use of a list needs so that its throw reaches the handler.
enum CheckNeed {
    /// A check of each of these lists first, in reading order.
    Settle(Vec<ListUse>),
    /// The statement itself as a call with the handler's unwind edge.
    Guard,
}

/// A position of a block, and what the use there needs, if anything.
type BlockUse = (usize, Option<CheckNeed>);

/// Every use inside a `try` of a list that may hold a foreign value.
fn check_sites(
    body: &ListUses<'_>,
    blocks: &[BasicBlock],
    entry: BlockId,
    marks: &HandlerMarks,
) -> Vec<CheckSite> {
    let edge_checks = checks_on_edges(
        body,
        &settled_at_entry(body, blocks, entry, &EdgeChecks::new()),
        blocks,
        marks,
    );
    let incoming = settled_at_entry(body, blocks, entry, &edge_checks);
    let is_read = |local: LocalId| {
        blocks.iter().any(|block| {
            let terminator = block.terminator.as_ref();
            block
                .statements
                .iter()
                .any(|found| found.reads_local(local))
                || terminator.is_some_and(|found| found.reads_local(local))
        })
    };
    let mut sites = Vec::new();
    for block in blocks {
        let mut settled = incoming.get(&block.id).cloned().unwrap_or_default();
        let mut uses: Vec<BlockUse> = Vec::new();
        for (position, statement) in block.statements.iter().enumerate() {
            let need = if body.looks_inside(statement)
                || body.meets_foreign(statement, &settled, &is_read)
            {
                Some(CheckNeed::Guard)
            } else {
                unsettled(body.used_by_statement(statement), &settled)
            };
            uses.push((position, need));
            body.step(statement, &mut settled);
        }
        if let Some(terminator) = &block.terminator {
            let need = unsettled(body.used_by_terminator(terminator), &settled);
            uses.push((block.statements.len(), need));
        }
        sites.extend(uses.into_iter().filter_map(|(position, need)| {
            Some(CheckSite {
                block: block.id,
                position,
                need: need?,
                handler: marks.at(block.id, position)?,
            })
        }));
        if let Some((target, lists)) = edge_checks.get(&block.id)
            && let Some(handler) = marks.at(*target, 0)
        {
            sites.push(CheckSite {
                block: block.id,
                position: block.statements.len(),
                need: CheckNeed::Settle(lists.iter().copied().map(ListUse::whole).collect()),
                handler,
            });
        }
    }
    sites
}

/// The check the uses `used` need where only `settled` lists are safe.
fn unsettled(used: Vec<ListUse>, settled: &Settled) -> Option<CheckNeed> {
    let mut checked: Vec<ListUse> = Vec::new();
    for found in used {
        if !settled.contains(&found.list) && !checked.contains(&found) {
            checked.push(found);
        }
    }
    (!checked.is_empty()).then_some(CheckNeed::Settle(checked))
}

/// The checks to make at the end of a block, before its `goto` to the block
/// that uses the lists.
type EdgeChecks = HashMap<BlockId, (BlockId, Vec<ListPlace>)>;

/// An edge into a block: where it comes from, and the lists settled along it.
type EnteringEdge<'a> = (&'a BasicBlock, Settled);

/// The checks that belong on the edges into a block rather than in it: of the
/// lists the block uses first thing, when at least one edge already brings them
/// settled. Every edge that does not must be a `goto`, which a check can precede
/// without running on another path.
fn checks_on_edges(
    body: &ListUses<'_>,
    incoming: &HashMap<BlockId, Settled>,
    blocks: &[BasicBlock],
    marks: &HandlerMarks,
) -> EdgeChecks {
    let mut entering: HashMap<BlockId, Vec<EnteringEdge<'_>>> = HashMap::new();
    for block in blocks {
        let mut settled = incoming.get(&block.id).cloned().unwrap_or_default();
        for statement in &block.statements {
            for (target, _) in yield_edges(statement) {
                entering
                    .entry(target)
                    .or_default()
                    .push((block, Settled::new()));
            }
            body.step(statement, &mut settled);
        }
        let Some(terminator) = &block.terminator else {
            continue;
        };
        if matches!(
            terminator,
            Terminator::Call { .. } | Terminator::Await { .. }
        ) {
            settled.clear();
        }
        for target in terminator.successors() {
            entering
                .entry(target)
                .or_default()
                .push((block, settled.clone()));
        }
    }
    let mut checks = EdgeChecks::new();
    for block in blocks {
        let Some(edges) = entering.get(&block.id) else {
            continue;
        };
        // One handler from its start to its end, so the check's is the use's.
        let handler = marks.at(block.id, 0);
        if handler.is_none() || handler != marks.at(block.id, block.statements.len()) {
            continue;
        }
        for list in body.used_first(block) {
            let missing: Vec<&BasicBlock> = edges
                .iter()
                .filter(|(_, settled)| !settled.contains(&list))
                .map(|(from, _)| *from)
                .collect();
            let all_goto = missing.iter().all(|from| {
                matches!(&from.terminator, Some(Terminator::Goto(target)) if *target == block.id)
            });
            if missing.len() < edges.len() && all_goto {
                for from in missing {
                    checks
                        .entry(from.id)
                        .or_insert_with(|| (block.id, Vec::new()))
                        .1
                        .push(list);
                }
            }
        }
    }
    checks
}

/// The lists settled where each block starts: those settled at the end of
/// every block that leads to it. Nothing is settled where the body starts, in a
/// handler, or after a call. A block no edge reaches yet (a handler whose only
/// throw is a check this pass adds) starts with nothing settled.
fn settled_at_entry(
    body: &ListUses<'_>,
    blocks: &[BasicBlock],
    entry: BlockId,
    edge_checks: &EdgeChecks,
) -> HashMap<BlockId, Settled> {
    let mut edges: HashMap<BlockId, Vec<BlockId>> = HashMap::new();
    let mut incoming: HashMap<BlockId, Settled> = HashMap::from([(entry, Settled::new())]);
    let mut reached: HashSet<BlockId> = HashSet::new();
    for block in blocks {
        for statement in &block.statements {
            for (target, _) in yield_edges(statement) {
                reached.insert(target);
                incoming.insert(target, Settled::new());
            }
        }
        let Some(terminator) = &block.terminator else {
            continue;
        };
        let targets = terminator.successors();
        reached.extend(&targets);
        if matches!(
            terminator,
            Terminator::Call { .. } | Terminator::Await { .. }
        ) {
            for target in targets {
                incoming.insert(target, Settled::new());
            }
        } else {
            edges.insert(block.id, targets);
        }
    }
    for block in blocks {
        if !reached.contains(&block.id) {
            incoming.insert(block.id, Settled::new());
        }
    }
    let mut pending: Vec<BlockId> = incoming.keys().copied().collect();
    pending.sort_unstable_by_key(|block| std::cmp::Reverse(block.0));
    while let Some(id) = pending.pop() {
        let (Some(block), Some(start)) = (blocks.get(id.index()), incoming.get(&id)) else {
            continue;
        };
        let mut settled = start.clone();
        for statement in &block.statements {
            body.step(statement, &mut settled);
        }
        if let Some((_, lists)) = edge_checks.get(&id) {
            settled.extend(lists);
        }
        for target in edges.get(&id).into_iter().flatten() {
            match incoming.get_mut(target) {
                None => {
                    incoming.insert(*target, settled.clone());
                    pending.push(*target);
                }
                Some(known) => {
                    let before = known.len();
                    known.retain(|list| settled.contains(list));
                    if known.len() != before {
                        pending.push(*target);
                    }
                }
            }
        }
    }
    incoming
}

/// Inserts the checks of `sites`, each under the handler of its position.
fn insert_sites(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut Vec<BasicBlock>,
    marks: &mut HandlerMarks,
    mut sites: Vec<CheckSite>,
    none_ty: TypeId,
) -> Result<(), String> {
    // From the last position back, so a split never moves a site still to go.
    sites.sort_by_key(|site| std::cmp::Reverse((site.block.0, site.position)));
    let call_dests = call_destinations(locals, blocks);
    for site in sites {
        let unwind = Some(site.handler);
        let first_new = blocks.len();
        let lists = match site.need {
            CheckNeed::Settle(lists) => lists,
            CheckNeed::Guard => {
                let at = (site.block, site.position);
                guard_statement(locals, blocks, marks, &call_dests, at)?;
                continue;
            }
        };
        let mut checks = Vec::with_capacity(lists.len());
        for list in lists {
            let (ListPlace::Local(local) | ListPlace::Field(local, _)) = list.list;
            let span = locals
                .get(local.index())
                .ok_or_else(|| format!("local {} is out of range", local.0))?
                .span;
            let dest = push_temp(locals, none_ty, span)?;
            checks.push(Check {
                op: Rvalue::ListCheck {
                    list: list.operand(),
                },
                ty: None,
                dest,
            });
        }
        let tail = insert_checks(blocks, site.block, site.position, checks, unwind)?;
        marks.split(site.block, site.position, first_new, tail);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
