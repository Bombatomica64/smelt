//! Where a container of a type parameter meets the erased value.
//!
//! Only a bare `T` (or an optional one) crosses into the erased value whole,
//! through `IntoSmeltUnknown`. A container of `T` does not: erasing a
//! `SmeltList<T>` builds a new list of erased elements, so a push through the
//! erased copy is lost to the caller, while the erased function shares the one
//! buffer. The way back, `SmeltFromUnknown`, builds a new container too.
//!
//! [`seams`] finds each place where a body would make such a copy and somebody
//! could tell, under what the context decided so far about the functions it
//! calls. Each one is an entry of the uses table ([`crate::type_param_uses`]).
//! These copies are not observable, so they are no entry:
//!
//! - of a list only this body names, once ([`BodyFacts::unshared`]);
//! - passed to a function that only reads it, or hands it back only as a
//!   result nothing keeps or changes ([`smelt_mir::ReadOnlyArguments`]);
//! - written back when the call returns (`mut_list_call`), by a function that
//!   keeps no handle on it;
//! - that the source makes itself (`Array.from`, a spread): the new list is
//!   its own, and only what it holds can be shared.
//!
//! A record is erased as a live view of itself, so erasing it copies nothing.
//!
//! Two losses of an absent value sit at the same places: `null` stored where
//! the one absent value is `undefined`, and an optional `T` asserted present.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Absence, Symbol, Type, TypeId};
use smelt_mir::{
    BasicBlock, BodyOwner, Callee, Constant, LocalId, Mir, MirFunction, Operand, Place, Rvalue,
    Statement, Terminator,
};

use super::call_decision::StaticCall;
use super::static_call_args::StaticArgumentKind;
use super::{EmitContext, EmitError, FunctionEmitter};
use crate::generic_bindings::{argument_list_slot, type_param_occurs};
use crate::generic_lifting::{type_is_erased_whole, type_mentions_unknown};
use crate::item_use::ItemUse;
use crate::type_param_uses::{TypeParamUse, UseReason, UseSite, closures_made, crosses_whole};

/// Every place in `function`, closures included, where a container of one of
/// its `lifted` type parameters would be copied, or an absent value of one
/// lost.
pub(super) fn seams(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
    lifted: &HashSet<Symbol>,
) -> Result<Vec<TypeParamUse>, EmitError> {
    // Types are rendered only to be compared: what that mints is not emitted.
    let mark = context.minted.mark();
    let mut emitter = FunctionEmitter::new(mir, context, function)?;
    emitter.apply_crate_generic_decision();
    let mut found = Vec::new();
    let names = function.type_params.iter().map(|param| param.name);
    let types = SeamTypes {
        mir,
        context,
        lifted: names.clone().filter(|name| lifted.contains(name)).collect(),
        erased: names.filter(|name| !lifted.contains(name)).collect(),
    };
    let owner = BodyOwner::Function(function.id);
    BodySeams::of(&emitter, &types, owner, HashSet::new()).walk(&mut found)?;
    let mut seen = HashSet::new();
    let mut pending: Vec<_> = closures_made(&function.blocks).collect();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(closure) = mir.closures.get(id.index()) else {
            continue;
        };
        pending.extend(closures_made(&closure.blocks));
        let body = FunctionEmitter::closure_function(mir, closure, None)?;
        let child = emitter.child_for_closure(&body, &closure.captures)?;
        let captured = closure
            .captures
            .iter()
            .filter_map(|capture| capture.target_local)
            .collect();
        BodySeams::of(&child, &types, BodyOwner::Closure(id), captured).walk(&mut found)?;
    }
    context.minted.rollback_to(&mark);
    Ok(found)
}

/// What the types of one function say about its own type parameters.
struct SeamTypes<'a> {
    /// The program.
    mir: &'a Mir,
    /// What the context decided of its classes and records.
    context: &'a EmitContext,
    /// The type parameters that are Rust generics, as declared.
    lifted: Vec<Symbol>,
    /// The function's other type parameters, which render erased.
    erased: Vec<Symbol>,
}

