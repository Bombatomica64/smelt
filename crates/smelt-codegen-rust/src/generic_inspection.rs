//! Scalar inspections of a value of a lifted type parameter.
//!
//! # The rule
//!
//! A generic free function may ask a value typed as its own bare type
//! parameter (`x: T`, `x?: T`, or a property of that type) one of the questions below and keep `T` a
//! real Rust generic. The question is answered on an erased COPY of the value,
//! obtained through the `IntoSmeltUnknown` bound every lifted parameter
//! declares (`classes::GENERATED_TYPE_PARAM_BOUNDS`):
//!
//! - whether it is absent: `x == null`, `x != null`, `x === undefined`,
//!   `x === null` and their negations;
//! - its run-time kind: `typeof x`, and a `typeof x === "string"` guard;
//! - its truthiness: `!x`, `Boolean(x)`, `if (x)`, `x ? a : b`;
//! - its text: `String(x)`, `` `${x}` ``, `"" + x`, and the primitive an
//!   operator asks it for.
//!
//! All four are asked of a union with such an arm (`T | D`) too, and so are
//! `Array.isArray(v)` and `v instanceof C`: the arm it holds answers, and what
//! the test proves is taken out of that arm. A container or
//! an instance taken so is the caller's own, so a write reaches it.
//!
//! Python's class tests (`isinstance(x, int)`, `type(x).__name__`, and the read
//! of `x` as the class found) need no copy: they are methods of the
//! `SmeltPyTyped` bound, answered by the type argument. So are the questions of
//! [`crate::item_use::Answer::Compares`] and [`crate::item_use::Answer::Shows`],
//! which it answers for a container too.
//!
//! In JavaScript the copies of TWO values answer as well ([`asks_of_copies`]):
//! an ordering (`a < b`), an equality (`a === b`, `Object.is(a, b)`), arithmetic.
//! So does the copy of one for the other operations of
//! [`crate::item_use::Answer::Asks`]: `Number.isNaN(x)`, `x instanceof Date`,
//! `Object.prototype.toString.call(x)`. A copy of an object is a handle to that
//! object, so two copies are identical where the two values are, and a
//! `valueOf` that writes to its object writes to the caller's.
//!
//! A hand port writes the same thing: the function stays generic and the one
//! place that needs the dynamic answer converts a clone.
//!
//! # Requirements
//!
//! - Behaviour: each question answers what JavaScript answers for the value
//!   the caller passed. The copy is only read: it is never written, stored,
//!   returned or handed on, so no alias of the original can observe it and no
//!   write can be lost to it. The original `T` value keeps flowing typed.
//! - Type preservation: the function's `T` stays a Rust generic; only the
//!   boolean or string ANSWER leaves the erased copy.
//!
//! # What is not a scalar inspection
//!
//! - A member read or write off a `T` (`obj[key]`, `obj.name = v`,
//!   [`crate::generic_lifting`]'s `place_projects_into_type_param`): the member
//!   must come out of, or go into, the caller's object itself, which an erased
//!   copy is not.
//! - A question asked of a CONTAINER of `T` (`items: T[]`): erasing a list
//!   copies its buffer, and the existing presence rules already answer
//!   `items == null` and `!items` without reading into it.
//! - `x ?? y`: the value itself is the result.
//! - The text of a `T`, or whether it equals another, in a function that may hold a missing one (`const last =
//!   items[i]`, or the result of a function that reads one so): it is
//!   `undefined`, which a typed read does not give ([`crate::missing_elements`]).
//!
//! # A guard does not license a reinterpretation
//!
//! `Array.isArray(item)` on an `item: T` is a scalar inspection, but what the
//! body then does with the narrowed value is judged on its own. Handing it to
//! a callback that reads it as a container of `T` ([`reinterprets_type_param`])
//! treats one `T` as many, which only the erased carrier can do, so such a
//! body keeps `T` erased. Uses at a `T`-free type (the `string` a
//! `typeof x === "string"` guard proves) were never moves and stay rejected
//! by [`crate::generic_lifting`]'s destination rules.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the lifting analysis and the emitter"
)]

