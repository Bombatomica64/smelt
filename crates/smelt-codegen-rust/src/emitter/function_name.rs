//! Emission of JavaScript `Function.prototype.name` reads ([`Rvalue::FunctionName`]).
//!
//! A function's name is fixed when the function value is created: a
//! declaration's own name, or the binding or property name the spec's
//! `NamedEvaluation` hands an anonymous function (`const f = () => 1` is `"f"`).
//! The frontend records it on the closure (`MirClosure::name`), so a read whose
//! operand provably holds one closure definition is a compile-time string, the
//! constant a hand port would write.
//!
//! A read off a class field or a module global (a static field) holds the
//! closure every store into that slot creates, when the stores agree
//! ([`super::slot_function_names`]).
//!
//! A read whose operand's closure is not statically known (a function
//! parameter, a list element, a local reassigned to different functions) reads
//! the name the closure's creation registered for its allocation
//! (`smelt_named_function` / `smelt_typed_function_name`): a typed `Rc<dyn Fn>`
//! or `&dyn Fn` handle has no name storage of its own. An anonymous function
//! answers the empty string.

use super::operators::FunctionKeyForm;
use super::slot_function_names::{CalledBody, FunctionSlot, HeldFunction, OwnBody, SlotFunctions};
use super::*;
use crate::rust::RustExpr;
use smelt_hir::FunctionLength;
use smelt_mir::DeclaredValue;

/// How many `a = b` copies are followed back to a closure definition.
const COPY_CHAIN_LIMIT: usize = 16;

