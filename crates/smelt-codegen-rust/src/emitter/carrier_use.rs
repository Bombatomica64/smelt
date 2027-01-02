//! Whether a program with generic items needs the erased runtime, decided
//! before any of it is written.
//!
//! [`crate::runtime_demand`] finds what the program's own types and operations
//! need. A program can need the erased runtime for one more reason: something
//! is done to a value of a type parameter that only an erased copy of it
//! answers. [`needs_the_carrier`] is that question, asked of every body the
//! program emits, inherited copies and closures included, once the generics
//! are decided ([`super::generic_decision`]).
//!
//! In a Python program it is asked of every value that goes to a place of another
//! type, of the operations of a union, which is an enum of its arms there, and of
//! the comparisons of objects.
//!
//! # The rule
//!
//! The answer is yes unless every operation that touches a type parameter, an
//! instance of a generic class or a Python union is known to need nothing. What is
//! known is in three places, each a match without a `_` arm or an allow-list whose
//! other side is yes:
//!
//! - [`FunctionEmitter::moves_of`]: the operations that move a value, and
//!   what each one moves where;
//! - [`FunctionEmitter::conversion_is_typed`]: the conversions between two types that
//!   keep the value as it is;
//! - [`FunctionEmitter::argument_needs`]: the ways an argument crosses a call.
//!
//! So an operation nobody thought of here adds the runtime to a program that
//! may not need it. It never leaves it out: a use the plan does not expect is an
//! error of the compiler (`RuntimeDemand::carrier`), which would refuse the
//! program.

use smelt_hir::{BinOp, DictProjectionOp};
use smelt_mir::GlobalProjection;

use super::call_decision::{StaticCall, for_each_emitted_body};
use super::coercion::{
    CallableStep, ContainerStep, Conversion, ListStep, OptionalStep, RecordStep, SharedObject,
};
use super::operators::{EqualityRule, Operation};
use super::python_value::PythonStep;
use super::static_call_args::StaticArgumentKind;
use super::*;

/// Whether some body of `mir`, whose generics `context` has decided, does
/// something to a value of a type parameter that needs the erased runtime.
pub(super) fn needs_the_carrier(mir: &Mir, context: &EmitContext) -> Result<bool, EmitError> {
    // Types are rendered only to be compared: what that mints is not emitted.
    let mark = context.minted.mark();
    let mut needed = false;
    for_each_emitted_body(mir, context, |body, _| {
        needed = needed || body.needs_the_carrier()?;
        Ok(())
    })?;
    context.minted.rollback_to(&mark);
    Ok(needed)
}

/// Values that move: the type each has, and the type of the place it goes to.
pub(super) type Moves = Vec<(TypeId, TypeId)>;