use std::collections::HashMap;

use smelt_hir::{BinOp, PrimitiveCastOp, Symbol, Type, TypeId, TypeParamDef, UnaryOp, UnknownKind};
use smelt_mir::{
    BasicBlock, BodyOwner, Constant, LocalDecl, LocalId, LocalKind, Mir, MirField, Operand, Place,
    Rvalue, Statement, Terminator,
};

use crate::{
    id_index,
    missing_elements::{HeldMissing, Question, may_be_of_param},
};

/// The type an inspected `operand` is read at: a whole local's, or a record's
/// property at the record's own type arguments (`o.v` with `o: Two<T>` and
/// `v: A` declared by `Two<A>` is a `T`).
///
/// `None` for a place read any other way. An element `items[i]` is one: past
/// the end it is no `T` ([`crate::missing_elements`]).
pub(crate) fn inspected_type(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> Option<TypeId> {
    let local_type = |local: LocalId| {
        let index = id_index(local.0, "local index does not fit usize").ok()?;
        locals.get(index).map(|decl| decl.ty)
    };
    match operand.place()? {
        Place::Local(local) => local_type(*local),
        Place::Field { base, field } => {
            let owner = mir.types.get(local_type(*base)?)?;
            // A missing key reads as the `None` of an optional value.
            if let Type::Dict(_, value) = owner {
                return (optional_payload(mir, *value) != *value).then_some(*value);
            }
            let Type::Class { name, args } = owner else {
                return None;
            };
            let (parameters, fields) = record_declaration(mir, *name)?;
            let declared = fields
                .into_iter()
                .find(|candidate| candidate.name == *field)?
                .ty;
            let payload = optional_payload(mir, declared);
            let Some(Type::TypeParam { name: parameter }) = mir.types.get(payload) else {
                return Some(declared);
            };
            let position = parameters
                .iter()
                .position(|known| known.name == *parameter)?;
            args.get(position).copied()
        }
        Place::Index { .. } | Place::Global { .. } => None,
    }
}

/// The type parameters and the fields, inherited ones included, of the class
/// or interface `name`.
fn record_declaration(mir: &Mir, name: Symbol) -> Option<(&[TypeParamDef], Vec<MirField>)> {
    if let Some(class) = crate::classes::find_class(mir, name) {
        let fields = crate::classes::effective_class_fields(mir, class);
        return Some((&class.type_params, fields));
    }
    let interface = mir
        .interfaces
        .iter()
        .find(|candidate| candidate.name == name)?;
    let fields = crate::classes::effective_interface_fields(mir, interface);
    Some((&interface.type_params, fields))
}

/// `ty` without the `Option`s around it: the `T` of a `v?: T | null`.
fn optional_payload(mir: &Mir, ty: TypeId) -> TypeId {
    smelt_hir::type_normalize::peel_optional(&mir.types, ty).0
}

/// Whether `operand` reads a whole local typed as the bare type parameter
/// `name`, or as an optional of it.
pub(crate) fn operand_is_bare_type_param(
    mir: &Mir,
    locals: &[LocalDecl],
    operand: &Operand,
    name: Symbol,
) -> bool {
    let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand else {
        return false;
    };
    let Some(decl) = id_index(local.0, "local index does not fit usize")
        .ok()
        .and_then(|index| locals.get(index))
    else {
        return false;
    };
    let payload = match mir.types.get(decl.ty) {
        Some(Type::Optional(inner, _)) => *inner,
        _ => decl.ty,
    };
    matches!(mir.types.get(payload), Some(Type::TypeParam { name: found }) if *found == name)
}

/// Whether `rvalue` moves a bare `T` value into a callable slot (`obj: T`
/// narrowed by `typeof obj === "function"`, then bound or called).
///
/// The slot's signature mentions the erased carrier, but this is no
/// `IntoSmeltUnknown` crossing: the value is taken apart to find the function
/// in it, which only the erased carrier can do.
pub(crate) fn recovers_callable(
    mir: &Mir,
    locals: &[LocalDecl],
    dest: LocalId,
    rvalue: &Rvalue,
    name: Symbol,
) -> bool {
    let callable_slot = id_index(dest.0, "local index does not fit usize")
        .ok()
        .and_then(|index| locals.get(index))
        .is_some_and(|decl| {
            let payload = smelt_hir::type_normalize::peel_optional(&mir.types, decl.ty).0;
            matches!(mir.types.get(payload), Some(Type::Function(_)))
        });
    if !callable_slot {
        return false;
    }
    let (Rvalue::Use(source) | Rvalue::UnknownCast { value: source, .. }) = rvalue else {
        return false;
    };
    operand_is_bare_type_param(mir, locals, source, name)
}

/// Which absent value a comparison tests for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Absent {
    /// `null`.
    Null,
    /// `undefined`.
    Undefined,
}

