//! Which value a program hands to which slot, and the types of both.
//!
//! A value keeps its own type at a slot of another one, so what the two types
//! make of it (one array seen at two element types, a record seen as another)
//! is read off these flows.

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};

use crate::list_escape::BodyKey;
use crate::{
    BasicBlock, Callee, Constant, FuncId, LocalDecl, LocalId, Mir, Operand, Place, Rvalue,
    Statement, Terminator,
};

/// The declared fields of the program's records, heritage included.
pub trait RecordTypes {
    /// The type of the field `field` of the record `record`.
    fn field(&self, record: Symbol, field: Symbol) -> Option<TypeId>;
    /// The type of the property spelled `key` in source.
    fn property(&self, record: Symbol, key: &str) -> Option<TypeId>;
    /// Every field with its type.
    fn fields(&self, record: Symbol) -> Vec<(Symbol, TypeId)>;
}

/// `ty` without its optional layers.
fn strip_optionals(mir: &Mir, mut ty: TypeId) -> TypeId {
    while let Some(Type::Optional(inner, _)) = mir.types.get(ty) {
        ty = *inner;
    }
    ty
}

/// The declared type of `local` in `locals`.
fn declared_local_type(locals: &[LocalDecl], local: LocalId) -> Option<TypeId> {
    locals.get(local.index()).map(|decl| decl.ty)
}

/// Whose type parameters a slot's type spells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlotOwner {
    /// The body's, assigned the operand as it is: this local.
    Local(LocalId),
    /// The body's: an element of one of its containers, or its return.
    Body,
    /// The declaration's that holds the slot: a callee's parameter, a record's
    /// field. The use may have them at other types.
    Declaration,
}

/// What the flows of one body are read off.
#[derive(Clone, Copy, Debug)]
pub struct FlowBody<'mir> {
    /// Its locals.
    pub locals: &'mir [LocalDecl],
    /// Its blocks.
    pub blocks: &'mir [BasicBlock],
    /// The type it returns.
    pub return_ty: TypeId,
}

/// Call `hand(operand, slot, owner)` for every operand one body hands to a slot,
/// with the slot's declared type.
///
/// These are the operands an assignment, a call and a `return` hand over, and with `parts` also
/// those that become a part of a record, a container or a global.
pub fn for_each_operand_flow(
    mir: &Mir,
    records: &impl RecordTypes,
    body: FlowBody<'_>,
    parts: bool,
    mut hand: impl FnMut(&Operand, TypeId, SlotOwner),
) {
    let FlowBody {
        locals,
        blocks,
        return_ty,
    } = body;
    let strip = |ty| strip_optionals(mir, ty);
    let local_ty = declared_local_type;
    for block in blocks {
        for statement in &block.statements {
            if let Statement::Assign {
                dest,
                value: Rvalue::Use(operand),
            } = statement
                && let Some(slot) = local_ty(locals, *dest)
            {
                hand(operand, slot, SlotOwner::Local(*dest));
            }
            if !parts {
                continue;
            }
            match statement {
                Statement::Assign {
                    value: Rvalue::Struct { class, fields },
                    ..
                } => {
                    for (field, operand) in fields {
                        if let Some(slot) = records.field(*class, *field) {
                            hand(operand, slot, SlotOwner::Declaration);
                        }
                    }
                }
                // A record literal is a keyed aggregate at a record
                // type: each value lands in the property its key names.
                Statement::Assign {
                    dest,
                    value: Rvalue::Dict(entries),
                } => {
                    if let Some(Type::Class { name, .. }) =
                        local_ty(locals, *dest).and_then(|ty| mir.types.get(strip(ty)))
                    {
                        for (key, operand) in entries {
                            let Operand::Const(Constant::String(property)) = key else {
                                continue;
                            };
                            if let Some(slot) = records.property(*name, property) {
                                hand(operand, slot, SlotOwner::Declaration);
                            }
                        }
                    }
                }
                Statement::Assign {
                    dest,
                    value: Rvalue::List(items),
                } => {
                    if let Some(Type::List(element)) =
                        local_ty(locals, *dest).and_then(|ty| mir.types.get(strip(ty)))
                    {
                        for operand in items {
                            hand(operand, *element, SlotOwner::Body);
                        }
                    }
                }
                Statement::Assign {
                    value: Rvalue::GlobalSet { global, value },
                    ..
                } => {
                    if let Some(slot) = usize::try_from(*global)
                        .ok()
                        .and_then(|index| mir.globals.get(index))
                    {
                        hand(value, slot.ty, SlotOwner::Declaration);
                    }
                }
                Statement::Assign {
                    value: Rvalue::ClosureCall { callee, args },
                    ..
                } => {
                    if let Some(Type::Function(function)) = callee
                        .local()
                        .and_then(|local| local_ty(locals, local))
                        .and_then(|ty| mir.types.get(strip(ty)))
                    {
                        for (operand, slot) in args.iter().zip(&function.params) {
                            hand(operand, *slot, SlotOwner::Declaration);
                        }
                    }
                }
                Statement::AssignPlace {
                    place: Place::Field { base, field },
                    value: Rvalue::Use(operand),
                } => {
                    if let Some(Type::Class { name, .. }) =
                        local_ty(locals, *base).and_then(|ty| mir.types.get(strip(ty)))
                        && let Some(slot) = records.field(*name, *field)
                    {
                        hand(operand, slot, SlotOwner::Declaration);
                    }
                }
                Statement::Assign { .. }
                | Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => {}
            }
        }
        match &block.terminator {
            Some(Terminator::Call {
                callee,
                args: passed,
                ..
            }) => {
                let args: &[Operand] = passed;
                let static_params = |function: &FuncId| -> Vec<TypeId> {
                    usize::try_from(function.0)
                        .ok()
                        .and_then(|index| mir.functions.get(index))
                        .map_or_default(|target| {
                            target
                                .params
                                .iter()
                                .filter_map(|param| local_ty(&target.locals, *param))
                                .collect()
                        })
                };
                // `(arguments, parameter types)`: a base initializer's
                // first argument is the derived receiver, and the rest are
                // the base constructor's own arguments (`super(record)`).
                let (handed, params) = match callee {
                    Callee::Static(function, _) => (args, static_params(function)),
                    Callee::BaseInit(function) => {
                        (args.get(1..).unwrap_or_default(), static_params(function))
                    }
                    Callee::Indirect(operand) => {
                        let params = operand
                            .local()
                            .and_then(|local| local_ty(locals, local))
                            .and_then(|ty| mir.types.get(strip(ty)));
                        if let Some(Type::Function(function)) = params {
                            (args, function.params.clone())
                        } else {
                            (args, Vec::new())
                        }
                    }
                    // A builtin's or an op's operands are not parameters
                    // of a body: what they keep is read beside the
                    // container they write (see above).
                    Callee::Builtin(_) | Callee::Op(..) => (args, Vec::new()),
                };
                for (operand, slot) in handed.iter().zip(params) {
                    hand(operand, slot, SlotOwner::Declaration);
                }
            }
            Some(Terminator::Return(operand)) => {
                hand(operand, return_ty, SlotOwner::Body);
            }
            _ => {}
        }
    }
}

