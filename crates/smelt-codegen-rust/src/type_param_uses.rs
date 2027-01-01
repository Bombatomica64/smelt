//! What each use of a type parameter in a body needs of it.
//!
//! A type parameter of a function stays a Rust generic when nothing in the
//! body needs more than an opaque value: it is moved, copied, handed on, or
//! asked a question its bounds answer. This module is the record of the uses
//! that need more. Each entry names the parameter, the place in the MIR and
//! the reason, so the decision ([`crate::emitter`]'s `generic_decision`), the
//! attribution of an erased generic and a conversion planned at that place all
//! read the same fact.
//!
//! Two walks fill it:
//!
//! - [`inspections`], here, finds the operations that read INTO a value of the
//!   parameter. It reads the MIR alone, so its answer never depends on what
//!   any other function decided.
//! - `emitter::type_param_seams` finds the places where a container holding
//!   the parameter meets the erased value and would be rebuilt there. It reads
//!   what the functions called decided.
//!
//! # Why the rule is inverted
//!
//! A value of an opaque type supports one operation: being moved. So it is
//! enough to know the operations that relocate their operands
//! ([`crate::item_use`], which answers for every operation) and to treat every
//! other read of a `T`-typed operand as an inspection.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the lifting gate and the emitter"
)]

use std::collections::{BTreeMap, HashSet};

use smelt_hir::{PrimitiveCastOp, Symbol, Type, TypeId, UnaryOp};
use smelt_mir::{
    BasicBlock, BodyOwner, Callee, FuncId, LocalDecl, LocalId, Mir, MirBody, MirFunction, Operand,
    Place, Rvalue, Statement, Terminator,
};

use crate::generic_bindings::type_param_occurs;
use crate::generic_inspection::{self, InspectedBody, operand_is_bare_type_param};
use crate::generic_lifting::{self, is_absent_constant};
use crate::item_use::{Answer, ItemUse};
use crate::missing_elements::{HeldMissing, Question};

/// Why a use of a type parameter needs more than an opaque value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum UseReason {
    /// A member is read out of the value or written into it.
    Member,
    /// The value, or an operation on it, is answered only by what it holds at
    /// run time.
    Inspected,
    /// The value is taken as something else built from the parameter, or as a
    /// function.
    Reinterpreted,
    /// A slot of the parameter's type is filled with a value of another type.
    FilledFromAnotherType,
    /// A branch asks what the value holds.
    Branched,
    /// The value keys a map, which compares keys as erased values.
    MapKey,
    /// A container of the parameter is stored or returned where the erased
    /// value is held, which copies it.
    CopiedIntoErased,
    /// A container of the parameter is an argument of a function that takes
    /// it erased, which copies it.
    CopiedIntoArgument,
    /// An erased container is taken as a container of the parameter, which
    /// copies it.
    RebuiltFromErased,
    /// `null` is stored where the only absent value is `undefined`.
    OtherAbsence,
    /// The parameter is the argument list of a function that is called with, or
    /// taken as one that gives, a list of erased values: only a list of known
    /// length can be a tuple.
    ArgumentList,
    /// A function that keeps the parameter erased gives a value it only claims
    /// to be of it ([`crate::claimed_params`]).
    Claimed,
    /// A recursion calls the function with ever larger types built from the
    /// parameter ([`crate::growing_instances`]).
    GrowsInRecursion,
}

impl UseReason {
    /// The stable text of the reason, for reports.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Member => "a member of a value of it is read or written",
            Self::Inspected => "an operation reads what a value of it holds",
            Self::Reinterpreted => "a value of it is taken as another type built from it",
            Self::FilledFromAnotherType => "a slot of its type is filled from another type",
            Self::Branched => "a branch reads what a value of it holds",
            Self::MapKey => "it keys a map",
            Self::CopiedIntoErased => "a container of it would be copied into an erased slot",
            Self::CopiedIntoArgument => "a container of it would be copied into an erased argument",
            Self::RebuiltFromErased => "an erased container would be copied into a container of it",
            Self::OtherAbsence => "`null` is stored where its absent value is `undefined`",
            Self::ArgumentList => "its argument list is given as a list of erased values",
            Self::Claimed => "a value a callback gave an erased function is claimed to be of it",
            Self::GrowsInRecursion => "a recursion instantiates it without end",
        }
    }
}

/// The place of a use in the MIR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UseSite {
    /// The body, the function's own or that of a closure in it.
    pub(crate) owner: BodyOwner,
    /// The position of the block in that body.
    pub(crate) block: usize,
    /// The statement in the block; `None` for its terminator.
    pub(crate) statement: Option<usize>,
    /// The local read, where one operand is to blame.
    pub(crate) operand: Option<LocalId>,
}

/// One use that needs more than an opaque value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TypeParamUse {
    /// The type parameter used.
    pub(crate) param: Symbol,
    /// Where; `None` for a reason that holds of the whole function.
    pub(crate) site: Option<UseSite>,
    /// What the use needs.
    pub(crate) reason: UseReason,
}

/// The uses that keep type parameters erased, by function, each function's in
/// the order they were found.
#[derive(Clone, Debug, Default)]
pub(crate) struct TypeParamUses {
    /// The entries of each function that has some.
    by_function: BTreeMap<FuncId, Vec<TypeParamUse>>,
}

impl TypeParamUses {
    /// Record `found` as uses in `function`.
    pub(crate) fn record(
        &mut self,
        function: FuncId,
        found: impl IntoIterator<Item = TypeParamUse>,
    ) {
        let mut uses = found.into_iter().peekable();
        if uses.peek().is_some() {
            self.by_function.entry(function).or_default().extend(uses);
        }
    }

