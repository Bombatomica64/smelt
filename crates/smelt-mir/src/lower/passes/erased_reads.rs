//! Member reads that can throw, inside a `try`.
//!
//! `v.x` throws a `TypeError` when `v` is absent. A typed receiver is proven
//! present before the read, but an erased one is only known at run time, so its
//! read is a place that can throw. So is the read of a typed property that a
//! wider view of its object may have left with a value of another type
//! ([`crate::stray_properties`]). Outside a `try` the throw unwinds to the call
//! a `try` surrounds. A read written directly in a `try` has no call around it,
//! so this pass gives it the handler's unwind edge.
//!
//! A property an accessor may answer ([`Getters`]) is one more such place: its
//! getter can throw on a read, and on a write its setter can, or the property
//! with only a getter refuses it. An operation that runs the accessor
//! ([`Rvalue::AccessorSet`]) comes before the write, which is then made only if
//! the property holds a value. The type of an erased value or of a record does not
//! say whether the property has an accessor: its write gets the operation
//! ([`Rvalue::KeyedAccessorSet`]) when the program declares one of that name.
//! So does a write at a text key of a declared object, which may name no field of it, and
//! a read at one gets the edge.
//! A class seen as an object refuses a value its static cannot hold
//! ([`StrayProperties::write_can_throw`]), which is a setter that throws.
//!
//! The edge goes to the statement that holds the read, not to the read:
//! `t = a.size !== b.size` becomes one call with two reads in it. Every operand
//! of a statement is a pure read, so which of them throws first cannot be told
//! from outside, and no read gets a temporary of its own. Only a statement that
//! cannot be a call takes its reads one by one, each into a temporary before it:
//!
//! - a write to a place, and a branch, which are not calls;
//! - an operation that suspends the body, whose text awaits and so cannot run
//!   where a panic is caught.
//!
//! An erased read answers `unknown`, which a temporary can hold. For a typed one
//! a check ([`Rvalue::PropertyReadCheck`]) comes before the statement, which then
//! reads the property itself.
//!
//! A call with an unwind edge needs nothing: its arguments are read under it.
//!
//! A write to a member of an erased value throws too, when the value is absent or
//! a primitive. JavaScript throws after it evaluated the assigned value, so the
//! check ([`Rvalue::PropertyWriteCheck`]) comes last before the write. A `delete`
//! of a member is an operation, and gets the edge as one.

use std::collections::HashMap;

use smelt_hir::{
    BinOp, DictProjectionOp, OriginalNameTable, PrimitiveCastOp, RecordMerge, Span, Symbol,
    SymbolInterner, Type, TypeId, TypeInterner,
};

use crate::getter_names::{GetterNames, ReadKey};
use crate::getters::{Getters, is_untyped_record, makes_erased_getters};
use crate::stray_properties::{PropertyKey, StrayProperties};
use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, Constant, ExceptionHandler, LocalDecl, LocalId, Mir,
    Operand, Place, Read, ReadMut, Rvalue, Statement, Terminator,
};

use super::super::erased_receivers::ErasedReceivers;
use super::super::scope::HandlerMarks;
use super::super::{LowerError, LoweringFacts};
use super::checked_reads::{Check, call_destinations, guard_statement, insert_checks, push_temp};