/// The function a record is built from.
#[derive(Clone, Copy)]
pub(super) enum FunctionValue<'a> {
    /// An operand of the MIR.
    Operand(&'a Operand),
    /// A value already rendered.
    Text(&'a RustExpr),
}

/// The function value an operand provably holds.
enum StaticFunction<'m> {
    /// A closure definition (a function expression, an adapter, an item
    /// wrapper).
    Closure(&'m MirClosure),
    /// What a module global holds.
    Global(u32),
    /// A field read off a class instance (`k.m`): a method value, or a data
    /// field holding a function.
    Method {
        /// The instance local the field is read off.
        base: LocalId,
        /// The field read.
        field: Symbol,
    },
}

/// The `Function.prototype.length` a closure reports: its recorded length (a
/// builtin's specified one), else its leading required parameters, else the
/// parameters before a rest parameter. A bound function's is its target's
/// (`FunctionEmitter::static_length_of`); this is what its parameters imply.
pub(super) fn closure_length(closure: &MirClosure) -> usize {
    match closure.length {
        Some(FunctionLength::Declared(length)) => length,
        Some(FunctionLength::Bound { .. }) | None => closure
            .required_params
            .unwrap_or_else(|| closure.rest.unwrap_or(closure.params.len())),
    }
}

/// The `Function.prototype.length` a static signature implies when the value
/// behind it is unknown: its leading required parameters, else the parameters
/// before a rest parameter.
pub(super) fn signature_length(function: &smelt_hir::FunctionType) -> usize {
    function
        .required_params
        .unwrap_or_else(|| function.rest.unwrap_or(function.params.len()))
}

impl FunctionEmitter<'_> {
    /// Emit `operand.name` for a function operand, typed at `dest_ty`.
    pub(super) fn function_name_expr(
        &self,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // A descriptor can give a function another name (`Object.defineProperty`).
        if self.context.demand().has(Need::DefineProperties)
            && matches!(self.mir.types.get(dest_ty), Some(Type::String))
        {
            return Ok(RustExpr::atom(format!(
                "smelt_defined_name({})",
                self.lent_argument(operand)?
            )));
        }
        let Some(name) = self.static_function_name(operand)? else {
            if let Some(read) = self.dynamic_function_name_expr(operand)? {
                return Ok(match self.mir.types.get(dest_ty) {
                    Some(Type::String) => {
                        RustExpr::atom(format!("JsString::from({})", read.delimited()))
                    }
                    _ => read,
                });
            }
            return Ok(match self.mir.types.get(dest_ty) {
                Some(Type::String) => RustExpr::js_string_literal(""),
                _ => RustExpr::string_literal(""),
            });
        };
        Ok(match self.mir.types.get(dest_ty) {
            Some(Type::String) => RustExpr::js_string_literal(&name),
            _ => RustExpr::string_literal(&name),
        })
    }

    /// Emit `function` with the name of `source` ([`Rvalue::FunctionNamedAs`]),
    /// recorded for its allocation in a program that reads function names.
    pub(super) fn function_named_as_expr(
        &self,
        function: &Operand,
        source: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let value = self.operand_expr(function)?;
        if !self.context.demand().has(Need::FunctionNames) || !self.is_callable_handle(dest_ty)? {
            return Ok(value);
        }
        let name = match self.static_function_name(source)? {
            Some(name) => RustExpr::string_literal(&name),
            None => match self.dynamic_function_name_expr(source)? {
                Some(read) => read,
                None => return Ok(value),
            },
        };
        Ok(RustExpr::atom(format!(
            "smelt_named_function({value}, {name})",
            value = value.delimited(),
            name = name.delimited()
        )))
    }

    /// The run-time name of a typed function value whose closure is not
    /// statically known (a parameter, a list element, a reassigned field): the
    /// name its creation registered (`smelt_typed_function_name`, see
    /// `FunctionEmitter::register_typed_function_name`), `""` for an anonymous
    /// function. `None` when the operand is not an `Rc<dyn Fn>` or `&dyn Fn`
    /// handle, or the program carries no name table.
    pub(super) fn dynamic_function_name_expr(
        &self,
        operand: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let ty = self.operand_ty(operand)?;
        // The erased callable of an all-rest function holds its allocation.
        if self.context.demand().has(Need::FunctionNames)
            && matches!(self.mir.types.get(ty), Some(Type::Function(_)))
            && self.callee_uses_erased_call_method(operand)?
        {
            return Ok(Some(RustExpr::atom(format!(
                "smelt_typed_function_name(&*{}.callback)",
                self.operand_expr(operand)?.tight()
            ))));
        }
        self.registered_function_name(&self.operand_expr(operand)?, ty)
    }

    /// [`Self::dynamic_function_name_expr`] of a function of type `ty` already
    /// rendered to `text`.
    pub(super) fn registered_function_name(
        &self,
        text: &RustExpr,
        ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.context.demand().has(Need::FunctionNames) {
            return Ok(None);
        }
        if !self.is_callable_handle(ty)? {
            return Ok(None);
        }
        Ok(Some(RustExpr::atom(format!(
            "smelt_typed_function_name(&*{})",
            text.tight()
        ))))
    }

    /// The name of the one function `operand` can hold, when that is known
    /// ([`Self::static_function_value`]).
    pub(super) fn static_function_name(
        &self,
        operand: &Operand,
    ) -> Result<Option<String>, EmitError> {
        Ok(match self.static_function_value(operand)? {
            Some(StaticFunction::Closure(closure)) => self.static_name_of(closure)?,
            Some(StaticFunction::Global(global)) => {
                match self.slot_closure(FunctionSlot::Global(global)) {
                    Some(closure) => self.static_name_of(closure)?,
                    None => None,
                }
            }
            Some(StaticFunction::Method { base, field }) => {
                match self.method_value_name(base, field)? {
                    Some(name) => Some(name),
                    None => match self.field_slot_closure(base, field)? {
                        Some(closure) => self.static_name_of(closure)?,
                        None => None,
                    },
                }
            }
            None => None,
        })
    }

    /// The `Function.prototype.length` of the one closure `operand` can hold,
    /// when that is known (followed as [`Self::static_function_name`] is).
    pub(super) fn static_closure_length(
        &self,
        operand: &Operand,
    ) -> Result<Option<usize>, EmitError> {
        Ok(match self.static_function_value(operand)? {
            Some(StaticFunction::Closure(closure)) => self.static_length_of(closure)?,
            Some(StaticFunction::Global(global)) => {
                match self.slot_closure(FunctionSlot::Global(global)) {
                    Some(closure) => self.static_length_of(closure)?,
                    None => None,
                }
            }
            Some(StaticFunction::Method { base, field }) => {
                match self.field_slot_closure(base, field)? {
                    Some(closure) => self.static_length_of(closure)?,
                    None => None,
                }
            }
            None => None,
        })
    }

    /// The one function value `operand` can hold, when that is known.
    ///
    /// Only a local assigned exactly once is followed, through plain copies, to
    /// its `Rvalue::Closure` or a field read off a class instance: a local
    /// written twice may hold either value at the read, and a parameter is
    /// written by the caller.
    fn static_function_value(
        &self,
        operand: &Operand,
    ) -> Result<Option<StaticFunction<'_>>, EmitError> {
        let (Operand::Copy(mut place) | Operand::Move(mut place)) = operand.clone() else {
            return Ok(None);
        };
        for _ in 0..COPY_CHAIN_LIMIT {
            if let Place::Field { base, field } = place {
                return Ok(Some(StaticFunction::Method { base, field }));
            }
            let Place::Local(local) = place else {
                return Ok(None);
            };
            match self.single_assigned_value(local) {
                Some(Rvalue::Closure { id, .. }) => {
                    let closure = self
                        .mir
                        .closures
                        .get(id_index(id.0, "closure index does not fit usize")?)
                        .ok_or_else(|| EmitError::new("function name read of a missing closure"))?;
                    return Ok(Some(StaticFunction::Closure(closure)));
                }
                // A receiver installed for its calls leaves it that function.
                Some(
                    Rvalue::Use(Operand::Copy(source) | Operand::Move(source))
                    | Rvalue::BindThis {
                        callee: Operand::Copy(source) | Operand::Move(source),
                        ..
                    }
                    | Rvalue::BindOwnThis {
                        callee: Operand::Copy(source) | Operand::Move(source),
                    },
                ) => {
                    place = source.clone();
                }
                Some(Rvalue::GlobalGet { global }) => {
                    return Ok(Some(StaticFunction::Global(*global)));
                }
                _ => return Ok(None),
            }
        }
        Ok(None)
    }

    /// Whether `operand` can only hold functions that `accepts` takes
    /// ([`SlotFunctions::only_holds`]).
    pub(super) fn only_holds(
        &self,
        operand: &Operand,
        accepts: impl Fn(CalledBody<'_>) -> bool,
    ) -> bool {
        self.held_function(operand)
            .is_some_and(|held| self.slot_functions().only_holds(self.mir, &held, accepts))
    }

    /// Where the function `operand` holds comes from.
    fn held_function(&self, operand: &Operand) -> Option<HeldFunction> {
        let closure = self.closure.and_then(|id| self.mir.closure(id));
        let own = OwnBody::with(&self.function.blocks, closure, |local| {
            self.is_changed_elsewhere(local)
        });
        HeldFunction::of(self.mir, &own, &self.function.locals, operand)
    }

    /// The closure that `operand` is, where this body creates it and puts no
    /// other function in that local.
    pub(super) fn created_closure(&self, operand: &Operand) -> Option<&MirClosure> {
        match self.held_function(operand)? {
            HeldFunction::Body(BodyOwner::Closure(id)) => self.mir.closure(id),
            HeldFunction::Body(BodyOwner::Function(_))
            | HeldFunction::Global(_)
            | HeldFunction::Field { .. }
            | HeldFunction::Answer(_)
            | HeldFunction::Captured(..) => None,
        }
    }

    /// The declared value ([`crate::declared_values`]) of the function `operand`
    /// holds, with the key of its item, where every function it can hold is a value of one item
    /// ([`SlotFunctions::one_item`]).
    pub(super) fn declared_item(&self, operand: &Operand) -> Option<(usize, DeclaredValue)> {
        if self.mir.declared_item_values.is_empty() {
            return None;
        }
        let held = self.held_function(operand)?;
        let key = self
            .slot_functions()
            .one_item(self.mir, &held)?
            .function_item_key?;
        Some((key, *self.mir.declared_item_values.get(&key)?))
    }

    /// What the program stores into its slots.
    fn slot_functions(&self) -> &SlotFunctions {
        self.context
            .slot_functions
            .get_or_init(|| SlotFunctions::of(self.mir))
    }

    /// The closure every store into `slot` creates, when they agree on one
    /// ([`super::slot_function_names`]).
    fn slot_closure(&self, slot: FunctionSlot) -> Option<&MirClosure> {
        let id = self.slot_functions().closure(slot)?;
        self.mir.closures.get(usize::try_from(id.0).ok()?)
    }

    /// The closure a data field of a class instance holds (`k.handler`, or
    /// `K.handler` on a per-evaluation statics frame), when every store into
    /// the field agrees on one.
    ///
    /// Only a class's own declared field counts: an interface or object-literal
    /// record can be written through an erased live view, a store no MIR body
    /// spells.
    fn field_slot_closure(
        &self,
        base: LocalId,
        field: Symbol,
    ) -> Result<Option<&MirClosure>, EmitError> {
        Ok(self
            .is_class_data_field(base, field)?
            .then(|| self.slot_closure(FunctionSlot::Field(field)))
            .flatten())
    }

    /// Whether `field` of the local `base` is a data field a class declares.
    fn is_class_data_field(&self, base: LocalId, field: Symbol) -> Result<bool, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty) else {
            return Ok(false);
        };
        Ok(self.mir.has_class(*name)
            && !self.is_interface_record_type(base_ty)
            && !self.is_erased_class_type(base_ty)
            && self.class_has_named_field(base_ty, field))
    }

    /// A closure's `Function.prototype.name` (`""` when anonymous).
    pub(super) fn closure_source_name(&self, closure: &MirClosure) -> String {
        closure
            .name
            .and_then(|name| self.symbol_source_name(name).ok())
            .unwrap_or_default()
            .to_owned()
    }

    /// The name of a method read off a class instance (`k.m`): the method's
    /// property name, whichever class in the chain declares it. A data field
    /// holding a function reports the stored function's name, which is not
    /// known here.
    fn method_value_name(&self, base: LocalId, field: Symbol) -> Result<Option<String>, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty) else {
            return Ok(None);
        };
        if self.class_has_named_field(base_ty, field)
            || self.find_class_method_function(*name, field).is_none()
        {
            return Ok(None);
        }
        let written = self.symbol_source_name(field)?;
        let spelled = if written.starts_with('#') {
            smelt_hir::declared_private_name(written)
        } else {
            written
        };
        Ok(Some(spelled.to_owned()))
    }

    /// Whether a statement of another body can write `local`: a closure created
    /// here does, or it is captured in a cell others write.
    fn is_changed_elsewhere(&self, local: LocalId) -> bool {
        self.local_binding(local)
            .map_or(true, |binding| binding.shared_cell().is_some())
            || self
                .context
                .shared_locals
                .get_or_init(|| smelt_mir::opt::shared_locals::SharedLocals::of(self.mir))
                .is_written_by_closures(self.mir, &self.function.blocks, local)
    }

    /// The value of the one assignment writing a function local.
    ///
    /// `let f: F;` writes an `undefined` placeholder first; TypeScript's
    /// definite-assignment check rejects a read before the real assignment, so
    /// that write is never observed and does not count. Any other second write
    /// (`f = g` later) answers `None`, as does a write through a dict entry.
    ///
    /// A local some closure writes, or one captured in a cell others write, can
    /// hold another value by now.
    pub(super) fn single_assigned_value(&self, local: LocalId) -> Option<&Rvalue> {
        if self.is_changed_elsewhere(local) {
            return None;
        }
        let writes: Vec<&Rvalue> = self
            .function
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(|statement| {
                if let Statement::Assign { dest, value } = statement
                    && *dest == local
                {
                    return Some(value);
                }
                if let Statement::AssignPlace {
                    place: Place::Local(dest),
                    value,
                } = statement
                    && *dest == local
                {
                    return Some(value);
                }
                None
            })
            .collect();
        // A dict entry bound to the local is a write the index counts and this
        // scan does not; it disqualifies the local.
        if writes.len() != self.local_assignment_count(local) {
            return None;
        }
        let mut observed = writes
            .into_iter()
            .filter(|value| !matches!(value, Rvalue::Use(Operand::Const(Constant::Undefined))));
        let value = observed.next()?;
        observed.next().is_none().then_some(value)
    }
}