/// The temporaries of a body that only ever hold an absent value: exactly
/// one definition in the whole body, and that definition is the `null` or
/// `undefined` constant. This is what a lowered `x === undefined` compares
/// against (`%1 = undefined; %2 = copy %0 == move %1`).
///
/// A parameter or a user binding never qualifies (a caller, or a later
/// assignment through a closure, can give it a real value), and neither does
/// a temporary joined from two branches.
pub(crate) fn absent_only_locals(
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
) -> HashMap<LocalId, Absent> {
    let mut definitions: HashMap<LocalId, usize> = HashMap::new();
    let mut absent: HashMap<LocalId, Absent> = HashMap::new();
    for block in blocks {
        for statement in &block.statements {
            let Some(dest) = statement.defs() else {
                continue;
            };
            let count = definitions.entry(dest).or_default();
            *count = count.saturating_add(1);
            if let Statement::Assign {
                value: Rvalue::Use(Operand::Const(constant)),
                ..
            } = statement
            {
                if matches!(constant, Constant::None) {
                    absent.insert(dest, Absent::Null);
                } else if matches!(constant, Constant::Undefined) {
                    absent.insert(dest, Absent::Undefined);
                }
            }
        }
        if let Some(dest) = block.terminator.as_ref().and_then(Terminator::defs) {
            let count = definitions.entry(dest).or_default();
            *count = count.saturating_add(1);
        }
    }
    absent.retain(|local, _| {
        definitions.get(local) == Some(&1)
            && id_index(local.0, "local index does not fit usize")
                .ok()
                .and_then(|index| locals.get(index))
                .is_some_and(|decl| matches!(decl.kind, LocalKind::Temp))
    });
    absent
}

/// The absent value `operand` is: a `null`/`undefined` constant, or a
/// temporary that only ever holds one (`absent_locals`, from
/// [`absent_only_locals`]).
pub(crate) fn operand_absence(
    operand: &Operand,
    absent_locals: &HashMap<LocalId, Absent>,
) -> Option<Absent> {
    if matches!(operand, Operand::Const(Constant::None)) {
        return Some(Absent::Null);
    }
    if matches!(operand, Operand::Const(Constant::Undefined)) {
        return Some(Absent::Undefined);
    }
    if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = operand {
        return absent_locals.get(local).copied();
    }
    None
}

/// What the equalities and tag tests of a body ask about the absence of a type parameter's
/// value.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AskedAbsences {
    /// Whether one asks at all.
    pub(crate) any: bool,
    /// Whether one asks for `null` or `undefined` alone.
    pub(crate) tells_apart: bool,
}