    /// The uses recorded in `function`.
    pub(crate) fn of(&self, function: FuncId) -> &[TypeParamUse] {
        self.by_function.get(&function).map_or(&[], Vec::as_slice)
    }

    /// Whether no type parameter is kept erased by a use.
    pub(crate) fn is_empty(&self) -> bool {
        self.by_function.is_empty()
    }

    /// The first use that keeps `param` of `function` erased.
    pub(crate) fn first(&self, function: FuncId, param: Symbol) -> Option<&TypeParamUse> {
        self.of(function).iter().find(|used| used.param == param)
    }
}

/// Every operation of `function`, closures included, that reads into a value
/// of its type parameter `param`.
///
/// `missing` answers whether the function may hold a missing value of a `T`
/// ([`crate::missing_elements`]).
pub(crate) fn inspections<'held>(
    mir: &'held Mir,
    function: &'held MirFunction,
    param: Symbol,
    missing: &'held dyn Fn() -> HeldMissing<'held>,
) -> Vec<TypeParamUse> {
    let is_date = crate::bound_traits::type_param_is_date_bounded(mir, function, param);
    let is_bounded =
        crate::bound_traits::declared_bounds(mir, &function.type_params).contains_key(&param);
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut pending = vec![function.as_mir_body()];
    while let Some(body) = pending.pop() {
        let mut walk = BodyWalk {
            mir,
            owner: body.owner,
            locals: body.locals,
            param,
            is_date,
            is_bounded,
            language: function.language,
            absent: absent_locals(body.blocks),
            inspected: InspectedBody::of(mir, body.owner, (body.locals, body.blocks), missing),
        };
        walk.blocks(body.blocks, &mut found);
        let return_ty = match body.owner {
            BodyOwner::Function(_) => Some(function.return_ty),
            BodyOwner::Closure(id) => mir.closure(id).map(|closure| closure.return_ty),
        };
        found.extend(return_ty.and_then(|ty| walk.lost_in_erased_slot(body, ty)));
        for id in closures_made(body.blocks) {
            if seen.insert(id)
                && let Some(closure) = mir.body(BodyOwner::Closure(id))
            {
                pending.push(closure);
            }
        }
    }
    found
}

/// Visit the body of `function` and of every closure made in it, however deep:
/// its locals, its blocks and the type it returns.
pub(crate) fn for_each_body_of(
    mir: &Mir,
    function: &MirFunction,
    mut visit: impl FnMut(&[LocalDecl], &[BasicBlock], TypeId),
) {
    visit(&function.locals, &function.blocks, function.return_ty);
    let mut seen = HashSet::new();
    let mut pending: Vec<_> = closures_made(&function.blocks).collect();
    while let Some(id) = pending.pop() {
        if seen.insert(id)
            && let Some(closure) = mir.closures.get(id.index())
        {
            visit(&closure.locals, &closure.blocks, closure.return_ty);
            pending.extend(closures_made(&closure.blocks));
        }
    }
}

/// The closures `blocks` make.
pub(crate) fn closures_made(blocks: &[BasicBlock]) -> impl Iterator<Item = smelt_mir::ClosureId> {
    blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| match statement {
            Statement::Assign {
                value: Rvalue::Closure { id, .. },
                ..
            }
            | Statement::AssignPlace {
                value: Rvalue::Closure { id, .. },
                ..
            } => Some(*id),
            Statement::Assign { .. }
            | Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => None,
        })
}

/// Locals that are given an absent value (`t = none`), the operand a lowered
/// `x === undefined` compares against.
fn absent_locals(blocks: &[BasicBlock]) -> HashSet<LocalId> {
    blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| match statement {
            Statement::Assign {
                dest,
                value: Rvalue::Use(operand),
            } if is_absent_constant(operand) => Some(*dest),
            Statement::Assign { .. }
            | Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => None,
        })
        .collect()
}

/// Whether a value of type `ty` crosses the erased seam whole, rebuilding no
/// structure around a type parameter: `unknown`, a type parameter, an
/// optional of either, or a union each of whose arms is one of those or a
/// scalar (`T | string`, `T | number | null`).
///
/// A bare `T` crosses through `IntoSmeltUnknown` / `SmeltFromUnknown` as
/// itself. A union of such arms is a generic enum (`SmeltUnionN<T>`) whose
/// recovery from the carrier picks one arm by the value's run-time tag and
/// recovers that arm whole: the `T` arm as a bare `T`, a scalar arm by value
/// (it has no identity a copy could lose). A container of `T` (`T[]`,
/// `Box<T>`) or a union holding one is rebuilt element by element, which is
/// a snapshot of the object, not the object.
pub(crate) fn crosses_whole(mir: &Mir, ty: TypeId) -> bool {
    let payload = smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
    match mir.types.get(payload) {
        Some(Type::Unknown | Type::TypeParam { .. }) => true,
        Some(Type::Union(members)) => members.iter().all(|member| {
            crosses_whole(mir, *member)
                || mir.types.get(*member).is_some_and(|kind| {
                    is_scalar(kind) || matches!(kind, Type::None(_) | Type::Never)
                })
        }),
        _ => false,
    }
}

/// One body walked for one type parameter.
struct BodyWalk<'a> {
    /// The program.
    mir: &'a Mir,
    /// The body.
    owner: BodyOwner,
    /// Its locals.
    locals: &'a [LocalDecl],
    /// The type parameter looked for.
    param: Symbol,
    /// Whether the parameter is bounded by `Date`.
    is_date: bool,
    /// Whether the function bounds the parameter by a class or an interface.
    is_bounded: bool,
    /// The language the function was written in.
    language: smelt_hir::Language,
    /// See [`absent_locals`].
    absent: HashSet<LocalId>,
    /// What a question about one value depends on.
    inspected: InspectedBody<'a>,
}