/// Gives every member read inside a `try` that can throw the handler's unwind
/// edge (see the module docs), and keeps `facts` true of the blocks it splits.
///
/// # Errors
///
/// A body has more blocks or locals than an id can name.
pub(in crate::lower) fn guard_erased_reads(
    mir: &mut Mir,
    facts: &mut LoweringFacts,
) -> Result<(), LowerError> {
    if facts.handler_marks.values().all(HandlerMarks::is_empty) {
        return Ok(());
    }
    let erased = ErasedReceivers::of_mir(mir);
    let strays = StrayProperties::of(mir);
    let getters = Getters::of_mir(mir);
    let freezes = super::frozen_writes::sets_integrity_levels(mir);
    let objects_convert = mir.objects_convert_themselves;
    let records_compute = makes_erased_getters(mir);
    let property_types = property_types(mir);
    let mixes_entries = mixes_entries(mir);
    let Mir {
        functions,
        closures,
        types,
        names,
        symbols,
        accessor_names,
        ..
    } = mir;
    let bodies = functions
        .iter_mut()
        .map(|function| {
            (
                BodyOwner::Function(function.id),
                &mut function.locals,
                &mut function.blocks,
            )
        })
        .chain(closures.iter_mut().map(|closure| {
            (
                BodyOwner::Closure(closure.id),
                &mut closure.locals,
                &mut closure.blocks,
            )
        }));
    for (owner, locals, blocks) in bodies {
        let Some(marks) = facts
            .handler_marks
            .get_mut(&owner)
            .filter(|marks| !marks.is_empty())
        else {
            continue;
        };
        let mut body = GuardedBody {
            erased: &erased,
            freezes,
            objects_convert,
            strays: &strays,
            getters: &getters,
            accessors: &*accessor_names,
            records_compute,
            mixes_entries,
            property_types: &property_types,
            names: Names { names, symbols },
            types,
            locals,
            blocks,
            marks,
        };
        body.guard().map_err(|message| LowerError {
            message: format!("{owner:?}: {message}"),
            span: None,
        })?;
    }
    Ok(())
}

/// Whether the program writes an untyped object, which a dictionary of typed values may
/// be another name of: a read of one then throws where the value is of another type.
fn mixes_entries(mir: &Mir) -> bool {
    crate::stray_properties::property_writes(mir)
        .into_iter()
        .any(|(written, _)| match mir.types.get(written) {
            Some(Type::Unknown | Type::TypeParam { .. }) => true,
            Some(Type::Dict(_, value)) => mir.types.get(*value) == Some(&Type::Unknown),
            _ => false,
        })
}

/// The properties `operation` reads as an operation and not as a place, each
/// with the value it reads it of: one (`o?.v`), or every one of a dictionary
/// (`Object.values(d)`, `{ ...d }`).
fn operation_reads(operation: Option<&Rvalue>) -> Vec<(&Operand, PropertyKey<'_>)> {
    match operation {
        Some(Rvalue::OptionalField { receiver, field }) => {
            vec![(receiver, PropertyKey::Field(*field))]
        }
        Some(
            Rvalue::OptionalIndex {
                receiver, index, ..
            }
            | Rvalue::DictGet {
                dict: receiver,
                key: index,
                ..
            },
        ) => vec![(receiver, PropertyKey::of_index(index))],
        Some(
            Rvalue::DictProjection {
                op: DictProjectionOp::Values | DictProjectionOp::Entries,
                dict,
            }
            | Rvalue::DictCopy { dict }
            | Rvalue::StructuredClone { operand: dict, .. }
            | Rvalue::DictUpdate { other: dict, .. },
        ) => vec![(dict, PropertyKey::Computed)],
        Some(Rvalue::DictAssign { sources, .. }) => sources
            .iter()
            .map(|source| (source, PropertyKey::Computed))
            .collect(),
        _ => Vec::new(),
    }
}

/// A type for each property of a class or a record, by its owner and its name.
type PropertyTypes = HashMap<(Symbol, Symbol), TypeId>;

/// The declared type of each property of a class or a record of `mir`, a
/// getter's answer included. A generic owner's are left out: its parameters are
/// spelled in them.
fn property_types(mir: &Mir) -> PropertyTypes {
    let records = mir
        .interfaces
        .iter()
        .filter(|record| record.type_params.is_empty())
        .flat_map(|record| record.fields.iter().map(|field| (record.name, field)));
    let classes = mir
        .classes
        .iter()
        .filter(|class| class.type_params.is_empty());
    let fields = classes
        .clone()
        .flat_map(|class| class.fields.iter().map(|field| (class.name, field)));
    let computed = classes.flat_map(|class| {
        class
            .descriptors
            .iter()
            .map(|member| ((class.name, member.name), member.read_ty))
    });
    records
        .chain(fields)
        .map(|(owner, field)| ((owner, field.name), field.ty))
        .chain(computed)
        .collect()
}

