//! Which record fields the program can write after something points to the
//! record (`docs/design/memory.md` §6, "Early and late references").
//!
//! A field written only while nothing points to its record yet leads to an
//! older value, so it cannot close a reference cycle: `early_only` in
//! `proofs/src/Cycle.antt`. The write is *early*; any other is *late*.
//!
//! # Early writes
//!
//! A record literal's own fields are early. So is a write `x.f = v` when `x` is
//! *private* at every moment: each of its definitions makes a new record, and it
//! is only read as the base of a field, copied to a private local, returned, or
//! handed to a base class's constructor (`super(..)`) whose own instance is
//! private. A constructor that only stores its arguments is the common case.
//! Calling a method on `this`, capturing it, or storing it anywhere is a use
//! that may keep a reference, and then every write through it is late.
//!
//! Private locals that copy each other, and the instance of a base constructor
//! and those handed to it, stand or fall together: one use that shares one of
//! them makes the writes through all of them late. That is more than needed
//! (the write may come before the use), and asks for no order.
//!
//! # Late writes
//!
//! A late write counts for its field's *name*, in every record: the record may
//! be written through a base class, an interface, a union or an erased view of
//! it. A write whose field is only known when the program runs (`x[k] = v`, a
//! property definition, a store into a dictionary that may be a live view of a
//! record) counts for every field.
//!
//! A write of a primitive or an absent value adds no reference and counts for
//! nothing.

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    BasicBlock, Body, Callee, FuncId, GlobalProjection, LocalId, Mir, Operand, Place, Rvalue,
    Statement, Terminator,
};

use super::is_leaf;

/// The fields a program can write late, see the module docs.
#[derive(Debug, Default)]
pub(super) struct LateWrites {
    /// Whether some write may reach any field.
    any_field: bool,
    /// The source names of the fields written late.
    names: HashSet<String>,
}

impl LateWrites {
    /// The late writes of `mir`.
    pub(super) fn of(mir: &Mir) -> Self {
        let shared = SharedRecords::of(mir);
        let mut late = Self::default();
        for (index, body) in bodies(mir).enumerate() {
            for block in body.blocks {
                for statement in &block.statements {
                    late.statement(mir, body, statement, |base| {
                        shared.reaches(index, base)
                    });
                }
                if let Some(Terminator::Call {
                    callee: Callee::Op(op, _),
                    ..
                }) = &block.terminator
                {
                    late.operation(mir, body, op);
                }
            }
        }
        late
    }

    /// Whether the field `name` can be written late.
    pub(super) fn reaches(&self, mir: &Mir, name: Symbol) -> bool {
        self.any_field || source_name(mir, name).is_none_or(|name| self.names.contains(name))
    }

    /// Notes what `statement` writes; `is_shared` says whether something may
    /// point to the record a local holds.
    fn statement(
        &mut self,
        mir: &Mir,
        body: Body<'_>,
        statement: &Statement,
        is_shared: impl Fn(LocalId) -> bool,
    ) {
        match statement {
            Statement::Assign { value, .. } => self.operation(mir, body, value),
            Statement::AssignPlace { place, value } => {
                self.operation(mir, body, value);
                if stores_no_reference(mir, body, value) {
                    return;
                }
                match place {
                    Place::Local(_) => {}
                    Place::Field { base, field } => {
                        if is_shared(*base) {
                            self.field(mir, *field);
                        }
                    }
                    Place::Global {
                        projection: GlobalProjection::Field(field),
                        ..
                    } => self.field(mir, *field),
                    Place::Index { base, .. } => {
                        self.keyed_store(mir, body.local_decl(*base).map(|decl| decl.ty));
                    }
                    Place::Global {
                        base,
                        projection: GlobalProjection::Index { .. },
                    } => self.keyed_store(mir, mir.global(*base).map(|global| global.ty)),
                }
            }
            Statement::DictEntryUpdate { base, value, .. } => {
                self.operation(mir, body, value);
                self.keyed_store(mir, body.local_decl(*base).map(|decl| decl.ty));
            }
            Statement::StorageLive(_) => {}
        }
    }