/// The scan behind [`for_each_value_flow`] (`parts` off) and
/// [`for_each_value_flow_into_parts`] (`parts` on), with the body and the
/// operand of each flow: `flow(body, operand, source, slot)`.
pub fn for_each_typed_flow(
    mir: &Mir,
    records: &impl RecordTypes,
    parts: bool,
    mut flow: impl FnMut(BodyKey, &Operand, TypeId, TypeId),
) {
    let strip = |ty| strip_optionals(mir, ty);
    let local_ty = declared_local_type;
    let mut scan = |key: BodyKey, body: FlowBody<'_>| {
        let locals = body.locals;
        for_each_operand_flow(mir, records, body, parts, |operand, slot, _| {
            let (Operand::Copy(place) | Operand::Move(place)) = operand else {
                return;
            };
            let handed = match place {
                Place::Local(local) => local_ty(locals, *local),
                // A value read out of a record's field or a container's
                // element, handed on without a local of its own.
                Place::Field { base, field } if parts => {
                    match local_ty(locals, *base).and_then(|ty| mir.types.get(strip(ty))) {
                        Some(Type::Class { name, .. }) => records.field(*name, *field),
                        _ => None,
                    }
                }
                Place::Index { base, .. } if parts => {
                    match local_ty(locals, *base).and_then(|ty| mir.types.get(strip(ty))) {
                        Some(Type::List(element) | Type::Dict(_, element)) => Some(*element),
                        _ => None,
                    }
                }
                Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => None,
            };
            if let Some(source) = handed {
                flow(key, operand, source, slot);
            }
        });
    };
    for function in &mir.functions {
        scan(
            BodyKey::Function(function.id),
            FlowBody {
                locals: &function.locals,
                blocks: &function.blocks,
                return_ty: function.return_ty,
            },
        );
    }
    for closure in &mir.closures {
        scan(
            BodyKey::Closure(closure.id),
            FlowBody {
                locals: &closure.locals,
                blocks: &closure.blocks,
                return_ty: closure.return_ty,
            },
        );
    }
}

/// The element types an array is seen at together: those of the lists inside
/// the values followed and of the list slots they land in, at any depth.
#[derive(Debug, Default)]
pub struct ListElementPairs {
    /// The type pairs already followed.
    seen: HashSet<(TypeId, TypeId)>,
    /// The pairs of different element types.
    found: HashSet<(TypeId, TypeId)>,
}

impl ListElementPairs {
    /// The pairs `(held, slot)` found.
    #[must_use]
    pub fn into_found(self) -> HashSet<(TypeId, TypeId)> {
        self.found
    }

    /// Follow a value of the first type of `pair` seen as the second.
    pub fn follow(&mut self, mir: &Mir, records: &impl RecordTypes, pair: (TypeId, TypeId)) {
        let mut work = vec![pair];
        while let Some((from, to)) = work.pop() {
            let (held, wanted) = (strip_optionals(mir, from), strip_optionals(mir, to));
            if held == wanted || !self.seen.insert((held, wanted)) {
                continue;
            }
            match (mir.types.get(held), mir.types.get(wanted)) {
                (Some(Type::List(source_item)), Some(Type::List(target_item))) => {
                    if source_item != target_item {
                        self.found.insert((*source_item, *target_item));
                    }
                    work.push((*source_item, *target_item));
                }
                (Some(Type::Dict(_, source_item)), Some(Type::Dict(_, target_item))) => {
                    work.push((*source_item, *target_item));
                }
                (Some(Type::Tuple(source_items)), Some(Type::Tuple(target_items))) => {
                    work.extend(
                        source_items
                            .iter()
                            .copied()
                            .zip(target_items.iter().copied()),
                    );
                }
                (Some(Type::Class { name: own, .. }), Some(Type::Class { name: seen_as, .. })) => {
                    for (field, ty) in records.fields(*seen_as) {
                        if let Some(own_ty) = records.field(*own, field) {
                            work.push((own_ty, ty));
                        }
                    }
                }
                (_, Some(Type::Union(arms))) => {
                    work.extend(arms.iter().map(|arm| (held, *arm)));
                }
                _ => {}
            }
        }
    }
}