impl SeamTypes<'_> {
    /// Whether `ty` mentions a lifted type parameter.
    fn mentions_own(&self, ty: TypeId) -> bool {
        self.lifted
            .iter()
            .any(|name| type_param_occurs(self.mir, ty, *name))
    }

    /// Whether erasing a value of type `ty` copies a container of the type
    /// parameter `name`.
    ///
    /// A bare `T` crosses whole. A function and a promise hold nothing a copy
    /// could lose: one called through an adapter does the same, one awaited
    /// through another gives the same. A record, a list, a set and a map are
    /// erased as live views of themselves (`super::live_view`,
    /// [`Self::erases_live`]), so only what they hold can be copied.
    fn erasing_copies(&self, ty: TypeId, name: Symbol) -> bool {
        match self.past_optional(ty) {
            None | Some(Type::Function(_) | Type::Future(_) | Type::TypeParam { .. }) => false,
            Some(Type::Union(arms)) => arms.iter().any(|arm| self.erasing_copies(*arm, name)),
            Some(Type::Dict(_, value)) => self.erasing_copies(*value, name),
            Some(kind @ (Type::List(_) | Type::Set(_) | Type::JsMap(..)))
                if self.erases_live(kind) =>
            {
                kind.children().any(|held| self.erasing_copies(held, name))
            }
            Some(Type::Class { name: class, args }) if self.is_viewed(*class) => {
                args.iter().any(|arg| self.erasing_copies(*arg, name))
                    || (args
                        .iter()
                        .any(|arg| type_param_occurs(self.mir, *arg, name))
                        && self.holds_containers(*class, &mut HashSet::new()))
            }
            Some(_) => type_param_occurs(self.mir, ty, name),
        }
    }

    /// Whether a container of type `kind` is erased as a live view of itself
    /// (`FunctionEmitter::container_erasure_method`): what it holds converts
    /// both ways.
    fn erases_live(&self, kind: &Type) -> bool {
        kind.children().all(|held| {
            super::record_coercion::type_round_trips_unknown(self.mir, self.context, held)
        })
    }

    /// Whether a value of type `ty` that is erased into `slot`, or into a part
    /// of it for a `part`, is copied there as a container of the type parameter
    /// `name`. Each type parameter in the slot of an `unpinned` call is erased.
    ///
    /// Where any value goes a container goes as its live view. A list goes to a
    /// list of erased items linked to it (`crate::list_links`). Every other
    /// container is built again at another type.
    fn copied_at(&self, ty: TypeId, name: Symbol, slot: Slot) -> bool {
        let Slot::At {
            ty: slot,
            part,
            unpinned,
        } = slot
        else {
            return self.erasing_copies(ty, name);
        };
        let is_erased = |item: TypeId| match self.past_optional(item) {
            Some(Type::Unknown) => true,
            Some(Type::TypeParam { name: held }) => unpinned || self.erased.contains(held),
            _ => false,
        };
        let whole = [slot];
        let parts = if part { self.parts(slot) } else { Vec::new() };
        let slots = if parts.is_empty() { &whole[..] } else { &parts };
        slots
            .iter()
            .filter(|at| unpinned || self.erases(**at))
            .any(
                |at| match (self.past_optional(ty), self.past_optional(*at)) {
                    (Some(Type::List(held)), Some(Type::List(item)))
                        if is_erased(*item) && self.erases_live(&Type::List(*held)) =>
                    {
                        self.erasing_copies(*held, name)
                    }
                    (Some(Type::Dict(..) | Type::Class { .. } | Type::Union(_)), _) => {
                        self.erasing_copies(ty, name)
                    }
                    _ if is_erased(*at) => self.erasing_copies(ty, name),
                    (
                        None | Some(Type::Function(_) | Type::Future(_) | Type::TypeParam { .. }),
                        _,
                    ) => false,
                    _ => type_param_occurs(self.mir, ty, name),
                },
            )
    }

    /// Whether an object of type `class` is erased as a live view of itself.
    fn is_viewed(&self, class: Symbol) -> bool {
        self.context.is_live_record(class) || self.context.is_live_class(class)
    }

    /// Whether an object of the viewed type `class` holds, however deep, a
    /// container that mentions a type parameter: a read of it through the view
    /// copies that one.
    fn holds_containers(&self, class: Symbol, seen: &mut HashSet<Symbol>) -> bool {
        seen.insert(class)
            && crate::classify::record_fields(self.mir, class)
                .iter()
                .filter(|field| {
                    crate::generic_bindings::visit_type_params(self.mir, field.ty, &mut |_| true)
                })
                .any(|field| match self.past_optional(field.ty) {
                    None | Some(Type::Function(_) | Type::Future(_) | Type::TypeParam { .. }) => {
                        false
                    }
                    Some(Type::Class { name, .. }) if self.is_viewed(*name) => {
                        self.holds_containers(*name, seen)
                    }
                    Some(_) => true,
                })
    }

    /// Whether an erased value taken at `ty` is built again as a container of
    /// the type parameter `name`. A record is: the erased object is no store
    /// of typed values. A list is linked to the erased array it is read from
    /// (`crate::list_links`), so only what it holds can be built again.
    fn taking_rebuilds(&self, ty: TypeId, name: Symbol) -> bool {
        match self.past_optional(ty) {
            None | Some(Type::Function(_) | Type::Future(_) | Type::TypeParam { .. }) => false,
            Some(Type::Union(arms)) => arms.iter().any(|arm| self.taking_rebuilds(*arm, name)),
            Some(kind @ Type::List(item)) if self.erases_live(kind) => {
                self.taking_rebuilds(*item, name)
            }
            Some(_) => type_param_occurs(self.mir, ty, name),
        }
    }

    /// Whether `ty` holds a function whose argument list is the type parameter
    /// `name`. An erased call gives and takes one list of erased values, which
    /// no tuple of unknown length is.
    fn takes_as_arguments(&self, ty: TypeId, name: Symbol) -> bool {
        self.mir.types.get(ty).is_some_and(|kind| {
            matches!(kind, Type::Function(function)
                if argument_list_slot(self.mir, function).is_some_and(|(_, list)| list == name))
                || kind
                    .children()
                    .any(|child| self.takes_as_arguments(child, name))
        })
    }

    /// Whether `ty` holds a function whose argument list is a lifted parameter.
    fn spells_own_arguments(&self, ty: TypeId) -> bool {
        self.lifted
            .iter()
            .any(|name| self.takes_as_arguments(ty, *name))
    }

    /// Whether an erased value taken at `ty` is built again as a container of a
    /// lifted parameter.
    fn rebuilt_when_taken(&self, ty: TypeId) -> bool {
        self.lifted
            .iter()
            .any(|name| self.taking_rebuilds(ty, *name))
    }

    /// Whether a value of type `from` is at `to` as it is: one type, whatever
    /// optional layers are around it.
    fn same(&self, from: TypeId, to: TypeId) -> bool {
        let payload = |ty| smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0;
        payload(from) == payload(to)
    }

    /// The types of what a value of type `ty` holds, one container down.
    fn parts(&self, ty: TypeId) -> Vec<TypeId> {
        match self.past_optional(ty) {
            Some(Type::Union(arms)) => arms.iter().flat_map(|arm| self.parts(*arm)).collect(),
            Some(kind) => kind.children().collect(),
            None => Vec::new(),
        }
    }

    /// Whether `ty` holds the erased value.
    fn holds_erased(&self, ty: TypeId) -> bool {
        type_mentions_unknown(self.mir, ty)
            || self
                .erased
                .iter()
                .any(|name| type_param_occurs(self.mir, ty, *name))
    }

    /// Whether a value stored at `ty` is erased there: `ty` holds the erased
    /// value and nothing of a lifted parameter.
    fn erases(&self, ty: TypeId) -> bool {
        self.holds_erased(ty) && !self.mentions_own(ty)
    }

    /// Whether `ty` is a list, optional or not.
    fn is_list(&self, ty: TypeId) -> bool {
        matches!(self.past_optional(ty), Some(Type::List(_)))
    }

    /// Whether `ty` is a list that holds the erased value. Only a list has a
    /// buffer to share: an erased callable taken at a typed signature is
    /// wrapped, not copied.
    fn erased_list(&self, ty: TypeId) -> bool {
        self.is_list(ty) && self.holds_erased(ty)
    }

    /// `ty` without the optional layers around it.
    fn past_optional(&self, ty: TypeId) -> Option<&Type> {
        self.mir
            .types
            .get(smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0)
    }

    /// The types of what a container of type `ty` gives another it is merged
    /// into: an item, or the value under a key.
    fn items(&self, ty: TypeId) -> Vec<TypeId> {
        match self.past_optional(ty) {
            Some(Type::List(item) | Type::Set(item)) => vec![*item],
            Some(Type::Dict(_, value) | Type::JsMap(_, value)) => vec![*value],
            _ => self.parts(ty),
        }
    }

    /// The type of what the container `ty` holds, for a list or a set.
    fn element(&self, ty: TypeId) -> Option<TypeId> {
        match self.past_optional(ty) {
            Some(Type::List(item) | Type::Set(item)) => Some(*item),
            _ => None,
        }
    }

    /// Whether `null` stored at `ty` reads back as `undefined`: an optional
    /// `T` whose one absent value is `undefined`. The erased function keeps the
    /// two apart.
    fn loses_null(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Optional(inner, Absence::Undefined))
                if matches!(self.mir.types.get(*inner), Some(Type::TypeParam { name }) if self.lifted.contains(name))
        )
    }
}