/// The absences the equalities and tag tests of `blocks` ask of values of a type parameter.
pub(crate) fn absences_asked_of_params(
    mir: &Mir,
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
) -> AskedAbsences {
    let is_param = |operand: &Operand| {
        crate::place_types::operand_ty(mir, locals, operand)
            .is_some_and(|ty| matches!(mir.types.get(ty), Some(Type::TypeParam { .. })))
    };
    let mut asked = AskedAbsences::default();
    let mut absent_locals = None;
    for statement in blocks.iter().flat_map(|block| &block.statements) {
        let Statement::Assign { value, .. } = statement else {
            continue;
        };
        if let Rvalue::UnknownIs {
            value: tested,
            kind: UnknownKind::Null | UnknownKind::Undefined,
        } = value
            && is_param(tested)
        {
            asked = AskedAbsences {
                any: true,
                tells_apart: true,
            };
        }
        let Rvalue::Binary { op, lhs, rhs } = value else {
            continue;
        };
        if !is_equality(*op) || !(is_param(lhs) || is_param(rhs)) {
            continue;
        }
        let absent = absent_locals.get_or_insert_with(|| absent_only_locals(locals, blocks));
        if operand_absence(lhs, absent).is_some() || operand_absence(rhs, absent).is_some() {
            asked.any = true;
            asked.tells_apart |= !matches!(op, BinOp::Eq | BinOp::NotEq);
        }
    }
    asked
}

/// Whether `op` is an equality or inequality test.
pub(crate) const fn is_equality(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Eq
            | BinOp::NotEq
            | BinOp::StrictEq
            | BinOp::StrictNotEq
            | BinOp::JsStrictEq
            | BinOp::JsStrictNotEq
    )
}

/// What the scalar inspections of one body depend on beyond the operation.
pub(crate) struct InspectedBody<'fact> {
    /// The program.
    mir: &'fact Mir,
    /// The body.
    owner: BodyOwner,
    /// Its locals.
    locals: &'fact [LocalDecl],
    /// The temporaries that only hold an absent value ([`absent_only_locals`]).
    absent: HashMap<LocalId, Absent>,
    /// The missing values of a type parameter the function may hold
    /// ([`crate::missing_elements`]). A typed one is a value like any other, so
    /// it answers no question as `undefined` does.
    pub(crate) missing: &'fact dyn Fn() -> HeldMissing<'fact>,
}

impl<'fact> InspectedBody<'fact> {
    /// The facts of the body with these `locals` and `blocks`, in a function
    /// that `missing` answers for.
    pub(crate) fn of(
        mir: &'fact Mir,
        owner: BodyOwner,
        (locals, blocks): (&'fact [LocalDecl], &'fact [BasicBlock]),
        missing: &'fact dyn Fn() -> HeldMissing<'fact>,
    ) -> Self {
        Self {
            mir,
            owner,
            locals,
            absent: absent_only_locals(locals, blocks),
            missing,
        }
    }

    /// Whether what `operand` reads may be a missing value of a type parameter.
    pub(crate) fn may_be_missing(&self, operand: &Operand, asked: Question) -> bool {
        (self.missing)().reaches(self.owner, operand, asked)
            && inspected_type(self.mir, self.locals, operand)
                .is_none_or(|ty| may_be_of_param(self.mir, ty))
    }

    /// Whether what `operand` reads may be one, or a container that holds one.
    pub(crate) fn may_hold_missing(&self, operand: &Operand, asked: Question) -> bool {
        (self.missing)().reaches(self.owner, operand, asked)
    }

    /// Whether an operand of `value` may be one.
    pub(crate) fn reads_missing(&self, value: &Rvalue, asked: Question) -> bool {
        let mut found = false;
        value.reads(|operand| found |= self.may_be_missing(operand, asked));
        found
    }
}