    /// Notes a late write of `field`.
    fn field(&mut self, mir: &Mir, field: Symbol) {
        match source_name(mir, field) {
            Some(name) => {
                self.names.insert(name.to_owned());
            }
            None => self.any_field = true,
        }
    }

    /// Notes a store under a key into a value of type `ty`: into a list or a
    /// map, whose elements are always late, or possibly into a record.
    fn keyed_store(&mut self, mir: &Mir, ty: Option<TypeId>) {
        let record = match ty.and_then(|ty| mir.types.get(ty)) {
            Some(Type::List(_) | Type::JsMap(..) | Type::Set(_) | Type::Tuple(_)) => false,
            // A dictionary can be a live view of a record
            // (`crate::dict_adoption`).
            Some(Type::Dict(_, item)) => !is_leaf(mir, *item),
            _ => true,
        };
        self.any_field |= record;
    }

    /// Notes what an operation writes besides its destination.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the listed operations define properties; every operation that mutates an operand states it in the op table"
    )]
    fn operation(&mut self, mir: &Mir, body: Body<'_>, value: &Rvalue) {
        match value {
            Rvalue::DefineProperties { .. }
            | Rvalue::SetPrototypeOf { .. }
            | Rvalue::CallableObjectAssign { .. }
            | Rvalue::VitestSpyOn { .. } => self.any_field = true,
            _ => {
                if let Some(receiver) = value.mutated_receiver() {
                    let ty = receiver
                        .local()
                        .and_then(|local| body.local_decl(local))
                        .map(|decl| decl.ty);
                    self.keyed_store(mir, ty);
                }
            }
        }
    }
}

/// The name `symbol` has in the source.
fn source_name(mir: &Mir, symbol: Symbol) -> Option<&str> {
    mir.names.get(symbol).or_else(|| mir.symbols.get(symbol))
}

/// Whether `value` is a constant or a primitive held by a local: storing it
/// adds no reference.
fn stores_no_reference(mir: &Mir, body: Body<'_>, value: &Rvalue) -> bool {
    match value {
        Rvalue::Use(Operand::Const(_)) => true,
        Rvalue::Use(operand) => operand
            .local()
            .and_then(|local| body.local_decl(local))
            .is_some_and(|decl| is_leaf(mir, decl.ty)),
        _ => false,
    }
}

/// Every body of the program: the functions by their index, then the closures.
fn bodies(mir: &Mir) -> impl Iterator<Item = Body<'_>> {
    mir.functions
        .iter()
        .map(smelt_mir::MirFunction::body)
        .chain(mir.closures.iter().map(smelt_mir::MirClosure::body))
}

/// The locals whose record something may point to, by body and local.
struct SharedRecords {
    /// Every local that is not private, see the module docs.
    locals: HashSet<(usize, LocalId)>,
    /// The locals with a definition this analysis read: any other holds a
    /// record of unknown origin.
    defined: HashSet<(usize, LocalId)>,
    /// Pairs that are private only together.
    links: Vec<[(usize, LocalId); 2]>,
}

impl SharedRecords {
    /// The shared locals of `mir`.
    fn of(mir: &Mir) -> Self {
        let mut shared = Self {
            locals: HashSet::new(),
            defined: HashSet::new(),
            links: Vec::new(),
        };
        for (index, function) in mir.functions.iter().enumerate() {
            shared
                .locals
                .extend(function.params.iter().map(|param| (index, *param)));
        }
        for (index, closure) in mir.closures.iter().enumerate() {
            let body = mir.functions.len().saturating_add(index);
            shared.locals.extend(
                closure
                    .params
                    .iter()
                    .copied()
                    .chain(closure.captures.iter().filter_map(|it| it.target_local))
                    .map(|local| (body, local)),
            );
        }
        for (index, body) in bodies(mir).enumerate() {
            for block in body.blocks {
                shared.block(mir, index, block);
            }
        }
        shared.spread();
        shared
    }

