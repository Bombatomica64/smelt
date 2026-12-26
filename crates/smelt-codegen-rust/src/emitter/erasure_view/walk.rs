//! From an erased place back to the first one that lost the type.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use smelt_hir::{ErasureClass, ErasureReason, ErasureRecord, Span, Symbol, Type, TypeId};
use smelt_mir::{
    BodyOwner, Callee, ClosureId, FuncId, LocalId, LocalKind, MirFunction, Operand, Place, Rvalue,
    Statement, Terminator,
};

use super::records::{Declared, Named, Records};
use super::slot::{Loss, Slot, Slots, body_span};
use super::{LossStage, Origin};
use crate::emitter::call_attribution::{CauseStage, variant_name};
use crate::generic_bindings::type_param_occurs;

/// What gives a local its value.
#[derive(Clone, Copy)]
enum Definition<'mir> {
    /// An assignment.
    Value(&'mir Rvalue),
    /// The result of a call.
    Call(&'mir Callee, &'mir [Operand]),
    /// The result of an await.
    Await(&'mir Operand),
    /// A caught exception.
    Caught,
}

/// What an erased place comes from.
#[derive(Clone)]
pub(super) enum Expansion {
    /// The type is lost here.
    Lost(usize),
    /// It was lost before, at the first of these that leads to an origin.
    From {
        /// The erased places it is made from.
        sources: Rc<[Slot]>,
        /// The origin when they only lead back to each other.
        otherwise: usize,
    },
}

/// An origin, and the places between a use and it, nearest first.
pub(super) type Trace = (usize, Vec<String>);

/// What makes two losses one origin.
#[derive(Clone, PartialEq, Eq, Hash)]
enum OriginKey {
    /// A recorded decision: where, why, its detail, and whether it is only the
    /// nearest one.
    Record(Span, ErasureReason, String, bool),
    /// A value of this type, or this member of it, read at an erased type.
    Retyped(TypeId, Option<Symbol>),
    /// A dynamic type the source spells.
    Spelled(Span, ErasureReason),
    /// A type parameter of a function that is no Rust generic.
    Parameter(FuncId, Symbol),
    /// A type parameter of a nested function.
    Nested(BodyOwner, Symbol),
    /// A type the backend cannot spell, wherever it is used.
    Type(Loss),
    /// A declaration or expression, by where it is and what was decided there.
    /// One inlined into several bodies is one.
    Place(Option<Span>, String),
}

/// The search for origins over one program.
pub(super) struct Walk<'run> {
    /// The places.
    pub(super) slots: Slots<'run>,
    /// The recorded decisions.
    pub(super) records: Records<'run>,
    /// What gives each local its value.
    definitions: HashMap<(BodyOwner, LocalId), Vec<Definition<'run>>>,
    /// The places the value of each local is handed to.
    consumers: HashMap<(BodyOwner, LocalId), Vec<Slot>>,
    /// The body and local each closure is created in.
    creators: HashMap<ClosureId, (BodyOwner, LocalId)>,
    /// What is stored in each field and module variable, with the body storing it.
    stores: HashMap<Slot, Vec<(BodyOwner, &'run Operand)>>,
    /// The calls of each function: the calling body and the arguments.
    callers: HashMap<FuncId, Vec<(BodyOwner, &'run [Operand])>>,
    /// Places already expanded.
    expanded: HashMap<Slot, Expansion>,
    /// Places already traced.
    traced: HashMap<Slot, Trace>,
    /// The origins found.
    origins: Vec<Origin>,
    /// Their positions.
    known: HashMap<OriginKey, usize>,
}

impl<'run> Walk<'run> {
    /// Index the data flow of the program of `slots`.
    pub(super) fn new(slots: Slots<'run>, records: Records<'run>) -> Self {
        let mut walk = Self {
            slots,
            records,
            definitions: HashMap::new(),
            consumers: HashMap::new(),
            creators: HashMap::new(),
            stores: HashMap::new(),
            callers: HashMap::new(),
            expanded: HashMap::new(),
            traced: HashMap::new(),
            origins: Vec::new(),
            known: HashMap::new(),
        };
        let mir = walk.slots.mir;
        for body in mir.bodies() {
            for block in body.blocks {
                for statement in &block.statements {
                    walk.index_statement(body.owner, statement);
                }
                if let Some(terminator) = &block.terminator {
                    walk.index_terminator(body.owner, terminator);
                }
            }
        }
        walk
    }

    /// The origins found, and the decisions that are none of the origins in
    /// `used`.
    pub(super) fn finish(self, used: &HashSet<usize>) -> (Vec<Origin>, Vec<ErasureRecord>) {
        let reached = self
            .known
            .iter()
            .filter(|(_, origin)| used.contains(origin))
            .filter_map(|(key, _)| match key {
                OriginKey::Record(span, reason, detail, _) => {
                    Some((*span, *reason, detail.as_str()))
                }
                OriginKey::Parameter(..)
                | OriginKey::Nested(..)
                | OriginKey::Type(_)
                | OriginKey::Spelled(..)
                | OriginKey::Retyped(..)
                | OriginKey::Place(..) => None,
            })
            .collect();
        let unreached = self.records.unreached(&reached);
        (self.origins, unreached)
    }

    /// Note that `value` is what `local` holds.
    fn define(&mut self, owner: BodyOwner, local: LocalId, value: Definition<'run>) {
        self.definitions
            .entry((owner, local))
            .or_default()
            .push(value);
    }

    /// Note that `operand` is handed to `slot`.
    fn hand(&mut self, owner: BodyOwner, operand: &Operand, slot: Slot) {
        if let Some(local) = operand.local() {
            self.consumers.entry((owner, local)).or_default().push(slot);
        }
    }

    /// Note that `operand` is stored in `slot`.
    fn store(&mut self, owner: BodyOwner, operand: &'run Operand, slot: Slot) {
        self.hand(owner, operand, slot);
        self.stores.entry(slot).or_default().push((owner, operand));
    }

    /// Index one statement.
    fn index_statement(&mut self, owner: BodyOwner, statement: &'run Statement) {
        match statement {
            Statement::Assign { dest, value } => {
                self.define(owner, *dest, Definition::Value(value));
                self.index_value(owner, value, Some(*dest));
            }
            Statement::AssignPlace { place, value } => {
                if let (Some(slot), Rvalue::Use(operand)) = (self.stored_slot(owner, place), value)
                {
                    self.store(owner, operand, slot);
                }
                self.index_value(owner, value, None);
            }
            Statement::DictEntryUpdate { value, .. } => self.index_value(owner, value, None),
            Statement::StorageLive(_) => {}
        }
    }

    /// Index what an rvalue assigned to `dest` does with its operands.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "recognises the rvalues that matter here; every other one only computes"
    )]
    fn index_value(&mut self, owner: BodyOwner, value: &'run Rvalue, dest: Option<LocalId>) {
        match value {
            Rvalue::Closure { id, .. } => {
                if let Some(local) = dest {
                    self.creators.insert(*id, (owner, local));
                }
                return;
            }
            Rvalue::GlobalSet {
                global,
                value: stored,
            } => {
                self.store(owner, stored, Slot::Global(*global));
            }
            Rvalue::Struct { class, fields } => {
                for (field, operand) in fields {
                    self.store(owner, operand, Slot::Field(*class, *field));
                }
            }
            _ => {}
        }
        // A callback is given what the other operands of its operation hold,
        // and gives what the result holds.
        let mut locals = Vec::new();
        value.reads(|operand| locals.extend(operand.local()));
        for local in &locals {
            let handed_to = self.consumers.entry((owner, *local)).or_default();
            handed_to.extend(
                locals
                    .iter()
                    .filter(|other| *other != local)
                    .chain(dest.as_ref())
                    .map(|other| Slot::Local(owner, *other)),
            );
        }
    }

    /// Index a terminator.
    fn index_terminator(&mut self, owner: BodyOwner, terminator: &'run Terminator) {
        match terminator {
            Terminator::Call {
                callee,
                args,
                dest,
                unwind,
                ..
            } => {
                self.define(owner, *dest, Definition::Call(callee, args));
                self.index_call(owner, callee, args, *dest);
                self.index_handler(owner, unwind.and_then(|handler| handler.exception_local));
            }
            Terminator::Await {
                future,
                dest,
                unwind,
                ..
            } => {
                self.define(owner, *dest, Definition::Await(future));
                self.index_handler(owner, unwind.and_then(|handler| handler.exception_local));
            }
            Terminator::Return(operand) => self.store(owner, operand, Slot::Return(owner)),
            Terminator::Goto(_)
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Throw(_) => {}
        }
    }

    /// Note the local a handler binds what it catches to.
    fn index_handler(&mut self, owner: BodyOwner, caught: Option<LocalId>) {
        if let Some(local) = caught {
            self.define(owner, local, Definition::Caught);
        }
    }

    /// Index what a call does with its arguments.
    fn index_call(
        &mut self,
        owner: BodyOwner,
        callee: &'run Callee,
        args: &'run [Operand],
        dest: LocalId,
    ) {
        match callee {
            Callee::Static(function, _) | Callee::BaseInit(function) => {
                self.callers
                    .entry(*function)
                    .or_default()
                    .push((owner, args));
                let params = self
                    .slots
                    .mir
                    .function(*function)
                    .map_or(&[][..], |found| found.params.as_slice());
                for (argument, param) in args.iter().zip(params) {
                    let slot = Slot::Local(BodyOwner::Function(*function), *param);
                    self.hand(owner, argument, slot);
                }
                // A callback of a generic function is given what the other
                // arguments put there.
                for argument in args {
                    for other in args.iter().filter(|other| *other != argument) {
                        if let Some(local) = other.local() {
                            self.hand(owner, argument, Slot::Local(owner, local));
                        }
                    }
                }
            }
            Callee::Op(value, _) => self.index_value(owner, value, Some(dest)),
            Callee::Indirect(value) => {
                if let Some(local) = value.local() {
                    for argument in args {
                        self.hand(owner, argument, Slot::Local(owner, local));
                    }
                }
            }
            Callee::Builtin(_) => {}
        }
    }

    /// The field or module variable a store to `place` writes.
    pub(super) fn stored_slot(&self, owner: BodyOwner, place: &Place) -> Option<Slot> {
        match place {
            Place::Field { base, field } => self.field_of(owner, *base, *field),
            Place::Global { base, .. } => Some(Slot::Global(*base)),
            Place::Local(_) | Place::Index { .. } => None,
        }
    }

    /// The declared field a projection of the local `base` reads or writes.
    fn field_of(&self, owner: BodyOwner, base: LocalId, field: Symbol) -> Option<Slot> {
        let ty = self.slots.ty(Slot::Local(owner, base))?;
        self.slots.member(ty, field)
    }

    /// The erased places `operand` of the body `owner` reads.
    fn sources_of(&self, owner: BodyOwner, operand: &Operand) -> Vec<Slot> {
        operand
            .place()
            .map_or_else(Vec::new, |place| self.sources_of_place(owner, place))
    }

    /// The erased places a read of `place` reads.
    pub(super) fn sources_of_place(&self, owner: BodyOwner, place: &Place) -> Vec<Slot> {
        let read = match place {
            Place::Local(local) => vec![Slot::Local(owner, *local)],
            Place::Field { base, field } => self
                .field_of(owner, *base, *field)
                .into_iter()
                .chain([Slot::Local(owner, *base)])
                .collect(),
            Place::Index { base, .. } => vec![Slot::Local(owner, *base)],
            Place::Global { base, .. } => vec![Slot::Global(*base)],
        };
        self.erased(read)
    }

    /// Those of `slots` whose type is erased.
    fn erased(&self, slots: impl IntoIterator<Item = Slot>) -> Vec<Slot> {
        slots
            .into_iter()
            .filter(|slot| self.slots.loss(*slot).is_some())
            .collect()
    }

    /// The erased places the result of `value` comes from.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "recognises the rvalues that matter here; every other one only computes"
    )]
    fn sources_of_value(&self, owner: BodyOwner, value: &Rvalue) -> Vec<Slot> {
        let mut found = match value {
            Rvalue::GlobalGet { global } => self.erased([Slot::Global(*global)]),
            Rvalue::Closure { id, .. } => {
                let body = BodyOwner::Closure(*id);
                let params = self
                    .slots
                    .mir
                    .closure(*id)
                    .map_or(&[][..], |closure| closure.params.as_slice());
                self.erased(
                    params
                        .iter()
                        .map(|param| Slot::Local(body, *param))
                        .chain([Slot::Return(body)]),
                )
            }
            Rvalue::OptionalField { receiver, field } => {
                self.erased(self.member_of(owner, receiver, *field))
            }
            Rvalue::BoundField { bound, field, .. } => self.erased([Slot::Field(*bound, *field)]),
            Rvalue::UnionMethod {
                receiver, method, ..
            }
            | Rvalue::BoundMethod {
                receiver, method, ..
            }
            | Rvalue::OptionalMethod {
                receiver, method, ..
            } => self.erased(self.method_results(owner, receiver, *method)),
            _ => Vec::new(),
        };
        if !matches!(value, Rvalue::Closure { .. }) {
            value.reads(|operand| found.extend(self.sources_of(owner, operand)));
        }
        found
    }

    /// The declared field `field` of the value of `receiver`.
    fn member_of(&self, owner: BodyOwner, receiver: &Operand, field: Symbol) -> Option<Slot> {
        let ty = self.slots.operand_ty(owner, receiver)?;
        self.slots.member(ty, field)
    }

    /// What the methods `method` of the classes `receiver` can be return.
    fn method_results(&self, owner: BodyOwner, receiver: &Operand, method: Symbol) -> Vec<Slot> {
        let mir = self.slots.mir;
        let Some(ty) = receiver
            .local()
            .and_then(|local| self.slots.ty(Slot::Local(owner, local)))
        else {
            return Vec::new();
        };
        let mut classes = Vec::new();
        let mut pending = vec![ty];
        while let Some(found) = pending.pop() {
            match mir.types.get(found) {
                Some(Type::Class { name, .. }) => classes.push(*name),
                Some(Type::Optional(inner, _)) => pending.push(*inner),
                Some(Type::Union(arms)) => pending.extend(arms),
                _ => {}
            }
        }
        classes
            .iter()
            .filter_map(|class| crate::classes::find_class(mir, *class))
            .flat_map(|class| &class.methods)
            .filter(|id| mir.function(**id).is_some_and(|found| found.name == method))
            .map(|id| Slot::Return(BodyOwner::Function(*id)))
            .collect()
    }

    /// The origin of the erased part of `slot`, and the places between.
    ///
    /// A depth-first search that stops at the first loss. Places that only
    /// lead back to each other lost their type together: they have one origin,
    /// the best explained one among them.
    pub(super) fn origin(&mut self, slot: Slot) -> Trace {
        let mut seen = HashSet::from([slot]);
        let mut chain = vec![slot];
        let mut pending: Vec<(Rc<[Slot]>, usize)> = Vec::new();
        let mut fallback = None;
        let mut current = slot;
        loop {
            if let Some(known) = self.traced.get(&current).cloned() {
                return self.traced_through(&chain, known);
            }
            match self.expand(current) {
                Expansion::Lost(origin) => {
                    return self.traced_through(&chain, (origin, Vec::new()));
                }
                Expansion::From { sources, otherwise } => {
                    fallback = Some(self.better(fallback, otherwise));
                    pending.push((sources, 0));
                }
            }
            let Some(source) = next_source(&mut pending, &mut chain, &mut seen) else {
                break;
            };
            chain.push(source);
            current = source;
        }
        let found = (fallback.unwrap_or_default(), Vec::new());
        for place in seen {
            self.traced.insert(place, found.clone());
        }
        found
    }

    /// Note that every place of `chain` leads to where its last one does, and
    /// return the trace of the first.
    fn traced_through(&mut self, chain: &[Slot], last: Trace) -> Trace {
        /// Places of a chain kept for the report.
        const KEPT: usize = 6;
        let mut trace = last;
        let mut after: Option<Slot> = None;
        for place in chain.iter().rev() {
            if let Some(next) = after {
                let (name, owner) = self.slots.name(next);
                trace.1.insert(0, format!("{name} of {owner}"));
                trace.1.truncate(KEPT);
            }
            self.traced.insert(*place, trace.clone());
            after = Some(*place);
        }
        trace
    }

    /// Of two origins found on one chain, the first that is explained, else the
    /// one nearer to its start.
    fn better(&self, first: Option<usize>, second: usize) -> usize {
        first
            .filter(|origin| self.is_explained(*origin))
            .unwrap_or(second)
    }

    /// The origin of an erased value the body `owner` keeps in `place`; `None`
    /// when no place it reads is erased.
    pub(super) fn origin_of_place(&mut self, owner: BodyOwner, place: &Place) -> Option<Trace> {
        let first = *self.sources_of_place(owner, place).first()?;
        Some(self.origin(first))
    }

    /// What `slot` comes from.
    fn expand(&mut self, slot: Slot) -> Expansion {
        if let Some(known) = self.expanded.get(&slot) {
            return known.clone();
        }
        let loss = self.slots.loss(slot).unwrap_or(Loss::Opaque);
        let expansion = self.expand_part(slot, loss);
        self.expanded.insert(slot, expansion.clone());
        expansion
    }

    /// What every erased part of the type of `slot` comes from.
    pub(super) fn expand_every_part(&mut self, slot: Slot) -> Vec<Expansion> {
        let losses = self.slots.losses(slot);
        let mut found = vec![self.expand(slot)];
        for loss in losses.into_iter().skip(1) {
            found.push(self.expand_part(slot, loss));
        }
        found
    }

    /// What the erased part `loss` of the type of `slot` comes from.
    fn expand_part(&mut self, slot: Slot, loss: Loss) -> Expansion {
        match loss {
            Loss::Parameter(name) => self.expand_parameter(slot, name),
            Loss::Opaque | Loss::Callable(_) => self.expand_opaque(slot),
            Loss::Union(_)
            | Loss::Class(_)
            | Loss::Never
            | Loss::TypeLevel
            | Loss::Unrendered(_) => Expansion::Lost(self.lost_type(slot, loss)),
        }
    }

    /// The origin of the erased part `loss` of a value kept in `slot`. A part no
    /// decision is known for is in a declaration the program does not have,
    /// which is what the whole type lost.
    pub(super) fn origin_of_part(&mut self, slot: Slot, loss: Loss) -> Trace {
        let own = match self.expand_part(slot, loss) {
            Expansion::Lost(origin) => (origin, Vec::new()),
            Expansion::From { sources, otherwise } => sources
                .first()
                .map_or((otherwise, Vec::new()), |source| self.origin(*source)),
        };
        if self.is_explained(own.0) {
            return own;
        }
        self.origin(slot)
    }

    /// Whether a decision is known for `origin`.
    fn is_explained(&self, origin: usize) -> bool {
        self.origins
            .get(origin)
            .is_some_and(|found| found.stage != LossStage::Unexplained)
    }

    /// `sources`, or `otherwise` when there are none.
    fn from_or(sources: Vec<Slot>, otherwise: usize) -> Expansion {
        if sources.is_empty() {
            Expansion::Lost(otherwise)
        } else {
            Expansion::From {
                sources: sources.into(),
                otherwise,
            }
        }
    }

    /// A type parameter that is no Rust generic in the scope of `slot`.
    fn expand_parameter(&mut self, slot: Slot, name: Symbol) -> Expansion {
        let (Slot::Local(owner, _) | Slot::Return(owner)) = slot else {
            let origin = self.lost_type(slot, Loss::Parameter(name));
            return Expansion::Lost(origin);
        };
        let Some(function) = self.slots.emitted_function(owner) else {
            return self.expand_opaque(slot);
        };
        if function.type_params.iter().any(|param| param.name == name) {
            return self.demoted(function, name);
        }
        // One a nested function declares: its body is a Rust closure.
        if let (BodyOwner::Closure(_), Slot::Local(_, local)) = (owner, slot)
            && self.slots.is_param(owner, local)
            && let Some(span) = self.slots.span(slot)
            && let Some(annotation) = self.records.parameter_rest(span)
        {
            let origin = self.nested_parameter(owner, name, annotation);
            return Expansion::Lost(origin);
        }
        // Another function's: the result or the argument of a call here.
        self.expand_opaque(slot)
    }

    /// The type parameter `name` that the nested function `owner` declares.
    fn nested_parameter(&mut self, owner: BodyOwner, name: Symbol, span: Span) -> usize {
        let body = self.slots.body_name(owner);
        self.intern(
            OriginKey::Nested(owner, name),
            Origin {
                stage: LossStage::LiftGate,
                reason: ErasureReason::ErasedGeneric.name().to_owned(),
                class: Some(ErasureReason::ErasedGeneric.class()),
                rule: "a generic function used as a value is a closure, which has no type \
                       parameters"
                    .to_owned(),
                subject: format!("{} of {body}", self.slots.symbol(name)),
                owner: body,
                file: self.slots.file_of(Some(span)),
                span: Some(span),
                approximate: false,
            },
        )
    }

    /// `function`'s own type parameter `name`, which it does not lift.
    fn demoted(&mut self, function: &'run MirFunction, name: Symbol) -> Expansion {
        let (stage, rule) = self
            .slots
            .context
            .own_param_demotion(self.slots.mir, function, name);
        let implicit = function
            .type_params
            .iter()
            .find(|param| param.name == name && param.implicit_param.is_some());
        let reason = if implicit.is_some() {
            ErasureReason::ExplicitAny
        } else {
            ErasureReason::ErasedGeneric
        };
        let span = implicit
            .map(|param| param.span)
            .or_else(|| body_span(function.as_mir_body()));
        let owner = self.slots.function_name(function.id);
        let origin = self.intern(
            OriginKey::Parameter(function.id, name),
            Origin {
                stage: match stage {
                    CauseStage::LiftGate => LossStage::LiftGate,
                    CauseStage::CallSite => LossStage::CallSite,
                    CauseStage::Frontend
                    | CauseStage::BodyUse
                    | CauseStage::Forwarding
                    | CauseStage::TypeRendering => LossStage::BodyUse,
                },
                reason: reason.name().to_owned(),
                class: Some(reason.class()),
                rule: rule.to_owned(),
                subject: format!("{} of {owner}", self.slots.symbol(name)),
                owner,
                file: self.slots.file_of(span),
                span,
                approximate: false,
            },
        );
        // A caller that passes it an erased argument was erased before it.
        let given =
            if rule == crate::generic_lifting::ERASED_ARGUMENT || stage == CauseStage::Forwarding {
                self.erased_arguments(function, name)
            } else {
                Vec::new()
            };
        Self::from_or(given, origin)
    }

    /// The erased places the calls of `function` pass where it spells `name`.
    fn erased_arguments(&self, function: &MirFunction, name: Symbol) -> Vec<Slot> {
        let mir = self.slots.mir;
        self.callers
            .get(&function.id)
            .into_iter()
            .flatten()
            .flat_map(|(owner, args)| {
                args.iter()
                    .zip(&function.params)
                    .filter(|(_, param)| {
                        function
                            .locals
                            .get(param.index())
                            .is_some_and(|decl| type_param_occurs(mir, decl.ty, name))
                    })
                    .flat_map(|(argument, _)| self.sources_of(*owner, argument))
            })
            .collect()
    }

    /// A place whose type no longer says what was lost.
    fn expand_opaque(&mut self, slot: Slot) -> Expansion {
        match slot {
            Slot::Local(owner, local) => self.expand_local(owner, local),
            Slot::Return(owner) => self.expand_return(owner),
            Slot::Field(..) | Slot::Global(_) => {
                let span = self.slots.span(slot);
                let annotation = span.and_then(|name| self.records.annotation(name));
                if let Some(origin) = self
                    .declared_inside(annotation)
                    .or_else(|| self.declared_inside(span))
                    .or_else(|| self.declared_inside(self.slots.synthesized_in(slot)))
                {
                    return Expansion::Lost(origin);
                }
                let mut sources = self.stored_in(slot);
                if let Slot::Global(global) = slot
                    && let Some(smelt_mir::MirGlobalInit::Call(initializer)) =
                        self.slots.mir.global(global).map(|found| &found.init)
                {
                    let result = Slot::Return(BodyOwner::Function(*initializer));
                    sources.extend(self.erased([result]));
                }
                let otherwise = self.lost_at_declaration(slot, annotation.is_some());
                Self::from_or(sources, otherwise)
            }
        }
    }

    /// The origin of an erased field or module variable no decision is recorded
    /// for and nothing erased is stored in.
    fn lost_at_declaration(&mut self, slot: Slot, annotated: bool) -> usize {
        if annotated {
            return self.unexplained(slot, "a declaration without a recorded decision");
        }
        let (stage, reason, rule) = if self.slots.is_inherited(slot) {
            (
                LossStage::Source,
                ErasureReason::SourceUnknown,
                "a member a standard class declares unknown",
            )
        } else {
            (
                LossStage::Frontend,
                ErasureReason::MissingAnnotation,
                "a member of a type Smelt made for an object without a declared one",
            )
        };
        self.lost_here(slot, stage, reason, rule)
    }

    /// The erased places stored in `slot`.
    fn stored_in(&self, slot: Slot) -> Vec<Slot> {
        self.stores
            .get(&slot)
            .into_iter()
            .flatten()
            .flat_map(|(owner, operand)| self.sources_of(*owner, operand))
            .collect()
    }

    /// The decision a declaration holds.
    fn declared_inside(&mut self, declaration: Option<Span>) -> Option<usize> {
        let declared = self.records.declared(declaration?)?;
        Some(self.declared(&declared))
    }

    /// The origin of what a declaration says.
    fn declared(&mut self, declared: &Declared<'_>) -> usize {
        match declared {
            Declared::Recorded(record) => self.recorded(record, false),
            Declared::Spelled { reason, rule, span } => {
                let file = self.slots.file_of(Some(*span));
                self.intern(
                    OriginKey::Spelled(*span, *reason),
                    Origin {
                        stage: stage_of(*reason),
                        reason: reason.name().to_owned(),
                        class: Some(reason.class()),
                        rule: (*rule).to_owned(),
                        subject: String::new(),
                        owner: String::new(),
                        file,
                        span: Some(*span),
                        approximate: false,
                    },
                )
            }
        }
    }

    /// An erased local.
    fn expand_local(&mut self, owner: BodyOwner, local: LocalId) -> Expansion {
        let slot = Slot::Local(owner, local);
        let (Some(body), Some(span)) = (self.slots.mir.body(owner), self.slots.span(slot)) else {
            let origin = self.unexplained(slot, "a place MIR does not define");
            return Expansion::Lost(origin);
        };
        if body.params.contains(&local) {
            return self.expand_param(owner, slot, span);
        }
        if let Some(capture) = body
            .captures
            .iter()
            .find(|capture| capture.target_local == Some(local))
            && let BodyOwner::Closure(id) = owner
            && let Some((creator, _)) = self.creators.get(&id).copied()
        {
            let source = Slot::Local(creator, capture.source_local);
            let otherwise = self.unexplained(slot, "a captured value typed where it is defined");
            return Self::from_or(self.erased([source]), otherwise);
        }
        let kind = body.local_decl(local).map(|decl| decl.kind);
        let is_temp = kind == Some(LocalKind::Temp);
        let annotation = match kind {
            Some(LocalKind::UserBinding(_)) => self.records.annotation(span),
            Some(LocalKind::Param { .. } | LocalKind::Temp) | None => None,
        };
        if let Some(origin) = self.declared_inside(annotation) {
            return Expansion::Lost(origin);
        }
        let definitions = self
            .definitions
            .get(&(owner, local))
            .cloned()
            .unwrap_or_default();
        let mut sources = Vec::new();
        for definition in &definitions {
            sources.extend(self.sources_of_definition(owner, *definition));
        }
        let defined_by_erased = !sources.is_empty();
        if !defined_by_erased {
            if let Some(origin) = self.decided_at_definition(slot, span, is_temp) {
                return Expansion::Lost(origin);
            }
            // A literal, a closure or an empty collection has the type of the
            // place it is made for. What a call gives has its own.
            let is_called = definitions
                .iter()
                .any(|definition| matches!(definition, Definition::Call(..)));
            let made_for = self.consumers.get(&(owner, local)).filter(|_| !is_called);
            sources = made_for.map_or_default(|handed| self.erased(handed.iter().copied()));
        }
        let otherwise = if defined_by_erased {
            self.unexplained(slot, "places that only lead back to each other")
        } else {
            self.lost_at_definition(slot, span, &definitions)
        };
        Self::from_or(sources, otherwise)
    }

    /// The erased places one definition of a local reads.
    fn sources_of_definition(&self, owner: BodyOwner, definition: Definition<'run>) -> Vec<Slot> {
        match definition {
            Definition::Value(value) => self.sources_of_value(owner, value),
            Definition::Await(future) => self.sources_of(owner, future),
            Definition::Caught => Vec::new(),
            Definition::Call(callee, args) => match callee {
                Callee::Static(id, _) | Callee::BaseInit(id) => {
                    let result = self.erased([Slot::Return(BodyOwner::Function(*id))]);
                    if result.is_empty() {
                        args.iter()
                            .flat_map(|argument| self.sources_of(owner, argument))
                            .collect()
                    } else {
                        result
                    }
                }
                Callee::Indirect(value) => self.sources_of(owner, value),
                Callee::Op(value, _) => self.sources_of_value(owner, value),
                Callee::Builtin(_) => Vec::new(),
            },
        }
    }

    /// The origin of a local none of whose sources is erased.
    fn lost_at_definition(
        &mut self,
        slot: Slot,
        span: Span,
        definitions: &[Definition<'run>],
    ) -> usize {
        let Slot::Local(owner, _) = slot else {
            return self.unexplained(slot, "not a local");
        };
        if matches!(definitions.first(), Some(Definition::Caught)) {
            let reason = ErasureReason::SourceUnknown;
            return self.lost_here(slot, LossStage::Source, reason, "a caught value");
        }
        if let Some(Loss::Parameter(_)) = self.slots.loss(slot) {
            return self.foreign_parameter(slot);
        }
        if let Some(origin) = self.lost_in_mir(slot).or_else(|| {
            let read = definitions.iter().find_map(|found| copied_place(*found))?;
            self.retyped_read(slot, owner, read)
        }) {
            return origin;
        }
        let around = self
            .enclosing(owner)
            .and_then(|body| self.records.around(span, body));
        if let Some(record) = around {
            return self.recorded(record, true);
        }
        match definitions.first() {
            Some(Definition::Call(Callee::Static(..), _)) => self.lost_here(
                slot,
                LossStage::CallSite,
                ErasureReason::ErasedGeneric,
                "the call does not say what the callee's type parameter is",
            ),
            Some(Definition::Call(Callee::Op(value, _), _)) => self.lost_result(slot, value),
            Some(Definition::Value(value)) => self.lost_result(slot, value),
            Some(Definition::Call(callee, _)) => {
                let rule = format!("the result of a call ({})", variant_name(*callee));
                self.unexplained(slot, &rule)
            }
            Some(Definition::Await(_)) => self.unexplained(slot, "an awaited value"),
            Some(Definition::Caught) | None => self.lost_here(
                slot,
                LossStage::Frontend,
                ErasureReason::MissingAnnotation,
                "a variable without a declared type that nothing sets any more",
            ),
        }
    }

    /// The origin of a value whose type HIR has and optimized MIR does not, or
    /// of a variable MIR adds.
    fn lost_in_mir(&mut self, slot: Slot) -> Option<usize> {
        if self.slots.name(slot).0 == smelt_mir::PENDING_THROWN_LOCAL {
            let reason = ErasureReason::SourceUnknown;
            return Some(self.lost_here(slot, LossStage::Source, reason, "a caught value"));
        }
        self.slots.is_typed_in_hir(slot).then(|| {
            self.lost_here(
                slot,
                LossStage::Mir,
                ErasureReason::ErasedGeneric,
                "a type parameter HIR has and optimized MIR erased",
            )
        })
    }

    /// The origin of a typed value read at an erased type: an overloaded member,
    /// or a callable object, is read at one of its signatures. Every such read
    /// of one declaration is one origin, at the declaration.
    fn retyped_read(&mut self, read: Slot, owner: BodyOwner, place: &Place) -> Option<usize> {
        let (base, field) = match place {
            Place::Local(base) => (*base, None),
            Place::Field { base, field } => (*base, Some(*field)),
            Place::Index { .. } | Place::Global { .. } => return None,
        };
        let ty = self.slots.ty(Slot::Local(owner, base))?;
        let (slot, span) = match field {
            Some(name) => {
                let member = self.slots.member(ty, name)?;
                (member, self.slots.span(member))
            }
            None => (Slot::Local(owner, base), self.slots.record_span(ty)),
        };
        if self.slots.loss(slot).is_some() {
            return None;
        }
        if let Some(origin) = self.declared_inside(span) {
            return Some(origin);
        }
        let declared_by = smelt_mir::type_display(self.slots.mir, ty);
        let subject = field.map_or_else(String::new, |name| self.slots.symbol(name));
        let rule = if field.is_some() || self.slots.is_record(ty) {
            "an overloaded or callable value is read at one erased signature"
        } else {
            "a typed value is kept at an erased type"
        };
        // A declaration of a package without sources is known by its first use.
        let shown = span.or_else(|| self.slots.span(read));
        Some(self.intern(
            OriginKey::Retyped(ty, field),
            Origin {
                stage: LossStage::Frontend,
                reason: ErasureReason::TypeLevel.name().to_owned(),
                class: Some(ErasureReason::TypeLevel.class()),
                rule: rule.to_owned(),
                subject,
                owner: declared_by,
                file: self.slots.file_of(shown),
                span: shown,
                approximate: false,
            },
        ))
    }

    /// The decision recorded for the definition of a local.
    fn decided_at_definition(&mut self, slot: Slot, span: Span, temp: bool) -> Option<usize> {
        if let Some(record) = self.records.at(span) {
            return Some(self.recorded(record, false));
        }
        if temp || matches!(self.slots.loss(slot), Some(Loss::Parameter(_))) {
            return None;
        }
        let cast = self.records.cast(span)?;
        Some(self.declared(&cast))
    }

    /// The origin of a value that has the type parameter of a function it was
    /// passed to or got from.
    fn foreign_parameter(&mut self, slot: Slot) -> usize {
        self.lost_here(
            slot,
            LossStage::CallSite,
            ErasureReason::ErasedGeneric,
            "a value has another function's type parameter",
        )
    }

    /// The origin of the result of an operation no decision is recorded for:
    /// what a literal is made of, or a type the operation does not give.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other operation computes its own result type"
    )]
    fn lost_result(&mut self, slot: Slot, value: &Rvalue) -> usize {
        let mut operands = 0_usize;
        value.reads(|_| operands = operands.saturating_add(1));
        let (reason, rule) = match value {
            Rvalue::List(_) | Rvalue::Set(_) | Rvalue::Dict(_) if operands == 0 => (
                ErasureReason::MissingAnnotation,
                format!("an empty {} without a declared type", variant_name(value)),
            ),
            Rvalue::List(_) | Rvalue::Set(_) | Rvalue::Dict(_) | Rvalue::Tuple(_) => (
                ErasureReason::DynamicOperator,
                format!("a {} of values with no common type", variant_name(value)),
            ),
            Rvalue::UnknownCast { .. } => (
                ErasureReason::DynamicOperator,
                "a cast to a type that is erased".to_owned(),
            ),
            // What it reads is not erased, or the search had gone on there.
            Rvalue::Use(_) => (
                ErasureReason::DynamicOperator,
                "a typed value is kept at an erased type".to_owned(),
            ),
            Rvalue::ClosureCall { .. }
            | Rvalue::ClosureCallSpread { .. }
            | Rvalue::ClosureCallRest { .. } => (
                ErasureReason::DynamicOperator,
                "the result of a typed callable is kept at an erased type".to_owned(),
            ),
            Rvalue::Closure { .. }
            | Rvalue::UnionMethod { .. }
            | Rvalue::BoundMethod { .. }
            | Rvalue::OptionalMethod { .. } => {
                return self.unexplained_result(slot, value);
            }
            _ if variant_name(value).starts_with("Vitest") => (
                ErasureReason::TestHarness,
                "a value of the test harness".to_owned(),
            ),
            _ => (
                ErasureReason::UntypedBuiltin,
                format!("the result of {}", variant_name(value)),
            ),
        };
        self.lost_here(slot, stage_of(reason), reason, &rule)
    }

    /// The origin of the result of an operation no decision is recorded for.
    fn unexplained_result(&mut self, slot: Slot, value: &Rvalue) -> usize {
        self.unexplained(slot, &format!("the result of {}", variant_name(value)))
    }

    /// The source range a decision about a value of `owner` can be made in.
    fn enclosing(&self, owner: BodyOwner) -> Option<Span> {
        let function = self.slots.emitted_function(owner)?;
        self.slots
            .declared(function)
            .map(|declared| declared.span)
            .or_else(|| body_span(function.as_mir_body()))
    }

    /// An erased parameter.
    fn expand_param(&mut self, owner: BodyOwner, slot: Slot, span: Span) -> Expansion {
        let rest = self.records.parameter_rest(span);
        if let Some(origin) = self
            .declared_inside(rest)
            .or_else(|| self.declared_inside(Some(span)))
        {
            return Expansion::Lost(origin);
        }
        let otherwise = self.lost_at_signature(owner, slot, "a parameter");
        let handed = match owner {
            // A callback without annotations has the types its consumer gives it.
            BodyOwner::Closure(id) => self.consumers_of(id),
            // A function made for the types of one call has those of its
            // arguments, whatever its source declares.
            BodyOwner::Function(id) if !self.is_explained(otherwise) => self.passed_to(id, slot),
            BodyOwner::Function(_) => Vec::new(),
        };
        Self::from_or(handed, otherwise)
    }

    /// The erased places the calls of `function` pass for its parameter `slot`.
    fn passed_to(&self, function: FuncId, slot: Slot) -> Vec<Slot> {
        let position = self.slots.mir.function(function).and_then(|callee| {
            let is_slot =
                |param: &LocalId| Slot::Local(BodyOwner::Function(function), *param) == slot;
            callee.params.iter().position(is_slot)
        });
        self.callers
            .get(&function)
            .into_iter()
            .flatten()
            .filter_map(|(owner, args)| Some((*owner, args.get(position?)?)))
            .flat_map(|(owner, argument)| self.sources_of(owner, argument))
            .collect()
    }

    /// The origin of an erased parameter or result nothing declares erased.
    fn lost_at_signature(&mut self, owner: BodyOwner, slot: Slot, what: &str) -> usize {
        if let Some(Loss::Parameter(_)) = self.slots.loss(slot) {
            return self.foreign_parameter(slot);
        }
        if let Some(origin) = self.undeclared(owner, slot) {
            return origin;
        }
        let around = self
            .slots
            .span(slot)
            .zip(self.enclosing(owner))
            .and_then(|(span, body)| self.records.around(span, body));
        match around {
            Some(record) => self.recorded(record, true),
            None => self.unexplained(slot, &format!("{what} without a recorded decision")),
        }
    }

    /// The origin of a parameter or a result that has no annotation, or is a
    /// rest parameter typed by a type parameter.
    fn undeclared(&mut self, owner: BodyOwner, slot: Slot) -> Option<usize> {
        let span = self.slots.span(slot)?;
        let (reason, rule) = match slot {
            Slot::Return(_) => {
                let annotation = self.return_annotation(owner);
                if annotation.is_some_and(|range| self.records.is_annotated(range)) {
                    let ty = self.slots.ty(slot)?;
                    if !matches!(self.slots.mir.types.get(ty)?, Type::Generator { .. }) {
                        return None;
                    }
                    let rule = "a generator type without its next type";
                    let reason = ErasureReason::UnfilledGeneric;
                    return Some(self.lost_here(slot, LossStage::Frontend, reason, rule));
                }
                (
                    ErasureReason::MissingAnnotation,
                    "a result without a declared type",
                )
            }
            Slot::Local(..) if self.records.is_rest(span) => (
                ErasureReason::TypeLevel,
                "a rest parameter typed by a type parameter",
            ),
            Slot::Local(..) if self.records.annotated_part(span).is_some() => return None,
            Slot::Local(..) if self.records.parameter_rest(span).is_none() => (
                ErasureReason::MissingAnnotation,
                "a parameter without a declared type",
            ),
            Slot::Local(..) if !self.records.is_typed(span) => (
                ErasureReason::MissingAnnotation,
                "a parameter typed by its default alone",
            ),
            Slot::Local(..) | Slot::Field(..) | Slot::Global(_) => return None,
        };
        Some(self.lost_here(slot, LossStage::Frontend, reason, rule))
    }

    /// The erased places the closure `id` is handed to.
    fn consumers_of(&self, id: ClosureId) -> Vec<Slot> {
        self.creators
            .get(&id)
            .and_then(|created| self.consumers.get(created))
            .map_or_default(|handed| self.erased(handed.iter().copied()))
    }

    /// An erased result of a body.
    fn expand_return(&mut self, owner: BodyOwner) -> Expansion {
        let slot = Slot::Return(owner);
        let annotation = self.return_annotation(owner);
        if let Some(origin) = self.declared_inside(annotation) {
            return Expansion::Lost(origin);
        }
        let mut sources = self.stored_in(slot);
        if let BodyOwner::Closure(id) = owner {
            sources.extend(self.consumers_of(id));
        }
        let otherwise = self.lost_at_signature(owner, slot, "a result");
        Self::from_or(sources, otherwise)
    }

    /// The type the source declares for `slot`, as it is written; `None` for a
    /// place the source gives no type.
    pub(super) fn declared_text(&self, slot: Slot) -> Option<String> {
        let annotation = match slot {
            Slot::Return(owner) => self
                .return_annotation(owner)
                .filter(|range| self.records.is_annotated(*range)),
            Slot::Local(owner, local) if self.slots.is_param(owner, local) => {
                let span = self.slots.span(slot)?;
                self.records
                    .parameter_rest(span)
                    .or_else(|| self.records.annotated_part(span))
            }
            Slot::Local(owner, local) => {
                let decl = self.slots.mir.body(owner)?.local_decl(local)?;
                matches!(decl.kind, LocalKind::UserBinding(_))
                    .then(|| self.records.annotation(decl.span))
                    .flatten()
            }
            Slot::Field(..) | Slot::Global(_) => self.records.annotation(self.slots.span(slot)?),
        };
        self.records.spelled(annotation?)
    }

    /// Where the return annotation of a body is.
    fn return_annotation(&self, owner: BodyOwner) -> Option<Span> {
        let body = self.slots.mir.body(owner)?;
        let block = body_span(body)?;
        if let BodyOwner::Function(id) = owner {
            let declared = self.slots.declared(self.slots.mir.function(id)?)?;
            return self.records.return_annotation(declared, block);
        }
        let last = body.params.last()?;
        let rest = self.records.parameter_rest(body.local_decl(*last)?.span)?;
        (rest.end <= block.start).then(|| Span::new(block.file, rest.end, block.start))
    }

    /// The origin a recorded decision is.
    fn recorded(&mut self, record: &ErasureRecord, approximate: bool) -> usize {
        let class = record.reason.class();
        let rule = if !record.detail.is_empty() {
            record.detail.clone()
        } else if record.reason == ErasureReason::TypeLevel {
            self.records.construct(record.span).to_owned()
        } else {
            record.reason.name().to_owned()
        };
        let file = self.slots.file_of(Some(record.span));
        self.intern(
            OriginKey::Record(
                record.span,
                record.reason,
                record.detail.clone(),
                approximate,
            ),
            Origin {
                stage: stage_of(record.reason),
                reason: record.reason.name().to_owned(),
                class: Some(class),
                rule,
                subject: String::new(),
                owner: String::new(),
                file,
                span: Some(record.span),
                approximate,
            },
        )
    }

    /// A type the backend has no typed spelling for.
    fn lost_type(&mut self, slot: Slot, loss: Loss) -> usize {
        let mut declared = None;
        let types = self.slots.mir;
        let (rule, subject) = match loss {
            Loss::Union(ty) => (
                "a union without an enum of its own".to_owned(),
                smelt_mir::type_display(types, ty),
            ),
            Loss::Class(name) => {
                let subject = self.slots.symbol(name);
                let rule = match self.records.named(&subject) {
                    Named::Declared(place) => {
                        declared = Some(place);
                        "a type a source declares and the program does not have"
                    }
                    Named::Imported => "a type imported from a package that is not evaluated",
                    Named::Ambient => "a class nothing declares",
                };
                (rule.to_owned(), subject)
            }
            Loss::Parameter(name) => (
                "a type parameter of no declaration in scope".to_owned(),
                self.slots.symbol(name),
            ),
            Loss::Never => ("a value of type never".to_owned(), String::new()),
            Loss::TypeLevel => ("an unevaluated indexed access".to_owned(), String::new()),
            Loss::Opaque | Loss::Callable(_) => return self.unexplained(slot, "opaque"),
            Loss::Unrendered(ty) => {
                let rule = format!(
                    "a type the renderer refused: {}",
                    smelt_mir::type_display(types, ty)
                );
                return self.unexplained(slot, &rule);
            }
        };
        let (_, owner) = self.slots.name(slot);
        let span = declared.or_else(|| self.slots.span(slot));
        let reason = loss.reason().unwrap_or(ErasureReason::Unclassified);
        self.intern(
            OriginKey::Type(loss),
            Origin {
                stage: LossStage::Representation,
                reason: reason.name().to_owned(),
                class: Some(reason.class()),
                rule,
                subject,
                owner,
                file: self.slots.file_of(span),
                span,
                approximate: false,
            },
        )
    }

    /// An origin at `slot` itself.
    fn lost_here(
        &mut self,
        slot: Slot,
        stage: LossStage,
        reason: ErasureReason,
        rule: &str,
    ) -> usize {
        let (subject, owner) = self.slots.name(slot);
        let span = self.slots.span(slot);
        self.intern(
            OriginKey::Place(span, rule.to_owned()),
            Origin {
                stage,
                reason: reason.name().to_owned(),
                class: Some(reason.class()),
                rule: rule.to_owned(),
                subject,
                owner,
                file: self.slots.file_of(span),
                span,
                approximate: false,
            },
        )
    }

    /// An origin whose decision is not recorded.
    fn unexplained(&mut self, slot: Slot, rule: &str) -> usize {
        let (subject, owner) = self.slots.name(slot);
        let span = self.slots.span(slot);
        self.intern(
            OriginKey::Place(span, rule.to_owned()),
            Origin {
                stage: LossStage::Unexplained,
                reason: UNEXPLAINED.to_owned(),
                class: None,
                rule: rule.to_owned(),
                subject,
                owner,
                file: self.slots.file_of(span),
                span,
                approximate: false,
            },
        )
    }

    /// The position of the origin `key`.
    fn intern(&mut self, key: OriginKey, origin: Origin) -> usize {
        let next = self.origins.len();
        let position = *self.known.entry(key).or_insert(next);
        if position == next {
            self.origins.push(origin);
        }
        position
    }
}