/// Where an erased value goes.
#[derive(Clone, Copy)]
enum Slot {
    /// Where any value goes.
    Any,
    /// A slot that has a type.
    At {
        /// The type.
        ty: TypeId,
        /// Whether the value becomes a part of what is there.
        part: bool,
        /// Whether it is a parameter of a call that gives its callee's type
        /// parameters erased.
        unpinned: bool,
    },
}

impl Slot {
    /// The slot of type `ty`, of the caller's own scope, that `source` goes to.
    const fn of(ty: TypeId, source: Source) -> Self {
        Self::At {
            ty,
            part: source.part,
            unpinned: false,
        }
    }
}

/// How the locals of one body are defined and read.
#[derive(Default)]
struct BodyFacts {
    /// Each local the body defines, and whether every definition makes a new
    /// list or object.
    fresh: HashMap<LocalId, bool>,
    /// How often each local is read whole.
    whole_reads: HashMap<LocalId, usize>,
    /// Locals whose container something can keep, change or compare, not only
    /// copy or measure: read whole there, written into, captured, or given to
    /// another local of this kind.
    handed_on: HashSet<LocalId>,
    /// Each local given to another as it is, with that other one.
    renamed: Vec<(LocalId, LocalId)>,
    /// The pairs of [`Self::renamed`] where only a position of a tuple is given.
    taken_apart: HashSet<(LocalId, LocalId)>,
    /// The values stored into each local by element, field or push.
    stored_into: HashMap<LocalId, Vec<LocalId>>,
}

impl BodyFacts {
    /// The facts of `blocks`, whose calls read the arguments `read_only`
    /// answers for and keep nothing of them. A local that holds what `is_whole`
    /// says is the same value whichever container it was read out of.
    fn of(
        blocks: &[BasicBlock],
        read_only: impl Fn(&Terminator, usize) -> bool,
        is_whole: impl Fn(LocalId) -> bool,
    ) -> Self {
        let mut facts = Self::default();
        for block in blocks {
            for statement in &block.statements {
                facts.add_statement(statement);
            }
            if let Some(terminator) = &block.terminator {
                facts.add_terminator(terminator, &read_only);
            }
        }
        facts.renamed.retain(|(given, name)| {
            !facts.taken_apart.contains(&(*given, *name)) || !is_whole(*name)
        });
        // Each round hands on at least one more local, or is the last.
        let mut grows = true;
        while grows {
            grows = false;
            for (given, name) in &facts.renamed {
                grows |= facts.handed_on.contains(name) && facts.handed_on.insert(*given);
            }
        }
        facts
    }

    /// Count one whole read of `local`, which `keeps` it or not.
    fn add_read(&mut self, local: LocalId, keeps: bool) {
        let count = self.whole_reads.entry(local).or_default();
        *count = count.saturating_add(1);
        if keeps {
            self.handed_on.insert(local);
        }
    }

    /// Add what `statement` defines, reads and stores.
    fn add_statement(&mut self, statement: &Statement) {
        let copies_only = matches!(statement, Statement::Assign { value, .. }
            if only_copies(value) || matches!(value, Rvalue::Use(_) | Rvalue::TupleIndex { .. }));
        if let Some(Rvalue::Closure { captures, .. }) = statement.value() {
            self.handed_on
                .extend(captures.iter().filter_map(Operand::local));
        }
        statement.reads(|read| {
            if let smelt_mir::Read::Operand(operand) = read
                && let Some(local) = operand.local()
            {
                self.add_read(local, !copies_only);
            }
        });
        match statement {
            Statement::Assign { dest, value } => {
                let entry = self.fresh.entry(*dest).or_insert(true);
                *entry &= makes_new(value);
                if let Rvalue::Use(operand) | Rvalue::TupleIndex { tuple: operand, .. } = value
                    && let Some(given) = operand.local()
                {
                    self.renamed.push((given, *dest));
                    if !matches!(value, Rvalue::Use(_)) {
                        self.taken_apart.insert((given, *dest));
                    }
                }
                if let Rvalue::ListPush { list, item } = value
                    && let (Some(base), Some(stored)) = (list.local(), item.local())
                {
                    self.stored_into.entry(base).or_default().push(stored);
                }
            }
            Statement::AssignPlace {
                place: Place::Local(dest),
                ..
            }
            | Statement::DictEntryUpdate { current: dest, .. } => {
                self.fresh.insert(*dest, false);
            }
            Statement::AssignPlace {
                place: Place::Index { base, .. } | Place::Field { base, .. },
                value,
            } => {
                self.handed_on.insert(*base);
                value.reads(|operand| {
                    if let Some(stored) = operand.local() {
                        self.stored_into.entry(*base).or_default().push(stored);
                    }
                });
            }
            // A global's cell is no local, and a fresh binding cell defines no
            // value.
            Statement::AssignPlace { .. } | Statement::StorageLive(_) => {}
        }
    }