/// A use found at one statement or terminator: the reason, and the local read.
type Found = Option<(UseReason, Option<LocalId>)>;

impl BodyWalk<'_> {
    /// Add every use in `blocks` to `found`.
    fn blocks(&mut self, blocks: &[BasicBlock], found: &mut Vec<TypeParamUse>) {
        for (block, content) in blocks.iter().enumerate() {
            self.inspected.block = Some(block);
            let mut add = |statement: Option<usize>, use_found: Found| {
                found.extend(use_found.map(|(reason, operand)| TypeParamUse {
                    param: self.param,
                    site: Some(UseSite {
                        owner: self.owner,
                        block,
                        statement,
                        operand,
                    }),
                    reason,
                }));
            };
            for (at, statement) in content.statements.iter().enumerate() {
                add(Some(at), self.statement(statement));
            }
            add(
                None,
                content
                    .terminator
                    .as_ref()
                    .and_then(|end| self.terminator(end)),
            );
        }
        self.inspected.block = None;
    }

    /// The first value of the parameter that may be missing and that a slot of the
    /// erased type takes in `body`, which returns a `return_ty`: as an argument, an
    /// item or a property. It would hold the type argument's default there, where
    /// JavaScript has `undefined`.
    fn lost_in_erased_slot(&self, body: MirBody<'_>, return_ty: TypeId) -> Option<TypeParamUse> {
        let mut lost = None;
        crate::classify::for_each_operand_flow(
            self.mir,
            (body.locals, body.blocks),
            return_ty,
            true,
            |operand, slot, _| {
                let is_erased = matches!(self.payload_of(slot), Some(Type::Unknown));
                if lost.is_none() && is_erased && self.is_missing_bare(operand) {
                    lost = base_local(operand);
                }
            },
        );
        lost.map(|operand| TypeParamUse {
            param: self.param,
            site: Some(UseSite {
                owner: self.owner,
                block: 0,
                statement: None,
                operand: Some(operand),
            }),
            reason: UseReason::Inspected,
        })
    }

    /// Whether `operand` is a bare value of the parameter that may be missing.
    fn is_missing_bare(&self, operand: &Operand) -> bool {
        self.is_bare(operand) && self.inspected.may_be_missing(operand, Question::Presence)
    }

    /// The type of `local`.
    fn local_ty(&self, local: LocalId) -> Option<TypeId> {
        self.locals.get(local.index()).map(|decl| decl.ty)
    }

    /// Whether the type of `local` mentions the parameter.
    fn local_mentions(&self, local: LocalId) -> bool {
        self.local_ty(local)
            .is_some_and(|ty| type_param_occurs(self.mir, ty, self.param))
    }

    /// Whether `operand` reads a local whose type mentions the parameter.
    ///
    /// A projection is attributed to its base local's type, except for a field
    /// that holds none (`box.label` of a `Box<T>`, [`Self::field_holds_none`]).
    /// A global's cell has no local and its type is no lifting candidate.
    fn mentions(&self, operand: &Operand) -> bool {
        base_local(operand).is_some_and(|local| self.local_mentions(local))
            && !self.field_holds_none(operand)
    }

    /// Whether `operand` reads a field that holds no value of a type parameter:
    /// its declared type names none, or only ones of the record that the record
    /// has at a type without any (`pair.count` of a `Pair<T, int>` declared
    /// `count: U`).
    fn field_holds_none(&self, operand: &Operand) -> bool {
        let Some(ty) = self.field_ty(operand) else {
            return false;
        };
        let names_none = |held: TypeId| {
            !crate::generic_bindings::visit_type_params(self.mir, held, &mut |_| true)
        };
        let owner = operand
            .place()
            .and_then(|place| crate::place_types::owner_ty(self.mir, self.locals, place));
        let Some(Type::Class { name, args }) = owner.and_then(|held| self.mir.types.get(held))
        else {
            return names_none(ty);
        };
        let declared = crate::structural_views::record_type_params(self.mir, *name);
        !crate::generic_bindings::visit_type_params(self.mir, ty, &mut |param| {
            let position = declared.iter().position(|own| *own == param);
            !position
                .and_then(|index| args.get(index))
                .is_some_and(|arg| names_none(*arg))
        })
    }

    /// Whether `value` is `record?.name` of a field that holds none
    /// ([`Self::field_holds_none`]): whether the record is there is all it asks.
    fn chains_past_none(&self, value: &Rvalue) -> bool {
        let Rvalue::OptionalField { receiver, field } = value else {
            return false;
        };
        receiver.local().is_some_and(|base| {
            self.field_holds_none(&Operand::Copy(Place::Field {
                base,
                field: *field,
            }))
        })
    }

    /// The declared type of the field `operand` reads, if it reads one that
    /// every arm of its owner declares alike.
    fn field_ty(&self, operand: &Operand) -> Option<TypeId> {
        let Some(Place::Field { base, field }) = operand.place() else {
            return None;
        };
        let owner =
            smelt_hir::type_normalize::peel_optional(&self.mir.types, self.local_ty(*base)?).0;
        let Some(Type::Union(arms)) = self.mir.types.get(owner) else {
            return crate::place_types::field_ty(self.mir, owner, *field);
        };
        let mut declared = arms
            .iter()
            .map(|arm| crate::place_types::field_ty(self.mir, *arm, *field));
        let first = declared.next()??;
        declared
            .all(|ty| {
                ty.is_some_and(|other| {
                    other == first
                        || !crate::generic_bindings::visit_type_params(self.mir, other, &mut |_| {
                            true
                        })
                })
            })
            .then_some(first)
    }

    /// Whether `operand` reads a whole local typed as the bare parameter.
    fn is_bare(&self, operand: &Operand) -> bool {
        operand_is_bare_type_param(self.mir, self.locals, operand, self.param)
    }

    /// Whether `place` reads or writes a member of a value typed as the bare
    /// parameter; one of a container of it reads the container.
    fn projects_into(&self, place: &Place) -> bool {
        generic_lifting::place_projects_into_type_param(self.mir, self.locals, place, self.param)
    }

    /// The payload of a whole local's type, past every optional layer.
    fn payload(&self, operand: &Operand) -> Option<&Type> {
        self.payload_of(self.local_ty(operand.local()?)?)
    }

    /// [`Self::payload`] of a field too, as its record declares it. A parameter of
    /// the record is no type of what it holds here.
    fn read_payload(&self, operand: &Operand) -> Option<&Type> {
        self.payload(operand)
            .or_else(|| self.payload_of(self.field_ty(operand)?))
    }

    /// `ty` past every optional layer.
    fn payload_of(&self, ty: TypeId) -> Option<&Type> {
        self.mir
            .types
            .get(smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0)
    }

    /// Whether `operand` is typed as an optional.
    fn is_optional(&self, operand: &Operand) -> bool {
        operand
            .local()
            .and_then(|local| self.local_ty(local))
            .or_else(|| self.field_ty(operand))
            .is_some_and(|ty| matches!(self.mir.types.get(ty), Some(Type::Optional(..))))
    }

    /// Whether the truthiness of `operand` is only its presence: its payload
    /// is always truthy (a list, set, map, record, instance or function), so
    /// `!x` and a branch on `x` never read into a `T` it holds.
    fn truthiness_is_presence(&self, operand: &Operand) -> bool {
        matches!(
            self.read_payload(operand),
            Some(
                Type::List(_)
                    | Type::Set(_)
                    | Type::Dict(..)
                    | Type::JsMap(..)
                    | Type::Tuple(_)
                    | Type::Class { .. }
                    | Type::Function(_)
            )
        )
    }

    /// Whether `value` compares an absent value with one whose payload is
    /// itself never absent, so that only the presence of the optional is read,
    /// or two objects. A bare `T` may hold `null`, which the comparison then
    /// inspects.
    fn is_absence_test(&self, value: &Rvalue) -> bool {
        let Rvalue::Binary { op, lhs, rhs } = value else {
            return false;
        };
        let absent = |operand: &Operand| {
            is_absent_constant(operand)
                || operand
                    .local()
                    .is_some_and(|local| self.absent.contains(&local))
        };
        let never_nullish = |operand: &Operand| {
            self.read_payload(operand).is_some_and(|kind| {
                if let Type::Union(arms) = kind {
                    arms.iter()
                        .all(|arm| self.mir.types.get(*arm).is_some_and(is_never_nullish))
                } else {
                    is_never_nullish(kind)
                }
            })
        };
        generic_inspection::is_equality(*op)
            && ((absent(lhs) && never_nullish(rhs))
                || (absent(rhs) && never_nullish(lhs))
                // Two objects are compared by identity, whatever they hold.
                || (self.truthiness_is_presence(lhs) && self.truthiness_is_presence(rhs)))
    }

    /// The local of the first operand of `value` that `matches`.
    fn first_read(value: &Rvalue, matches: impl Fn(&Operand) -> bool) -> Option<LocalId> {
        let mut first = None;
        value.reads(|operand| {
            if first.is_none() && matches(operand) {
                first = base_local(operand);
            }
        });
        first
    }

    /// What `statement` needs of a value of the parameter.
    fn statement(&self, statement: &Statement) -> Found {
        let value = match statement {
            Statement::Assign { value, .. } => value,
            Statement::AssignPlace { place, value } => {
                // A field of a bounded `T` is written through the bound's trait,
                // which `generic_lifting::bounded_type_param_liftable` asked for
                // it; what is written has the field's type, which is no `T`.
                if self.is_bounded
                    && matches!(place, Place::Field { .. })
                    && self.projects_into(place)
                {
                    let field = Slot {
                        ty: slot_ty(self.mir, self.locals, statement),
                        local: None,
                    };
                    return self.takes_apart(field, value).or_else(|| {
                        let given = Self::first_read(value, |operand| self.mentions(operand));
                        given.map(|local| (UseReason::Inspected, Some(local)))
                    });
                }
                // `obj[key] = v` with `obj: T` writes into the `T`.
                if self.projects_into(place) {
                    return Some((UseReason::Member, None));
                }
                value
            }
            // A fused entry update and a fresh per-iteration binding cell
            // write no value a `T` projection could read.
            Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => return None,
        };
        // Filling a slot with the absent value carries no `T` at all, read from a
        // variable that holds nothing else (`d: None`) or not.
        let is_absent = |operand: &Operand| {
            is_absent_constant(operand)
                || base_local(operand)
                    .and_then(|local| self.local_ty(local))
                    .is_some_and(|ty| matches!(self.mir.types.get(ty), Some(Type::None(_))))
        };
        if let Rvalue::Use(operand) = value
            && is_absent(operand)
        {
            return None;
        }
        let slot = Slot {
            ty: slot_ty(self.mir, self.locals, statement),
            local: match statement {
                Statement::Assign { dest, .. }
                | Statement::AssignPlace {
                    place: Place::Local(dest),
                    ..
                } => Some(*dest),
                Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => None,
            },
        };
        self.operation(slot, value)
    }

    /// What the operation `value`, whose result goes to `slot`, needs of a value
    /// of the parameter.
    fn operation(&self, slot: Slot, value: &Rvalue) -> Found {
        self.takes_apart(slot, value)
            .or_else(|| self.inspects(slot, value))
    }

    /// Whether `value` takes a `T` apart: a member of it, the container or the
    /// function it is at run time.
    fn takes_apart(&self, slot: Slot, value: &Rvalue) -> Found {
        let projected = Self::first_read(value, |operand| {
            operand
                .place()
                .is_some_and(|place| self.projects_into(place))
        });
        if projected.is_some() {
            return Some((UseReason::Member, projected));
        }
        // `x?.name` with `x: T` reads a member off the `T`; the optional chain
        // only lowers to its own operation instead of a projected place.
        if let Rvalue::OptionalField { receiver, .. } | Rvalue::OptionalIndex { receiver, .. } =
            value
            && self.is_bare(receiver)
        {
            return Some((UseReason::Member, base_local(receiver)));
        }
        if let Some(found) = self.fills_argument_list(value) {
            return Some(found);
        }
        if let Some(given) = self.lost_in_erased_call(value) {
            return Some((UseReason::Inspected, Some(given)));
        }
        if generic_inspection::reinterprets_type_param(self.mir, self.locals, value, self.param) {
            return Some((
                UseReason::Reinterpreted,
                Self::first_read(value, |arg| self.is_bare(arg)),
            ));
        }
        if let Some(dest) = slot.local
            && generic_inspection::recovers_callable(self.mir, self.locals, dest, value, self.param)
        {
            return Some((
                UseReason::Reinterpreted,
                Self::first_read(value, |arg| self.is_bare(arg)),
            ));
        }
        None
    }

    /// Whether `value` calls a function whose argument list is the parameter
    /// with anything but a value of it.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "these are the calls of a function value"
    )]
    fn fills_argument_list(&self, value: &Rvalue) -> Found {
        let (callee, list) = match value {
            Rvalue::ClosureCall { callee, args } => (callee, args.last()),
            Rvalue::ClosureCallSpread { callee, args } => (callee, Some(args)),
            Rvalue::ClosureCallRest { callee, .. } => (callee, None),
            _ => return None,
        };
        let Some(Type::Function(signature)) = self.payload(callee) else {
            return None;
        };
        let (_, name) = crate::generic_bindings::argument_list_slot(self.mir, signature)?;
        let given = list.is_some_and(|operand| self.is_bare(operand));
        (name == self.param && !given).then_some((UseReason::ArgumentList, base_local(callee)))
    }

    /// The value of the parameter that may be missing among the arguments of a call
    /// of an erased function, which takes each of them erased.
    fn lost_in_erased_call(&self, value: &Rvalue) -> Option<LocalId> {
        let called = smelt_mir::list_escape::rvalue_called_operands(value);
        // Where the function is a value, it says what it takes, and not what is given to it.
        let is_value = called
            .iter()
            .any(|operand| crate::item_use::is_callee(value, operand));
        // What an erased object has under a name has no type of its own.
        let is_erased = called.iter().any(|operand| {
            operand.place().is_some()
                && (!is_value || crate::item_use::is_callee(value, operand))
                && crate::place_types::operand_ty(self.mir, self.locals, operand)
                    .is_none_or(|ty| matches!(self.mir.types.get(ty), Some(Type::Unknown)))
        });
        if !is_erased {
            return None;
        }
        Self::first_read(value, |operand| self.is_missing_bare(operand))
    }

    /// Whether `value` asks what a `T` holds, or fills a slot of it with
    /// something else.
    fn inspects(&self, slot: Slot, value: &Rvalue) -> Found {
        let used = ItemUse::of(value);
        // `x ?? fallback` on a value that is not an optional asks whether the
        // value ITSELF is nullish. A `T` answers through
        // `IntoSmeltUnknown::smelt_is_nullish` and moves whole; any other
        // value that holds a `T` is read into.
        if let Rvalue::OptionalCoalesce { optional, .. } = value
            && self.mentions(optional)
            && !self.is_optional(optional)
            && !crate::place_types::operand_ty(self.mir, self.locals, optional)
                .is_some_and(|ty| matches!(self.mir.types.get(ty), Some(Type::TypeParam { .. })))
        {
            return Some((UseReason::Inspected, base_local(optional)));
        }
        // `JSON.stringify(x)` hands the `T` to the JSON writer through a
        // method of the bound every lifted parameter carries
        // (`crate::json_typed`); a replacer whose own type mentions `T` is
        // left to the general rule.
        if let Rvalue::JsonStringify { replacer, .. } = value
            && !replacer.as_ref().is_some_and(|given| self.mentions(given))
        {
            return None;
        }
        if self.language == smelt_hir::Language::Python
            && (type_argument_answers(&used, value) || self.is_held_at_any(slot, value))
        {
            return None;
        }
        // The trait of a `Date` bound (`DateLike`) gives the date itself.
        if self.is_date && date_read(value).is_some_and(|date| self.is_bare(date)) {
            return None;
        }
        // Answered from an erased copy of each bare `T` value. Python asks by
        // methods the copies do not carry, which the type argument has.
        let of_copies = self.language == smelt_hir::Language::TypeScript
            && matches!(used.answer, Answer::Asks | Answer::Compares)
            && !slot
                .ty
                .is_some_and(|ty| type_param_occurs(self.mir, ty, self.param))
            && generic_inspection::asks_of_copies(
                self.mir,
                self.locals,
                value,
                self.param,
                &self.inspected,
            );
        if of_copies
            || generic_inspection::is_scalar_inspection(
                self.mir,
                self.locals,
                value,
                self.param,
                &self.inspected,
            )
        {
            // Asked of an empty slot, it is about the `undefined` that a slot
            // of a typed list cannot hold.
            let asks_slot = (self.inspected.missing)().gap
                && self.inspected.reads_missing(value, Question::Presence);
            return asks_slot.then(|| {
                (
                    UseReason::Inspected,
                    Self::first_read(value, |arg| self.mentions(arg)),
                )
            });
        }
        if let Rvalue::ListSort { list, .. } = value
            && self.language == smelt_hir::Language::TypeScript
            && self.mentions(list)
            && self.inspected.may_hold_missing(list, Question::Text)
        {
            // A sort puts each `undefined` last, which a missing `T` is not.
            return Some((UseReason::Inspected, base_local(list)));
        }
        self.operates_on(slot, &used, value)
            .or_else(|| self.leaks(slot, &used, value))
    }

    /// Whether `value` is moved whole to a slot of type `Any`: its type argument
    /// makes the value of no static type (`SmeltPyTyped::into_py_value`).
    fn is_held_at_any(&self, slot: Slot, value: &Rvalue) -> bool {
        let is_any = |ty| self.mir.types.get(ty) == Some(&Type::PyValue);
        matches!(value, Rvalue::Use(_)) && slot.ty.is_some_and(is_any)
    }

    /// Whether `value` is an operation ON a bare `T` value (`u.length` once
    /// `typeof u === "string"` narrowed it): only the erased carrier answers
    /// it. The operations that keep `T` opaque act on a container or a
    /// callback holding it.
    fn operates_on(&self, slot: Slot, used: &ItemUse<'_>, value: &Rvalue) -> Found {
        let subject = used
            .on
            .into_iter()
            .chain(smelt_mir::list_escape::rvalue_receiver_operands(value))
            .find(|operand| !matches!(used.answer, Answer::Passes) && self.is_bare(operand));
        if let Some(operand) = subject {
            return Some((UseReason::Inspected, base_local(operand)));
        }
        // A literal built straight into a bare `T` slot is a concrete value
        // claimed to be a `T`, not a container of it.
        if matches!(value, Rvalue::List(_) | Rvalue::Tuple(_) | Rvalue::Dict(_))
            && slot
                .local
                .is_some_and(|local| self.is_bare(&Operand::Copy(Place::Local(local))))
        {
            return Some((UseReason::FilledFromAnotherType, None));
        }
        // The primitive of a value holding a `T` leaves in an erased slot,
        // which is no hand-off: a missing `T` has none to give.
        if let Rvalue::PrimitiveCast { op, operand } = value
            && op.converts_objects()
            && self.mentions(operand)
        {
            return Some((UseReason::Inspected, base_local(operand)));
        }
        None
    }

    /// Whether `value` reads a `T` into a slot that is neither of it nor
    /// erased, or fills a slot of `T` with neither a `T` nor an erased value.
    fn leaks(&self, slot: Slot, used: &ItemUse<'_>, value: &Rvalue) -> Found {
        let dest = slot.ty;
        let into_own = dest.is_some_and(|ty| type_param_occurs(self.mir, ty, self.param));
        if matches!(used.answer, Answer::Makes)
            || (!into_own && self.asks_nothing(used))
            || self.is_absence_test(value)
            || truthiness_asked(value).is_some_and(|asked| self.truthiness_is_presence(asked))
            || self.chains_past_none(value)
            || (into_own && dest.is_some_and(|ty| self.is_whole_in(ty, value)))
            || dest.is_some_and(|ty| {
                generic_inspection::takes_union_arm(self.mir, self.locals, ty, value)
            })
        {
            return None;
        }
        // A member read or call through the parameter's bound dispatches
        // through its generated trait; only its arguments can inspect.
        let through_bound = if let Rvalue::BoundMethod { receiver, .. }
        | Rvalue::BoundField { receiver, .. }
        | Rvalue::BoundValue {
            value: receiver, ..
        } = value
        {
            Some(receiver)
        } else {
            None
        };
        let read = Self::first_read(value, |operand| {
            !through_bound.is_some_and(|receiver| std::ptr::eq(receiver, operand))
                && self.mentions(operand)
        });
        if into_own {
            // `item = arr[i]` moves a `T` out of a list of them. A slot filled
            // from an erased value is a checked recovery (`SmeltFromUnknown`).
            // Filled from anything else, it is a value claimed to be a `T`.
            let relocates = read.is_some()
                || Self::first_read(value, |operand| {
                    base_local(operand)
                        .and_then(|local| self.local_ty(local))
                        .is_some_and(|ty| self.mentions_erasure(ty))
                })
                .is_some();
            return (!relocates).then_some((UseReason::FilledFromAnotherType, None));
        }
        // Stored into an erased slot, a `T` crosses the bound every lifted
        // parameter carries: an adapter at that statement.
        let into_erased = dest.is_some_and(|ty| self.mentions_erasure(ty));
        // A missing one is lost there, but for an element read in place, which
        // gives the slot its own `undefined`.
        let lost = into_erased
            .then(|| Self::first_read(value, |operand| self.is_missing_bare(operand)))
            .flatten();
        (!into_erased)
            .then_some(read)
            .flatten()
            .or(lost)
            .map(|local| (UseReason::Inspected, Some(local)))
    }

    /// Whether `ty` holds the erased value or another function's parameter.
    fn mentions_erasure(&self, ty: TypeId) -> bool {
        generic_lifting::type_mentions_erasure(self.mir, ty, self.param)
    }

    /// What `terminator` needs of a value of the parameter.
    fn terminator(&self, terminator: &Terminator) -> Found {
        // `return obj[key]` moves the MEMBER out, but reading it is a lookup
        // on `obj`.
        let mut projected = None;
        terminator.reads(|operand| {
            if projected.is_none()
                && operand
                    .place()
                    .is_some_and(|place| self.projects_into(place))
            {
                projected = base_local(operand);
            }
        });
        if projected.is_some() {
            return Some((UseReason::Member, projected));
        }
        // Branching on a `T` needs JavaScript truthiness or an equality an
        // opaque `T` cannot answer; on a bare one it is that of its erased
        // copy (`crate::generic_inspection`).
        if let Terminator::Switch { cond: probe, .. }
        | Terminator::Match {
            scrutinee: probe, ..
        } = terminator
            && self.is_bare(probe)
            && self.inspected.may_be_missing(probe, Question::Presence)
        {
            return Some((UseReason::Branched, base_local(probe)));
        }
        if let Terminator::Switch { cond: probe, .. }
        | Terminator::Match {
            scrutinee: probe, ..
        } = terminator
            && self.mentions(probe)
            && !self.truthiness_is_presence(probe)
            && !self.is_bare(probe)
        {
            return Some((UseReason::Branched, base_local(probe)));
        }
        if let Terminator::Call {
            callee, args, dest, ..
        } = terminator
        {
            // An operation that can throw is judged as one that cannot.
            return if let Callee::Op(op, _) = callee {
                let slot = Slot {
                    ty: self.local_ty(*dest),
                    local: Some(*dest),
                };
                self.operation(slot, op)
            } else {
                self.call(callee, args, *dest)
            };
        }
        None
    }

    /// What a call needs: a bare `T` called has the function taken out of it,
    /// and a result slot of `T` needs an operand that carried one in.
    fn call(&self, callee: &Callee, args: &[Operand], dest: LocalId) -> Found {
        let subject = match callee {
            Callee::Indirect(operand) => Some(operand),
            Callee::Static(..) | Callee::Builtin(_) | Callee::BaseInit(_) | Callee::Op(..) => None,
        };
        if let Some(operand) = subject
            && self.is_bare(operand)
        {
            return Some((UseReason::Reinterpreted, base_local(operand)));
        }
        // What the function asks of a missing one it is given has no answer, and
        // one that is printed (`console.log(item)`) has no text.
        let asks = match callee {
            Callee::Static(function, _) => (self.inspected.missing)().is_asked_by(*function),
            Callee::Builtin(_) => true,
            Callee::Indirect(_) | Callee::BaseInit(_) | Callee::Op(..) => false,
        };
        if asks && let Some(given) = args.iter().find(|arg| self.may_be_or_hold_missing(arg)) {
            return Some((UseReason::Inspected, base_local(given)));
        }
        // It asks the same of one that a function it made is given: what reaches the
        // variable that function is in reaches the function.
        let answer = Operand::Copy(Place::Local(dest));
        if asks
            && (self.inspected.missing)().is_received((self.owner, dest))
            && self
                .local_ty(dest)
                .is_some_and(|ty| crate::stored_params::may_hold_function(self.mir, ty))
            && self.may_be_or_hold_missing(&answer)
        {
            return Some((UseReason::Inspected, Some(dest)));
        }
        if !self.local_mentions(dest) {
            return None;
        }
        // A callback that gives a `T` (`mk: () => T`) carried it in as well.
        let mentioned = args.iter().chain(subject).any(|arg| self.mentions(arg));
        // A function that is given no `T` and answers a container of it made
        // the container, and nothing is in it.
        let made = matches!(callee, Callee::Static(..))
            && self
                .local_ty(dest)
                .is_some_and(|ty| !crosses_whole(self.mir, ty));
        (!mentioned && !made).then_some((UseReason::FilledFromAnotherType, None))
    }

    /// Whether `operand` is, or holds, a `T` that may be missing.
    fn may_be_or_hold_missing(&self, operand: &Operand) -> bool {
        self.mentions(operand) && self.inspected.may_hold_missing(operand, Question::Presence)
    }

    /// Whether the slot `slot`, of a type that mentions the parameter, holds the
    /// moved `value` as it is: by an arm of its union that has the value's type,
    /// or as a `T` bounded by the class the value is an instance of. A scalar in
    /// a slot of `T` is not: `"none" as T` holds a string whatever `T` is.
    fn is_whole_in(&self, slot: TypeId, value: &Rvalue) -> bool {
        let (Rvalue::Use(operand) | Rvalue::UnknownCast { value: operand, .. }) = value else {
            return false;
        };
        let read = match operand {
            Operand::Const(constant) => {
                crate::generic_bindings::literal_type(self.mir, self.language, constant)
            }
            Operand::Copy(_) | Operand::Move(_) => {
                operand.local().and_then(|local| self.local_ty(local))
            }
        };
        let Some(ty) = read else {
            return false;
        };
        let arms = |of: TypeId| match self.mir.types.get(of) {
            Some(Type::Union(arms)) => arms.clone(),
            _ => vec![of],
        };
        let slot_arms = arms(slot);
        arms(ty).iter().all(|arm| slot_arms.contains(arm))
            || matches!(self.mir.types.get(ty), Some(Type::Class { name, args })
                if args.is_empty() && crate::classes::find_class(self.mir, *name).is_some())
    }

    /// Whether an operation that does `used`, and whose result holds no `T`,
    /// asks nothing of one: it moves what it is given, or orders it by what a
    /// function gives for each. A map is asked by a key of the type it has: one
    /// keyed by the parameter carries the equality ([`UseReason::MapKey`]).
    fn asks_nothing(&self, used: &ItemUse<'_>) -> bool {
        match used.answer {
            Answer::Makes | Answer::Moves | Answer::Keyed(None) => true,
            Answer::Keyed(Some(key)) => {
                !self.mentions(key) || used.on.is_some_and(|map| self.is_own_key(map, key))
            }
            Answer::Orders(Some(by)) => {
                matches!(self.payload(by), Some(Type::Function(function))
                    if !type_param_occurs(self.mir, function.return_ty, self.param))
            }
            Answer::Orders(None)
            | Answer::Compares
            | Answer::Shows
            | Answer::Passes
            | Answer::Asks
            | Answer::Reads => false,
        }
    }

    /// Whether `key` has the type `map` is keyed by. A map in a record's field is
    /// declared by the record's own parameters: where it is keyed by one, the
    /// key asked for is of what that one is here.
    fn is_own_key(&self, map: &Operand, key: &Operand) -> bool {
        let is_param = |ty: TypeId| matches!(self.mir.types.get(ty), Some(Type::TypeParam { .. }));
        let asked = key.local().and_then(|local| self.local_ty(local));
        crate::place_types::operand_ty(self.mir, self.locals, map)
            .and_then(|ty| self.mir.types.get(ty))
            .is_some_and(|kind| {
                matches!(kind, Type::JsMap(own, _) | Type::Dict(own, _)
                    if asked.is_some_and(|ty| ty == *own || (is_param(ty) && is_param(*own))))
            })
    }
}