/// The place an assignment copies.
const fn copied_place(definition: Definition<'_>) -> Option<&Place> {
    match definition {
        Definition::Value(Rvalue::Use(operand)) => operand.place(),
        Definition::Value(_) | Definition::Call(..) | Definition::Await(_) | Definition::Caught => {
            None
        }
    }
}

/// The next place of a depth-first search that was not seen yet; `chain` is
/// cut back to the place it is a source of.
fn next_source(
    pending: &mut Vec<(Rc<[Slot]>, usize)>,
    chain: &mut Vec<Slot>,
    seen: &mut HashSet<Slot>,
) -> Option<Slot> {
    while let Some((sources, at)) = pending.last_mut() {
        let candidate = sources.get(*at).copied();
        *at = at.saturating_add(1);
        match candidate {
            None => {
                pending.pop();
                chain.truncate(pending.len());
            }
            Some(source) if seen.insert(source) => return Some(source),
            Some(_) => {}
        }
    }
    None
}

/// The stage a decision with this reason is made at: `any` and a genuine
/// boundary are in the source, everything else is what a frontend made of it.
fn stage_of(reason: ErasureReason) -> LossStage {
    if reason == ErasureReason::ExplicitAny || reason.class() == ErasureClass::Legitimate {
        LossStage::Source
    } else {
        LossStage::Frontend
    }
}

/// The reason of an origin with no recorded decision.
const UNEXPLAINED: &str = "unexplained";