/// How a statement with a throwing read gets the unwind edge.
enum Guard {
    /// The statement becomes the call.
    Whole,
    /// Each read becomes a call before it.
    PerRead,
}

/// The source names of a program's members.
#[derive(Clone, Copy)]
struct Names<'a> {
    /// The names as written.
    names: &'a OriginalNameTable,
    /// The names as rendered, for one that is written the same.
    symbols: &'a SymbolInterner,
}

impl Names<'_> {
    /// The key `field` stands for, as a constant.
    fn key(self, field: Symbol) -> Option<Operand> {
        let name = self.names.get(field).or_else(|| self.symbols.get(field))?;
        Some(Operand::Const(Constant::String(name.to_owned())))
    }
}

/// One body whose reads are being guarded.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a fact of its own about the program"
)]
struct GuardedBody<'a> {
    /// The types held erased.
    erased: &'a ErasedReceivers,
    /// Whether some object of the program may be frozen.
    freezes: bool,
    /// [`Mir::objects_convert_themselves`].
    objects_convert: bool,
    /// The typed properties that may hold a value of another type.
    strays: &'a StrayProperties,
    /// The properties an accessor may answer.
    getters: &'a Getters,
    /// The names of the program's accessors.
    accessors: &'a GetterNames,
    /// Whether a record of untyped values may hold a getter, a class's included.
    records_compute: bool,
    /// Whether a dictionary of typed values may be given one of another type.
    mixes_entries: bool,
    /// The declared type of each property, by its owner.
    property_types: &'a PropertyTypes,
    /// The source names of its members.
    names: Names<'a>,
    /// The program's types.
    types: &'a mut TypeInterner,
    /// The body's locals.
    locals: &'a mut Vec<LocalDecl>,
    /// The body's blocks.
    blocks: &'a mut Vec<BasicBlock>,
    /// The handler of each position.
    marks: &'a mut HandlerMarks,
}

