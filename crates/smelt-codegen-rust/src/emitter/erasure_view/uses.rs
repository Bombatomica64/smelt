//! The uses of a program, each classified and, when erased, traced.

use std::collections::{BTreeMap, HashSet};

use smelt_hir::{Item, Span, Type, TypeId};
use smelt_mir::{
    BodyOwner, Callee, LocalId, Mir, MirBody, Operand, Place, Rvalue, Statement, Terminator,
};

use super::reach::Reach;
use super::slot::{Loss, Slot};
use super::walk::Walk;
use super::{ErasedUse, ErasureView, PlannedSignature, UseKind};
use crate::EmitError;
use crate::emitter::call_sites::{CallSite, Through, for_each_call};
use crate::emitter::typedness::{
    KindCounts, ReadSite, Typedness, counted_call, counted_read, for_each_read, for_each_value,
};

/// Where a use is: the body it is in and the file that body counts under.
struct Site<'run> {
    /// The body.
    owner: BodyOwner,
    /// Its MIR.
    body: MirBody<'run>,
    /// Its file.
    file: String,
}

/// An operand handed to a place that keeps it.
struct Handoff<'mir> {
    /// What is handed over.
    operand: &'mir Operand,
    /// The place.
    slot: Slot,
}

/// What the place `place` of the body `owner` is inside of.
const fn base_slot(owner: BodyOwner, place: &Place) -> Slot {
    match place {
        Place::Local(base) | Place::Field { base, .. } | Place::Index { base, .. } => {
            Slot::Local(owner, *base)
        }
        Place::Global { base, .. } => Slot::Global(*base),
    }
}

/// The enumeration of every use.
pub(super) struct Inventory<'run> {
    /// The search for origins.
    walk: Walk<'run>,
    /// The program.
    mir: &'run Mir,
    /// The erased uses found.
    uses: Vec<ErasedUse>,
    /// The places each erased use reads its value from.
    read: Vec<Vec<Slot>>,
    /// Every use, by file and kind.
    totals: BTreeMap<String, BTreeMap<UseKind, KindCounts>>,
}

impl<'run> Inventory<'run> {
    /// An empty enumeration over the program of `walk`.
    pub(super) const fn new(walk: Walk<'run>) -> Self {
        Self {
            mir: walk.slots.mir,
            walk,
            uses: Vec::new(),
            read: Vec::new(),
            totals: BTreeMap::new(),
        }
    }

    /// Enumerate and trace every use.
    pub(super) fn run(mut self) -> Result<ErasureView, EmitError> {
        let mut unions = HashSet::new();
        for body in self.mir.bodies() {
            // What the typedness metric leaves out: see `for_each_body`.
            if let BodyOwner::Closure(id) = body.owner
                && self
                    .mir
                    .closure(id)
                    .is_some_and(|closure| self.mir.is_declared_value(closure))
            {
                continue;
            }
            let site = Site {
                owner: body.owner,
                body,
                file: self.walk.slots.file(body.owner),
            };
            self.values(&site);
            self.reads(&site);
            self.calls(&site);
            self.boundaries(&site);
            self.stores(&site);
            self.handoffs(&site);
            self.unions(&site, &mut unions);
        }
        self.declarations();
        let reach = Reach::of(&mut self.walk, self.read.iter().flatten().copied());
        for (erased, slots) in self.uses.iter_mut().zip(&self.read) {
            erased.also = reach.beside(slots, erased.origin);
        }
        let signatures = self.signatures();
        let used = self.uses.iter().map(|erased| erased.origin).collect();
        let (origins, unreached) = self.walk.finish(&used);
        Ok(ErasureView {
            uses: self.uses,
            origins,
            totals: self.totals,
            unreached,
            signatures,
        })
    }