impl FunctionEmitter<'_> {
    /// Whether something in this body needs the erased runtime.
    fn needs_the_carrier(&self) -> Result<bool, EmitError> {
        match self.override_moves()? {
            Some(moves) if self.moves_need(&moves)? => return Ok(true),
            Some(_) => {}
            None => return Ok(self.needed(format_args!("a call passed on to an override"))),
        }
        for ty in self
            .function
            .locals
            .iter()
            .map(|local| local.ty)
            .chain([self.function.return_ty])
        {
            if self.is_generic(ty) {
                let text = self.rendered_type(ty)?;
                if text.holds_carrier() {
                    return Ok(self.needed(format_args!("a value of type `{text}`")));
                }
            }
        }
        for block in &self.function.blocks {
            for statement in &block.statements {
                if self.statement_needs(statement)? {
                    return Ok(true);
                }
            }
            if let Some(terminator) = &block.terminator
                && self.terminator_needs(terminator)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether a value of type `ty` is or holds one of a type parameter, or an
    /// instance of a class or an interface that has type parameters.
    pub(super) fn is_generic(&self, ty: TypeId) -> bool {
        // Asked of both sides of every move.
        let known = self.context.generic_types.borrow().get(&ty).copied();
        known.unwrap_or_else(|| {
            let answer = self.find_generic(ty);
            self.context.generic_types.borrow_mut().insert(ty, answer);
            answer
        })
    }

    /// [`Self::is_generic`], by a walk of all that `ty` holds.
    fn find_generic(&self, ty: TypeId) -> bool {
        self.find_component(ty, |found| {
            let declares = matches!(found, Type::TypeParam { .. })
                || matches!(found, Type::Class { name, args } if !args.is_empty()
                    || crate::classes::find_class(self.mir, *name)
                        .is_some_and(|class| !class.type_params.is_empty()));
            declares.then_some(())
        })
        .is_some()
    }

    /// Whether a value of type `ty` is or holds one of a type parameter, an instance
    /// of a generic class that is not given every argument, or a union of Python.
    ///
    /// An operation on any other value is one of the program's own types, which
    /// [`crate::runtime_demand`] answers for, an instance `Box<number>` included.
    fn is_open(&self, ty: TypeId) -> bool {
        self.find_component(ty, |found| {
            let is_open = matches!(found, Type::TypeParam { .. })
                || self.is_enum_of_python(found)
                || matches!(found, Type::Class { name, args }
                    if crate::classes::find_class(self.mir, *name)
                        .is_some_and(|class| class.type_params.len() > args.len()));
            is_open.then_some(())
        })
        .is_some()
    }

    /// Whether `ty` is a union of a Python program: an enum of its arms that needs
    /// nothing itself, so what is done to a value of it says what the program needs.
    /// A union of another language is written against the erased runtime.
    fn is_enum_of_python(&self, ty: &Type) -> bool {
        matches!(ty, Type::Union(_)) && crate::stdlib::is_python(self.mir)
    }

    /// Whether `ty` is or holds a union of a Python program.
    fn holds_enum(&self, ty: TypeId) -> bool {
        let is_enum = |found: &Type| self.is_enum_of_python(found).then_some(());
        self.find_component(ty, is_enum).is_some()
    }

    /// Whether a value of type `ty` is or holds a generic one or a union of Python.
    pub(super) fn holds_generic_or_enum(&self, ty: TypeId) -> bool {
        self.is_generic(ty) || self.holds_enum(ty)
    }

    /// Whether a value that goes to a place of type `ty` is asked if it needs the
    /// erased runtime: every value of a Python program, and a generic one of another.
    pub(super) fn is_asked_about(&self, ty: TypeId) -> bool {
        crate::stdlib::is_python(self.mir) || self.is_generic(ty)
    }

    /// Whether `local` is a value of a type parameter.
    fn is_parameter(&self, local: LocalId) -> Result<bool, EmitError> {
        Ok(matches!(
            self.mir.types.get(self.local_decl(local)?.ty),
            Some(Type::TypeParam { .. })
        ))
    }

    /// Whether `statement` needs the erased runtime.
    fn statement_needs(&self, statement: &Statement) -> Result<bool, EmitError> {
        match statement {
            Statement::Assign { dest, value } => {
                self.operation_needs(value, self.local_decl(*dest)?.ty)
            }
            Statement::AssignPlace { place, value } => {
                let slot = match place {
                    Place::Field { base, field } if self.is_parameter(*base)? => {
                        let Some((_, stored)) =
                            self.bound_store(self.local_decl(*base)?.ty, *field)
                        else {
                            return Ok(self.needed(format_args!("a write to {place:?}")));
                        };
                        stored
                    }
                    Place::Local(_) | Place::Field { .. } => self.place_ty(place)?,
                    Place::Index { .. } => {
                        if self.read_needs(&Operand::Copy(place.clone()))? {
                            return Ok(self.needed(format_args!("a write to {place:?}")));
                        }
                        self.place_ty(place)?
                    }
                    // An entry of a dictionary.
                    Place::Global { base, projection } => {
                        let Some(Type::Dict(key, held)) =
                            self.mir.types.get(self.global_ty(*base)?)
                        else {
                            return Ok(self.needed(format_args!("a write to {place:?}")));
                        };
                        if let GlobalProjection::Index { index, .. } = projection
                            && self.move_needs(self.operand_ty(index)?, *key)?
                        {
                            return Ok(true);
                        }
                        *held
                    }
                };
                self.operation_needs(value, slot)
            }
            Statement::DictEntryUpdate { base, .. } => Ok(self.is_open(self.local_decl(*base)?.ty)),
            Statement::StorageLive(_) => Ok(false),
        }
    }

    /// Whether `terminator` needs the erased runtime.
    fn terminator_needs(&self, terminator: &Terminator) -> Result<bool, EmitError> {
        let read = match terminator {
            Terminator::Return(value)
            | Terminator::Switch { cond: value, .. }
            | Terminator::Match {
                scrutinee: value, ..
            }
            | Terminator::Throw(value)
            | Terminator::Await { future: value, .. } => std::slice::from_ref(value),
            Terminator::Call { args, .. } => args,
            Terminator::Goto(_) => &[],
        };
        for operand in read {
            if self.read_needs(operand)? {
                return Ok(self.needed(format_args!("the read of {operand:?}")));
            }
        }
        match terminator {
            Terminator::Return(value) => {
                self.moves_need(&vec![(self.operand_ty(value)?, self.body_return_ty())])
            }
            Terminator::Call {
                callee, args, dest, ..
            } => self.call_needs(callee, args, self.local_decl(*dest)?.ty),
            Terminator::Switch { cond: asked, .. }
            | Terminator::Match {
                scrutinee: asked, ..
            }
            | Terminator::Throw(asked) => Ok(self.is_open(self.operand_ty(asked)?)),
            Terminator::Await { future, .. } => Ok(self.is_open(self.operand_ty(future)?)),
            Terminator::Goto(_) => Ok(false),
        }
    }

    /// Whether `value`, whose result goes to a place of type `slot`, needs the
    /// erased runtime.
    fn operation_needs(&self, value: &Rvalue, slot: TypeId) -> Result<bool, EmitError> {
        let is_python = crate::stdlib::is_python(self.mir);
        let mut concerned = is_python || self.is_generic(slot);
        let mut open = self.is_open(slot);
        let mut looks_up = false;
        let mut failed = None;
        value.reads(
            |operand| match (self.operand_ty(operand), self.read_needs(operand)) {
                (Ok(ty), Ok(needs)) => {
                    concerned |= self.is_generic(ty);
                    open |= self.is_open(ty);
                    looks_up |= needs;
                }
                (Err(error), _) | (_, Err(error)) => failed = Some(error),
            },
        );
        if let Some(error) = failed {
            return Err(error);
        }
        if looks_up {
            return Ok(self.needed(format_args!("a member read in {value:?}")));
        }
        if !concerned {
            return Ok(false);
        }
        if let Rvalue::UnknownCast {
            value: held,
            target,
        } = value
            && is_python
            && self.cast_needs(self.operand_ty(held)?, *target)?
        {
            return Ok(true);
        }
        match self.moves_of(value, slot)? {
            Some(moves) => self.moves_need(&moves),
            None => Ok((open || is_python && self.compares_objects(value)?)
                && self.needed(format_args!("{value:?}"))),
        }
    }

    /// Whether `value` is an equality of values that are or hold an object.
    fn compares_objects(&self, value: &Rvalue) -> Result<bool, EmitError> {
        let Rvalue::Binary {
            op: BinOp::Eq | BinOp::NotEq,
            lhs,
            rhs,
        } = value
        else {
            return Ok(false);
        };
        let is_object =
            |found: &Type| matches!(found, Type::Class { .. } | Type::PyValue).then_some(());
        Ok([self.operand_ty(lhs)?, self.operand_ty(rhs)?]
            .into_iter()
            .any(|ty| self.find_component(ty, is_object).is_some()))
    }

    /// Whether a cast of a value of type `source` to `target` needs the erased
    /// runtime: an object held by value is read as one of a class below by its
    /// members.
    fn cast_needs(&self, source: TypeId, target: TypeId) -> Result<bool, EmitError> {
        let class_of = |ty| match self.past_absence(ty) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        };
        if let (Some(own), Some(wanted)) = (class_of(source), class_of(target))
            && !self.mir.class_derives_from(own, wanted)
            && !(self.context.is_reference_class(own) && self.context.is_reference_class(wanted))
        {
            return Ok(self.needed(format_args!("a cast to a class below")));
        }
        self.conversion_needs(source, target)
    }

    /// The answer yes, for the reason `why`: a developer trace prints it.
    fn needed(&self, why: std::fmt::Arguments<'_>) -> bool {
        plan::trace_carrier(self.symbol_name(self.function.name).unwrap_or("?"), why);
        true
    }

    /// The values the operation `value`, whose result goes to a place of type
    /// `slot`, moves; `None` for one that needs the erased runtime or is not
    /// known to do without.
    ///
    /// Python's questions of a type parameter are methods of its type argument
    /// (`SmeltPyTyped`), so they move nothing and need nothing.
    ///
    /// Every operation is named, so a new one does not compile until someone says
    /// which of the two it is.
    #[expect(clippy::too_many_lines, reason = "one arm for each kind of operation")]
    fn moves_of(&self, value: &Rvalue, slot: TypeId) -> Result<Option<Moves>, EmitError> {
        let ty = |operand: &Operand| self.operand_ty(operand);
        let is_python = self.function.language == smelt_hir::Language::Python;
        let nothing = Moves::new;
        Ok(match value {
            // The value itself, or the function under another name.
            Rvalue::Use(moved)
            | Rvalue::StoreBack(moved)
            | Rvalue::FunctionNamedAs {
                function: moved, ..
            } => Some(vec![(ty(moved)?, slot)]),
            Rvalue::PresentValue { value: moved, .. } => Some(vec![(
                smelt_hir::type_normalize::peel_optional(&self.mir.types, ty(moved)?).0,
                smelt_hir::type_normalize::peel_optional(&self.mir.types, slot).0,
            )]),
            Rvalue::GlobalSet {
                global,
                value: moved,
            } => Some(vec![(ty(moved)?, self.global_ty(*global)?)]),

            // Something made of the values.
            Rvalue::Closure { .. } => Some(nothing()),
            Rvalue::List(items) => self
                .element_of(slot)
                .map_or(Ok(None), |element| self.each_to(items, element).map(Some))?,
            Rvalue::Tuple(items) => match self.past_absence(slot) {
                Some(Type::Tuple(elements)) if elements.len() == items.len() => Some(
                    items
                        .iter()
                        .zip(elements)
                        .map(|(item, element)| Ok((ty(item)?, *element)))
                        .collect::<Result<_, EmitError>>()?,
                ),
                _ => None,
            },
            Rvalue::Struct { fields, .. } => self.fields_filled(slot, fields)?,
            Rvalue::Dict(entries) => self.entries_filled(slot, entries)?,

            // A call of a function value.
            Rvalue::ClosureCall { callee, args } => {
                self.function_value_moves(callee, args, slot)?
            }

            // The value as it is, a size, a name, a position.
            Rvalue::GlobalGet { .. } | Rvalue::PyListStoreAt { .. } => Some(nothing()),
            Rvalue::Len { operand } => (!matches!(
                self.past_absence(ty(operand)?),
                Some(
                    Type::Unknown
                        | Type::Union(_)
                        | Type::TypeParam { .. }
                        | Type::IndexedAccess { .. }
                )
            ))
            .then(nothing),
            Rvalue::FunctionName { .. }
            | Rvalue::CollectionNext { .. }
            | Rvalue::CheckedCollectionNext { .. }
            | Rvalue::RemovalCount { .. } => Some(nothing()),

            // Into a list, out of one, or from one to another.
            Rvalue::ListPush { list, item } => self
                .element_of(ty(list)?)
                .map(|element| Ok::<_, EmitError>(vec![(ty(item)?, element)]))
                .transpose()?,
            Rvalue::ListCopy { list } => Some(vec![(ty(list)?, slot)]),
            Rvalue::ListConcat { left, right } => Some(vec![(ty(left)?, slot), (ty(right)?, slot)]),
            Rvalue::PythonListRead { list, .. } => self
                .element_of(ty(list)?)
                .map(|element| vec![(element, slot)]),
            Rvalue::PythonSliceAssign { list, items, .. } => Some(vec![(ty(items)?, ty(list)?)]),
            Rvalue::TupleIndex { tuple, index } => match self.past_absence(ty(tuple)?) {
                Some(Type::Tuple(elements)) => {
                    elements.get(*index).map(|element| vec![(*element, slot)])
                }
                _ => None,
            },

            // A record or a map by its key.
            Rvalue::DictProjection {
                op: DictProjectionOp::Keys | DictProjectionOp::ForInKeys,
                ..
            }
            | Rvalue::CollectionAt { .. } => Some(nothing()),
            Rvalue::PythonDictRead { dict, key } => match self.past_absence(ty(dict)?) {
                Some(Type::Dict(own, held)) => Some(vec![(ty(key)?, *own), (*held, slot)]),
                _ => None,
            },
            Rvalue::DictSetDefault { dict, key, default } => match self.past_absence(ty(dict)?) {
                Some(Type::Dict(own, held)) => {
                    Some(vec![(ty(key)?, *own), (ty(default)?, *held), (*held, slot)])
                }
                _ => None,
            },

            Rvalue::BoundField { .. } | Rvalue::BoundMethod { .. } | Rvalue::BoundValue { .. } => {
                self.bound_moves(value, slot)?
            }
            Rvalue::AccessorFunction { .. } => Some(nothing()),

            Rvalue::Binary { op, lhs, rhs } => {
                self.equality_is_typed(*op, lhs, rhs, slot)?.then(nothing)
            }
            // Python's, by the type argument.
            Rvalue::PyStr { .. }
            | Rvalue::PyRepr { .. }
            | Rvalue::PyExceptionNew { .. }
            | Rvalue::PyExceptionArgsNew { .. }
            | Rvalue::PyExceptionClassNew { .. }
            | Rvalue::PyValueInstance { .. }
            | Rvalue::PyValueTypeName { .. }
            | Rvalue::PyValueRead { .. }
            | Rvalue::PyValueCall { .. }
            | Rvalue::PyValueMeasured { .. }
            | Rvalue::PyValueMethod { .. }
            | Rvalue::PyValueContains { .. }
            | Rvalue::PyValueUnpack { .. }
            | Rvalue::PyValueIterate { .. }
            | Rvalue::PySorted { .. }
            | Rvalue::PyListSort { .. }
            | Rvalue::PyExtremum { .. }
            | Rvalue::PythonListExtrema { .. }
            | Rvalue::PyCollectionNew { .. }
            | Rvalue::PyCollectionOp { .. }
            | Rvalue::PyLibraryCall { .. }
            | Rvalue::PyBytesLiteral { .. } => Some(nothing()),
            // Every item is one of the tuple's.
            Rvalue::PythonUnpack { items, .. } => {
                let item = match self.past_absence(ty(items)?) {
                    Some(Type::List(item) | Type::Generator { yield_ty: item, .. }) => Some(*item),
                    _ => None,
                };
                match (item, self.past_absence(slot)) {
                    (Some(given), Some(Type::Tuple(taken))) => {
                        Some(taken.iter().map(|part| (given, *part)).collect())
                    }
                    _ => None,
                }
            }
            // A check answers nothing. The call of a function value answers what
            // the function that takes its arguments packed does.
            Rvalue::PyCallBinding { step, args } => match (step, args.last()) {
                (smelt_hir::PyCallStep::Held, Some(packed)) => {
                    match self.past_absence(ty(packed)?) {
                        Some(Type::Function(signature)) => Some(vec![(signature.return_ty, slot)]),
                        _ => None,
                    }
                }
                _ => Some(nothing()),
            },
            // An item of another type than the list's is found through its enum.
            Rvalue::ListContains { list, item } | Rvalue::ListIndex { list, item, .. }
                if is_python =>
            {
                let (held, sought) = (self.element_of(ty(list)?), ty(item)?);
                let is_enum =
                    self.holds_enum(sought) || held.is_some_and(|own| self.holds_enum(own));
                (!is_enum || held == Some(sought)).then(nothing)
            }
            Rvalue::UnionArmTest { .. } if is_python => Some(nothing()),
            Rvalue::UnionMethod {
                receiver,
                method,
                args,
                ..
            } => self.union_method_moves(receiver, *method, args, slot)?,
            // The encoder of each arm, or the number each arm holds.
            Rvalue::PyJsonDumps { value: held, .. } => (!self.is_generic(ty(held)?)).then(nothing),
            Rvalue::NumericExtrema { .. } if is_python => Some(nothing()),
            // The keys, the values or the entries of the collection itself.
            Rvalue::CollectionIterator { .. } if is_python => Some(nothing()),
            Rvalue::GeneratorNext { .. }
            | Rvalue::GeneratorValue { .. }
            | Rvalue::GeneratorDone { .. }
            | Rvalue::GeneratorStarted { .. }
            | Rvalue::GeneratorYield { .. }
            | Rvalue::GeneratorCollect { .. }
                if is_python =>
            {
                self.generator_moves(value, slot)?
            }
            // Only a list that an erased view is linked to is looked at, and the
            // link asks for the runtime (`Need::ListLinks`).
            Rvalue::ListCheck { .. } => Some(nothing()),
            Rvalue::UnknownCast {
                value: held,
                target,
            } if is_python => Some(vec![(ty(held)?, *target), (*target, slot)]),
            Rvalue::ListSlice { .. }
            | Rvalue::ListReverse { .. }
            | Rvalue::ListReversed { .. }
            | Rvalue::ListCopyWithin { .. }
            | Rvalue::ListResize { .. }
            | Rvalue::ListClear { .. }
            | Rvalue::ListRepeat { .. }
            | Rvalue::PyListDeleteAt { .. }
            | Rvalue::PythonSliceDelete { .. }
            | Rvalue::PythonStepSlice { .. }
            | Rvalue::ListFromLength { .. }
            | Rvalue::ListFlat { .. }
            | Rvalue::ListPop { .. }
            | Rvalue::ListShift { .. }
            | Rvalue::PyListPopAt { .. }
            | Rvalue::ListSplice { .. }
            | Rvalue::ListUnshift { .. }
            | Rvalue::ListExtend { .. }
            | Rvalue::ListInsert { .. }
            | Rvalue::ListWith { .. }
            | Rvalue::ListFill { .. }
            | Rvalue::ListRemove { .. }
            | Rvalue::ListCount { .. }
            | Rvalue::ListSort { .. }
            | Rvalue::ListSorted { .. }
            | Rvalue::ListEnumerate { .. }
            | Rvalue::ListZip { .. }
            | Rvalue::ListCallback { .. }
            | Rvalue::ListReduce { .. }
            | Rvalue::ListIterator { .. }
            | Rvalue::TupleToList { .. } => self.list_moves(value, slot)?,
            Rvalue::DictContainsKey { .. }
            | Rvalue::EnumeratedKeyKept { .. }
            | Rvalue::DictRemoveKey { .. }
            | Rvalue::DictSet { .. }
            | Rvalue::DictGet { .. }
            | Rvalue::DictPop { .. }
            | Rvalue::DictProjection { .. }
            | Rvalue::DictCopy { .. }
            | Rvalue::DictClear { .. }
            | Rvalue::DictPopItem { .. }
            | Rvalue::DictUpdate { .. }
            | Rvalue::DictAssign { .. }
            | Rvalue::ListPairsToDict { .. }
            | Rvalue::DictEntryPush { .. } => self.dict_moves(value, slot)?,
            Rvalue::Set { .. }
            | Rvalue::SetAdd { .. }
            | Rvalue::SetBinary { .. }
            | Rvalue::SetClear { .. }
            | Rvalue::SetContains { .. }
            | Rvalue::SetCopy { .. }
            | Rvalue::SetDisjoint { .. }
            | Rvalue::SetProjection { .. }
            | Rvalue::SetRelation { .. }
            | Rvalue::SetRemove { .. }
            | Rvalue::SetUpdate { .. }
            | Rvalue::ListToSet { .. } => self.set_moves(value, slot)?,
            Rvalue::OptionalIndex { .. }
            | Rvalue::OptionalField { .. }
            | Rvalue::OptionalCoalesce { .. }
            | Rvalue::RecordSpread { .. }
            | Rvalue::IsEmpty { .. }
            | Rvalue::Unary { .. } => self.optional_moves(value, slot)?,
            // The trait of a `Date` bound (`DateLike`) gives the date itself.
            Rvalue::DateFromValue { .. }
            | Rvalue::DateGetPart { .. }
            | Rvalue::DateSetPart { .. }
            | Rvalue::DateSetTime { .. }
            | Rvalue::DateTimezoneOffset { .. }
            | Rvalue::DateToIsoString { .. }
            | Rvalue::DateToString { .. }
            | Rvalue::DateToUtcString { .. } => {
                let date = crate::type_param_uses::date_read(value)
                    .map(ty)
                    .transpose()?;
                date.is_some_and(|read| self.is_date(read)).then(nothing)
            }
            Rvalue::PrimitiveCast { op, operand } => {
                self.cast_is_typed(*op, operand, slot)?.then(nothing)
            }
            // An erased copy answers these, or nobody has shown that none is
            // needed.
            Rvalue::AbortOp { .. }
            | Rvalue::AccessorSet { .. }
            | Rvalue::ArgumentsObject { .. }
            | Rvalue::ArrayLength { .. }
            | Rvalue::AsyncOp { .. }
            | Rvalue::Await { .. }
            | Rvalue::Base64Transcode { .. }
            | Rvalue::BigIntCall { .. }
            | Rvalue::BindOwnThis { .. }
            | Rvalue::BindThis { .. }
            | Rvalue::BindingCheck { .. }
            | Rvalue::BlobFromParts { .. }
            | Rvalue::BlobOp { .. }
            | Rvalue::BoxPrimitive { .. }
            | Rvalue::BuiltinNamespace { .. }
            | Rvalue::ByteArrayOp { .. }
            | Rvalue::CallableObjectAssign { .. }
            | Rvalue::ClassValue { .. }
            | Rvalue::ClosureCallRest { .. }
            | Rvalue::ClosureCallSpread { .. }
            | Rvalue::CollectionIterator { .. }
            | Rvalue::ConcatSpread { .. }
            | Rvalue::ConsoleText { .. }
            | Rvalue::ConsoleValue
            | Rvalue::Construct { .. }
            | Rvalue::ConstructSpread { .. }
            | Rvalue::ConstructLike { .. }
            | Rvalue::CryptoOp { .. }
            | Rvalue::DataViewAccess { .. }
            | Rvalue::DateFromParts { .. }
            | Rvalue::DateNow
            | Rvalue::DateResetNow
            | Rvalue::DateResetTimezoneOffset
            | Rvalue::DateSetNow { .. }
            | Rvalue::DateSetTimezoneOffset { .. }
            | Rvalue::DateTimezoneContext { .. }
            | Rvalue::DefineProperties { .. }
            | Rvalue::PropertyDescriptor { .. }
            | Rvalue::ReflectDefine { .. }
            | Rvalue::ReflectGet { .. }
            | Rvalue::ReflectSet { .. }
            | Rvalue::ErasedArrayLike { .. }
            | Rvalue::RequireList { .. }
            | Rvalue::ErasedFunctionMethodCall { .. }
            | Rvalue::ErasedIterableTake { .. }
            | Rvalue::ErasedIterate { .. }
            | Rvalue::ErasedPatternCall { .. }
            | Rvalue::EventEmitterNew
            | Rvalue::EventEmitterOp { .. }
            | Rvalue::ErrorNew { .. }
            | Rvalue::ExternalClassInstance { .. }
            | Rvalue::FastCheckNamespace
            | Rvalue::FastCheckRun { .. }
            | Rvalue::FormDataNew
            | Rvalue::FormDataOp { .. }
            | Rvalue::FunctionTableLookup { .. }
            | Rvalue::GeneratorCollect { .. }
            | Rvalue::GeneratorCompleted { .. }
            | Rvalue::GeneratorDone { .. }
            | Rvalue::GeneratorFromProtocol { .. }
            | Rvalue::GeneratorNext { .. }
            | Rvalue::GeneratorStarted { .. }
            | Rvalue::GeneratorTake { .. }
            | Rvalue::GeneratorValue { .. }
            | Rvalue::GeneratorYield { .. }
            | Rvalue::GeneratorYielded { .. }
            | Rvalue::GlobalObject
            | Rvalue::GlobalPattern { .. }
            | Rvalue::GlobalTextPush { .. }
            | Rvalue::HeadersNew { .. }
            | Rvalue::HeadersOp { .. }
            | Rvalue::HostConstruct { .. }
            | Rvalue::HostGlobalPresent { .. }
            | Rvalue::HostGlobalRead { .. }
            | Rvalue::HostGlobalWrite { .. }
            | Rvalue::HostModuleCall { .. }
            | Rvalue::HttpCreateFetchServer { .. }
            | Rvalue::HttpCreateServer { .. }
            | Rvalue::HttpGetText { .. }
            | Rvalue::HttpServerOp { .. }
            | Rvalue::IncomingMessageOp { .. }
            | Rvalue::InstanceOf { .. }
            | Rvalue::InstanceOfValue { .. }
            | Rvalue::JsonIndent { .. }
            | Rvalue::JsonParse { .. }
            | Rvalue::JsonStringify { .. }
            | Rvalue::ListBoolFold { .. }
            | Rvalue::ListContains { .. }
            | Rvalue::ListFromLengthMap { .. }
            | Rvalue::ListIndex { .. }
            | Rvalue::ListProjection { .. }
            | Rvalue::ListRandomChoice { .. }
            | Rvalue::ListRange { .. }
            | Rvalue::ListSearch { .. }
            | Rvalue::ListSum { .. }
            | Rvalue::ListToTuple { .. }
            | Rvalue::ListVacate { .. }
            | Rvalue::ListWithCapacity { .. }
            | Rvalue::MethodCheck { .. }
            | Rvalue::MethodPlaceholder
            | Rvalue::NumberToLocaleString { .. }
            | Rvalue::NumericAbs { .. }
            | Rvalue::NumericAtan2 { .. }
            | Rvalue::NumericExtrema { .. }
            | Rvalue::NumericFormat { .. }
            | Rvalue::NumericHypot { .. }
            | Rvalue::NumericPow { .. }
            | Rvalue::NumericPredicate { .. }
            | Rvalue::NumericRandom
            | Rvalue::NumericRandomInt { .. }
            | Rvalue::NumericRound { .. }
            | Rvalue::NumericToStringRadix { .. }
            | Rvalue::NumericUnaryFunc { .. }
            | Rvalue::ObjectFromPrototype { .. }
            | Rvalue::ObjectIntegrityGuard { .. }
            | Rvalue::KeyedAccessorSet { .. }
            | Rvalue::ObjectIntegritySet { .. }
            | Rvalue::ObjectIntegrityTest { .. }
            | Rvalue::ObjectToStringTag { .. }
            | Rvalue::OptionalDefault { .. }
            | Rvalue::OptionalMethod { .. }
            | Rvalue::ParseIntRadix { .. }
            | Rvalue::ProcessArgv
            | Rvalue::ProcessEnv
            | Rvalue::ProcessEnvRead { .. }
            | Rvalue::ProcessStream { .. }
            | Rvalue::PropertyKept { .. }
            | Rvalue::EntriesKept { .. }
            | Rvalue::PropertyReadAt { .. }
            | Rvalue::PropertyReadCheck { .. }
            | Rvalue::PropertyWriteCheck { .. }
            | Rvalue::PrototypeSentinel { .. }
            | Rvalue::PyExceptionArgs { .. }
            | Rvalue::PyExceptionCaughtBy { .. }
            | Rvalue::PyExceptionClassBelow { .. }
            | Rvalue::PyExceptionClassName { .. }
            | Rvalue::PyExceptionClassOf { .. }
            | Rvalue::PyExceptionContext { .. }
            | Rvalue::PyExceptionDefaultText { .. }
            | Rvalue::PyExceptionFromInstance { .. }
            | Rvalue::PyExceptionHandling { .. }
            | Rvalue::PyExceptionInstance { .. }
            | Rvalue::PyExceptionTraceback { .. }
            | Rvalue::PyExceptionTypeName { .. }
            | Rvalue::PyExceptionValue { .. }
            | Rvalue::PyFormat { .. }
            | Rvalue::PyFormatDynamic { .. }
            | Rvalue::PyJsonLoads { .. }
            | Rvalue::PyMemoContains { .. }
            | Rvalue::PyMemoGet { .. }
            | Rvalue::PyMemoStore { .. }
            | Rvalue::PyNumericCall { .. }
            | Rvalue::PyStrByteLen { .. }
            | Rvalue::PyStrCall { .. }
            | Rvalue::PyStrCharAt { .. }
            | Rvalue::PyStrSlice { .. }
            | Rvalue::PyWrite { .. }
            | Rvalue::PythonDivision { .. }
            | Rvalue::PythonSequenceRead { .. }
            | Rvalue::RegExpCompile { .. }
            | Rvalue::RegexExec { .. }
            | Rvalue::RegexFind { .. }
            | Rvalue::RegexIsMatch { .. }
            | Rvalue::RegexMatchAll { .. }
            | Rvalue::RegexReplace { .. }
            | Rvalue::RegexReplaceCallback { .. }
            | Rvalue::RegexSplit { .. }
            | Rvalue::RegexTest { .. }
            | Rvalue::RequestNew { .. }
            | Rvalue::RequestOp { .. }
            | Rvalue::RequirePromiseReceiver { .. }
            | Rvalue::ResponseNew { .. }
            | Rvalue::ResponseOp { .. }
            | Rvalue::ServerResponseOp { .. }
            | Rvalue::SetPrototypeOf { .. }
            | Rvalue::SqliteOp { .. }
            | Rvalue::SqliteOpen { .. }
            | Rvalue::StaticDispatch { .. }
            | Rvalue::StreamWrite { .. }
            | Rvalue::StringAffix { .. }
            | Rvalue::StringCase { .. }
            | Rvalue::StringCharAt { .. }
            | Rvalue::StringCharCodeAt { .. }
            | Rvalue::StringChars { .. }
            | Rvalue::StringCodePointAt { .. }
            | Rvalue::StringContains { .. }
            | Rvalue::StringFromCodes { .. }
            | Rvalue::StringIsWellFormed { .. }
            | Rvalue::StringJoin { .. }
            | Rvalue::StringLocaleCompare { .. }
            | Rvalue::StringNormalize { .. }
            | Rvalue::StringNormalizeTo { .. }
            | Rvalue::StringPad { .. }
            | Rvalue::StringPredicate { .. }
            | Rvalue::StringRemoveAffix { .. }
            | Rvalue::StringRepeat { .. }
            | Rvalue::StringReplace { .. }
            | Rvalue::StringSearch { .. }
            | Rvalue::StringSlice { .. }
            | Rvalue::StringSplit { .. }
            | Rvalue::StringToWellFormed { .. }
            | Rvalue::StringTrim { .. }
            | Rvalue::StructuredClone { .. }
            | Rvalue::SymbolDescribed { .. }
            | Rvalue::SymbolDescription { .. }
            | Rvalue::SymbolFor { .. }
            | Rvalue::SymbolKeyFor { .. }
            | Rvalue::SymbolUnique { .. }
            | Rvalue::TestRuntimeCheck { .. }
            | Rvalue::TextDecoderNew { .. }
            | Rvalue::TextDecoderOp { .. }
            | Rvalue::TextEncoderNew
            | Rvalue::TextEncoderOp { .. }
            | Rvalue::ThisRead
            | Rvalue::TupleContains { .. }
            | Rvalue::TupleSlice { .. }
            | Rvalue::TupleToSet { .. }
            | Rvalue::TypedArrayNew { .. }
            | Rvalue::TypeofValue { .. }
            | Rvalue::UnionArmTest { .. }
            | Rvalue::UnknownCast { .. }
            | Rvalue::ClaimedRead { .. }
            | Rvalue::UnknownIs { .. }
            | Rvalue::UnmodeledImport
            | Rvalue::UriTranscode { .. }
            | Rvalue::UrlField { .. }
            | Rvalue::UrlNew { .. }
            | Rvalue::UrlOp { .. }
            | Rvalue::UrlSearchParamsNew { .. }
            | Rvalue::UrlSearchParamsOp { .. }
            | Rvalue::VitestAsymmetricEqual { .. }
            | Rvalue::VitestMockCalledTimes { .. }
            | Rvalue::VitestMockCalledWith { .. }
            | Rvalue::VitestMockFn { .. }
            | Rvalue::VitestMockLastResolvedWith { .. }
            | Rvalue::VitestRestoreAllMocks
            | Rvalue::VitestSpyOn { .. }
            | Rvalue::WalkGoesOn { .. }
            | Rvalue::WeakCollection { .. } => None,
        })
    }

    /// `ty` without the optional layers around it.
    fn past_absence(&self, ty: TypeId) -> Option<&Type> {
        self.mir
            .types
            .get(smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0)
    }

    /// The type of what a list or a set of type `ty` holds.
    pub(super) fn element_of(&self, ty: TypeId) -> Option<TypeId> {
        match self.past_absence(ty) {
            Some(Type::List(element) | Type::Set(element)) => Some(*element),
            _ => None,
        }
    }

    /// Every one of `values`, moved to a place of type `slot`.
    fn each_to(&self, values: &[Operand], slot: TypeId) -> Result<Moves, EmitError> {
        values
            .iter()
            .map(|value| Ok((self.operand_ty(value)?, slot)))
            .collect()
    }

    /// The fields of a new instance of type `slot`, filled with `values`.
    pub(super) fn fields_filled(
        &self,
        slot: TypeId,
        values: &[(Symbol, Operand)],
    ) -> Result<Option<Moves>, EmitError> {
        let Some(declared) = self.structural_record_fields(slot) else {
            return Ok(None);
        };
        let mut moves = Moves::new();
        for (name, value) in values {
            let Some(field) = declared.iter().find(|field| field.name == *name) else {
                return Ok(None);
            };
            moves.push((self.operand_ty(value)?, field.ty));
        }
        // Any other field starts at the default value of its type.
        let is_filled = declared.iter().all(|field| {
            values.iter().any(|(name, _)| *name == field.name) || self.default_is_typed(field.ty)
        });
        Ok(is_filled.then_some(moves))
    }

    /// The entries of a new dictionary or record of type `slot`.
    fn entries_filled(
        &self,
        slot: TypeId,
        entries: &[(Operand, Operand)],
    ) -> Result<Option<Moves>, EmitError> {
        if let Some(Type::Dict(key, held)) = self.past_absence(slot) {
            return entries
                .iter()
                .flat_map(|(name, value)| [(name, *key), (value, *held)])
                .map(|(value, at)| Ok((self.operand_ty(value)?, at)))
                .collect::<Result<_, EmitError>>()
                .map(Some);
        }
        let Some(declared) = self.structural_record_fields(slot) else {
            return Ok(None);
        };
        let mut moves = Moves::new();
        for (key, value) in entries {
            let Operand::Const(Constant::String(name)) = key else {
                return Ok(None);
            };
            let named = |field: &&MirField| {
                self.symbol_source_name(field.name)
                    .is_ok_and(|text| text == name)
            };
            let Some(field) = declared.iter().find(named) else {
                return Ok(None);
            };
            moves.push((self.operand_ty(value)?, field.ty));
        }
        Ok(Some(moves))
    }

    /// The arguments given to the function value `callee`, and its answer.
    fn function_value_moves(
        &self,
        callee: &Operand,
        args: &[Operand],
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let Some(Type::Function(signature)) = self.past_absence(self.operand_ty(callee)?) else {
            return Ok(None);
        };
        if self.is_erased_unknown_rest_function(signature)
            || !signature
                .params
                .iter()
                .skip(args.len())
                .all(|param| self.default_is_typed(*param))
        {
            return Ok(None);
        }
        let mut moves = vec![(signature.return_ty, slot)];
        for (given, param) in args.iter().zip(&signature.params) {
            moves.push((self.operand_ty(given)?, *param));
        }
        Ok(Some(moves))
    }

    /// Whether the operator `op` is an equality of typed values: Python's, which
    /// the type argument answers, the identity of two objects or two functions, or
    /// whether an optional is absent.
    fn equality_is_typed(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
        slot: TypeId,
    ) -> Result<bool, EmitError> {
        let operation = self.operation(op, lhs, rhs, slot)?;
        let left = self.operand_ty(lhs)?;
        // Rust's own `==` of a type that derives it, or the walk of its parts.
        if matches!(op, BinOp::Eq | BinOp::NotEq)
            && left == self.operand_ty(rhs)?
            && matches!(
                operation,
                Operation::Infix(_) | Operation::Equality(EqualityRule::Contents)
            )
        {
            return Ok(self.contents_stay_typed(left));
        }
        if matches!(
            operation,
            Operation::Equality(EqualityRule::HoldsContents(_))
        ) {
            let held = self.present(left);
            return Ok(
                held == self.present(self.operand_ty(rhs)?) && self.contents_stay_typed(held)
            );
        }
        // The address of each function, without what stands for it erased.
        if operation == Operation::Equality(EqualityRule::FunctionKeys) {
            let is_function = |ty| matches!(self.past_absence(ty), Some(Type::Function(_)));
            return Ok(is_function(left) && is_function(self.operand_ty(rhs)?));
        }
        Ok(matches!(operation, Operation::Equality(rule) if rule.is_typed()))
    }

    /// Whether one of `moves` needs the erased runtime.
    fn moves_need(&self, moves: &Moves) -> Result<bool, EmitError> {
        for (source, target) in moves {
            if self.move_needs(*source, *target)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether a value of type `source` needs the erased runtime to be at a
    /// place of type `target`.
    pub(super) fn move_needs(&self, source: TypeId, target: TypeId) -> Result<bool, EmitError> {
        if source == target || !(self.is_asked_about(source) || self.is_asked_about(target)) {
            return Ok(false);
        }
        self.conversion_needs(source, target)
    }

    /// Whether the conversion of a value of type `source` to one of type `target`
    /// needs the erased runtime.
    fn conversion_needs(&self, source: TypeId, target: TypeId) -> Result<bool, EmitError> {
        let (own, wanted) = (self.rendered_type(source)?, self.rendered_type(target)?);
        if own.holds_carrier() || wanted.holds_carrier() {
            return Ok(self.needed(format_args!("a move of `{own}` to `{wanted}`")));
        }
        if own == wanted {
            return Ok(false);
        }
        let scope = self.render_scope();
        let conversion = self.convert(source, target, &scope)?;
        if matches!(conversion, Conversion::Record(RecordStep::Copied)) {
            let _copied = self.enter_type_expansion(source, target);
            return match self.record_copy_moves(source, target, &scope)? {
                Some(moves) => self.moves_need(&moves),
                None => Ok(self.needed(format_args!("the copy of `{own}` as `{wanted}`"))),
            };
        }
        // A list of the items, each converted.
        if let Conversion::Container(ContainerStep::List(ListStep::Copied | ListStep::Renamed)) =
            conversion
            && let (Some(Type::List(held)), Some(Type::List(item))) =
                (self.mir.types.get(source), self.mir.types.get(target))
        {
            return self.move_needs(*held, *item);
        }
        if let Some(moves) = self.parts_moved(&conversion, source, target, &scope)? {
            return self.moves_need(&moves);
        }
        if let Conversion::Union(step) = &conversion
            && let Some(moves) = self.arms_moved(step, source, target)
        {
            return self.moves_need(&moves);
        }
        if let Conversion::Optional(step) = conversion
            && let Some((value, place)) = self.layers_moved(step, source, target)
        {
            return self.move_needs(value, place);
        }
        if matches!(conversion, Conversion::Callable(CallableStep::Adapted)) {
            return Ok(self.function_needs(source, target)?
                && self.needed(format_args!("a function `{own}` called as `{wanted}`")));
        }
        Ok(!self.conversion_is_typed(source, target, &conversion)
            && self.needed(format_args!("`{own}` to `{wanted}`: {conversion:?}")))
    }

    /// The value that converts where `step` takes the optional `source` to
    /// `target`, and what to: Rust's `Option` carries the absent values. `None`
    /// for a step that moves nothing else, or that asks an erased value.
    fn layers_moved(
        &self,
        step: OptionalStep,
        source: TypeId,
        target: TypeId,
    ) -> Option<(TypeId, TypeId)> {
        let inside = |ty| match self.mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => *inner,
            _ => ty,
        };
        match step {
            OptionalStep::Payload => Some((inside(source), inside(target))),
            OptionalStep::PresentConverted => Some((source, inside(target))),
            OptionalStep::OneAbsence => Some((inside(source), target)),
            OptionalStep::NarrowedOfBoth { .. } => Some((self.present(source), target)),
            OptionalStep::IntoOuter => Some((self.present(source), inside(target))),
            OptionalStep::IntoInner | OptionalStep::OneLayer => {
                Some((self.present(source), self.present(target)))
            }
            OptionalStep::Same
            | OptionalStep::Flat
            | OptionalStep::Present
            | OptionalStep::Unwrapped
            | OptionalStep::UnwrappedConverted
            | OptionalStep::BoundArm
            | OptionalStep::SettledLayers
            | OptionalStep::ByAbsence
            | OptionalStep::ErasedInner
            | OptionalStep::TagOfTwo
            | OptionalStep::Tag => None,
        }
    }

    /// Whether `conversion`, of a `source` to a `target`, keeps the value typed.
    fn conversion_is_typed(&self, source: TypeId, target: TypeId, conversion: &Conversion) -> bool {
        match conversion {
            Conversion::Same
            | Conversion::Present { .. }
            | Conversion::PyInt(_)
            | Conversion::Member
            | Conversion::Number(_)
            | Conversion::Text(_)
            | Conversion::Exception
            | Conversion::Python(PythonStep::Read | PythonStep::Store)
            | Conversion::Callable(CallableStep::Handle)
            | Conversion::Container(ContainerStep::List(
                ListStep::Alias { .. } | ListStep::Itself,
            ))
            | Conversion::Optional(
                OptionalStep::Same
                | OptionalStep::Flat
                | OptionalStep::Present
                | OptionalStep::Unwrapped,
            )
            | Conversion::Record(
                RecordStep::Handle
                | RecordStep::Reentered { hoisted: true }
                | RecordStep::Shared(
                    SharedObject::Handle
                    | SharedObject::Upcast
                    | SharedObject::Widened
                    | SharedObject::Viewed,
                ),
            ) => true,
            // A type parameter tells which absent value it holds by its policy. Where
            // Python declares no absent value stands the default of the type.
            Conversion::Absent(_) => {
                matches!(self.mir.types.get(target), Some(Type::Optional(..)))
                    || crate::stdlib::is_python(self.mir)
                        && !matches!(self.mir.types.get(target), Some(Type::TypeParam { .. }))
                        && self.default_is_typed(target)
            }
            Conversion::Truth => self.truth(source).is_ok_and(|truth| truth.is_typed()),
            Conversion::Key { .. }
            | Conversion::KeyOfUnion
            | Conversion::Python(PythonStep::Cross(_))
            | Conversion::ThroughErased
            | Conversion::Erase
            | Conversion::Recover
            | Conversion::Host(_)
            | Conversion::Container(_)
            | Conversion::Optional(_)
            | Conversion::Union(_)
            | Conversion::HeldContainer
            | Conversion::Callable(_)
            | Conversion::Record(_) => false,
        }
    }

    /// Whether the call `callee(args)`, whose result goes to a `dest`, needs the
    /// erased runtime.
    fn call_needs(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest: TypeId,
    ) -> Result<bool, EmitError> {
        match callee {
            Callee::Op(operation, _) => self.operation_needs(operation, dest),
            Callee::Indirect(function) => {
                let Some(moves) = self.function_value_moves(function, args, dest)? else {
                    return Ok(self.is_open(self.operand_ty(function)?));
                };
                self.moves_need(&moves)
            }
            Callee::BaseInit(function) => {
                let Some(params) = self
                    .function_by_id(*function)
                    .map(|found| self.base_initializer_params(found))
                    .transpose()?
                else {
                    return Ok(self.needed(format_args!("an unknown base constructor")));
                };
                let given = args.get(1..).unwrap_or_default();
                let mut moves = Moves::new();
                for (arg, param) in given.iter().zip(&params) {
                    moves.push((self.operand_ty(arg)?, *param));
                }
                Ok(self.moves_need(&moves)?
                    || (params
                        .iter()
                        .skip(given.len())
                        .any(|param| self.is_generic(*param))
                        && self.needed(format_args!("a missing argument of {callee:?}"))))
            }
            Callee::Builtin(builtin) => {
                // An enum of Python is printed by the texts of its arms.
                let prints = matches!(builtin, BuiltinFn::ConsoleLog { .. });
                for arg in args {
                    let given = self.operand_ty(arg)?;
                    let is_printed =
                        prints && self.holds_enum(given) && self.type_has_py_repr(given);
                    if self.is_open(given) && !is_printed {
                        return Ok(self.needed(format_args!("an argument of {callee:?}")));
                    }
                }
                Ok(false)
            }
            Callee::Static(..) => self
                .static_call_of(callee, args, Some(dest))?
                .map_or(Ok(false), |call| self.static_call_needs(call, dest)),
        }
    }

    /// Whether `call`, whose result goes to a `dest`, needs the erased runtime.
    fn static_call_needs(&self, call: StaticCall<'_>, dest: TypeId) -> Result<bool, EmitError> {
        let function = call.function;
        let name = self.symbol_name(function.name).unwrap_or("?");
        // An own parameter that is no Rust generic, or that this call does not
        // give, is given the erased value where the signature names it.
        let names_one = function
            .params
            .iter()
            .filter_map(|param| function.locals.get(param.index()))
            .map(|param| param.ty)
            .chain([function.return_ty])
            .any(|ty| self.is_open(ty));
        let pinned = self.call_monomorphization(call)?;
        if !function.type_params.is_empty()
            && (names_one && pinned.is_none() || self.names_the_carrier(call, pinned.as_ref())?)
        {
            return Ok(self.needed(format_args!("the call of `{name}` gives no type")));
        }
        // A static method is named through its class, whose parameters nothing
        // at the call gives.
        if self.is_static_of_a_generic_class(function) {
            return Ok(self.needed(format_args!("the static call of `{name}`")));
        }
        let kinds = self.call_arguments(call)?.kinds;
        let receivers = call.args.len().saturating_sub(kinds.len());
        for (arg, kind) in call.args.iter().skip(receivers).zip(&kinds) {
            if self.argument_needs(call, arg, kind)? {
                return Ok(self.needed(format_args!("an argument of `{name}`")));
            }
        }
        if matches!(function.origin, HirOrigin::ClassConstructor { .. }) {
            return Ok(false);
        }
        self.move_needs(self.static_call_result_ty(call, dest)?, dest)
    }

    /// Whether an argument of type `given` needs the erased runtime to cross
    /// into its callee as `kind`.
    fn argument_needs(
        &self,
        call: StaticCall<'_>,
        arg: &Operand,
        kind: &StaticArgumentKind,
    ) -> Result<bool, EmitError> {
        let given = self.operand_ty(arg)?;
        match kind {
            // As it stands, or a function called at the types it has.
            StaticArgumentKind::Surplus
            | StaticArgumentKind::AsIs
            | StaticArgumentKind::CalleeGeneric { .. }
            | StaticArgumentKind::MonomorphizingPassthrough { .. } => Ok(false),
            StaticArgumentKind::BorrowedCallback {
                target_ty,
                under_bindings,
            } => {
                let pinned = self.call_monomorphization(call)?;
                let bindings = pinned.as_ref().map(|found| &found.bindings);
                self.callback_needs(arg, *target_ty, true, bindings.filter(|_| *under_bindings))
            }
            StaticArgumentKind::MemberCallback {
                target_ty,
                bindings,
            } => self.callback_needs(arg, *target_ty, true, Some(bindings)),
            StaticArgumentKind::ClassCallback {
                target_ty,
                bindings,
            } => self.callback_needs(arg, *target_ty, false, Some(bindings)),
            StaticArgumentKind::OwnedGenericCallback {
                substituted_target_ty,
                ..
            } => self.move_needs(given, *substituted_target_ty),
            StaticArgumentKind::AtType(target)
            | StaticArgumentKind::Coerced { target_ty: target }
            | StaticArgumentKind::ErasedFunctionDefault { target_ty: target }
            | StaticArgumentKind::HeldCallbacks {
                instantiated_ty: target,
                ..
            }
            | StaticArgumentKind::MutableReference {
                substituted_target_ty: target,
                ..
            } => self.move_needs(given, *target),
            StaticArgumentKind::Erased
            | StaticArgumentKind::ErasedCopy { .. }
            | StaticArgumentKind::GenericUnion { .. } => Ok(true),
        }
    }

    /// Whether `function` is a static method of a class that has type parameters.
    fn is_static_of_a_generic_class(&self, function: &MirFunction) -> bool {
        matches!(
            function.origin,
            HirOrigin::ClassStaticMethod { class, .. }
                if crate::classes::find_class(self.mir, class)
                    .is_some_and(|found| !found.type_params.is_empty())
        )
    }
}