impl GuardedBody<'_> {
    /// Guards every position of the body that needs it.
    fn guard(&mut self) -> Result<(), String> {
        let call_dests = call_destinations(self.locals, self.blocks);
        // The blocks a split adds hold only what was already looked at: a block
        // is gone through from its end.
        for index in 0..self.blocks.len() {
            let block =
                BlockId(u32::try_from(index).map_err(|error| format!("too many blocks: {error}"))?);
            let count = self
                .blocks
                .get(index)
                .map_or(0, |found| found.statements.len());
            for position in (0..=count).rev() {
                let Some(handler) = self.marks.at(block, position) else {
                    continue;
                };
                match self.needed_guard(block, position) {
                    None => {}
                    Some(Guard::Whole) => {
                        guard_statement(
                            self.locals,
                            self.blocks,
                            self.marks,
                            &call_dests,
                            (block, position),
                        )?;
                    }
                    Some(Guard::PerRead) => self.guard_reads(block, position, handler)?,
                }
            }
        }
        Ok(())
    }

    /// The operation that runs the accessor of the property `statement` writes, when
    /// that may have one.
    fn accessor_write(&self, statement: &Statement) -> Option<Rvalue> {
        let Statement::AssignPlace {
            place,
            value: Rvalue::Use(written),
        } = statement
        else {
            return None;
        };
        // The write that may follow reads the value again.
        let value = match written {
            Operand::Move(moved) => Operand::Copy(moved.clone()),
            Operand::Copy(_) | Operand::Const(_) => written.clone(),
        };
        let (Place::Field { base, .. } | Place::Index { base, .. }) = place else {
            return None;
        };
        let receiver = Operand::Copy(Place::Local(*base));
        if let Place::Field { field, .. } = place
            && (self.has_accessor(*base, *field)
                || self.may_refuse_write(*base, PropertyKey::Field(*field)))
        {
            return Some(Rvalue::AccessorSet {
                receiver,
                field: *field,
                value,
            });
        }
        self.keyed_accessor(place)
            .or_else(|| self.unbounded_key(place))
            .map(|key| Rvalue::KeyedAccessorSet {
                receiver,
                key,
                value,
            })
    }

    /// The key of `place`, a property of a declared object, when it is a text: one that
    /// names no field throws where the object, or the type of the read, has no room for it.
    fn unbounded_key(&self, place: &Place) -> Option<Operand> {
        let Place::Index { base, index, .. } = place else {
            return None;
        };
        let held = |local: LocalId| self.types.get(self.locals.get(local.index())?.ty);
        let is_object = matches!(held(*base), Some(Type::Class { .. } | Type::Union(_)));
        let is_text = matches!(
            index.local().and_then(held),
            Some(Type::String | Type::PropKey | Type::TypeParam { .. })
        );
        (is_object && is_text).then(|| index.as_ref().clone())
    }

    /// The key of `place`, a property of an erased value or of a record, when the
    /// program has an accessor of that name.
    fn keyed_accessor(&self, place: &Place) -> Option<Operand> {
        let (base, key, asked) = match place {
            Place::Field { base, field } => {
                (*base, self.names.key(*field)?, ReadKey::Named(*field))
            }
            Place::Index { base, index, .. } => {
                let local_ty = |local: LocalId| Some(self.locals.get(local.index())?.ty);
                let asked = ReadKey::of_operand(self.types, index, local_ty);
                (*base, index.as_ref().clone(), asked)
            }
            Place::Local(_) | Place::Global { .. } => return None,
        };
        (self.accessors.may_answer(asked) && self.may_store_accessor(base)).then_some(key)
    }

    /// Whether `local` holds an object whose type does not say if a property of it has
    /// an accessor: an erased value, or a record with text keys.
    fn may_store_accessor(&self, local: LocalId) -> bool {
        self.is_erased(local)
            || self.locals.get(local.index()).is_some_and(|decl| {
                matches!(self.types.get(decl.ty), Some(Type::Dict(named_by, _))
                    if self.types.get(*named_by).is_some_and(Type::is_text))
            })
    }

    /// Makes the first statement of `block`, a write, depend on `plain`, whether
    /// the property holds a value.
    fn write_if(
        &mut self,
        block: BlockId,
        plain: LocalId,
        handler: ExceptionHandler,
    ) -> Result<(), String> {
        let next = |blocks: &[BasicBlock]| {
            u32::try_from(blocks.len())
                .map(BlockId)
                .map_err(|error| format!("too many blocks: {error}"))
        };
        let join = next(self.blocks)?;
        let Some(split) = self.blocks.get_mut(block.index()) else {
            return Ok(());
        };
        let span = split.span;
        let rest = split.statements.split_off(1);
        let write = std::mem::take(&mut split.statements);
        let ending = split.terminator.take();
        let made = BlockId(join.0.saturating_add(1));
        split.terminator = Some(Terminator::Switch {
            cond: Operand::Copy(Place::Local(plain)),
            then_block: made,
            else_block: join,
        });
        for (id, statements, terminator) in [
            (join, rest, ending),
            (made, write, Some(Terminator::Goto(join))),
        ] {
            self.blocks.push(BasicBlock {
                id,
                statements,
                terminator,
                method_walk: false,
                span,
            });
        }
        self.marks.split(block, 1, join.index(), join);
        self.marks.record(made, 0, Some(handler));
        Ok(())
    }

    /// Whether an accessor may answer the property `field` of the value `local`
    /// holds.
    fn has_accessor(&self, local: LocalId, field: Symbol) -> bool {
        self.locals.get(local.index()).is_some_and(|decl| {
            self.getters
                .member_may_be_accessor(self.types, decl.ty, field)
        })
    }

    /// The type of the values of the record `local` holds, when there may be a getter
    /// among them, whatever its key. A record of typed values is no instance of a
    /// class, so only a stored getter can be in it. A value of another type throws as
    /// one that throws does.
    fn computed_values(&self, local: LocalId) -> Option<TypeId> {
        let decl = self.locals.get(local.index())?;
        let record = smelt_hir::type_normalize::peel_optional(self.types, decl.ty).0;
        let Some(Type::Dict(named_by, value)) = self.types.get(record) else {
            return None;
        };
        let may_compute = if is_untyped_record(self.types, record) {
            self.records_compute
        } else {
            self.types.get(*named_by).is_some_and(Type::is_text)
                && (self.getters.are_stored() || self.mixes_entries)
        };
        may_compute.then_some(*value)
    }

    /// Whether `local` holds a record that may have a getter.
    fn may_compute(&self, local: LocalId) -> bool {
        self.computed_values(local).is_some()
    }

    /// Whether the operation of `statement` runs an accessor.
    fn runs_accessor(&self, statement: &Statement) -> bool {
        if operation_reads(statement.value())
            .iter()
            .filter_map(|(object, _)| object.local())
            .any(|local| self.may_compute(local))
        {
            return true;
        }
        match statement.value() {
            // `null` has no keys to ask for.
            Some(
                Rvalue::DictProjection {
                    op: DictProjectionOp::OwnKeys | DictProjectionOp::OwnNames,
                    dict,
                }
                | Rvalue::DictContainsKey { dict, .. },
            ) => dict.local().is_some_and(|local| self.is_erased(local)),
            Some(Rvalue::OptionalField { receiver, field }) => receiver
                .local()
                .is_some_and(|local| self.has_accessor(local, *field)),
            // `Object.assign(target, ..)` writes whatever keys the sources have.
            Some(Rvalue::DictAssign {
                target,
                merge: RecordMerge::Assign,
                ..
            }) => {
                self.accessors.may_answer(ReadKey::Computed)
                    && target
                        .local()
                        .is_some_and(|local| self.may_store_accessor(local))
            }
            _ => false,
        }
    }

    /// The type of the property `field` of the value `local` holds, when its
    /// declaration alone says it.
    fn property_ty(&self, local: LocalId, field: Symbol) -> Option<TypeId> {
        let decl = self.locals.get(local.index())?;
        let owner = smelt_hir::type_normalize::peel_optional(self.types, decl.ty).0;
        let Some(Type::Class { name, .. }) = self.types.get(owner) else {
            return None;
        };
        self.property_types.get(&(*name, field)).copied()
    }

    /// What `position` of `block` needs, if it holds a read that can throw.
    fn needed_guard(&self, block: BlockId, position: usize) -> Option<Guard> {
        let found = self.blocks.get(block.index())?;
        let mut throws = false;
        if let Some(statement) = found.statements.get(position) {
            statement.reads(|read| {
                if let Read::Operand(operand) = read {
                    throws |= self.can_throw(operand);
                }
            });
            throws |= self.refusable(statement).is_some()
                || self.accessor_write(statement).is_some()
                || self.refuses_value(statement)
                || self.reads_stray(statement)
                || self.runs_accessor(statement);
            let whole = matches!(statement, Statement::Assign { value, .. } if !suspends(value));
            return throws.then_some(if whole { Guard::Whole } else { Guard::PerRead });
        }
        let terminator = found.terminator.as_ref()?;
        let guarded = matches!(
            terminator,
            Terminator::Call { callee, unwind: Some(_), .. }
                if !matches!(callee, Callee::Op(value, _) if suspends(value))
        );
        terminator.reads(|operand| throws |= self.can_throw(operand));
        (throws && !guarded).then_some(Guard::PerRead)
    }

    /// Whether reading `operand` can throw: it reads a member of an erased value,
    /// a typed property that may hold another value, one an accessor answers, or one
    /// of a record that may have getters, or its index does.
    fn can_throw(&self, operand: &Operand) -> bool {
        operand.place().is_some_and(|place| {
            self.is_stray(place)
                || match place {
                    Place::Field { base, field } => {
                        self.is_erased(*base)
                            || self.may_compute(*base)
                            || self.has_accessor(*base, *field)
                    }
                    Place::Index { base, index, .. } => {
                        self.is_erased(*base)
                            || self.may_compute(*base)
                            || self.unbounded_key(place).is_some()
                            || self.can_throw(index)
                    }
                    Place::Local(_) | Place::Global { .. } => false,
                }
        })
    }

    /// Whether `place` is a typed property that may hold a value of another type.
    fn is_stray(&self, place: &Place) -> bool {
        match place {
            Place::Field { base, field } => self.may_be_stray(*base, PropertyKey::Field(*field)),
            Place::Index { base, index, .. } => {
                self.may_be_stray(*base, PropertyKey::of_index(index))
            }
            Place::Local(_) | Place::Global { .. } => false,
        }
    }

    /// Whether the property `key` of the typed value `local` holds may be one.
    fn may_be_stray(&self, local: LocalId, key: PropertyKey<'_>) -> bool {
        self.locals
            .get(local.index())
            .is_some_and(|decl| self.strays.read_can_throw(decl.ty, key))
    }

    /// Whether `local` may hold a class whose static `key` refuses what the type of
    /// `local` admits.
    fn may_refuse_write(&self, local: LocalId, key: PropertyKey<'_>) -> bool {
        self.locals
            .get(local.index())
            .is_some_and(|decl| self.strays.write_can_throw(decl.ty, key))
    }

    /// Whether an operation of `statement` reads such a property.
    fn reads_stray(&self, statement: &Statement) -> bool {
        operation_reads(statement.value())
            .into_iter()
            .any(|(object, key)| {
                object
                    .local()
                    .is_some_and(|local| self.may_be_stray(local, key))
            })
    }

    /// The member of an erased value `statement` writes, as the local that holds
    /// the value and the member's key. The write throws when the value is absent
    /// or a primitive, which hold no member.
    fn refusable(&self, statement: &Statement) -> Option<(LocalId, Operand)> {
        let Statement::AssignPlace { place, .. } = statement else {
            return None;
        };
        match place {
            Place::Field { base, field } if self.is_erased(*base) => {
                Some((*base, self.names.key(*field)?))
            }
            Place::Index { base, index, .. } if self.is_erased(*base) => {
                Some((*base, index.as_ref().clone()))
            }
            Place::Local(_) | Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => {
                None
            }
        }
    }

    /// Whether `statement` is an operation on an erased value that throws for some
    /// values: a `delete` of a member or an `Object.assign` to it when the value is
    /// absent, a `structuredClone` when it holds a function. So is a `delete` of a
    /// property that a class seen as an object has as a static, and, in a program
    /// that freezes one, a function of `Object` that changes it. The conversion of an
    /// object runs its own method, which may throw.
    fn refuses_value(&self, statement: &Statement) -> bool {
        if let Some(Rvalue::DictRemoveKey { dict, key, .. }) = statement.value()
            && let Some(local) = dict.local()
            && self.may_refuse_write(local, PropertyKey::of_index(key))
        {
            return true;
        }
        if self.freezes
            && matches!(
                statement.value(),
                Some(
                    Rvalue::DictAssign {
                        merge: RecordMerge::Assign,
                        ..
                    } | Rvalue::DefineProperties { .. }
                        | Rvalue::SetPrototypeOf { .. }
                        | Rvalue::ObjectIntegritySet { .. }
                )
            )
        {
            return true;
        }
        if self.objects_convert && statement.value().is_some_and(|value| self.converts(value)) {
            return true;
        }
        matches!(
            statement,
            Statement::Assign {
                value: Rvalue::StructuredClone { typed: false, .. },
                ..
            }
        ) || matches!(
            statement,
            Statement::Assign {
                value: Rvalue::DictRemoveKey { dict: object, .. }
                    | Rvalue::DictAssign { target: object, .. },
                ..
            } if object.local().is_some_and(|local| self.is_erased(local))
        )
    }

    /// Whether `value` asks for the primitive of an object, which the object's own method
    /// answers and may refuse: a conversion, an operator, a `join`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an operation that is not here converts no object"
    )]
    fn converts(&self, value: &Rvalue) -> bool {
        let converted: &[&Operand] = match value {
            Rvalue::PrimitiveCast { op, operand }
                if op.converts_objects()
                    || op.gives_js_number()
                    || *op == PrimitiveCastOp::ToString =>
            {
                &[operand]
            }
            Rvalue::StringJoin { items, .. } => &[items],
            Rvalue::Binary { op, lhs, rhs }
                if !matches!(
                    op,
                    BinOp::Eq
                        | BinOp::NotEq
                        | BinOp::StrictEq
                        | BinOp::StrictNotEq
                        | BinOp::JsStrictEq
                        | BinOp::JsStrictNotEq
                        | BinOp::And
                        | BinOp::Or
                ) =>
            {
                &[lhs, rhs]
            }
            _ => &[],
        };
        converted.iter().any(|operand| {
            let local = operand.local().and_then(|own| self.locals.get(own.index()));
            local.is_some_and(|held| self.may_hold_object(held.ty))
        })
    }

    /// Whether a value of `ty` may be an object that only the running program knows the
    /// conversion of, or a list of some. The method of a class is called by name where the
    /// type is that class, and found by the program where it is one of several types.
    fn may_hold_object(&self, ty: TypeId) -> bool {
        let is_class = |part: &TypeId| {
            let held = self.types.get(self.types.stored(*part));
            matches!(held, Some(Type::Class { .. }))
        };
        match self.types.get(self.types.stored(ty)) {
            Some(Type::Unknown | Type::Dict(_, _)) => true,
            Some(Type::Optional(inner, _) | Type::List(inner)) => {
                is_class(inner) || self.may_hold_object(*inner)
            }
            Some(Type::Union(arms)) => {
                (arms.iter()).any(|arm| is_class(arm) || self.may_hold_object(*arm))
            }
            _ => false,
        }
    }

    /// Whether `local` holds an erased value.
    fn is_erased(&self, local: LocalId) -> bool {
        self.locals
            .get(local.index())
            .is_some_and(|decl| self.erased.member_read_can_throw(self.types, decl.ty))
    }

    /// Whether `place` is a property of an error that its type says is a text.
    fn is_error_text(&self, place: &Place) -> bool {
        let Place::Field { base, field } = place else {
            return false;
        };
        self.locals
            .get(base.index())
            .is_some_and(|held| is_error_text(self.types, self.names.symbols, held.ty, *field))
    }

    /// Takes each throwing read of `position` into a temporary of its own, read
    /// before it under `handler`.
    fn guard_reads(
        &mut self,
        block: BlockId,
        position: usize,
        handler: ExceptionHandler,
    ) -> Result<(), String> {
        let Some(found) = self.blocks.get(block.index()) else {
            return Ok(());
        };
        let span = found.span;
        let mut checks = Vec::new();
        let mut taken = Ok(());
        let mut plain = None;
        if let Some(mut statement) = found.statements.get(position).cloned() {
            statement.reads_mut(|read| {
                if let ReadMut::Operand(operand) = read
                    && taken.is_ok()
                {
                    taken = self.take_reads(operand, span, &mut checks);
                }
            });
            // The write itself comes last: its value is read before it throws.
            if taken.is_ok()
                && let Some((receiver, key)) = self.refusable(&statement)
            {
                taken = self.check_write(receiver, key, span, &mut checks);
            }
            if taken.is_ok()
                && let Some(op) = self.accessor_write(&statement)
            {
                let bool_ty = self.types.intern(Type::Bool);
                let dest = push_temp(self.locals, bool_ty, span)?;
                checks.push(Check {
                    op,
                    ty: Some(bool_ty),
                    dest,
                });
                plain = Some(dest);
            }
            if let Some(slot) = self
                .blocks
                .get_mut(block.index())
                .and_then(|holder| holder.statements.get_mut(position))
            {
                *slot = statement;
            }
        } else if let Some(mut terminator) = found.terminator.clone() {
            terminator.reads_mut(|operand| {
                if taken.is_ok() {
                    taken = self.take_reads(operand, span, &mut checks);
                }
            });
            if let Some(holder) = self.blocks.get_mut(block.index()) {
                holder.terminator = Some(terminator);
            }
        }
        taken?;
        let first_new = self.blocks.len();
        let tail = insert_checks(self.blocks, block, position, checks, Some(handler))?;
        self.marks.split(block, position, first_new, tail);
        plain.map_or(Ok(()), |test| self.write_if(tail, test, handler))
    }

    /// Adds to `checks` the one of a write of member `key` of `receiver`.
    fn check_write(
        &mut self,
        receiver: LocalId,
        key: Operand,
        span: Span,
        checks: &mut Vec<Check>,
    ) -> Result<(), String> {
        let none = self.types.intern(Type::UNDEFINED);
        checks.push(Check {
            op: Rvalue::PropertyWriteCheck {
                receiver: Operand::Copy(Place::Local(receiver)),
                key,
            },
            ty: None,
            dest: push_temp(self.locals, none, span)?,
        });
        Ok(())
    }

    /// Replaces the throwing read in `operand` by a temporary, and adds the read
    /// into it to `reads`. A typed read stays, and `reads` gets its check.
    fn take_reads(
        &mut self,
        operand: &mut Operand,
        span: Span,
        reads: &mut Vec<Check>,
    ) -> Result<(), String> {
        let (Operand::Copy(place) | Operand::Move(place)) = operand else {
            return Ok(());
        };
        if self.is_stray(place) {
            if let Place::Index { index, .. } = place {
                self.take_reads(index, span, reads)?;
            }
            let none = self.types.intern(Type::UNDEFINED);
            reads.push(Check {
                op: Rvalue::PropertyReadCheck {
                    read: Operand::Copy(place.clone()),
                },
                ty: None,
                dest: push_temp(self.locals, none, span)?,
            });
            return Ok(());
        }
        let is_text = self.is_error_text(place);
        let (Place::Field { base, .. } | Place::Index { base, .. }) = place else {
            return Ok(());
        };
        let ty = if is_text {
            self.types.intern(Type::String)
        } else if self.is_erased(*base) {
            self.types.intern(Type::Unknown)
        } else if let Some(value) = self.computed_values(*base) {
            value
        } else {
            let declared = match place {
                Place::Index { index, .. } => return self.take_reads(index, span, reads),
                Place::Field {
                    base: receiver,
                    field,
                } if self.has_accessor(*receiver, *field) => self.property_ty(*receiver, *field),
                Place::Local(_) | Place::Field { .. } | Place::Global { .. } => None,
            };
            let Some(known) = declared else {
                return Ok(());
            };
            known
        };
        let dest = push_temp(self.locals, ty, span)?;
        let read = std::mem::replace(operand, Operand::Copy(Place::Local(dest)));
        reads.push(Check {
            op: Rvalue::Use(read),
            ty: Some(ty),
            dest,
        });
        Ok(())
    }
}

/// Whether `value` suspends the body, so that its text cannot run in a closure.
const fn suspends(value: &Rvalue) -> bool {
    matches!(value, Rvalue::GeneratorYield { .. } | Rvalue::Await(_))
}

/// Whether the property `field` of an object of type `object` is one of the texts of an
/// error class of the language, whose properties no declaration lists.
pub(super) fn is_error_text(
    types: &TypeInterner,
    symbols: &SymbolInterner,
    object: TypeId,
    field: Symbol,
) -> bool {
    matches!(types.get(object), Some(Type::Class { name, .. })
        if symbols.get(*name).is_some_and(smelt_stdlib::is_error_class_name))
        && matches!(symbols.get(field), Some("name" | "message"))
}

#[cfg(test)]
mod tests;