    /// Add what `terminator` defines and reads.
    fn add_terminator(
        &mut self,
        terminator: &Terminator,
        read_only: &impl Fn(&Terminator, usize) -> bool,
    ) {
        // A branch reads only truthiness, and a callee that only reads an
        // argument keeps and changes nothing of it.
        let branches = matches!(
            terminator,
            Terminator::Switch { .. } | Terminator::Match { .. }
        );
        let args: &[Operand] = if let Terminator::Call { args, .. } = terminator {
            args
        } else {
            &[]
        };
        terminator.reads(|operand| {
            if let Some(local) = operand.local() {
                let read_only_argument = args
                    .iter()
                    .position(|arg| std::ptr::eq(arg, operand))
                    .is_some_and(|index| read_only(terminator, index));
                self.add_read(local, !branches && !read_only_argument);
            }
        });
        if let Some(dest) = terminator.defs() {
            self.fresh.insert(dest, false);
        }
    }

    /// Whether only this body ever names `list`: every buffer it holds was
    /// made here, it is read whole at most once (the use being judged), and so
    /// is every list stored into it. A copy of it at that one use cannot be
    /// told from the list itself.
    fn unshared(&self, list: LocalId, is_list: impl Fn(LocalId) -> bool) -> bool {
        let mut pending = vec![list];
        let mut visited = HashSet::new();
        while let Some(local) = pending.pop() {
            if !visited.insert(local) {
                continue;
            }
            if !self.fresh.get(&local).copied().unwrap_or(false)
                || self.whole_reads.get(&local).copied().unwrap_or(0) > 1
            {
                return false;
            }
            let stored = self.stored_into.get(&local).into_iter().flatten();
            pending.extend(stored.copied().filter(|element| is_list(*element)));
        }
        true
    }
}

/// Whether `value` only copies or measures the containers it reads, or tests
/// their presence or identity, which a copy with the same identity answers the
/// same.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "an operation that is not here may keep or change what it reads"
)]
fn only_copies(value: &Rvalue) -> bool {
    reads_in_place(value)
        || smelt_mir::rvalue_mints_fresh_list(value)
        || match value {
            Rvalue::Unary { op, .. } => *op == smelt_hir::UnaryOp::Not,
            Rvalue::Binary { op, .. } => crate::generic_inspection::is_equality(*op),
            _ => false,
        }
}

/// Whether the result of `value` is a new list, or the object of a `new`.
const fn makes_new(value: &Rvalue) -> bool {
    smelt_mir::rvalue_mints_fresh_list(value)
        || matches!(
            value,
            Rvalue::Construct { .. }
                | Rvalue::ConstructSpread { .. }
                | Rvalue::ConstructLike { .. }
                | Rvalue::HostConstruct { .. }
        )
}

/// Whether `value` reads the container it is given where it is, converting
/// nothing: a length, a name, a capture.
const fn reads_in_place(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::Len { .. }
            | Rvalue::IsEmpty { .. }
            | Rvalue::FunctionName { .. }
            | Rvalue::Closure { .. }
    )
}

/// One value that flows somewhere.
#[derive(Clone, Copy)]
struct Source {
    /// Its type.
    ty: TypeId,
    /// The local it is read from; `None` for a part of what that local holds.
    local: Option<LocalId>,
    /// Whether it becomes a part of the result rather than the result.
    part: bool,
}

impl Source {
    /// A value of type `ty` that is no local's own.
    const fn unnamed(ty: TypeId) -> Self {
        Self {
            ty,
            local: None,
            part: false,
        }
    }

    /// The same value, held by the result.
    const fn as_part(self) -> Self {
        Self { part: true, ..self }
    }
}

/// One body judged for its seams.
struct BodySeams<'a, 'mir> {
    /// Renders in the scope of the body.
    emitter: &'a FunctionEmitter<'mir>,
    /// What its types say.
    types: &'a SeamTypes<'a>,
    /// Which body it is.
    owner: BodyOwner,
    /// Its captured locals; none for a function's own body.
    captured: HashSet<LocalId>,
    /// How its locals are used.
    facts: BodyFacts,
}

impl<'a, 'mir> BodySeams<'a, 'mir> {
    /// The body `emitter` renders.
    fn of(
        emitter: &'a FunctionEmitter<'mir>,
        types: &'a SeamTypes<'a>,
        owner: BodyOwner,
        captured: HashSet<LocalId>,
    ) -> Self {
        let read_only = emitter.context.read_only_arguments(emitter.mir);
        let is_read_only = |terminator: &Terminator, index| {
            matches!(terminator, Terminator::Call { callee: Callee::Static(callee, _), args, .. }
                if read_only.argument_is_read_only(*callee, index, args.len()))
        };
        let is_whole = |local: LocalId| {
            let declared = emitter.function.locals.get(local.index());
            declared.is_some_and(|decl| !types.rebuilt_when_taken(decl.ty))
        };
        let facts = BodyFacts::of(&emitter.function.blocks, is_read_only, is_whole);
        Self {
            emitter,
            types,
            owner,
            captured,
            facts,
        }
    }