/// Where the result of an operation goes.
#[derive(Clone, Copy)]
struct Slot {
    /// The type it is stored at.
    ty: Option<TypeId>,
    /// The local it is, when it is a whole one.
    local: Option<LocalId>,
}

/// Whether the type argument answers what `value`, which does `used`, asks in a
/// Python body, of a `T` or of a container of it. The questions are methods of
/// `SmeltPyTyped`, the bound every type parameter of a Python program carries.
fn type_argument_answers(used: &ItemUse<'_>, value: &Rvalue) -> bool {
    match used.answer {
        Answer::Shows => true,
        Answer::Compares => {
            matches!(value, Rvalue::PyCollectionOp { .. })
                || crate::function_identity::identity_operands(value).is_some()
        }
        // Python's own operators and orders, and a value at its bound.
        Answer::Asks | Answer::Orders(_) => matches!(
            value,
            Rvalue::PyValueCall { .. }
                | Rvalue::PyValueMeasured { .. }
                | Rvalue::PyValueMethod { .. }
                | Rvalue::PyValueContains { .. }
                | Rvalue::PyValueIterate { .. }
                | Rvalue::PyValueUnpack { .. }
                | Rvalue::PyValueRead { .. }
                | Rvalue::PySorted { .. }
                | Rvalue::PyListSort { .. }
                | Rvalue::PyExtremum { .. }
        ),
        Answer::Makes | Answer::Moves | Answer::Keyed(_) | Answer::Passes | Answer::Reads => false,
    }
}