/// Whether `operand` is a string, so that `+` with it is a concatenation
/// whatever the other operand is.
fn operand_is_text(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> bool {
    matches!(operand, Operand::Const(Constant::String(_)))
        || inspected_type(mir, locals, operand)
            .and_then(|ty| mir.types.get(ty))
            .is_some_and(Type::is_text)
}

/// Whether `rvalue` is a scalar inspection (see the module docs) of a value of
/// the bare type parameter `name`: every operand of it that could carry a `T`
/// is read at type `T` (or `T | undefined`), from a local or a record's property,
/// and the operation is answered from an erased copy alone.
pub(crate) fn is_scalar_inspection(
    mir: &Mir,
    locals: &[LocalDecl],
    rvalue: &Rvalue,
    name: Symbol,
    body: &InspectedBody<'_>,
) -> bool {
    let absent_locals = &body.absent;
    let bare = |operand: &Operand| {
        inspected_type(mir, locals, operand).is_some_and(|ty| {
            matches!(
                mir.types.get(optional_payload(mir, ty)),
                Some(Type::TypeParam { name: found }) if *found == name
            )
        })
    };
    // The arm a union holds answers for it, a bare parameter by its own copy.
    let arm = |operand: &Operand| union_arms(mir, locals, operand).is_some();
    // Of a missing value no copy answers.
    let missing = |asked| body.reads_missing(rvalue, asked);
    if let Rvalue::Binary { op, lhs, rhs } = rvalue {
        let is_text = |operand: &Operand| operand_is_text(mir, locals, operand);
        if *op == BinOp::Add {
            let part = |operand: &Operand| is_text(operand) || bare(operand) || arm(operand);
            return (is_text(lhs) || is_text(rhs))
                && part(lhs)
                && part(rhs)
                && !missing(Question::Text);
        }
        // Of a union that is no optional the arm itself is compared, and a `T`
        // that is `undefined` has no typed form.
        let optional = |operand: &Operand| {
            inspected_type(mir, locals, operand).is_some_and(|ty| optional_payload(mir, ty) != ty)
        };
        let asked = |operand: &Operand| bare(operand) || (optional(operand) && arm(operand));
        return is_equality(*op)
            && !missing(Question::Presence)
            && ((asked(lhs) && operand_absence(rhs, absent_locals).is_some())
                || (asked(rhs) && operand_absence(lhs, absent_locals).is_some()));
    }
    if let Rvalue::TypeofValue { value } | Rvalue::UnknownIs { value, .. } = rvalue {
        return (bare(value) || union_arms(mir, locals, value).is_some())
            && !missing(Question::Presence);
    }
    if let Rvalue::InstanceOf { value, .. } = rvalue {
        return arm(value) && !missing(Question::Presence);
    }
    // Which arm a union is in is told by its tag, whatever the arms hold.
    if let Rvalue::UnionArmTest { .. } = rvalue {
        return true;
    }
    // Python's class tests are methods of a bound the parameter carries
    // (`SmeltPyTyped`), so the type argument answers them.
    if let Rvalue::PyValueInstance { value, .. } | Rvalue::PyValueTypeName { value, .. } = rvalue {
        return bare(value) || tells_union_arm(mir, locals, value);
    }
    if let Rvalue::PrimitiveCast {
        op:
            PrimitiveCastOp::ToString
            | PrimitiveCastOp::ToPrimitive
            | PrimitiveCastOp::ToNumericPrimitive,
        operand,
    } = rvalue
    {
        return (bare(operand) || arm(operand)) && !missing(Question::Text);
    }
    if let Rvalue::PrimitiveCast {
        op: PrimitiveCastOp::ToBool,
        operand,
    }
    | Rvalue::Unary {
        op: UnaryOp::Not,
        operand,
    } = rvalue
    {
        return (bare(operand) || arm(operand)) && !missing(Question::Presence);
    }
    false
}

/// Whether `rvalue`, an operation of [`crate::item_use::Answer::Asks`] or an
/// equality, asks nothing of the parameter `name` but what each bare value of it is
/// ([`inspected_type`], or an element of a list), so that a copy of each answers.
///
/// A missing number is held as the number hole, which is less than nothing,
/// greater than nothing and no number, as `undefined` is. Other questions
/// would tell the two apart.
pub(crate) fn asks_of_copies(
    mir: &Mir,
    locals: &[LocalDecl],
    rvalue: &Rvalue,
    name: Symbol,
    body: &InspectedBody<'_>,
) -> bool {
    let mut asked = false;
    let mut only_bare = true;
    rvalue.reads(|operand| {
        let Some(ty) = crate::place_types::operand_ty(mir, locals, operand) else {
            return;
        };
        if crate::generic_bindings::type_param_occurs(mir, ty, name) {
            asked = true;
            // An element read that finds none answers as below.
            let element = matches!(operand.place(), Some(Place::Index { .. })).then_some(ty);
            only_bare &= element
                .or_else(|| inspected_type(mir, locals, operand))
                .is_some_and(|read| {
                    matches!(
                        mir.types.get(optional_payload(mir, read)),
                        Some(Type::TypeParam { name: found }) if *found == name
                    )
                });
        }
    });
    let as_hole = matches!(rvalue, Rvalue::NumericPredicate { .. })
        || matches!(rvalue, Rvalue::Binary { op, .. } if op.is_ordering());
    asked && only_bare && (as_hole || !body.reads_missing(rvalue, Question::Text))
}

/// Whether a class test of `value` is answered by which arm of its union it is
/// in: no arm is a bare type parameter or an erased value, so the test reads
/// the arm and nothing inside it.
fn tells_union_arm(mir: &Mir, locals: &[LocalDecl], value: &Operand) -> bool {
    union_arms(mir, locals, value).is_some_and(|arms| {
        arms.iter().all(|arm| {
            !matches!(
                mir.types.get(*arm),
                Some(Type::TypeParam { .. } | Type::Mapped(_) | Type::Unknown) | None
            )
        })
    })
}

/// The arms of the union `value` is read at. What kind of value it holds is
/// told by the arm it is in, and for an arm that is a bare type parameter by
/// the erased copy of that arm.
fn union_arms<'mir>(
    mir: &'mir Mir,
    locals: &[LocalDecl],
    value: &Operand,
) -> Option<&'mir [TypeId]> {
    let ty = inspected_type(mir, locals, value)?;
    match mir.types.get(optional_payload(mir, ty)) {
        Some(Type::Union(arms)) => Some(arms),
        _ => None,
    }
}