    /// The signature each function with a Rust name is planned to have.
    fn signatures(&self) -> Vec<PlannedSignature> {
        let slots = &self.walk.slots;
        self.mir
            .functions
            .iter()
            .filter_map(|function| {
                let owner = BodyOwner::Function(function.id);
                let name = slots.context.names().function(function.id)?;
                Some(PlannedSignature {
                    name: name.as_str().to_owned(),
                    owner: slots.function_name(function.id),
                    file: slots.file(owner),
                    parameters: function
                        .params
                        .iter()
                        .filter(|param| slots.loss(Slot::Local(owner, **param)).is_some())
                        .count(),
                    result: slots.loss(Slot::Return(owner)).is_some(),
                })
            })
            .collect()
    }

    /// Count one use of `kind`.
    fn count(&mut self, file: &str, kind: UseKind, typedness: Typedness) {
        self.totals
            .entry(file.to_owned())
            .or_default()
            .entry(kind)
            .or_default()
            .add(typedness);
    }

    /// Record an erased use of the type `ty`, spelled `rust`, at `slot`.
    fn record(
        &mut self,
        file: &str,
        kind: UseKind,
        slot: Slot,
        (ty, rust): (Option<TypeId>, String),
        (origin, through): (usize, Vec<String>),
    ) {
        let (name, owner) = self.walk.slots.name(slot);
        let hir = (ty == self.walk.slots.ty(slot))
            .then(|| self.walk.slots.hir(slot))
            .flatten();
        self.uses.push(ErasedUse {
            file: file.to_owned(),
            span: self.walk.slots.span(slot),
            owner,
            kind,
            name,
            hir,
            mir: ty.map_or_else(String::new, |found| {
                smelt_mir::type_display(self.mir, found)
            }),
            rust,
            origin,
            also: None,
            declared: self.walk.declared_text(slot),
            through,
        });
        self.read.push(vec![slot]);
    }

    /// Count the use `kind` of `slot` itself, and trace it when erased.
    fn slot(&mut self, file: &str, kind: UseKind, slot: Slot) {
        let typedness = self.walk.slots.typedness(slot);
        self.count(file, kind, typedness);
        if typedness == Typedness::Erased {
            self.erased_slot(file, kind, slot);
        }
    }

    /// Record the erased use `kind` of `slot` itself.
    fn erased_slot(&mut self, file: &str, kind: UseKind, slot: Slot) {
        let spelled = (self.walk.slots.ty(slot), self.walk.slots.rust(slot));
        let traced = self.walk.origin(slot);
        self.record(file, kind, slot, spelled, traced);
    }

    /// The locals the metric counts.
    fn values(&mut self, site: &Site<'run>) {
        for_each_value(site.body, |local| {
            self.slot(&site.file, UseKind::Value, Slot::Local(site.owner, local));
        });
    }

    /// The reads the metric counts.
    fn reads(&mut self, site: &Site<'run>) {
        for_each_read(site.body.blocks, |read| {
            let Some(typedness) = self
                .walk
                .slots
                .emitter(site.owner)
                .and_then(|emitter| counted_read(emitter, site.body, read))
            else {
                return;
            };
            self.count(&site.file, UseKind::Read, typedness);
            if typedness != Typedness::Erased {
                return;
            }
            match read {
                ReadSite::Operand(operand) => {
                    if let Some(place) = operand.place() {
                        self.erased_place(site, UseKind::Read, place);
                    }
                }
                ReadSite::Assigned(dest) => {
                    self.erased_slot(&site.file, UseKind::Read, Slot::Local(site.owner, dest));
                }
                ReadSite::Bound { dest, receiver } => {
                    self.erased_result(site, UseKind::Read, dest, Some(receiver));
                }
            }
        });
    }