    /// Add every seam of the body to `found`.
    fn walk(&self, found: &mut Vec<TypeParamUse>) -> Result<(), EmitError> {
        for (block, content) in self.emitter.function.blocks.iter().enumerate() {
            let mut at = Site {
                types: self.types,
                place: UseSite {
                    owner: self.owner,
                    block,
                    statement: None,
                    operand: None,
                },
                found,
            };
            for (index, statement) in content.statements.iter().enumerate() {
                at.place.statement = Some(index);
                match statement {
                    Statement::Assign { dest, value } => self.assigned(*dest, value, &mut at),
                    Statement::AssignPlace { place, value } => {
                        self.placed(place, value, &mut at);
                    }
                    Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => {}
                }
            }
            at.place.statement = None;
            match &content.terminator {
                Some(Terminator::Return(operand))
                    if matches!(self.owner, BodyOwner::Function(_)) =>
                {
                    self.returned(operand, &mut at);
                }
                Some(Terminator::Call {
                    callee, args, dest, ..
                }) => self.called(callee, args, *dest, &mut at)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// The type of `local`.
    fn local_ty(&self, local: LocalId) -> Option<TypeId> {
        self.emitter
            .function
            .locals
            .get(local.index())
            .map(|decl| decl.ty)
    }

    /// `operand`, when it reads a whole local.
    fn source(&self, operand: &Operand) -> Option<Source> {
        let local = operand.local()?;
        Some(Source {
            ty: self.local_ty(local)?,
            local: Some(local),
            part: false,
        })
    }

    /// Whether only this body names the list in `local`.
    fn unshared(&self, local: Option<LocalId>) -> bool {
        local.is_some_and(|list| {
            self.facts.unshared(list, |element| {
                self.local_ty(element)
                    .is_some_and(|ty| self.types.is_list(ty))
            })
        })
    }

    /// The type `source` is built again at when it is taken at `slot`: a
    /// container of a lifted parameter, from an erased value somebody shares.
    fn rebuilt_at(&self, source: Source, slot: TypeId) -> Option<TypeId> {
        let erased = type_is_erased_whole(self.types.mir, source.ty)
            || (self.types.erased_list(source.ty) && !self.unshared(source.local));
        if !erased {
            return None;
        }
        if !source.part {
            return (self.types.rebuilt_when_taken(slot) && !self.types.same(source.ty, slot))
                .then_some(slot);
        }
        // One of several parts: it is at the one that takes it as it is.
        let parts = self.types.parts(slot);
        if parts
            .iter()
            .any(|part| self.types.same(source.ty, *part) || crosses_whole(self.types.mir, *part))
        {
            return None;
        }
        parts
            .into_iter()
            .find(|part| self.types.rebuilt_when_taken(*part))
    }

    /// The seams of `dest = value`.
    fn assigned(&self, dest: LocalId, value: &Rvalue, at: &mut Site<'_>) {
        let Some(dest_ty) = self.local_ty(dest) else {
            return;
        };
        if let Rvalue::Use(operand) = value {
            self.absences(operand, dest_ty, at);
        }
        if reads_in_place(value) {
            return;
        }
        self.callback_arguments(value, at);
        self.put_in(value, at);
        self.yielded(value, at);
        let erases = self.types.erases(dest_ty);
        // A copy only copied again or measured is never seen as a container of
        // its own.
        let kept = self.facts.handed_on.contains(&dest);
        for source in self.result_sources(value, dest_ty) {
            if erases {
                at.copied(
                    UseReason::CopiedIntoErased,
                    source,
                    Slot::of(dest_ty, source),
                );
            } else if kept && let Some(slot) = self.rebuilt_at(source, dest_ty) {
                at.rebuilt(slot, source);
            }
        }
    }

    /// The seams of `value` putting what it is given into the container it
    /// works on (`kept.push(items)`).
    fn put_in(&self, value: &Rvalue, at: &mut Site<'_>) {
        let used = ItemUse::of(value);
        let Some(container) = used.on.and_then(|operand| self.read_ty(operand)) else {
            return;
        };
        if let Some(list) = used.on.and_then(Operand::local) {
            for given in used
                .stores
                .iter()
                .filter_map(|operand| self.emitter.operand_ty(operand).ok())
            {
                self.filled(list, given, at);
            }
            for merged in used
                .merges
                .iter()
                .filter_map(|operand| self.read_ty(operand))
            {
                for given in self.types.items(merged) {
                    self.filled(list, given, at);
                }
            }
        }
        for operand in used.stores {
            if let Some(source) = self.source(operand) {
                self.stored(source.as_part(), container, at);
            }
        }
        for source in used
            .merges
            .into_iter()
            .filter_map(|operand| self.source(operand))
        {
            for item in self.types.items(source.ty) {
                self.stored(Source::unnamed(item).as_part(), container, at);
            }
        }
    }

    /// The seam of putting a value of type `given` into the erased list `list`,
    /// where that is a list of a type parameter under another name: no
    /// `SmeltList<T>` holds it, and the body may read it back out of there.
    fn filled(&self, list: LocalId, given: TypeId, at: &mut Site<'_>) {
        if !self
            .local_ty(list)
            .is_some_and(|ty| self.types.erased_list(ty))
        {
            return;
        }
        let mut names = vec![list];
        let mut seen = HashSet::from([list]);
        while let Some(name) = names.pop() {
            let item = self.local_ty(name).and_then(|ty| self.types.element(ty));
            if let Some(item) = item
                && !self.types.same(given, item)
                && !self
                    .local_ty(name)
                    .is_some_and(|ty| self.types.erased_list(ty))
            {
                at.mentioned(UseReason::FilledFromAnotherType, item, Some(name));
            }
            let behind = self.facts.renamed.iter().filter(|(_, to)| *to == name);
            names.extend(behind.filter_map(|(from, _)| seen.insert(*from).then_some(*from)));
        }
    }

    /// The seam of a `yield`: the value goes out at the type the generator
    /// yields.
    fn yielded(&self, value: &Rvalue, at: &mut Site<'_>) {
        if let Rvalue::GeneratorYield { value: given, .. } = value
            && let Ok(slot) = self.emitter.body_yield_ty()
            && let Some(source) = self.source(given)
        {
            self.stored(source, slot, at);
        }
    }

    /// The seams of `place = value`, for a place that is no local of its own.
    fn placed(&self, place: &Place, value: &Rvalue, at: &mut Site<'_>) {
        let locals = &self.emitter.function.locals;
        let Some(slot) = crate::place_types::place_ty(self.types.mir, locals, place) else {
            return;
        };
        if let Rvalue::Use(operand) = value {
            self.absences(operand, slot, at);
        }
        if reads_in_place(value) {
            return;
        }
        self.callback_arguments(value, at);
        self.put_in(value, at);
        self.yielded(value, at);
        if let Place::Index { base, .. } = place
            && let Rvalue::Use(operand) = value
            && let Ok(given) = self.emitter.operand_ty(operand)
        {
            self.filled(*base, given, at);
        }
        for source in self.result_sources(value, slot) {
            self.stored(source, slot, at);
        }
    }

    /// The seams of storing `source` at `slot`, or in it. A list only this body
    /// names is the same list as its copy.
    fn stored(&self, source: Source, slot: TypeId, at: &mut Site<'_>) {
        if self.types.erases(slot) {
            if !self.unshared(source.local) {
                at.copied(UseReason::CopiedIntoErased, source, Slot::of(slot, source));
            }
        } else if let Some(rebuilt) = self.rebuilt_at(source, slot) {
            at.rebuilt(rebuilt, source);
        }
    }

    /// The type of what `operand` reads.
    fn read_ty(&self, operand: &Operand) -> Option<TypeId> {
        crate::place_types::operand_ty(self.types.mir, &self.emitter.function.locals, operand)
    }

    /// The absent values `operand` loses at `dest_ty`.
    fn absences(&self, operand: &Operand, dest_ty: TypeId, at: &mut Site<'_>) {
        // Python has the one absent value.
        let one_absence = self.emitter.function.language == smelt_hir::Language::Python;
        if matches!(operand, Operand::Const(Constant::None))
            && !one_absence
            && self.types.loses_null(dest_ty)
        {
            at.mentioned(UseReason::OtherAbsence, dest_ty, None);
        }
        // A captured variable the closure fills itself keeps what an earlier
        // call stored, which no path of this one shows: the assertion is what
        // the source knows, as for a value of any concrete type.
        let kept_between_calls = |local: LocalId| {
            self.captured.contains(&local) && self.facts.fresh.contains_key(&local)
        };
        // Where Python takes an optional as a `T`, its checker proved a value.
        let asserted = |local: LocalId| {
            !one_absence
                && !kept_between_calls(local)
                && self
                    .emitter
                    .context
                    .asserts_optional(self.emitter.mir, self.owner, local)
        };
        if let Some(Source {
            ty: source, local, ..
        }) = self.source(operand)
            && matches!(self.types.mir.types.get(source), Some(Type::Optional(inner, _)) if *inner == dest_ty)
            && matches!(
                self.types.mir.types.get(dest_ty),
                Some(Type::TypeParam { .. })
            )
            && self.types.mentions_own(dest_ty)
            && local.is_none_or(asserted)
        {
            at.mentioned(UseReason::AssertedPresent, dest_ty, local);
        }
    }

    /// The values the result of `value`, a `dest_ty`, is or holds.
    ///
    /// An operation that calls a function evaluates to that function's answer
    /// and to what it passes through, never to the arguments it hands over. A
    /// list the operation makes itself is its own, so what it was made FROM
    /// counts by its elements.
    fn result_sources(&self, value: &Rvalue, dest_ty: TypeId) -> Vec<Source> {
        // A push gives the new length; what it stores is judged by `put_in`. A
        // `yield` gives what the caller sends back; what goes out is judged by
        // `yielded`.
        if matches!(
            value,
            Rvalue::ListPush { .. } | Rvalue::GeneratorYield { delegate: None, .. }
        ) {
            return Vec::new();
        }
        let elements = |operand: &Operand| {
            let source = self.source(operand)?;
            let part = self.types.element(source.ty).map(Source::unnamed);
            Some(part.unwrap_or(source).as_part())
        };
        let stored = smelt_mir::list_escape::rvalue_stored_operands(value);
        let passed = smelt_mir::list_escape::rvalue_passed_through_operands(value);
        let called = smelt_mir::list_escape::rvalue_called_operands(value);
        let mut sources: Vec<Source> = stored
            .iter()
            .filter_map(|operand| self.source(operand).map(Source::as_part))
            .chain(passed.iter().filter_map(|operand| self.source(operand)))
            .collect();
        if !called.is_empty() {
            sources.extend(called.into_iter().filter_map(|operand| {
                let source = self.source(operand)?;
                match self.types.past_optional(source.ty) {
                    Some(Type::Function(function)) => Some(self.answer(value, function.return_ty)),
                    Some(Type::Unknown) if is_callee(value, operand) => Some(source),
                    _ if is_callee(value, operand) || answers_only(value) => None,
                    _ => elements(operand),
                }
            }));
            return sources;
        }
        let kept: Vec<&Operand> = stored.into_iter().chain(passed).collect();
        let fresh = smelt_mir::rvalue_mints_fresh_list(value);
        value.reads(|operand| {
            if kept.iter().any(|known| std::ptr::eq(*known, operand)) {
                return;
            }
            sources.extend(if fresh {
                elements(operand)
            } else {
                self.source(operand)
                    .map(|source| self.read_out(source, dest_ty))
            });
        });
        sources
    }

    /// What a function answered `value`: the result, or an element of it for a
    /// list made of the answers.
    fn answer(&self, value: &Rvalue, ty: TypeId) -> Source {
        let source = Source::unnamed(ty);
        if matches!(value, Rvalue::ListCallback { .. }) {
            return source.as_part();
        }
        source
    }

    /// What an operation whose result is a `dest_ty` takes from `source`: what
    /// `source` holds, when that is what the result is.
    fn read_out(&self, source: Source, dest_ty: TypeId) -> Source {
        self.types
            .parts(source.ty)
            .into_iter()
            .find(|part| self.types.same(*part, dest_ty))
            .map_or(source, Source::unnamed)
    }

    /// The seams of the arguments `value` hands to a function value.
    fn callback_arguments(&self, value: &Rvalue, at: &mut Site<'_>) {
        if let Rvalue::ClosureCall { callee, args } = value {
            self.function_value_arguments(callee, args, at);
        }
        // The callback of a list takes an element, and the list itself last.
        if let Rvalue::ListCallback { list, callback, .. } = value
            && let Some(all) = self.source(list)
            && let Some(function) = self.source(callback)
            && let Some(Type::Function(signature)) = self.types.past_optional(function.ty)
        {
            let element = self.types.element(all.ty).map(Source::unnamed);
            for (position, param) in signature.params.iter().enumerate() {
                let given = if position == 0 {
                    element
                } else {
                    self.types.is_list(*param).then_some(all)
                };
                if let Some(source) = given {
                    self.handed_over(source, *param, at);
                }
            }
        }
    }

    /// The seams of `args` handed to the function value `callee`.
    fn function_value_arguments(&self, callee: &Operand, args: &[Operand], at: &mut Site<'_>) {
        let Some(Type::Function(signature)) = self
            .source(callee)
            .and_then(|function| self.types.past_optional(function.ty))
        else {
            return;
        };
        for (arg, param) in args.iter().zip(&signature.params) {
            let Some(source) = self.source(arg) else {
                continue;
            };
            self.handed_over(source, *param, at);
        }
    }

    /// The seams of handing `source` to a parameter of type `param` of a
    /// function value.
    fn handed_over(&self, source: Source, param: TypeId, at: &mut Site<'_>) {
        if self.types.erases(param) {
            at.copied(
                UseReason::CopiedIntoArgument,
                source,
                Slot::of(param, source),
            );
        }
        if let Some(slot) = self.rebuilt_at(source, param) {
            at.rebuilt(slot, source);
        }
    }

    /// The seams of returning `operand`.
    fn returned(&self, operand: &Operand, at: &mut Site<'_>) {
        let return_ty = self.emitter.body_return_ty();
        let python = self.emitter.function.language == smelt_hir::Language::Python;
        if matches!(operand, Operand::Const(Constant::None))
            && !python
            && self.types.loses_null(return_ty)
        {
            at.mentioned(UseReason::OtherAbsence, return_ty, None);
        }
        let Some(source) = self.source(operand) else {
            return;
        };
        if self.types.same(source.ty, return_ty) {
            return;
        }
        // A `T` the return type mentions only where no Rust type reads it
        // leaves a type that renders erased at every instantiation.
        let reaches_own = self
            .types
            .lifted
            .iter()
            .any(|name| self.emitter.type_param_reaches_rust(return_ty, *name));
        if !reaches_own && (self.types.mentions_own(return_ty) || self.types.erases(return_ty)) {
            at.copied(
                UseReason::CopiedIntoErased,
                source,
                Slot::of(return_ty, source),
            );
        }
        // The caller no longer shares a rebuilt container with whatever else
        // holds it.
        if reaches_own
            && self.types.rebuilt_when_taken(return_ty)
            && self.types.holds_erased(source.ty)
            && !self.unshared(source.local)
        {
            at.rebuilt(return_ty, source);
        }
    }

    /// The seams of a call.
    fn called(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest: LocalId,
        at: &mut Site<'_>,
    ) -> Result<(), EmitError> {
        match callee {
            Callee::Op(op, _) => self.assigned(dest, op, at),
            Callee::Indirect(function) => self.function_value_arguments(function, args, at),
            Callee::Static(..) => {
                if let Some(call) =
                    self.emitter
                        .static_call_of(callee, args, self.local_ty(dest))?
                {
                    self.static_arguments(call, dest, at)?;
                }
            }
            Callee::Builtin(_) | Callee::BaseInit(_) => {}
        }
        Ok(())
    }

    /// The seams of the arguments of `call`, as each one crosses.
    fn static_arguments(
        &self,
        call: StaticCall<'_>,
        dest: LocalId,
        at: &mut Site<'_>,
    ) -> Result<(), EmitError> {
        let concerned = |arg: &Operand| {
            self.source(arg).is_some_and(|source| {
                self.types.mentions_own(source.ty)
                    || self.types.erased_list(source.ty)
                    || self.types.spells_own_arguments(source.ty)
            })
        };
        if !call.args.iter().any(concerned) {
            return Ok(());
        }
        let pinned = self.emitter.call_monomorphization(call)?.is_some()
            || self.emitter.builds_typed_instance(call);
        let kinds = self.emitter.call_arguments(call)?.kinds;
        let written_back = self.emitter.written_back_arguments(call)?;
        // A method's receiver is its first argument and crosses on its own.
        let receivers = call.args.len().saturating_sub(kinds.len());
        let read_only = self.emitter.context.read_only_arguments(self.types.mir);
        let count = call.args.len();
        let crossing = call.args.iter().enumerate().skip(receivers).zip(&kinds);
        for ((index, arg), kind) in crossing {
            let Some(source) = self.source(arg) else {
                continue;
            };
            if let Some(slot) = caller_side_slot(kind)
                && let Some(part) = self.rebuilt_at(source, slot)
            {
                at.rebuilt(part, source);
            }
            if !self.argument_erases(call.function, index, kind, pinned) {
                continue;
            }
            at.gathered(source);
            let callee = call.function.id;
            let unobservable = self.unshared(source.local)
                || (written_back.contains(&index)
                    && !read_only.argument_is_published(callee, index, count))
                || read_only.argument_is_read_only(callee, index, count)
                || (read_only.argument_only_returned_unmutated(callee, index, count)
                    && !self.facts.handed_on.contains(&dest));
            if !unobservable {
                let slot = argument_slot(call.function, index, kind, pinned);
                at.copied(UseReason::CopiedIntoArgument, source, slot);
            }
        }
        Ok(())
    }

    /// Whether an argument that crosses as `kind`, the `index`-th of a call of
    /// `callee`, is erased on the way. `pinned` says whether the call gives the
    /// callee's type parameters; one that does not instantiates them erased.
    fn argument_erases(
        &self,
        callee: &MirFunction,
        index: usize,
        kind: &StaticArgumentKind,
        pinned: bool,
    ) -> bool {
        let declared = callee
            .params
            .get(index)
            .and_then(|param| callee.locals.get(param.index()))
            .map(|decl| decl.ty);
        let slot_erases = |ty: TypeId| {
            if pinned {
                return self.types.erases(ty);
            }
            type_mentions_unknown(self.types.mir, ty)
                || callee
                    .type_params
                    .iter()
                    .any(|param| type_param_occurs(self.types.mir, ty, param.name))
        };
        match kind {
            StaticArgumentKind::Erased | StaticArgumentKind::ErasedCopy { .. } => true,
            StaticArgumentKind::AtType(slot)
            | StaticArgumentKind::Coerced { target_ty: slot }
            | StaticArgumentKind::ErasedFunctionDefault { target_ty: slot }
            | StaticArgumentKind::MutableReference {
                substituted_target_ty: slot,
                ..
            } => {
                // A constructor's slot is spelled at the instance built, which
                // may hold erased what its class declares as a parameter.
                slot_erases(if pinned {
                    *slot
                } else {
                    declared.unwrap_or(*slot)
                }) || type_mentions_unknown(self.types.mir, *slot)
            }
            StaticArgumentKind::GenericUnion { .. } => !pinned,
            // Passed as it stands, or a function that is only called.
            StaticArgumentKind::Surplus
            | StaticArgumentKind::CalleeGeneric { .. }
            | StaticArgumentKind::BorrowedCallback { .. }
            | StaticArgumentKind::MemberCallback { .. }
            | StaticArgumentKind::OwnedGenericCallback { .. }
            | StaticArgumentKind::MonomorphizingPassthrough { .. }
            | StaticArgumentKind::ClassCallback { .. }
            | StaticArgumentKind::AsIs => false,
        }
    }
}

/// Where the `index`-th argument of a call of `callee`, which crosses as `kind`
/// and is erased on the way ([`BodySeams::argument_erases`]), goes.
fn argument_slot(
    callee: &MirFunction,
    index: usize,
    kind: &StaticArgumentKind,
    pinned: bool,
) -> Slot {
    let declared = callee
        .params
        .get(index)
        .and_then(|param| callee.locals.get(param.index()))
        .map(|decl| decl.ty);
    let own = if let StaticArgumentKind::AtType(slot)
    | StaticArgumentKind::Coerced { target_ty: slot }
    | StaticArgumentKind::MutableReference {
        substituted_target_ty: slot,
        ..
    } = kind
    {
        Some(*slot)
    } else {
        None
    };
    match (own, declared) {
        (Some(ty), _) if pinned => Slot::At {
            ty,
            part: false,
            unpinned: false,
        },
        (Some(_), Some(ty)) => Slot::At {
            ty,
            part: false,
            unpinned: true,
        },
        _ => Slot::Any,
    }
}

/// The type an argument is converted to, spelled in the caller's scope.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other kind passes the argument at a type of the callee's, or as it is"
)]
const fn caller_side_slot(kind: &StaticArgumentKind) -> Option<TypeId> {
    match kind {
        StaticArgumentKind::AtType(slot)
        | StaticArgumentKind::MutableReference {
            substituted_target_ty: slot,
            caller_side: true,
        } => Some(*slot),
        _ => None,
    }
}

/// Whether `operand` is the function `value` calls.
fn is_callee(value: &Rvalue, operand: &Operand) -> bool {
    matches!(value,
        Rvalue::ClosureCall { callee, .. }
        | Rvalue::ClosureCallSpread { callee, .. }
        | Rvalue::ClosureCallRest { callee, .. }
        if std::ptr::eq(callee, operand))
}

/// Whether the result of `value` is what a function answered, and holds
/// nothing of the arguments.
const fn answers_only(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::ClosureCall { .. }
            | Rvalue::ClosureCallSpread { .. }
            | Rvalue::ClosureCallRest { .. }
            | Rvalue::ErasedFunctionMethodCall { .. }
            | Rvalue::ListCallback {
                op: smelt_hir::ListCallbackOp::Map | smelt_hir::ListCallbackOp::FlatMap,
                ..
            }
    )
}