    /// Notes what the statements and the terminator of `block`, in the body
    /// `body`, say about its locals.
    fn block(&mut self, mir: &Mir, body: usize, block: &BasicBlock) {
        for statement in &block.statements {
            match statement {
                Statement::Assign { dest, value }
                | Statement::AssignPlace {
                    place: Place::Local(dest),
                    value,
                } => self.definition(body, *dest, value),
                Statement::AssignPlace { place, value } => {
                    if let Place::Index { base, .. } = place {
                        self.locals.insert((body, *base));
                    }
                    self.uses(body, value);
                }
                Statement::DictEntryUpdate {
                    base,
                    index,
                    default,
                    current,
                    value,
                } => {
                    self.locals.extend([(body, *base), (body, *current)]);
                    self.use_of(body, index);
                    self.use_of(body, default);
                    self.uses(body, value);
                }
                Statement::StorageLive(_) => {}
            }
        }
        match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::BaseInit(base),
                args,
                dest,
                unwind,
                ..
            }) => {
                let mut args = args.iter();
                self.base_call(mir, body, *base, args.next(), *dest);
                for argument in args {
                    self.use_of(body, argument);
                }
                self.locals.extend(
                    unwind
                        .and_then(|handler| handler.exception_local)
                        .map(|local| (body, local)),
                );
            }
            Some(Terminator::Return(_)) | None => {}
            Some(terminator) => {
                terminator.reads(|operand| self.use_of(body, operand));
                for edge in terminator.edges() {
                    self.locals.extend(edge.defines.map(|local| (body, local)));
                }
            }
        }
    }

    /// Whether something may point to the record `local` of `body` holds.
    fn reaches(&self, body: usize, local: LocalId) -> bool {
        self.locals.contains(&(body, local)) || !self.defined.contains(&(body, local))
    }

    /// `dest = value`.
    fn definition(&mut self, body: usize, dest: LocalId, value: &Rvalue) {
        self.defined.insert((body, dest));
        match value {
            Rvalue::Struct { .. } => self.uses(body, value),
            Rvalue::Use(
                Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source)),
            ) => {
                self.links.push([(body, dest), (body, *source)]);
            }
            _ => {
                self.locals.insert((body, dest));
                self.uses(body, value);
            }
        }
    }

    /// `dest = super(receiver, ..)` with the constructor `base`: the receiver,
    /// the result and the instance that constructor writes are one record.
    fn base_call(
        &mut self,
        mir: &Mir,
        body: usize,
        base: FuncId,
        receiver: Option<&Operand>,
        dest: LocalId,
    ) {
        let instances = usize::try_from(base.0).ok().and_then(|index| {
            let function = mir.functions.get(index)?;
            let class = crate::base_init::constructor_class(function)?;
            let built = crate::classify::constructor_instance_local(mir, function, class)?;
            let mut instances = vec![(index, built)];
            for block in &function.blocks {
                if let Some(Terminator::Return(operand)) = &block.terminator {
                    instances.push((index, operand.local()?));
                }
            }
            Some(instances)
        });
        let receiver = receiver.and_then(Operand::local);
        self.defined.insert((body, dest));
        if let (Some(receiver), Some(instances)) = (receiver, instances) {
            self.links.push([(body, receiver), (body, dest)]);
            self.links.extend(
                instances
                    .into_iter()
                    .map(|instance| [(body, dest), instance]),
            );
        } else {
            self.locals.insert((body, dest));
            self.locals.extend(receiver.map(|local| (body, local)));
        }
    }

    /// Notes every operand of `value` as a use.
    fn uses(&mut self, body: usize, value: &Rvalue) {
        value.reads(|operand| self.use_of(body, operand));
    }

    /// Notes a use of `operand` that may keep a reference to the record it
    /// names. Reading a field keeps none.
    fn use_of(&mut self, body: usize, operand: &Operand) {
        if let Some(Place::Local(local) | Place::Index { base: local, .. }) = operand.place() {
            self.locals.insert((body, *local));
        }
    }

    /// Carries "shared" along the links until nothing changes.
    fn spread(&mut self) {
        let mut changed = true;
        while changed {
            changed = false;
            for [left, right] in &self.links {
                if self.locals.contains(left) != self.locals.contains(right) {
                    self.locals.extend([*left, *right]);
                    changed = true;
                }
            }
        }
    }
}