/// Whether `rvalue` takes a union as one of its own arms, `dest`: the value the
/// arm holds moves out, whatever parameter another arm mentions.
pub(crate) fn takes_union_arm(
    mir: &Mir,
    locals: &[LocalDecl],
    dest: TypeId,
    rvalue: &Rvalue,
) -> bool {
    let Rvalue::UnknownCast { value, .. } = rvalue else {
        return false;
    };
    union_arms(mir, locals, value).is_some_and(|arms| arms.contains(&dest))
}

/// Whether `rvalue` hands a value of the bare type parameter `name` to a
/// callback parameter that reads it as something else built from `name`
/// (`recursive(item)` with `item: T` narrowed by `Array.isArray` and
/// `recursive: (arr: T[]) => void`).
///
/// TypeScript accepts the call after the guard; under erasure it works
/// because the value is whatever it is at run time. A lifted `T` instantiated
/// with `number[]` would have its elements recovered as `T` (`number[]`
/// again), which they are not: es-toolkit's `flatMap` printed nested empty
/// lists that way. Such a body reinterprets its `T`, so `name` does not lift.
/// A parameter that takes the value whole (`T | U`) reads it as the `T` it is.
pub(crate) fn reinterprets_type_param(
    mir: &Mir,
    locals: &[LocalDecl],
    rvalue: &Rvalue,
    name: Symbol,
) -> bool {
    let Rvalue::ClosureCall { callee, args } = rvalue else {
        return false;
    };
    let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = callee else {
        return false;
    };
    let Some(decl) = id_index(local.0, "local index does not fit usize")
        .ok()
        .and_then(|index| locals.get(index))
    else {
        return false;
    };
    let signature = match mir.types.get(decl.ty) {
        Some(Type::Optional(inner, _)) => mir.types.get(*inner),
        other => other,
    };
    let Some(Type::Function(function)) = signature else {
        return false;
    };
    args.iter().zip(&function.params).any(|(arg, param)| {
        operand_is_bare_type_param(mir, locals, arg, name)
            && crate::generic_bindings::type_param_occurs(mir, *param, name)
            && !crate::type_param_uses::crosses_whole(mir, *param)
    })
}