impl FunctionEmitter<'_> {
    /// A function value used at an object type (`const n: { name: string;
    /// length: number } = hello`): the record built from the properties every
    /// function owns.
    ///
    /// TypeScript accepts a function at an object type whose members are all
    /// `Function.prototype` members or optional, so the record's `name` and
    /// `length` are read off the function and every other field takes its
    /// `undefined` (an optional member the function lacks). With the `operand`
    /// at hand the reads are the ones `f.name` and `f.length` emit (a static
    /// name, the recorded arity). Of a value already rendered to `text` (the
    /// payload of an optional function) the name is the registered one, the
    /// arity the signature's, and the record is still that function.
    ///
    /// A string or an array `operand` whose record declares only `length` is
    /// read the same way.
    ///
    /// A `target` that may be absent holds the record as a present value.
    ///
    /// Answers `None` when `target` is not a record type or has a required
    /// member other than `name` and `length`, which keeps the caller's
    /// conversion.
    pub(super) fn function_record_expr(
        &self,
        value: FunctionValue<'_>,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let function = match self.mir.types.get(source) {
            Some(Type::Function(function)) => Some(function),
            Some(Type::String | Type::List(_))
                if matches!(value, FunctionValue::Operand(_)) && self.indexes_utf16() =>
            {
                None
            }
            _ => return Ok(None),
        };
        if let Some(&Type::Optional(present, _)) = self.mir.types.get(target) {
            let record = self.function_record_expr(value, source, present)?;
            return Ok(record.map(|built| RustExpr::atom(format!("Some({})", built.delimited()))));
        }
        let Some(Type::Class { name: class, args }) = self.mir.types.get(target) else {
            return Ok(None);
        };
        if self.is_erased_class_type(target)
            || (!self.is_interface_record_type(target) && !self.mir.has_class(*class))
        {
            return Ok(None);
        }
        let Some(fields) = self.structural_record_fields(target) else {
            return Ok(None);
        };
        let signature_length = function.map_or(0, |signature| {
            signature
                .required_params
                .unwrap_or_else(|| signature.rest.unwrap_or(signature.params.len()))
        });
        let mut parts = Vec::new();
        let mut reads_bound = false;
        // Every read is of one evaluation of a rendered value.
        let bound = RustExpr::path("smelt_function");
        for field in fields {
            let field_ty = self.mir.types.get(field.ty);
            let read = match (self.symbol_source_name(field.name)?, field_ty) {
                ("name", Some(Type::String)) if function.is_some() => Some(match value {
                    FunctionValue::Operand(operand) => {
                        self.function_name_expr(operand, field.ty)?
                    }
                    FunctionValue::Text(_) => {
                        match self.registered_function_name(&bound, source)? {
                            Some(name) => {
                                reads_bound = true;
                                RustExpr::atom(format!("JsString::from({})", name.delimited()))
                            }
                            None => RustExpr::js_string_literal(""),
                        }
                    }
                }),
                ("length", Some(Type::Float | Type::Int)) => Some(match value {
                    FunctionValue::Operand(operand) => self.len_expr(operand, field.ty)?,
                    FunctionValue::Text(_) if matches!(field_ty, Some(Type::Float)) => {
                        RustExpr::atom(format!("{signature_length}.0"))
                    }
                    FunctionValue::Text(_) => RustExpr::atom(format!("{signature_length}")),
                }),
                // Only a function's other members are known to be missing: a
                // string and an array have prototype methods
                // (`builtin_value_at_record` reads those).
                _ if function.is_none() => return Ok(None),
                _ => None,
            };
            let accessor = crate::accessor_prelude::is_accessor_field(self.mir, *class, field.name);
            let presence = crate::presence_storage::is_presence_field(self.mir, *class, field.name);
            let stored = match read {
                // A member the function owns is a present key; one it does
                // not own is absent.
                Some(own) if presence => crate::presence_storage::present_expr(&own),
                None if presence => RustExpr::path(crate::presence_storage::ABSENT),
                Some(own) if accessor => crate::accessor_prelude::constant_expr(&own),
                Some(own) => {
                    self.record_field_value_at_slot_abi(own.into_string(), target, &field)?
                }
                // An optional member the function does not own reads `undefined`.
                None if matches!(field_ty, Some(Type::Optional(..))) => {
                    let default = self.default_value(field.ty)?;
                    if accessor {
                        crate::accessor_prelude::stored_expr(self.mir, &field, &default)
                    } else {
                        default
                    }
                }
                // A required member this conversion cannot read (a
                // `Function.prototype` method): keep the caller's conversion.
                None => return Ok(None),
            };
            let field_name = self.context.names().field_text(self.mir, field.name);
            parts.push(format!(
                "{field_name}: {stored}",
                stored = stored.delimited()
            ));
        }
        // The record IS the function in JavaScript: it carries the function's
        // identity, so `===` and `Object.is` still see one object
        // (`crate::function_identity`).
        if function.is_some() && self.context.carries_function_identity(*class) {
            let token = match value {
                FunctionValue::Operand(operand) => {
                    self.function_identity_key_text(operand, FunctionKeyForm::Token)?
                }
                FunctionValue::Text(_) => {
                    reads_bound = true;
                    self.function_reference_token(&bound, source)?
                }
            };
            parts.push(format!(
                "{}: {token}",
                crate::function_identity::FUNCTION_IDENTITY_FIELD
            ));
        }
        let record = self.finish_record_literal(*class, args.len(), target, parts)?;
        Ok(Some(
            if let FunctionValue::Text(text) = value
                && reads_bound
            {
                RustExpr::atom(format!(
                    "{{ let smelt_function = {}; {} }}",
                    text.cloned_value().delimited(),
                    record.delimited()
                ))
            } else {
                record
            },
        ))
    }
}