/// The value `value` asks the truthiness of: `!x` or `Boolean(x)`.
const fn truthiness_asked(value: &Rvalue) -> Option<&Operand> {
    if let Rvalue::Unary {
        op: UnaryOp::Not,
        operand,
    }
    | Rvalue::PrimitiveCast {
        op: PrimitiveCastOp::ToBool,
        operand,
    } = value
    {
        Some(operand)
    } else {
        None
    }
}

/// Whether a value of type `kind` is never `null` nor `undefined`.
const fn is_never_nullish(kind: &Type) -> bool {
    !matches!(
        kind,
        Type::TypeParam { .. }
            | Type::Unknown
            | Type::Union(_)
            | Type::Optional(..)
            | Type::None(_)
    )
}

/// Whether `kind` is a scalar: a value with no identity a copy could lose.
const fn is_scalar(kind: &Type) -> bool {
    matches!(
        kind,
        Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::Float
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::String
            | Type::Variants(_)
            | Type::PyStr
            | Type::Symbol
            | Type::PropKey
    )
}

/// The date `value` reads or sets, for an operation of a `Date`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other operation is none of a date"
)]
pub(crate) const fn date_read(value: &Rvalue) -> Option<&Operand> {
    match value {
        Rvalue::PrimitiveCast { operand: date, .. }
        | Rvalue::DateFromValue { value: date }
        | Rvalue::DateGetPart {
            timestamp_ms: date, ..
        }
        | Rvalue::DateSetPart {
            timestamp_ms: date, ..
        }
        | Rvalue::DateSetTime { date, .. }
        | Rvalue::DateTimezoneOffset { timestamp_ms: date }
        | Rvalue::DateToIsoString { timestamp_ms: date }
        | Rvalue::DateToString {
            timestamp_ms: date, ..
        }
        | Rvalue::DateToUtcString { timestamp_ms: date } => Some(date),
        _ => None,
    }
}