/// Records the seams of one statement or terminator.
struct Site<'a> {
    /// What the function's types say.
    types: &'a SeamTypes<'a>,
    /// Where it is; the operand is filled in for each entry.
    place: UseSite,
    /// The entries found so far.
    found: &'a mut Vec<TypeParamUse>,
}

impl Site<'_> {
    /// Add `reason` for every parameter whose container erasing `source`
    /// into `slot` copies.
    fn copied(&mut self, reason: UseReason, source: Source, slot: Slot) {
        self.gathered(source);
        let types = self.types;
        self.add(reason, source.local, |name| {
            types.copied_at(source.ty, name, slot)
        });
    }

    /// Add every parameter that is the argument list of a function in `source`,
    /// which is erased.
    fn gathered(&mut self, source: Source) {
        let types = self.types;
        self.add(UseReason::ArgumentList, source.local, |name| {
            types.takes_as_arguments(source.ty, name)
        });
    }

    /// Add that `source` is built again as the container `slot` is.
    fn rebuilt(&mut self, slot: TypeId, source: Source) {
        let types = self.types;
        self.add(UseReason::RebuiltFromErased, source.local, |name| {
            types.taking_rebuilds(slot, name)
        });
    }

    /// Add `reason` for each parameter `ty` holds, read from `operand`.
    fn mentioned(&mut self, reason: UseReason, ty: TypeId, operand: Option<LocalId>) {
        let types = self.types;
        self.add(reason, operand, |name| {
            type_param_occurs(types.mir, ty, name)
        });
    }

    /// Add `reason` for every lifted parameter `concerns` holds of, read from
    /// `operand`.
    fn add(
        &mut self,
        reason: UseReason,
        operand: Option<LocalId>,
        concerns: impl Fn(Symbol) -> bool,
    ) {
        let site = UseSite {
            operand,
            ..self.place
        };
        self.found.extend(
            self.types
                .lifted
                .iter()
                .copied()
                .filter(|name| concerns(*name))
                .map(|param| TypeParamUse {
                    param,
                    site: Some(site),
                    reason,
                }),
        );
    }
}