    /// The calls the metric counts.
    fn calls(&mut self, site: &Site<'run>) {
        for_each_call(site.body.blocks, |call: CallSite<'_>| {
            let Some(typedness) = self
                .walk
                .slots
                .emitter(site.owner)
                .and_then(|emitter| counted_call(emitter, site.body, &call))
            else {
                return;
            };
            self.count(&site.file, UseKind::Call, typedness);
            if typedness != Typedness::Erased {
                return;
            }
            let through = match call.counted {
                Some(Through::Local(value) | Through::Projected(value)) => Some(value),
                Some(Through::Nothing) | None => None,
            };
            if let Some(dest) = call.dest {
                self.erased_result(site, UseKind::Call, dest, through);
            }
        });
    }

    /// Record a use classified by the worse of its result and the value it
    /// goes through: at the result when that is erased, else at the value.
    fn erased_result(
        &mut self,
        site: &Site<'run>,
        kind: UseKind,
        dest: LocalId,
        through: Option<&Operand>,
    ) {
        let slot = Slot::Local(site.owner, dest);
        if self.walk.slots.loss(slot).is_none()
            && let Some(place) = through.and_then(Operand::place)
        {
            self.erased_place(site, kind, place);
        } else {
            self.erased_slot(&site.file, kind, slot);
        }
    }

    /// Record the erased use `kind` of a place of the body of `site`.
    fn erased_place(&mut self, site: &Site<'run>, kind: UseKind, place: &Place) {
        let slot = base_slot(site.owner, place);
        let ty = self.walk.slots.place_ty(site.owner, place);
        let loss = ty
            .and_then(|found| self.walk.slots.loss_in(site.owner, found))
            .unwrap_or(Loss::Opaque);
        let rust = ty.map_or_else(
            || self.walk.slots.rust(slot),
            |found| self.walk.slots.rust_in(site.owner, found),
        );
        let traced = self
            .walk
            .origin_of_place(site.owner, place)
            .unwrap_or_else(|| self.walk.origin_of_part(slot, loss));
        self.record(&site.file, kind, slot, (ty, rust), traced);
        let sources = self.walk.sources_of_place(site.owner, place);
        if let Some(read) = self.read.last_mut()
            && !sources.is_empty()
        {
            *read = sources;
        }
    }

    /// What a body returns and what it takes from around it.
    fn boundaries(&mut self, site: &Site<'run>) {
        self.slot(&site.file, UseKind::Return, Slot::Return(site.owner));
        for capture in site.body.captures {
            if let Some(local) = capture.target_local {
                self.slot(&site.file, UseKind::Capture, Slot::Local(site.owner, local));
            }
        }
    }

    /// The stores into fields, elements and module variables, and the
    /// collections built.
    fn stores(&mut self, site: &Site<'run>) {
        for statement in site.body.blocks.iter().flat_map(|block| &block.statements) {
            match statement {
                Statement::Assign { dest, value } => self.built(site, *dest, value),
                Statement::AssignPlace { place, .. } => self.stored(site, place),
                Statement::DictEntryUpdate { current, .. } => {
                    let slot = Slot::Local(site.owner, *current);
                    self.slot(&site.file, UseKind::Write, slot);
                }
                Statement::StorageLive(_) => {}
            }
        }
    }

    /// The stores an rvalue makes, and the elements of a collection it builds.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "recognises the rvalues that matter here; every other one only computes"
    )]
    fn built(&mut self, site: &Site<'run>, dest: LocalId, value: &Rvalue) {
        match value {
            Rvalue::Struct { class, fields } => {
                for (field, _) in fields {
                    self.slot(&site.file, UseKind::Write, Slot::Field(*class, *field));
                }
            }
            Rvalue::GlobalSet { global, .. } => {
                self.slot(&site.file, UseKind::Write, Slot::Global(*global));
            }
            Rvalue::List(_) | Rvalue::Set(_) | Rvalue::Dict(_) | Rvalue::Tuple(_) => {
                self.slot(&site.file, UseKind::Element, Slot::Local(site.owner, dest));
            }
            _ => {}
        }
    }

    /// A store into `place`.
    fn stored(&mut self, site: &Site<'run>, place: &Place) {
        let slots = &self.walk.slots;
        let typedness = slots
            .place_ty(site.owner, place)
            .zip(slots.emitter(site.owner))
            .map_or_else(
                || slots.typedness(base_slot(site.owner, place)),
                |(ty, emitter)| emitter.typedness_of(ty),
            );
        self.count(&site.file, UseKind::Write, typedness);
        if typedness == Typedness::Erased {
            self.erased_place(site, UseKind::Write, place);
        }
    }

    /// The conversions between a typed value and an erased one: every operand
    /// handed to a place of the other kind.
    fn handoffs(&mut self, site: &Site<'run>) {
        let mut found = Vec::new();
        for block in site.body.blocks {
            for statement in &block.statements {
                self.statement_handoffs(site.owner, statement, &mut found);
            }
            if let Some(terminator) = &block.terminator {
                self.terminator_handoffs(site.owner, terminator, &mut found);
            }
        }
        for Handoff { operand, slot } in found {
            self.conversion(site, operand, slot);
        }
    }

    /// What a statement hands over.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "recognises the rvalues that matter here; every other one only computes"
    )]
    fn statement_handoffs<'mir>(
        &self,
        owner: BodyOwner,
        statement: &'mir Statement,
        found: &mut Vec<Handoff<'mir>>,
    ) {
        match statement {
            Statement::Assign { dest, value } => match value {
                Rvalue::Struct { class, fields } => {
                    found.extend(fields.iter().map(|(field, operand)| Handoff {
                        operand,
                        slot: Slot::Field(*class, *field),
                    }));
                }
                Rvalue::GlobalSet { global, value: set } => found.push(Handoff {
                    operand: set,
                    slot: Slot::Global(*global),
                }),
                other => found.extend(kept_operand(other).map(|operand| Handoff {
                    operand,
                    slot: Slot::Local(owner, *dest),
                })),
            },
            Statement::AssignPlace { place, value } => found.extend(
                kept_operand(value)
                    .zip(self.walk.stored_slot(owner, place))
                    .map(|(operand, slot)| Handoff { operand, slot }),
            ),
            Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => {}
        }
    }

    /// What a terminator hands over.
    fn terminator_handoffs<'mir>(
        &self,
        owner: BodyOwner,
        terminator: &'mir Terminator,
        found: &mut Vec<Handoff<'mir>>,
    ) {
        match terminator {
            Terminator::Return(operand) => found.push(Handoff {
                operand,
                slot: Slot::Return(owner),
            }),
            Terminator::Call {
                callee: Callee::Static(function, _) | Callee::BaseInit(function),
                args,
                ..
            } => {
                let params = self
                    .mir
                    .function(*function)
                    .map_or(&[][..], |callee| callee.params.as_slice());
                found.extend(args.iter().zip(params).map(|(operand, param)| Handoff {
                    operand,
                    slot: Slot::Local(BodyOwner::Function(*function), *param),
                }));
            }
            Terminator::Call {
                callee: Callee::Op(value, _),
                dest,
                ..
            } => found.extend(kept_operand(value).map(|operand| Handoff {
                operand,
                slot: Slot::Local(owner, *dest),
            })),
            Terminator::Call { .. }
            | Terminator::Goto(_)
            | Terminator::Await { .. }
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Throw(_) => {}
        }
    }

    /// Count `operand` handed to `slot`, a conversion when one of them is
    /// erased and the other is not.
    ///
    /// An erased value handed to a generic slot is an instance at the erased
    /// value, not a conversion.
    fn conversion(&mut self, site: &Site<'run>, operand: &Operand, slot: Slot) {
        let slots = &self.walk.slots;
        let given = match (slots.operand_ty(site.owner, operand), operand.place()) {
            (Some(ty), _) => slots
                .emitter(site.owner)
                .map_or(Typedness::Erased, |emitter| emitter.typedness_of(ty)),
            // A place the type table does not type is as typed as its base.
            (None, Some(place)) => slots.typedness(base_slot(site.owner, place)),
            (None, None) => Typedness::Concrete,
        };
        let kept = slots.typedness(slot);
        let erases = given != Typedness::Erased && kept == Typedness::Erased;
        let restores = given == Typedness::Erased && kept == Typedness::Concrete;
        for (kind, converts) in [(UseKind::Erases, erases), (UseKind::Restores, restores)] {
            let typedness = if converts {
                Typedness::Erased
            } else {
                given.min(kept)
            };
            if converts || typedness != Typedness::Erased {
                self.count(&site.file, kind, typedness);
            }
        }
        if erases {
            self.erased_slot(&site.file, UseKind::Erases, slot);
        } else if restores && let Some(place) = operand.place() {
            self.erased_place(site, UseKind::Restores, place);
        }
    }

    /// The arms of every union a local of the body has, each union once.
    fn unions(&mut self, site: &Site<'run>, seen: &mut HashSet<TypeId>) {
        for_each_value(site.body, |local| {
            let slot = Slot::Local(site.owner, local);
            let mut pending: Vec<TypeId> = self.walk.slots.ty(slot).into_iter().collect();
            while let Some(ty) = pending.pop() {
                let Some(found) = self.mir.types.get(ty) else {
                    continue;
                };
                if let Type::Union(arms) = found
                    && seen.insert(ty)
                {
                    self.arms(site, slot, ty, arms);
                }
                pending.extend(found.children());
            }
        });
    }

    /// The arms of the union `ty`, first met in the type of `slot`.
    fn arms(&mut self, site: &Site<'run>, slot: Slot, ty: TypeId, arms: &[TypeId]) {
        let whole = self.walk.slots.loss_in(site.owner, ty);
        for arm in arms {
            let own = self.walk.slots.loss_in(site.owner, *arm);
            let Some(loss) = own.or(whole) else {
                self.count(&site.file, UseKind::UnionArm, Typedness::Concrete);
                continue;
            };
            self.count(&site.file, UseKind::UnionArm, Typedness::Erased);
            let rust = self.walk.slots.rust_in(site.owner, *arm);
            let traced = self.walk.origin_of_part(slot, loss);
            self.record(
                &site.file,
                UseKind::UnionArm,
                slot,
                (Some(*arm), rust),
                traced,
            );
        }
    }

    /// The declared fields and module variables.
    fn declarations(&mut self) {
        let krate = self.walk.slots.krate;
        for item in &krate.items {
            let (record, fields) = match item {
                Item::Class(class) => (class.name, &class.fields),
                Item::Interface(interface) => (interface.name, &interface.fields),
                Item::Function(_)
                | Item::TypeAlias(_)
                | Item::Const(_)
                | Item::MutableGlobal(_) => continue,
            };
            for field in fields {
                self.declaration(Slot::Field(record, field.name), Some(field.span));
            }
        }
        for index in (0u32..).zip(&self.mir.globals).map(|(index, _)| index) {
            let slot = Slot::Global(index);
            self.declaration(slot, self.walk.slots.span(slot));
        }
    }

    /// One declared slot, where the program has it.
    fn declaration(&mut self, slot: Slot, span: Option<Span>) {
        if self.walk.slots.ty(slot).is_some() {
            let file = self.walk.slots.file_of(span);
            self.slot(&file, UseKind::Slot, slot);
        }
    }
}

/// The value an operation keeps as it is, at another type at most.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "recognises the operations that only convert; every other one computes"
)]
const fn kept_operand(value: &Rvalue) -> Option<&Operand> {
    match value {
        Rvalue::Use(operand)
        | Rvalue::UnknownCast { value: operand, .. }
        | Rvalue::BoxPrimitive { value: operand }
        | Rvalue::PyValueRead { value: operand, .. } => Some(operand),
        _ => None,
    }
}