/// The type of the slot `statement` fills: a local's, or that of the field or
/// element it writes. `box.count = n` fills a number whatever the `Box<T>` holds.
/// `box.value = v` fills the `T` of a `Box<T>`, however the class names its own.
/// A member no declaration describes is read as the whole local.
pub(crate) fn slot_ty(mir: &Mir, locals: &[LocalDecl], statement: &Statement) -> Option<TypeId> {
    let of_local = |local: LocalId| locals.get(local.index()).map(|decl| decl.ty);
    match statement {
        Statement::Assign { dest, .. } => of_local(*dest),
        Statement::AssignPlace { place, .. } => crate::place_types::settled_ty(mir, locals, place)
            .or_else(|| place_base(place).and_then(of_local)),
        // The container the entry update writes through is what it fills.
        Statement::DictEntryUpdate { base, .. } => of_local(*base),
        Statement::StorageLive(_) => None,
    }
}

/// The local `place` is, or projects off; a global's cell has none.
const fn place_base(place: &Place) -> Option<LocalId> {
    match place {
        Place::Local(local)
        | Place::Field { base: local, .. }
        | Place::Index { base: local, .. } => Some(*local),
        Place::Global { .. } => None,
    }
}

/// The local `operand` reads, whole or through a projection.
pub(crate) fn base_local(operand: &Operand) -> Option<LocalId> {
    operand.place().and_then(place_base)
}
